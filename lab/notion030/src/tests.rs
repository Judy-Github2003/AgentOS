use super::*;
use flate2::{Compression, write::GzEncoder};
use std::{
    cell::Cell,
    fs,
    io::Write,
    process::{Command, Stdio},
};

const TOKEN: &str = "local-fixture-credential";
const MD: &str = "---\nname: local-reuse\ndescription: >-\n  合成技能\n  审核流程\n---\n\nsynthetic-markdown-body";
struct Lab(PathBuf);
impl Lab {
    fn new() -> Self {
        let mut nonce = [0u8; 16];
        getrandom::fill(&mut nonce).unwrap();
        let base =
            std::env::temp_dir().join(format!("aos-notion-{:032x}", u128::from_le_bytes(nonce)));
        fs::create_dir(&base).unwrap();
        Self(base)
    }
    fn root(&self) -> PathBuf {
        self.0.join("AgentOS-Studio/notion-v1")
    }
    fn file(&self) -> PathBuf {
        self.root().join("library.dpapi")
    }
    fn act(&self, source: &Mock, a: &str, input: Value) -> Result<Value> {
        run(&self.root(), a, input, source)
    }
    fn connect(&self, s: &Mock) {
        let r = self.act(s, "connect", json!({"token":TOKEN})).unwrap();
        assert_eq!(r["configured"], true);
        assert!(!r.to_string().contains(TOKEN));
    }
    fn enable(&self, s: &Mock, skill: &Value, on: bool) -> Result<Value> {
        self.act(
            s,
            "enable",
            json!({"id":skill["id"],"version":skill["version"],"enabled":on}),
        )
    }
    fn ready(&self, s: &Mock) -> Value {
        self.connect(s);
        let item = self.act(s, "sync", json!({})).unwrap()["items"][0].clone();
        assert_eq!(item["source"], "notion");
        assert_eq!(item["enabled"], false);
        assert!(!item.to_string().contains("synthetic-markdown-body"));
        item
    }
}
impl Drop for Lab {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn archive_with(files: &[(&str, &str)]) -> Vec<u8> {
    let mut writer = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
    for &(path, contents) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(contents.len() as u64);
        header.set_mode(0o644);
        header.set_entry_type(if path == "link" {
            tar::EntryType::Symlink
        } else {
            tar::EntryType::Regular
        });
        header.as_mut_bytes()[..path.len()].copy_from_slice(path.as_bytes());
        header.set_cksum();
        writer.append(&header, contents.as_bytes()).unwrap();
    }
    writer.into_inner().unwrap().finish().unwrap()
}
struct Mock {
    downloads: Cell<usize>,
    revision: u8,
    denied: bool,
    fail: bool,
    size: usize,
}
impl Default for Mock {
    fn default() -> Self {
        Self {
            downloads: Cell::new(0),
            revision: 1,
            denied: false,
            fail: false,
            size: 1,
        }
    }
}
impl Source for Mock {
    fn probe(&self, key: &str) -> Result<()> {
        if self.denied || key == "invalid-credential" {
            return Err(format!("{ACCESS}没有权限。"));
        }
        assert!(matches!(key, TOKEN | "other-fixture-credential"));
        Ok(())
    }
    fn list(&self, key: &str) -> Result<Vec<Plugin>> {
        self.probe(key)?;
        Ok((0..self.size)
            .map(|i| Plugin {
                id: format!("plugin{i}"),
                name: format!("团队 {i}"),
                description: String::new(),
                version_id: format!("v{}", self.revision),
            })
            .collect())
    }
    fn download(&self, key: &str, p: &Plugin) -> Result<Vec<u8>> {
        self.probe(key)?;
        self.downloads.set(self.downloads.get() + 1);
        if self.fail && p.id == "plugin1" {
            return Err("断网".into());
        }
        Ok(archive_with(&[
            ("plugin.json", "{}"),
            (
                "skills/local-reuse/SKILL.md",
                &format!("{MD}-{}", self.revision),
            ),
            ("skills/local-reuse/scripts/a.exe", "ignored-attachment"),
        ]))
    }
}

#[test]
fn repository_markdown_and_duplicates() {
    assert_eq!(verify_library().unwrap(), 21);
    let lab = Lab::new();
    let s = Mock::default();
    let snapshot = lab.act(&s, "status", json!({})).unwrap();
    assert_eq!(snapshot["configured"], false);
    assert!(!lab.root().exists());
    let items = snapshot["items"].as_array().unwrap();
    let mut found = Vec::new();
    for item in items {
        if item["name"] == "uprobe-debugging" {
            found.push(item);
        }
        let d = lab
            .act(
                &s,
                "detail",
                json!({"id":item["id"],"version":item["version"]}),
            )
            .unwrap();
        assert!(d["detail"]["markdown"].as_str().unwrap().starts_with("---"));
    }
    assert_eq!(found.len(), 2);
    assert_ne!(found[0]["id"], found[1]["id"]);
    assert_ne!(found[0]["plugin"], found[1]["plugin"]);
    assert!(lab.enable(&s, found[0], true).is_err());
    assert!(!lab.file().exists());
}

