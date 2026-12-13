use super::*;
#[test]
fn authorization_and_completeness_are_independent() {
    let mut t = json!({"details":[]});
    bridge(
        &mut t,
        &json!({"reader":"0.2.8","extension":"0.2.8","worker":"0.2.8","status":"PARTIAL","mcp":true,"authorized":true,"expected":8,"observed":3}),
        "0.2.8",
        false,
    );
    assert_eq!(t["business"], "部分核验");
    assert_eq!(t["mcp"], "已通过");
    assert_eq!(t["connection"], "已连接");
    bridge(
        &mut t,
        &json!({"reader":"0.2.8","extension":"0.2.8","worker":"0.2.7","status":"OK","mcp":true,"authorized":true,"expected":3,"observed":3}),
        "0.2.8",
        false,
    );
    assert_eq!(t["business"], "部分核验");
}
#[test]
fn rejects_unknown_action_and_arbitrary_commands() {
    let dir = base().join("test-no-change");
    assert!(dispatch(&mut State::default(), &dir, "kill", "unknown", "").is_err());
    assert!(dispatch(&mut State::default(), &dir, "stop", "kanboard", "").is_err());
    let r = specs();
    let item = r.iter().find(|s| s.id == "duckdb").unwrap();
    for path in [
        r"\\server\duckdb.exe",
        "..\\duckdb.exe",
        r"C:\x\cmd.exe",
        r"C:\test\..\duckdb.exe",
    ] {
        assert!(safe_path(item, path).is_err())
    }
}
fn item(v: &V, id: &str) -> V {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == id)
        .unwrap()
        .clone()
}
#[test]
#[ignore = "requires the dedicated Windows Kanboard fixture"]
fn isolated_checks() {
    let dir = base().join(format!("checks-{}", std::process::id()));
    let mut state = State::default();
    let mut events = vec![];
    let file = base().join("studio-results.json");
    let mut log = |id: &str, t: &V| {
        let event = json!({"id":id,"version":t["version"],"installed":t["installed"],"connection":t["connection"],"running":t["running"],"mcp":t["mcp"],"business":t["business"],"details":t["details"],"advice":t["advice"],"owned":t["owned"]});
        println!(
            "{id} {} {} {} {}",
            t["version"], t["connection"], t["mcp"], t["business"]
        );
        events.push(event);
        fs::write(&file, serde_json::to_vec_pretty(&events).unwrap()).unwrap();
    };
    let start = dispatch(&mut state, &dir, "scan", "", "").unwrap();
    assert_eq!(start["items"].as_array().unwrap().len(), 28);
    for k in ["oleview", "insights", "hours"] {
        log(k, &item(&start, k))
    }
    let missing = dir.join("missing/duckdb.exe");
    let bad = dispatch(&mut state, &dir, "save", "duckdb", &normalized(&missing)).unwrap();
    assert_eq!(item(&bad, "duckdb")["installed"], "未找到");
    log("missing", &item(&bad, "duckdb"));
    let cfg = dir.join("tool-paths.json");
    let orig = fs::metadata(&cfg).unwrap().permissions();
    let mut ro = orig.clone();
    ro.set_readonly(true);
    fs::set_permissions(&cfg, ro).unwrap();
    let permission = dispatch(&mut state, &dir, "reset", "duckdb", "").unwrap_err();
    fs::set_permissions(&cfg, orig).unwrap();
    assert!(permission.contains("权限不足"));
    assert!(configs(&cfg).unwrap().contains_key("duckdb"));
    log("readonly-config", &json!({"advice":permission}));
    let reset = dispatch(&mut state, &dir, "reset", "duckdb", "").unwrap();
    assert_eq!(item(&reset, "duckdb")["installed"], "已安装");
    let mut failed = vec![];
    for id in [
        "kanboard",
        "adapter",
        "inspector",
        "cemcp",
        "duckdb",
        "hurl",
        "oasdiff",
        "progenitor",
        "spectral",
        "quicktype",
        "prism",
        "jfr",
        "playwright",
        "board",
        "otel",
        "jaeger",
        "com",
        "uia",
        "jab",
        "eventpipe",
        "ce",
        "reqable",
        "webmcp",
        "acp",
    ] {
        let report = dispatch(&mut state, &dir, "test", id, "").unwrap();
        let entry = item(&report, id);
        log(id, &entry);
        if id == "board" {
            assert!(entry["details"].to_string().contains("MCP 1."));
            assert_eq!(entry["business"], "已通过");
        }
        if id == "playwright" {
            assert_eq!(entry["mcp"], "已通过");
        }
        if id == "adapter" {
            assert_eq!(entry["business"], "已通过");
        }
        if !matches!(id, "otel" | "jaeger") && entry["connection"] == "不可用" {
            failed.push(id)
        }
    }
    assert!(!healthy("preview"), "refuse to take over a running preview");
    assert!(dispatch(&mut state, &dir, "stop", "preview", "").is_err());
    for action in ["start", "stop", "start", "stop"] {
        let r = dispatch(&mut state, &dir, action, "preview", "").unwrap();
        let t = item(&r, "preview");
        log(action, &t);
        assert_eq!(t["owned"], action == "start");
        assert_eq!(healthy("preview"), action == "start");
        if action == "start" {
            let mut other = State::default();
            assert!(dispatch(&mut other, &dir, "stop", "preview", "").is_err());
            assert!(healthy("preview"));
            assert!(dispatch(&mut other, &dir, "start", "preview", "").is_err());
        }
    }
    assert!(failed.is_empty(), "missing checks {failed:?}");
}
