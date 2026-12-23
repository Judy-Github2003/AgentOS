use super::*;
use serde_json::json;
use std::collections::VecDeque;

const TOKEN: &str = "ntn_Synthetic_Test_Only";
const ID: &str = "b2d0a1f4-9c3e-4c07-9a1d-5f6e7c8b9a01";

#[derive(Default)]
struct Mock {
    queue: VecDeque<Response>,
    requests: Vec<String>,
    pauses: Vec<u64>,
}
impl Transport for Mock {
    fn get(&mut self, r: &Request<'_>, _: Instant) -> Result<Response> {
        let key = match r {
            Request::Page {
                size,
                cursor,
                token,
            } => {
                assert!(*token == TOKEN);
                format!("page/{size}/{}", cursor.unwrap_or(""))
            }
            Request::Plugin { id, token } => {
                assert!(*token == TOKEN);
                format!("plugin/{id}")
            }
            Request::Archive(url) => {
                assert!(signed_url(url));
                "s3".into()
            }
            Request::AnonymousProbe => panic!("unexpected anonymous request"),
        };
        self.requests.push(key);
        Ok(self
            .queue
            .pop_front()
            .expect("unexpected additional request"))
    }
    fn pause(&mut self, seconds: u64) {
        self.pauses.push(seconds);
    }
}
fn mocked(responses: Vec<Response>) -> Client<'static, Mock> {
    Client::new(
        TOKEN,
        Mock {
            queue: responses.into(),
            ..Default::default()
        },
        60,
    )
    .unwrap()
}
fn response(status: u16, value: Value) -> Response {
    Response {
        status,
        retry_after: None,
        body: value.to_string().into_bytes(),
    }
}
fn plugin(id: &str) -> Plugin {
    Plugin {
        id: id.to_owned(),
        name: "Example".into(),
        description: "Synthetic".into(),
        version_id: "V".repeat(64),
    }
}
fn page(plugins: Vec<Plugin>, next: Option<&str>) -> Response {
    response(
        200,
        json!({"object":"list","type":"plugin","results":plugins,"next_cursor":next,"has_more":next.is_some(),"request_id":"ignored"}),
    )
}
fn signed(host_path: &str) -> String {
    format!(
        "https://{host_path}?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Expires=3600&X-Amz-Signature={}",
        "a".repeat(64)
    )
}
fn link() -> String {
    signed(
        "s3.us-west-2.amazonaws.com/notion-temporary-files/public-api/plugin-directories/a/b/engineering.tar.gz",
    )
}
fn directory(id: &str, version: &str, url: &str) -> Response {
    response(
        200,
        json!({"id":id,"version_id":version,"url":url,"request_id":"ignored"}),
    )
}
fn tarball(body: Vec<u8>) -> Response {
    Response {
        status: 200,
        retry_after: None,
        body,
    }
}

#[test]
fn list_requires_complete_consistent_pages_and_normalizes_only_uuids() {
    let same = ID.replace('-', "").to_uppercase();
    let mut c = mocked(vec![
        page(vec![plugin(ID), plugin("alpha-beta")], Some("NextPage2")),
        page(vec![plugin(&same), plugin("alphabeta")], None),
    ]);
    let list = c.all().unwrap();
    assert_eq!(list.len(), 3);
    assert_eq!(list[0].id, ID);
    assert_eq!(c.transport.requests, ["page/100/", "page/100/NextPage2"]);
    let mut changed = plugin(&same);
    changed.version_id = "s".repeat(64);
    assert!(
        mocked(vec![
            page(vec![plugin(ID)], Some("N")),
            page(vec![changed], None)
        ])
        .all()
        .is_err()
    );
    assert!(
        mocked(vec![
            page(vec![plugin(ID)], Some("p")),
            response(503, json!({}))
        ])
        .all()
        .is_err()
    );
    assert!(mocked(vec![page(vec![], None)]).all().unwrap().is_empty());
}

