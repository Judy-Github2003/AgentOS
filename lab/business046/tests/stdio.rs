//! Run the actual process. Test listener counts all received writes, even after client disconnect.
use serde_json::{Value as V, json};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};
const BIN: &str = env!("CARGO_BIN_EXE_agentos-business");
#[test]
fn durable_operation_and_input_checks() {
    let tmp = std::env::temp_dir().join(format!(
        "aos-business-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&tmp).unwrap();
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", server.local_addr().unwrap());
    let spec = json!({"openapi":"3.0.3","info":{"title":"Local","version":"1"},"paths":{"/items":{"post":{"operationId":"create","summary":"Create","requestBody":{"required":true,"content":{"application/json":{"schema":{"type":"object","required":["value"],"properties":{"value":{"type":"integer"}}}}}},"responses":{"200":{"description":"ok"}}}}}});
    fs::write(tmp.join("doc"), spec.to_string()).unwrap();
    fs::write(
        tmp.join("select"),
        json!([{"id":"create","name":"items.create","fields":[]}]).to_string(),
    )
    .unwrap();
    let build = |host: &str| {
        Command::new(BIN)
            .current_dir(&tmp)
            .args([
                "build", "--spec", "doc", "--out", "pack", "--select", "select", "--origin", host,
            ])
            .output()
            .unwrap()
    };
    for bad in [
        "http://localhost:8010",
        "https://127.0.0.1:8010",
        "http://127.0.0.1:8010/extra",
        "http://127.0.0.1:80",
    ] {
        assert!(!build(bad).status.success())
    }
    let first = build(&host);
    assert!(first.status.success(), "{:?}", first.stderr);
    assert!(!build(&host).status.success());
    let info: V = serde_json::from_slice(&first.stdout).unwrap();
    let digest = info["sha256"].as_str().unwrap();
    let call = |args: V| {
        let mut p = Command::new(BIN)
            .current_dir(&tmp)
            .args([
                "serve",
                "--pack",
                "pack",
                "--digest",
                digest,
                "--journal",
                "ledger",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(p.stdin.take().unwrap(),"{}",json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"items.create","arguments":args}})).unwrap();
        let o = p.wait_with_output().unwrap();
        assert!(o.status.success());
        let r: V = serde_json::from_slice(&o.stdout).unwrap();
        r["result"]["structuredContent"].clone()
    };
    let valid = json!({"_operation":"ref-1","body_value":1,"_execute":true});
    assert_eq!(
        call(json!({"_operation":"ref-1","body_value":1}))["status"],
        "PREVIEW"
    );
    for bad in [
        json!({"_operation":"ref-1","body_value":"1"}),
        json!({"body_value":1}),
        json!({"_operation":"ref-1","body_value":1,"extra":1}),
        json!({"_operation":"ref-1"}),
    ] {
        assert_eq!(call(bad)["status"], "INVALID")
    }
    assert!(!tmp.join("ledger").exists());
    let listener = std::thread::spawn(move || {
        let (mut socket, _) = server.accept().unwrap();
        let mut packet = [0; 4096];
        let n = socket.read(&mut packet).unwrap();
        assert!(packet[..n].starts_with(b"POST /items HTTP/1.1"));
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 101\r\n\r\n{}")
            .unwrap();
        drop(socket);
        server
    });
    assert_eq!(call(valid.clone())["status"], "UNKNOWN");
    let server = listener.join().unwrap();
    let dup = call(valid.clone());
    assert_eq!(dup["status"], "UNKNOWN");
    assert_eq!(dup["sent"], false);
    assert_eq!(
        call(json!({"_operation":"ref-1","body_value":2,"_execute":true}))["status"],
        "CONFLICT"
    );
    server.set_nonblocking(true).unwrap();
    assert!(server.accept().is_err());
    fs::write(tmp.join("pack"), b"{}").unwrap();
    let bad = Command::new(BIN)
        .current_dir(&tmp)
        .args(["serve", "--pack", "pack", "--digest", digest])
        .output()
        .unwrap();
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("digest mismatch"));
    fs::remove_dir_all(&tmp).unwrap();
}
