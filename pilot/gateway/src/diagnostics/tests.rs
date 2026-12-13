use super::*;
use crate::{Gateway, Profile, router, secrets};
use rmcp::{
    ServiceExt,
    transport::streamable_http_client::{
        StreamableHttpClientTransport, StreamableHttpClientTransportConfig,
    },
};
use std::{sync::Arc, time::Duration};

fn report(stamp: u64) -> Value {
    let checks: Vec<Value> = WINDOWS_IDS.iter().chain(RESEARCH_IDS).map(|id| {
        let status = if CE_IDS.contains(id) { "license_review_required" } else { "ready" };
        json!({"id":id, "status":status, "summary":"Local-only description", "details":"private.example"})
    }).collect();
    json!({
        "schemaVersion":1,
        "runId":format!("diag-{stamp}-73"),
        "capturedAt":jiff::Timestamp::from_nanosecond(stamp.into()).unwrap().to_string(),
        "studioVersion":env!("CARGO_PKG_VERSION"),
        "target":"all",
        "durationMs":200,
        "results":checks
    })
}

fn ce_report(stamp: u64) -> Value {
    let mut value = report(stamp);
    value["target"] = json!("ce");
    value["counts"] = json!([8, 3, 1, 1]);
    value["results"] = json!([
        {"id":"cheat-engine", "status":"missing", "summary":"Local-only", "details":"private.example"},
        {"id":"ce-community", "status":"ready", "summary":"Local-only", "details":"private.example"},
        {"id":"cescan", "status":"ready", "summary":"Local-only", "details":"private.example"}
    ]);
    value
}

#[test]
fn rejects_untrusted_fields_or_invalid_header() {
    let valid = report(1797110630123456789);
    let name = "diag-1797110630123456789-73.json";
    assert!(
        project(
            &serde_json::to_vec(&valid).unwrap(),
            name,
            ReportKind::Standard
        )
        .is_ok()
    );
    for (field, value) in [
        ("/runId", json!("diag-1797110630123456789-99")),
        ("/schemaVersion", json!(2)),
        ("/studioVersion", json!("other")),
        ("/capturedAt", json!("2026-01-01T00:00:00Z")),
        ("/results/0/id", json!("arbitrary")),
        ("/results/0/status", json!("arbitrary")),
        ("/results/0/id", json!("uprobe")),
        ("/results/0/details", json!(false)),
        ("/results/2/status", json!("ready")),
        ("/target", json!("research")),
    ] {
        let mut invalid = valid.clone();
        *invalid.pointer_mut(field).unwrap() = value;
        assert!(
            project(
                &serde_json::to_vec(&invalid).unwrap(),
                name,
                ReportKind::Standard
            )
            .is_err(),
            "{field}"
        );
    }
    assert!(run_key("diag-1797110630123456789-73.json.part").is_none());
    assert!(run_key("diag-1797110630123456789-73.txt").is_none());
}

#[test]
fn rejects_swapped_report_types_and_malformed_lab_rows() {
    let stamp = 1797110630123456793;
    let name = "diag-1797110630123456793-73.json";
    let standard = report(stamp);
    let valid = ce_report(stamp);
    let project_lab =
        |value: &Value| project(&serde_json::to_vec(value).unwrap(), name, ReportKind::CeLab);
    assert!(project_lab(&valid).is_ok());
    assert!(project_lab(&standard).is_err());
    assert!(
        project(
            &serde_json::to_vec(&valid).unwrap(),
            name,
            ReportKind::Standard
        )
        .is_err()
    );
    for (field, value) in [
        ("/counts", json!([8, 3, 1, 2])),
        ("/counts", json!([8, 3, 1])),
        ("/counts", Value::Null),
        ("/results/0/status", json!("ready")),
        ("/results/1/status", json!("detected")),
        ("/results/2/status", json!("license_review_required")),
        ("/results/2/id", json!("ce-community")),
        ("/results/2/id", json!("frida")),
        ("/results/0/details", json!("untrusted\ncontrol")),
        ("/target", json!("windows")),
    ] {
        let mut invalid = valid.clone();
        *invalid.pointer_mut(field).unwrap() = value;
        assert!(project_lab(&invalid).is_err(), "{field}");
    }
    let mut extra = valid.clone();
    extra["extra"] = json!("untrusted");
    assert!(project_lab(&extra).is_err());
    let mut without_counts = valid;
    without_counts.as_object_mut().unwrap().remove("counts");
    assert!(project_lab(&without_counts).is_err());
}

