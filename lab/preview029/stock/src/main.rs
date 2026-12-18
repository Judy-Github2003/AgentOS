#![forbid(unsafe_code)]
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, BufRead, Write},
    path::PathBuf,
    process::Command,
};
const PS: &[u8] = include_bytes!("../../northwind/northwind.ps1");
const TOOL: &str = "inventory_shortage";
fn schema() -> Value {
    json!({"name":TOOL,"description":"公开 Northwind 样例。查询在售且库存严格低于补货线的商品，逐页读取后与服务端筛选比对。live 联网，replay 离线复算。结果含全部命中数量、总缺口及前 limit 项。写入本地证据目录。","inputSchema":{"type":"object","additionalProperties":false,"required":["mode"],"properties":{"mode":{"type":"string","enum":["live","replay"]},"limit":{"type":"integer","minimum":1,"maximum":50,"default":5}}}})
}
fn parse(args: &Value) -> Result<(bool, usize), &'static str> {
    let a = args.as_object().ok_or("object arguments required")?;
    if a.keys().any(|k| k != "limit" && k != "mode") {
        return Err("unknown argument");
    }
    let live = match args["mode"].as_str() {
        Some("live") => true,
        Some("replay") => false,
        _ => return Err("mode must be live or replay"),
    };
    let n = match a.get("limit") {
        None => 5,
        Some(v) => v
            .as_u64()
            .filter(|n| (1..=50).contains(n))
            .ok_or("invalid limit")?,
    };
    Ok((live, n as usize))
}
fn query(live: bool, limit: usize) -> Result<Value, &'static str> {
    let p: PathBuf = std::env::current_exe()
        .map_err(|_| "path")?
        .parent()
        .ok_or("parent")?
        .join("northwind")
        .join("northwind.ps1");
    let bytes = fs::read(&p).map_err(|_| "missing northwind reader")?;
    if Sha256::digest(bytes) != Sha256::digest(PS) {
        return Err("reader changed");
    }
    let mut c = Command::new("pwsh");
    c.args(["-NoProfile", "-NonInteractive", "-File"]).arg(&p);
    if live {
        c.arg("-Live");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    let out = c.output().map_err(|_| "PowerShell 7.2+ required")?;
    if !out.status.success() {
        return Err("query or verification failed; no fallback");
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| "reader data invalid")?;
    let rows = v["matches"].as_array().ok_or("missing matches")?;
    if rows.len() as u64 != v["matched"].as_u64().ok_or("missing count")?
        || v["pages"]["filtered"]["count"] != v["matched"]
    {
        return Err("incomplete");
    }
    Ok(
        json!({"source":v["source"],"mode":if live{"live"}else{"replay"},"verification":"SAME_SOURCE_CROSSCHECK","pages":v["pages"],"matched":v["matched"],"totalGap":v["totalGap"],"items":&rows[..rows.len().min(limit)]}),
    )
}
fn run(q: &Value) -> Result<Value, (i32, &'static str)> {
    let p = &q["params"];
    match q["method"].as_str().unwrap_or("") {
        "initialize" => {
            let v = match p["protocolVersion"].as_str() {
                Some(s @ ("2025-11-25" | "2025-06-18" | "2025-03-26" | "2024-11-05")) => s,
                _ => "2025-11-25",
            };
            Ok(
                json!({"protocolVersion":v,"capabilities":{"tools":{}},"serverInfo":{"name":"agentos-online-stock","version":"0.1.0"}}),
            )
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools":[schema()]})),
        "tools/call" if p["name"] == TOOL => {
            let (live, limit) = parse(&p["arguments"]).map_err(|s| (-32602, s))?;
            Ok(match query(live, limit) {
                Ok(v) => {
                    json!({"content":[{"type":"text","text":v.to_string()}],"structuredContent":v,"isError":false})
                }
                Err(s) => json!({"content":[{"type":"text","text":s}],"isError":true}),
            })
        }
        "tools/call" => Err((-32602, "unknown tool")),
        _ => Err((-32601, "method not found")),
    }
}
fn main() -> io::Result<()> {
    let mut o = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let q = serde_json::from_str::<Value>(&line?);
        let r = match q {
            Err(_) => {
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"invalid JSON"}})
            }
            Ok(v) if v.get("id").is_none() => continue,
            Ok(v) => match run(&v) {
                Ok(data) => json!({"jsonrpc":"2.0","id":v["id"],"result":data}),
                Err((code, msg)) => {
                    json!({"jsonrpc":"2.0","id":v["id"],"error":{"code":code,"message":msg}})
                }
            },
        };
        writeln!(o, "{r}")?;
        o.flush()?;
    }
    Ok(())
}
#[test]
fn reject() {
    for v in [
        json!({"mode":"live","limit":0}),
        json!({"mode":"live","url":"x"}),
        json!({"mode":"write"}),
        json!({"mode":"live","limit":2.5}),
        json!({}),
    ] {
        assert!(parse(&v).is_err())
    }
}
#[test]
fn replay() {
    assert_eq!(parse(&json!({"mode":"replay"})), Ok((false, 5)))
}