#[test]
fn archive_accepts_one_root_skips_attachments_and_rejects_invalid() {
    let p = Mock::default().list(TOKEN).unwrap().remove(0);
    let good = archive_with(&[
        ("dir/plugin.json", "{}"),
        ("dir/skills/reuse/SKILL.md", &MD.replace('\n', "\r\n")),
        ("dir/skills/reuse/scripts/script", "ignored-attachment"),
    ]);
    let skills = archive::inspect(&p, &good).unwrap();
    assert_eq!(skills.len(), 1);
    assert_eq!(skills[0].description, "合成技能 审核流程");
    assert_eq!(skills[0].markdown, MD);
    let check = |path: &str, content: &str| {
        archive::inspect(
            &p,
            &archive_with(&[
                ("plugin.json", "{}"),
                ("skills/reuse/SKILL.md", MD),
                (path, content),
            ]),
        )
        .is_err()
    };
    for path in [
        "../evil",
        "/evil",
        "bad\\evil",
        "link",
        "skills/reuse/SKILL.md",
        "skills/another/SKILL.md",
        "other/skills/another/SKILL.md",
    ] {
        assert!(check(path, MD), "{path}");
    }
    assert!(check("skills/other/SKILL.md", &"a".repeat(131073)));
    assert!(archive::inspect(&p, &good[..good.len() - 1]).is_err());
    assert!(archive::inspect(&p, &archive_with(&[("skills/a/SKILL.md", MD)])).is_err());
    assert!(archive::inspect(&p, &archive_with(&[("plugin.json", "{}")])).is_err());
    assert!(archive::parse(&p, "xyz", b"no header").is_err());
}

#[test]
fn windows_encryption_and_atomic_account_switch() {
    let lab = Lab::new();
    let s = Mock::default();
    for (a, args) in [
        ("connect", json!({"token":"\r\ninvalid secret"})),
        ("sync", json!({"other":true})),
        ("shell", json!({})),
        ("test", json!({})),
    ] {
        assert!(lab.act(&s, a, args).is_err())
    }
    assert!(!lab.file().exists());
    let item = lab.ready(&s);
    lab.enable(&s, &item, true).unwrap();
    let bytes = fs::read(lab.file()).unwrap();
    for marker in [TOKEN, "synthetic-markdown-body", "ignored-attachment"] {
        assert!(!bytes.windows(marker.len()).any(|w| w == marker.as_bytes()))
    }
    assert!(
        lab.act(&s, "connect", json!({"token":"invalid-credential"}))
            .is_err()
    );
    assert_eq!(bytes, fs::read(lab.file()).unwrap());
    let guard = vault::lock(&lab.root()).unwrap();
    assert!(lab.act(&s, "disconnect", json!({})).is_err());
    drop(guard);
    let next = lab
        .act(&s, "connect", json!({"token":"other-fixture-credential"}))
        .unwrap();
    assert!(next["lastSync"].is_null());
    assert_eq!(next["items"].as_array().unwrap().len(), 21);
    assert!(vault::load(&lab.root()).unwrap().allowed.is_empty());
    fs::write(lab.file(), b"corrupt").unwrap();
    assert!(lab.act(&s, "status", json!({})).is_err());
    lab.act(&s, "disconnect", json!({})).unwrap();
    assert!(!lab.file().exists());
}

#[test]
fn incremental_sync_partial_failure_change_and_deletion() {
    let lab = Lab::new();
    let mut s = Mock::default();
    let item = lab.ready(&s);
    lab.enable(&s, &item, true).unwrap();
    let repeat = lab.act(&s, "sync", json!({})).unwrap();
    assert_eq!(s.downloads.get(), 1);
    assert_eq!(repeat["items"][0]["enabled"], true);
    let last = fs::read(lab.file()).unwrap();
    s.size = 2;
    s.revision = 2;
    s.fail = true;
    assert!(lab.act(&s, "sync", json!({})).is_err());
    assert_eq!(fs::read(lab.file()).unwrap(), last);
    s.fail = false;
    let next = lab.act(&s, "sync", json!({})).unwrap();
    let new = &next["items"][0];
    assert_eq!(new["id"], item["id"]);
    assert_ne!(new["version"], item["version"]);
    assert_eq!(new["enabled"], false);
    assert!(lab.enable(&s, &item, true).is_err());
    lab.enable(&s, new, true).unwrap();
    s.size = 0;
    lab.act(&s, "sync", json!({})).unwrap();
    let cleared = vault::load(&lab.root()).unwrap();
    assert!(cleared.groups.is_empty() && cleared.allowed.is_empty());
}