fn projected_rows(input: &Value) -> Vec<Value> {
    input["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| json!({"id":row["id"],"status":row["status"]}))
        .collect()
}

#[test]
fn reads_lab_before_any_ordinary_self_test() -> Result<()> {
    let root = std::env::temp_dir().join(format!("agentos-ce-first-{}", getrandom::u64().unwrap()));
    let labs = root.join("AgentOS-Discovery-Lab/diagnostics-027/ce-reports");
    fs::create_dir_all(&labs)?;
    let report = ce_report(1797110630123456789);
    let file = labs.join(format!("{}.json", report["runId"].as_str().unwrap()));
    fs::write(&file, serde_json::to_vec(&report)?)?;
    let pilot = root.join("AgentOS-Studio-Pilot");
    let summary = latest(&pilot)?.unwrap();
    assert_eq!(summary["target"], "ce");
    assert_eq!(summary["results"], json!([]));
    assert_eq!(summary["ceLab"]["counts"], report["counts"]);
    assert_eq!(summary["capturedAt"], summary["ceLab"]["capturedAt"]);
    fs::write(&file, b"{")?;
    assert!(latest(&pilot).is_err());
    fs::remove_file(file)?;
    fs::remove_dir(&labs)?;
    fs::remove_dir(labs.parent().unwrap())?;
    fs::remove_dir(root.join("AgentOS-Discovery-Lab"))?;
    fs::remove_dir(root)?;
    Ok(())
}

#[tokio::test]
async fn authenticated_http_reads_only_the_latest_report_with_core_down() -> Result<()> {
    let root = std::env::temp_dir().join(format!(
        "agentos-gateway-check-{}",
        getrandom::u64().unwrap()
    ));
    let pilot = root.join("AgentOS-Studio-Pilot");
    let reports = root.join("AgentOS-Discovery-Lab/diagnostics-027/reports");
    let labs = root.join("AgentOS-Discovery-Lab/diagnostics-027/ce-reports");
    fs::create_dir_all(&pilot)?;
    for actor in crate::IDENTITIES {
        secrets::create(&pilot, actor)?;
    }
    assert!(latest(&pilot)?.is_none());
    fs::create_dir_all(&reports)?;
    let bytes = match std::env::var_os("AGENTOS_TEST_STUDIO_REPORT") {
        Some(path) => fs::read(path)?,
        None => serde_json::to_vec(&report(1797110630123456789))?,
    };
    let source: Value = serde_json::from_slice(&bytes)?;
    let file = format!("{}.json", source["runId"].as_str().unwrap());
    let (stamp, _) = run_key(&file).ok_or("Invalid Studio fixture identifier")?;
    let rows = projected_rows(&source);
    let time: jiff::Timestamp = source["capturedAt"].as_str().unwrap().parse()?;
    let normal = json!({"ok":true, "result":{
        "capturedAt":time.to_string(), "studioVersion":source["studioVersion"],
        "target":source["target"], "results":rows
    }});
    use sha2::{Digest, Sha256};
    println!("report_sha256: {}", hex::encode(Sha256::digest(&bytes)));
    fs::write(reports.join(&file), &bytes)?;
    let previous = report(stamp - 1);
    let earlier = format!("{}.json", previous["runId"].as_str().unwrap());
    fs::write(reports.join(earlier), serde_json::to_vec(&previous)?)?;
    let newer = reports.join(format!("diag-{}-73.json", stamp + 1));
    fs::write(newer.with_extension("part"), b"partial")?;
    assert_eq!(latest(&pilot)?.unwrap(), normal["result"]);
    let lab_bytes = match std::env::var_os("AGENTOS_TEST_CE_REPORT") {
        Some(path) => fs::read(path)?,
        None => serde_json::to_vec(&ce_report(stamp + 5))?,
    };
    let lab_source: Value = serde_json::from_slice(&lab_bytes)?;
    let lab_file = format!("{}.json", lab_source["runId"].as_str().unwrap());
    let (lab_stamp, _) = run_key(&lab_file).ok_or("Invalid CE fixture identifier")?;
    let mut expected = normal.clone();
    let lab_time: jiff::Timestamp = lab_source["capturedAt"].as_str().unwrap().parse()?;
    expected["result"]["ceLab"] = json!({"capturedAt":lab_time.to_string(),"results":projected_rows(&lab_source),"counts":lab_source["counts"]});
    println!(
        "ce_report_sha256: {}",
        hex::encode(Sha256::digest(&lab_bytes))
    );
    fs::create_dir_all(&labs)?;
    fs::write(labs.join(lab_file), &lab_bytes)?;
    let newer_lab = labs.join(format!("diag-{}-73.json", lab_stamp + 1));
    fs::write(newer_lab.with_extension("part"), b"partial")?;
    let older_lab = ce_report(lab_stamp - 1);
    let earlier_lab = format!("{}.json", older_lab["runId"].as_str().unwrap());
    fs::write(labs.join(earlier_lab), serde_json::to_vec(&older_lab)?)?;
    let gateway = Gateway {
        dir: Arc::new(pilot.clone()),
        profile: Profile::Pilot,
        core: |_, _| Err(io::ErrorKind::NotFound.into()),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/mcp", listener.local_addr()?);
    let app = router(gateway);
    let server = tokio::spawn(async move { axum::serve(listener, app).await });
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(reqwest::header::HOST, Profile::Pilot.socket().parse()?);
    let http = reqwest::Client::builder()
        .no_proxy()
        .default_headers(headers)
        .timeout(Duration::from_secs(5))
        .build()?;
    assert_eq!(http.post(&url).send().await?.status(), 401);
    for actor in crate::IDENTITIES {
        let cfg = StreamableHttpClientTransportConfig::with_uri(url.clone())
            .auth_header(secrets::load(&pilot, actor)?);
        let client = ()
            .serve(StreamableHttpClientTransport::with_client(
                http.clone(),
                cfg,
            ))
            .await?;
        let list = client.list_all_tools().await;
        let call = client.call_tool(CallToolRequestParams::new(NAME)).await;
        if *actor == "claude" {
            assert!(list.is_err());
            assert!(call.is_err());
        } else {
            let list = list?;
            assert_eq!(list.len(), 1);
            assert_eq!(list[0].name, NAME);
            let mut inventory = vec![serde_json::to_value(&list[0])?];
            assert_eq!(
                crate::startup_status(Profile::Pilot, &inventory)["state"],
                "diagnostics_only"
            );
            inventory.push(json!({"name":"runtime.health"}));
            assert_eq!(
                crate::startup_status(Profile::Pilot, &inventory)["state"],
                "ready"
            );
            assert!(
                list[0]
                    .annotations
                    .as_ref()
                    .unwrap()
                    .read_only_hint
                    .unwrap()
            );
            let response = call?;
            let serialized = serde_json::to_string(&response)?;
            for private in [
                "Local-only",
                "private.example",
                "diag-",
                "durationMs",
                "summary",
                "details",
            ] {
                assert!(!serialized.contains(private));
            }
            let result = response.structured_content.unwrap();
            assert_eq!(result, expected);
            assert!(
                client
                    .call_tool(CallToolRequestParams::new("runtime.health"))
                    .await
                    .is_err()
            );
            let argument = json!({"path":"untrusted"});
            let request = CallToolRequestParams::new(NAME)
                .with_arguments(argument.as_object().unwrap().clone());
            assert!(client.call_tool(request).await.is_err());
            println!("{actor}: {result}");
        }
        client.cancel().await?;
    }
    fs::write(newer_lab, b"{")?;
    let cfg = StreamableHttpClientTransportConfig::with_uri(url)
        .auth_header(secrets::load(&pilot, "codex")?);
    let reader = ().serve(StreamableHttpClientTransport::with_client(http, cfg)).await?;
    let after_damage = reader.call_tool(CallToolRequestParams::new(NAME)).await?;
    assert_eq!(after_damage.structured_content.unwrap(), normal);
    reader.cancel().await?;
    server.abort();
    fs::write(newer, b"{")?;
    assert!(
        latest(&pilot).is_err(),
        "Do not fall back to an older green report"
    );
    Ok(())
}
