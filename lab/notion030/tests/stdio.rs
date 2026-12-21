use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const SEARCH: &str = "notion_skill_search";
const READ: &str = "notion_skill_read";
const SENTINEL: &str = "never-echo-private-input";

fn exchange(bytes: Vec<u8>, damaged: bool) -> Vec<Value> {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("notion-mcp-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let cache = dir.join("AgentOS-Studio/notion-v1");
    let file = cache.join("library.dpapi");
    if damaged {
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(&file, []).unwrap();
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_agentos-notion-mcp"))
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
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(!text.contains(SENTINEL));
    assert!(!text.contains(dir.file_name().unwrap().to_str().unwrap()));
    text.lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect()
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
