use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn real_stdio_discovery_session() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_agentos-openapi-mcp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let api = r#"{"openapi":"3.1.0","paths":{"/notes":{"post":{"operationId":"addNote","responses":{"201":{}}}}}}"#;
    let messages = [
        json!({"id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}),
        json!({"method":"notifications/initialized"}),
        json!({"id":2,"method":"tools/list"}),
        json!({"id":3,"method":"tools/call","params":{"name":"discover_openapi","arguments":{"input":api}}}),
        json!({"id":4,"method":"tools/call","params":{"name":"describe_operation","arguments":{"input":api,"operationId":"addNote"}}}),
        json!({"id":5,"method":"tools/call","params":{"name":"discover_openapi","arguments":{"input":"http://127.0.0.1:9/api.json"}}}),
        json!({"id":6,"method":"tools/call","params":{"name":"addNote","arguments":{}}}),
    ];
    let mut stdin = child.stdin.take().unwrap();
    for mut msg in messages {
        msg["jsonrpc"] = "2.0".into();
        writeln!(stdin, "{msg}").unwrap();
    }
    drop(stdin);
    let response = child.wait_with_output().unwrap();
    assert!(response.status.success());
    let data: Vec<Value> = String::from_utf8(response.stdout)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(data.len(), 6);
    assert_eq!(data[0]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(data[1]["result"]["tools"].as_array().unwrap().len(), 2);
    let report = &data[2]["result"]["structuredContent"];
    assert_eq!(report["executionAllowed"], false);
    let single = &data[3]["result"]["structuredContent"];
    assert_eq!(single["operation"], report["operations"][0]);
    assert_eq!(single["sourceSha256"], report["sourceSha256"]);
    assert_eq!(data[4]["result"]["isError"], true);
    assert_eq!(data[5]["error"]["code"], -32602);
}
