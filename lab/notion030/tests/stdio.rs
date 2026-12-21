use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Output, Stdio};

const SEARCH: &str = "notion_skill_search";
const READ: &str = "notion_skill_read";
const SENTINEL: &str = "never-echo-private-input";

fn run_child(args: &[&str], bytes: Vec<u8>, damaged: bool) -> Output {
    let nonce = getrandom::u64().unwrap();
    let dir = std::env::temp_dir().join(format!("notion-mcp-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let cache = dir.join("AgentOS-Studio/notion-v1");
    let file = cache.join("library.dpapi");
    if damaged {
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(&file, []).unwrap();
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_agentos-notion-mcp"))
        .args(args)
        .current_dir(&dir)
        .env("LOCALAPPDATA", &dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Read concurrently so either pipe may exceed the Windows pipe buffer.
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || stdin.write_all(&bytes));
    let output = child.wait_with_output().unwrap();
    writer.join().unwrap().unwrap();
    // Even a failed lookup must not create a cache or a configuration file.
    if damaged {
        assert_eq!(std::fs::metadata(&file).unwrap().len(), 0);
        std::fs::remove_file(&file).unwrap();
        std::fs::remove_dir(cache).unwrap();
        std::fs::remove_dir(dir.join("AgentOS-Studio")).unwrap();
    }
    std::fs::remove_dir(&dir).expect("stdio server wrote into its local home");
    for pipe in [&output.stdout, &output.stderr] {
        let text = std::str::from_utf8(pipe).unwrap();
        assert!(!text.contains(SENTINEL));
        assert!(!text.contains(dir.file_name().unwrap().to_str().unwrap()));
    }
    output
}

fn exchange_mode(args: &[&str], bytes: Vec<u8>, damaged: bool) -> Vec<Value> {
    let output = run_child(args, bytes, damaged);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let text = String::from_utf8(output.stdout).unwrap();
    text.lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect()
}

fn exchange(bytes: Vec<u8>, damaged: bool) -> Vec<Value> {
    exchange_mode(&[], bytes, damaged)
}

fn frames(messages: Vec<Value>) -> Vec<u8> {
    let mut bytes = Vec::new();
    for mut msg in messages {
        msg["jsonrpc"] = "2.0".into();
        writeln!(bytes, "{msg}").unwrap();
    }
    bytes
}

fn session(messages: Vec<Value>) -> Vec<Value> {
    let rows = exchange(frames(messages), false);
    assert!(rows.iter().all(|r| r["jsonrpc"] == "2.0"));
    rows
}

fn init() -> Value {
    json!({"id":"hello","method":"initialize","params":{"protocolVersion":"2025-06-18",
        "capabilities":{},"clientInfo":{"name":"test","version":"1"}}})
}

fn call(id: usize, name: &str, args: Value) -> Value {
    json!({"id":id,"method":"tools/call","params":{"name":name,"arguments":args}})
}

const MANAGEMENT: [&str; 3] = ["notion_status", "notion_test", "notion_sync"];

#[test]
fn default_process_rejects_all_management_requests() {
    let mut hello = init();
    hello["params"]["manage"] = true.into();
    let mut requests = vec![hello, json!({"id":1,"method":"tools/list"})];
    for name in MANAGEMENT {
        let mut req = call(requests.len(), name, json!({}));
        req["params"]["_meta"] = json!({"manage":true});
        requests.push(req);
        requests.push(call(requests.len(), name, json!({})));
    }
    let count = requests.len();
    let rows = session(requests);
    assert_eq!(rows.len(), count);
    assert_eq!(rows[1]["result"]["tools"].as_array().unwrap().len(), 2);
    for (id, row) in rows.iter().enumerate().skip(2) {
        assert_eq!(row["id"], id);
        assert_eq!(row["error"]["code"], -32602);
        assert!(row.get("result").is_none());
    }
}

#[test]
fn management_mode_reports_only_status_and_rejects_unconfigured_online_calls() {
    let input = frames(vec![
        init(),
        json!({"method":"notifications/initialized"}),
        json!({"id":1,"method":"tools/list"}),
        json!({"id":2,"method":"tools/call","params":{"name":"notion_status"}}),
        call(3, "notion_test", json!({})),
        call(4, "notion_sync", json!({})),
        call(5, SEARCH, json!({})),
        json!({"id":6,"method":"tools/call","params":{"name":"notion_status","arguments":{},"_meta":{"progressToken":123}}}),
        json!({"id":7,"method":"ping"}),
    ]);
    let rows = exchange_mode(&["--manage"], input, false);
    assert_eq!(rows.len(), 8);
    for (id, row) in rows.iter().enumerate().skip(1) {
        assert_eq!(row["id"], id);
    }
    let tools = rows[1]["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 5);
    assert_eq!(tools[0]["name"], SEARCH);
    assert_eq!(tools[1]["name"], READ);
    for (tool, name) in tools[2..].iter().zip(MANAGEMENT) {
        assert_eq!(tool["name"], name);
        assert_eq!(
            tool["inputSchema"],
            json!({"type":"object","properties":{},"additionalProperties":false})
        );
        let online = name != "notion_status";
        assert_eq!(tool["annotations"]["openWorldHint"], online);
        assert_eq!(tool["annotations"]["readOnlyHint"], !online);
        assert_eq!(tool["annotations"]["destructiveHint"], online);
    }
    let result = &rows[2]["result"];
    let info = &result["structuredContent"];
    assert_eq!(result["isError"], false);
    assert_eq!(info.as_object().unwrap().len(), 11);
    assert_eq!(info["state"], "unconfigured");
    for key in ["configured", "blocked", "checkedOnline", "syncedNow"] {
        assert_eq!(info[key], false);
    }
    assert!(info["builtinCount"].as_u64().is_some());
    assert_eq!(info["cachedCount"], 0);
    assert_eq!(info["enabledCount"], 0);
    assert_eq!(info.get("lastSync"), Some(&Value::Null));
    assert_eq!(info.get("lastTest"), Some(&Value::Null));
    assert!(info["message"].is_string());
    assert_eq!(result["content"][0]["text"], info.to_string());
    assert_eq!(rows[6]["result"], *result);
    assert_eq!(rows[3]["result"], rows[4]["result"]);
    assert_eq!(rows[3]["result"]["isError"], true);
    assert!(rows[3]["result"].get("structuredContent").is_none());
    assert_eq!(rows[5]["result"]["structuredContent"]["items"], json!([]));
    assert_eq!(rows[7]["result"], json!({}));
}

#[test]
fn management_rejects_parameters_and_cannot_grant_or_disconnect() {
    let mut messages = vec![init()];
    for name in MANAGEMENT {
        for args in [
            json!({"token":SENTINEL}),
            json!({"action":"enable"}),
            json!({"force":true}),
            json!([]),
            Value::Null,
        ] {
            messages.push(call(messages.len(), name, args));
        }
    }
    for name in [
        "notion_connect",
        "notion_configure",
        "notion_enable",
        "notion_disconnect",
        "notion_write",
        "notion_skill_run",
        "notion_sync ",
    ] {
        messages.push(call(messages.len(), name, json!({})));
    }
    for mut req in [
        json!({"params":{"name":"notion_status","token":SENTINEL}}),
        json!({"params":{"name":"notion_status","_meta":{"action":"enable"}}}),
        json!({"params":{"name":"notion_status","_meta":{"progressToken":{"action":"enable"}}}}),
        json!({"params":{"name":"notion_sync"},"action":"disconnect"}),
    ] {
        req["id"] = messages.len().into();
        req["method"] = "tools/call".into();
        messages.push(req);
    }
    let count = messages.len();
    messages.push(json!({"id":count,"method":"notion_sync"}));
    let rows = exchange_mode(&["--manage"], frames(messages), false);
    assert_eq!(rows.len(), count + 1);
    for (id, row) in rows.iter().enumerate().take(count).skip(1) {
        assert_eq!(row["id"], id);
        assert_eq!(row["error"]["code"], -32602);
        assert!(row.get("result").is_none());
    }
    assert_eq!(rows[count]["error"]["code"], -32601);
}

#[test]
fn management_status_masks_damaged_cache_errors() {
    let rows = exchange_mode(
        &["--manage"],
        frames(vec![init(), call(1, "notion_status", json!({}))]),
        true,
    );
    assert_eq!(rows[1]["result"]["isError"], true);
    assert!(rows[1]["result"].get("structuredContent").is_none());
    assert!(!rows[1].to_string().contains("library.dpapi"));
    assert!(!rows[1].to_string().contains("解密"));
}

#[test]
fn invalid_cli_exits_before_serving_even_with_manage_flag() {
    for args in [
        &["--manage", "--manage"][..],
        &["--manage", "--token", SENTINEL],
        &["--manage", SENTINEL],
        &["--", "--manage"],
        &["--manage=true"],
        &["--MANAGE"],
        &["manage"],
    ] {
        let out = run_child(args, Vec::new(), false);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn handshake_and_empty_cache_are_read_only() {
    let rows = session(vec![
        init(),
        json!({"method":"notifications/initialized"}),
        json!({"id":1,"method":"ping"}),
        json!({"id":2,"method":"tools/list","params":{}}),
        json!({"id":3,"method":"tools/call","params":{"name":SEARCH}}),
        call(
            4,
            SEARCH,
            json!({"query":"测".repeat(256),"offset":4096,"limit":50}),
        ),
        call(5, READ, json!({"id":"c".repeat(64)})),
        call(
            6,
            READ,
            json!({"id":"c".repeat(64),"version":"d".repeat(64)}),
        ),
        json!({"id":7,"method":"ping"}),
    ]);
    assert_eq!(rows.len(), 8);
    assert_eq!(rows[0]["id"], "hello");
    assert_eq!(rows[0]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(
        rows[0]["result"]["serverInfo"]["name"],
        "agentos-notion-mcp"
    );
    assert_eq!(
        rows[0]["result"]["serverInfo"]["version"],
        env!("CARGO_PKG_VERSION")
    );
    assert_eq!(
        rows[0]["result"]["capabilities"]["tools"]["listChanged"],
        false
    );
    for (id, row) in rows.iter().enumerate().skip(1) {
        assert_eq!(row["id"], id);
    }
    assert_eq!(rows[1]["result"], json!({}));
    assert_eq!(rows[7]["result"], json!({}));
    let tools = rows[2]["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 2);
    assert_eq!(tools[0]["name"], SEARCH);
    assert_eq!(tools[1]["name"], READ);
    for t in tools {
        assert_eq!(t["annotations"]["readOnlyHint"], true);
        assert_eq!(t["annotations"]["openWorldHint"], false);
        assert_eq!(t["inputSchema"]["additionalProperties"], false);
    }
    assert_eq!(
        tools[0]["inputSchema"]["properties"]["limit"]["maximum"],
        50
    );
    assert_eq!(tools[1]["inputSchema"]["required"], json!(["id"]));
    for (i, offset) in [(3, 0), (4, 4096)] {
        let result = &rows[i]["result"];
        assert_eq!(result["isError"], false);
        let report = &result["structuredContent"];
        assert_eq!(report["items"], json!([]));
        assert_eq!(report["total"], 0);
        assert_eq!(report["offset"], offset);
        assert!(report.get("nextOffset").is_none());
        assert_eq!(report["executionAllowed"], false);
        assert_eq!(report["requiresVerification"], true);
        assert_eq!(report["referenceOnly"], true);
        let content: Value =
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(report, &content);
    }
    for row in &rows[5..=6] {
        assert_eq!(row["result"]["isError"], true);
        assert!(row["result"].get("structuredContent").is_none());
        assert!(!row.to_string().contains(&"c".repeat(64)));
    }
}

#[test]
fn damaged_cache_is_not_an_empty_library_or_a_repair_request() {
    let messages = vec![
        init(),
        call(1, SEARCH, json!({"query":SENTINEL})),
        call(2, READ, json!({"id":"a".repeat(64)})),
        json!({"id":3,"method":"ping"}),
    ];
    let rows = exchange(frames(messages), true);
    assert_eq!(rows.len(), 4);
    for row in &rows[1..=2] {
        assert_eq!(row["result"]["isError"], true);
        assert!(row["result"].get("structuredContent").is_none());
        assert!(!row.to_string().contains("library.dpapi"));
    }
    assert_eq!(rows[3]["result"], json!({}));
}

#[test]
fn reject_unlisted_arguments_and_actions_without_echo() {
    let cases = [
        (SEARCH, json!(null)),
        (SEARCH, json!({"query":false})),
        (SEARCH, json!({"query":"字".repeat(257)})),
        (SEARCH, json!({"offset":4097})),
        (SEARCH, json!({"offset":-1})),
        (SEARCH, json!({"limit":0})),
        (SEARCH, json!({"limit":51})),
        (SEARCH, json!({"limit":1.5})),
        (SEARCH, json!({"limit":"20"})),
        (SEARCH, json!({"token":SENTINEL})),
        (SEARCH, json!({"url":SENTINEL})),
        (READ, json!({})),
        (READ, json!({"id":SENTINEL})),
        (READ, json!({"id":"A".repeat(64)})),
        (READ, json!({"id":"a".repeat(63)})),
        (READ, json!({"id":"a".repeat(64),"version":null})),
        (READ, json!({"id":"a".repeat(64),"version":"g".repeat(64)})),
        (READ, json!({"id":"a".repeat(64),"path":SENTINEL})),
        (READ, json!({"id":"a".repeat(64),"execute":true})),
        ("notion_skill_run", json!({"command":SENTINEL})),
    ];
    let mut requests = vec![init()];
    for (i, (name, args)) in cases.iter().enumerate() {
        requests.push(call(i + 1, name, args.clone()));
    }
    let rows = session(requests);
    assert_eq!(rows.len(), cases.len() + 1);
    for (id, row) in rows.iter().enumerate().skip(1) {
        assert_eq!(row["id"], id);
        assert_eq!(row["error"]["code"], -32602);
        assert!(row.get("result").is_none());
    }
}

#[test]
fn framing_failure_does_not_reinterpret_the_tail() {
    let ping = r#"{"jsonrpc":"2.0","id":"after","method":"ping"}"#;
    let mut bytes = b"{bad}\n\xff\n[]\n".to_vec();
    bytes.extend_from_slice(br#"{"jsonrpc":"2.0","id":4,"method":"unknown"}"#);
    bytes.push(b'\n');
    // A valid request follows the oversized prefix on the same line.
    bytes.extend(std::iter::repeat_n(b' ', 64 * 1024 + 2));
    writeln!(bytes, "{ping}").unwrap();
    bytes.extend(std::iter::repeat_n(b' ', 64 * 1024 - ping.len()));
    write!(bytes, "{ping}\r\n").unwrap();
    bytes.extend(std::iter::repeat_n(b'x', 64 * 1024 + 1));
    let rows = exchange(bytes, false);
    assert_eq!(rows.len(), 7);
    for (i, code) in [
        (0, -32700),
        (1, -32700),
        (2, -32600),
        (3, -32601),
        (4, -32600),
        (6, -32600),
    ] {
        assert_eq!(rows[i]["error"]["code"], code);
    }
    assert_eq!(rows[5]["id"], "after");
    assert_eq!(rows[5]["result"], json!({}));
}