#[test]
fn auth_failure_pauses_until_sync_and_new_grant() {
    let lab = Lab::new();
    let mut s = Mock::default();
    let item = lab.ready(&s);
    lab.enable(&s, &item, true).unwrap();
    s.denied = true;
    assert!(lab.act(&s, "test", json!({})).is_err());
    let snapshot = lab.act(&s, "status", json!({})).unwrap();
    assert_eq!(snapshot["blocked"], true);
    assert_eq!(snapshot["items"][0]["enabled"], false);
    assert!(lab.enable(&s, &item, true).is_err());
    s.denied = false;
    assert_eq!(lab.act(&s, "test", json!({})).unwrap()["blocked"], true);
    let next = lab.act(&s, "sync", json!({})).unwrap();
    assert_eq!(next["blocked"], false);
    assert_eq!(next["items"][0]["enabled"], false);
    assert_eq!(
        lab.enable(&s, &item, true).unwrap()["items"][0]["enabled"],
        true
    );
}

fn rpc(lab: &Lab, rows: &[Value]) -> Vec<Value> {
    let exe = std::env::var_os("AGENTOS_TEST_NOTION_MCP")
        .expect("set AGENTOS_TEST_NOTION_MCP to a built MCP binary");
    let mut child = Command::new(exe)
        .env("LOCALAPPDATA", &lab.0)
        .current_dir(&lab.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    writeln!(input,"{}",json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"acceptance","version":"1"}}})).unwrap();
    writeln!(
        input,
        "{}",
        json!({"jsonrpc":"2.0","method":"notifications/initialized"})
    )
    .unwrap();
    for (i, args) in rows.iter().enumerate() {
        writeln!(
            input,
            "{}",
            json!({"jsonrpc":"2.0","id":i+1,"method":"tools/call","params":args})
        )
        .unwrap();
    }
    drop(input);
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success() && result.stderr.is_empty());
    let text = String::from_utf8(result.stdout).unwrap();
    for banned in [
        TOKEN,
        "ignored-attachment",
        "library.dpapi",
        "notion-v1",
        "LOCALAPPDATA",
    ] {
        assert!(!text.contains(banned))
    }
    let responses = text
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(responses.len(), rows.len() + 1);
    assert_eq!(responses[0]["result"]["protocolVersion"], "2025-06-18");
    responses
        .into_iter()
        .enumerate()
        .skip(1)
        .map(|(n, r)| {
            assert_eq!(r["id"], n);
            r["result"].clone()
        })
        .collect()
}