#[test]
fn cursor_integrity_and_size_limits() {
    for cursor in ["", "a?x", "a/b", "a-b", "a\nb", "秘密", &"a".repeat(201)] {
        let mut c = mocked(vec![page(vec![], Some(cursor))]);
        assert!(c.all().is_err());
        assert_eq!(c.transport.requests.len(), 1);
    }
    assert!(
        mocked(vec![page(vec![], Some("N")), page(vec![], Some("N"))])
            .all()
            .is_err()
    );
    let rows = |from: usize, to: usize| {
        (from..to)
            .map(|i| plugin(&i.to_string()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        mocked(vec![
            page(rows(0, 100), Some("B")),
            page(rows(100, 200), None)
        ])
        .all()
        .unwrap()
        .len(),
        200
    );
    assert!(
        mocked(vec![
            page(rows(0, 100), Some("B")),
            page(rows(100, 200), Some("C")),
            page(rows(200, 201), None)
        ])
        .all()
        .unwrap_err()
        .contains("200")
    );
    assert!(mocked(vec![page(rows(0, 101), None)]).all().is_err());
    assert!(
        mocked(vec![response(
            200,
            json!({"object":"list","type":"plugin","results":[],"has_more":false})
        )])
        .all()
        .is_err()
    );
}

#[test]
fn identity_and_version_must_match_before_requesting_archive() {
    let p = plugin(ID);
    let bytes = vec![31, 139, 8, 0, 1, 2, 3];
    let mut c = mocked(vec![
        directory(&ID.replace('-', ""), &p.version_id, &link()),
        tarball(bytes.clone()),
    ]);
    assert_eq!(c.package(&p).unwrap(), bytes);
    assert_eq!(c.transport.requests, [format!("plugin/{ID}"), "s3".into()]);
    for wrong in [
        directory("other", &p.version_id, &link()),
        directory(ID, &"z".repeat(64), &link()),
        directory(ID, &p.version_id, "https://evil.example.invalid"),
        directory(ID, &p.version_id, &format!("{}&s={TOKEN}", link())),
    ] {
        let mut c = mocked(vec![wrong]);
        let msg = c.package(&p).unwrap_err();
        assert_eq!(c.transport.requests.len(), 1);
        assert!(!msg.contains(TOKEN) && !msg.contains("https"));
    }
    for id in [
        "..",
        "../private",
        "a?x",
        "x%2f",
        "x#y",
        "a\\b",
        "x\r\nheader",
    ] {
        assert!(mocked(vec![]).package(&plugin(id)).is_err());
    }
}

#[test]
fn apne1_bucket_is_pinned_to_notion_plugin_archives() {
    let host = "prod-notion-temporary-files-apne1.s3.ap-northeast-1.amazonaws.com";
    let path = "public-api/plugin-directories/aa/bb/example.tar.gz";
    let valid = signed(&format!("{host}/{path}"));
    assert!(signed_url(&valid));
    assert!(!signed_url(&valid.replace("https:", "http:")));
    assert!(!signed_url(&valid.replace("ap-northeast-1", "us-west-2")));
    assert!(!signed_url(&valid.replace("apne1.", "apne1-other.")));
    assert!(!signed_url(
        &valid.replace("amazonaws.com", "amazonaws.com.example.org")
    ));
    assert!(!signed_url(
        &valid.replace("amazonaws.com", "amazonaws.com:443")
    ));
    assert!(!signed_url(&valid.replace("plugin-directories", "other")));
    assert!(!signed_url(&valid.replace("/bb/", "/../")));
    assert!(!signed_url(&valid.replace(".tar.gz", ".html")));
    assert!(!signed_url(&valid.replace("X-Amz-Algorithm", "x-other")));
    assert!(!signed_url(&format!(
        "{valid}&X-Amz-Signature={}",
        "b".repeat(64)
    )));
}

#[test]
fn restrict_signed_hosts_to_notion_s3_and_reject_ambiguous_urls() {
    assert!(signed_url(&link()));
    assert!(signed_url(&signed(
        "notion-temporary-files.s3.us-west-2.amazonaws.com/public-api/other/object"
    )));
    assert!(signed_url(&signed(
        "notion-temporary-files.s3.amazonaws.com/stage/allowed.tar.gz"
    )));
    for invalid in [
        "notion-temporary-files.s3.evil.amazonaws.com/key",
        "notion-temporary-files.s3.us-west-2.amazonaws.com.evil.test/key",
        "s3.us-west-2.amazonaws.com/notion-temporary-files-other/key",
        "s3.us-west-2.amazonaws.com/evil/key",
        "s3.us-west-2.amazonaws.com/notion-temporary-files/../evil",
        "s3.us-west-2.amazonaws.com/notion-temporary-files/%2e%2e/evil",
        "notion-temporary-files.s3.amazonaws.com@evil.invalid/key",
        "user@notion-temporary-files.s3.amazonaws.com/key",
        "notion-temporary-files.s3.amazonaws.com:8443/key",
        "s3.us-west-2.amazonaws.com/notion-temporary-files/key\nurl=http://x",
        "s3.us-west-2.amazonaws.com/notion-temporary-files/key\"",
        "notion-temporary-files.s3.amazonaws.com/evil\\path",
        "127.0.0.1/key",
        "[::1]/key",
        "api.notion.com/path",
    ] {
        assert!(!signed_url(&signed(invalid)));
    }
    assert!(!signed_url(&link().replace("https:", "http:")));
    assert!(!signed_url(&format!("{}#fragment", link())));
    assert!(!signed_url(&format!(
        "{}&X-Amz-Signature={}",
        link(),
        "f".repeat(64)
    )));
    assert!(!signed_url(link().split('?').next().unwrap()));
}

#[test]
fn typed_permission_errors_are_not_leaked_or_triggered_by_s3() {
    for code in [301, 307, 401, 403, 404, 500] {
        let mut c = mocked(vec![response(
            code,
            json!({"message":TOKEN,"location":link()}),
        )]);
        let msg = c.page(1, None).unwrap_err();
        assert_eq!(msg.starts_with("NOTION_ACCESS:"), matches!(code, 401 | 403));
        if code == 401 {
            assert!(msg.contains("令牌"));
        }
        if code == 403 {
            assert!(msg.contains("Read content"));
        }
        assert!(!msg.contains(TOKEN) && !msg.contains("X-Amz"));
        assert_eq!(c.transport.requests, ["page/1/"]);
    }
    let p = plugin(ID);
    for status in [301, 302, 307, 308, 403, 429] {
        let mut c = mocked(vec![
            directory(ID, &p.version_id, &link()),
            response(status, json!({"url":link()})),
        ]);
        let msg = c.package(&p).unwrap_err();
        assert!(!msg.contains("X-Amz") && !msg.contains("NOTION_ACCESS"));
        assert_eq!(c.transport.requests.len(), 2);
    }
    let mut echo = plugin(ID);
    echo.description = format!("secret {TOKEN}");
    assert!(mocked(vec![page(vec![echo], None)]).all().is_err());
}

#[test]
fn do_not_accept_oversized_or_invalid_gzip() {
    let p = plugin(ID);
    for body in [
        vec![0; MAX_ARCHIVE + 1],
        b"<html>not an archive</html>".to_vec(),
        vec![],
    ] {
        let mut c = mocked(vec![directory(ID, &p.version_id, &link()), tarball(body)]);
        assert!(c.package(&p).is_err());
    }
}

#[test]
fn throttle_uses_header_or_body_once_only_and_handles_blocked_connections() {
    let mut limited = response(429, json!({"additional_data":{"retry_after":"1"}}));
    limited.retry_after = Some(3);
    let mut c = mocked(vec![limited, page(vec![], None)]);
    c.all().unwrap();
    assert_eq!(c.transport.pauses, [3]);
    assert_eq!(c.transport.requests.len(), 2);
    let busy = || response(529, json!({"additional_data":{"retry_after":"2"}}));
    let mut c = mocked(vec![busy(), busy()]);
    assert!(c.all().unwrap_err().contains("529"));
    assert_eq!(c.transport.pauses, [2, 2]);
    let mut c = mocked(vec![response(
        429,
        json!({"additional_data":{"retry_after":"60"}}),
    )]);
    assert!(c.all().unwrap_err().contains("60"));
    assert_eq!(c.transport.pauses, [60]);
    let mut c = mocked(vec![response(
        429,
        json!({"additional_data":{"rate_limit_reason":"public_api_request_blocked"}}),
    )]);
    assert!(c.all().is_err());
    assert!(c.transport.pauses.is_empty());
}

#[test]
fn invalid_token_and_expired_budget_never_call_transport() {
    assert!(Client::new("", Mock::default(), 20).is_err());
    let mut c = Client::new(TOKEN, Mock::default(), 0).unwrap();
    assert!(c.all().is_err());
    assert!(c.transport.requests.is_empty());
}