#[test]
#[ignore = "requires the packaged Windows MCP executable"]
fn packaged_mcp() {
    let lab = Lab::new();
    let mut s = Mock {
        size: 22,
        ..Default::default()
    };
    let first = lab.ready(&s);
    let search = json!({"name":"notion_skill_search","arguments":{"query":"审核"}});
    let read = json!({"name":"notion_skill_read","arguments":{"id":first["id"],"version":first["version"]}});
    let calls = vec![search.clone(), read.clone()];
    let closed = rpc(&lab, &calls);
    assert_eq!(closed[0]["structuredContent"]["total"], 0);
    assert_eq!(closed[1]["isError"], true);
    let items = lab.act(&s, "status", json!({})).unwrap();
    for skill in &items["items"].as_array().unwrap()[..22] {
        lab.enable(&s, skill, true).unwrap();
    }
    let stale =
        json!({"name":"notion_skill_read","arguments":{"id":first["id"],"version":"0".repeat(64)}});
    let page2 = json!({"name":"notion_skill_search","arguments":{"offset":20}});
    let results = rpc(&lab, &[search, read, stale, page2]);
    let page = &results[0]["structuredContent"];
    assert_eq!(page["total"], 22);
    assert_eq!(page["items"].as_array().unwrap().len(), 20);
    assert_eq!(page["nextOffset"], 20);
    assert!(!results[0].to_string().contains("synthetic-markdown-body"));
    let body = &results[1]["structuredContent"];
    assert_eq!(body["markdown"], format!("{MD}-1"));
    assert_eq!(body["referenceOnly"], true);
    assert_eq!(body["executionAllowed"], false);
    assert_eq!(results[2]["isError"], true);
    assert_eq!(
        results[3]["structuredContent"]["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    println!(
        "Real MCP via stdio + isolated DPAPI cache + synthetic Notion source. 0 -> 22 entries, 20+2 paging, reference-only read, stale denied."
    );
    lab.enable(&s, &first, false).unwrap();
    assert_eq!(rpc(&lab, &calls)[1]["isError"], true);
    s.denied = true;
    assert!(lab.act(&s, "sync", json!({})).is_err());
    assert_eq!(rpc(&lab, &calls)[0]["isError"], true);
    s.denied = false;
    s.revision = 2;
    lab.act(&s, "sync", json!({})).unwrap();
    let after = rpc(&lab, &calls);
    assert_eq!(after[0]["structuredContent"]["total"], 0);
    assert_eq!(after[1]["isError"], true);
    lab.act(&s, "disconnect", json!({})).unwrap();
    let empty = rpc(&lab, &calls);
    assert_eq!(empty[0]["structuredContent"]["total"], 0);
    assert_eq!(empty[1]["isError"], true);
    assert!(!lab.file().exists());
    println!(
        "Revocation, access denial, changed versions, disconnect all passed. No Notion account accessed."
    );
}

#[test]
fn report_states_and_duplicate_connection() {
    let lab = Lab::new();
    let mut source = Mock::default();
    let observe = |a: &str, s: &Mock| report(a, &lab.act(s, a, json!({})).unwrap()).unwrap();
    let blank = observe("status", &source);
    assert_eq!(blank["state"], "unconfigured");
    assert_eq!(blank["checkedOnline"], false);
    assert_eq!(blank["builtinCount"], 21);
    assert!(lab.act(&source, "sync", json!({})).is_err());
    assert!(!lab.root().exists());
    lab.connect(&source);
    assert_eq!(observe("status", &source)["state"], "not_synced");
    let before = fs::read(lab.file()).unwrap();
    assert!(
        dispatch(
            &lab.root(),
            "connect",
            json!({"token":"other-fixture-credential"}),
            &source,
            true
        )
        .is_err()
    );
    assert_eq!(before, fs::read(lab.file()).unwrap());
    source.size = 0;
    let empty = observe("sync", &source);
    assert_eq!(empty["state"], "empty");
    assert_eq!(empty["syncedNow"], true);
    source.size = 1;
    let synced = observe("sync", &source);
    assert_eq!(synced["state"], "cached");
    assert_eq!(synced["cachedCount"], 1);
    for fragment in ["mcpPath", "markdown", "local-reuse", "items", TOKEN, "团队"] {
        assert!(!synced.to_string().contains(fragment));
    }
    source.denied = true;
    assert!(lab.act(&source, "test", json!({})).is_err());
    assert_eq!(observe("status", &source)["state"], "blocked");
}

#[test]
#[ignore = "requires packaged Studio and Notion MCP in an isolated test directory"]
fn packaged_studio_api() {
    let lab = Lab::new();
    let fixture = Mock::default();
    let first = lab.ready(&fixture);
    let exe = std::env::var_os("AGENTOS_TEST_STUDIO").expect("studio path");
    let invoke = |args: &[&str], ok: bool| {
        let out = Command::new(&exe)
            .arg("--api")
            .args(args)
            .env("LOCALAPPDATA", &lab.0)
            .current_dir(&lab.0)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        assert_eq!(out.status.success(), ok);
        assert!(out.stderr.is_empty());
        let response = String::from_utf8(out.stdout).unwrap();
        assert!(!response.contains(TOKEN));
        let body: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(body["ok"], ok);
        body["result"].clone()
    };
    let id = first["id"].as_str().unwrap();
    let version = first["version"].as_str().unwrap();
    let search = vec![json!({"name":"notion_skill_search","arguments":{}})];
    let visible = || {
        rpc(&lab, &search)[0]["structuredContent"]["total"]
            .as_u64()
            .unwrap()
    };
    assert_eq!(visible(), 0);
    assert_eq!(invoke(&["notion.status"], true)["cachedCount"], 1);
    assert_eq!(
        invoke(&["notion.list", "notion"], true)["items"][0]["id"],
        id
    );
    assert_eq!(
        invoke(&["notion.preview", id, version], true)["skill"]["markdown"],
        format!("{MD}-1")
    );
    invoke(&["notion.enable", id, &"0".repeat(64)], false);
    assert_eq!(visible(), 0);
    let grant = invoke(&["notion.enable", id, version], true);
    assert_eq!(grant["enabledCount"], 1);
    assert!(grant.get("detail").is_none());
    assert_eq!(visible(), 1);
    assert_eq!(
        invoke(&["notion.disable", id, version], true)["enabledCount"],
        0
    );
    assert_eq!(visible(), 0);
    invoke(&["notion.disconnect"], false);
    assert!(lab.file().exists());
    assert_eq!(
        invoke(&["notion.disconnect", "--confirm"], true)["state"],
        "unconfigured"
    );
    assert!(!lab.file().exists());
    println!(
        "Studio --api and MCP, Windows DPAPI + synthetic skill: 0 -> reject stale -> 1 -> 0 -> disconnect confirmed. No live Notion."
    );
}
