use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs::OpenOptions,
    io::{BufRead, Read, Write},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle, process::CommandExt},
    process::Command,
    time::Duration,
};
use windows_sys::Win32::{
    Storage::FileSystem::{SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT},
    System::Pipes::GetNamedPipeServerProcessId,
};

type Check<T> = Result<T, &'static str>;
#[derive(Deserialize)]
struct Local {
    owner: Option<String>,
    pid: Option<u32>,
    variant: Option<String>,
    facts: Value,
}
#[derive(Deserialize)]
struct Version {
    version: String,
    meta: Option<bool>,
}
#[derive(Deserialize)]
struct Tun {
    enable: Option<bool>,
}
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Summary {
    mode: Option<String>,
    mixed_port: Option<u16>,
    allow_lan: Option<bool>,
    ipv6: Option<bool>,
    tun: Option<Tun>,
}

#[derive(Copy, Clone)]
enum Endpoint {
    Version,
    Config,
}
fn decode(raw: &[u8]) -> Check<&[u8]> {
    let n = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("NO_HTTP")?;
    let headers = std::str::from_utf8(&raw[..n]).map_err(|_| "HEADER")?;
    let code = headers
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1));
    match code {
        Some("200") => (),
        Some("401" | "403") => return Err("ACCESS_DENIED"),
        _ => return Err("NOT_OK"),
    }
    let body = &raw[n + 4..];
    if let Some(size) = headers
        .lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .map(|(_, v)| v.trim())
    {
        if size.parse::<usize>().ok() != Some(body.len()) {
            return Err("INCOMPLETE");
        }
    }
    Ok(body)
}
fn read<T: for<'de> Deserialize<'de>>(local: &Local, endpoint: Endpoint) -> Check<T> {
    let channel = match local.variant.as_deref() {
        Some("production") => "production",
        Some("sidecar-release") => "sidecar-release",
        _ => return Err("UNBOUND"),
    };
    let owner = local.owner.as_deref().ok_or("NO_ID")?;
    if owner.len() != 64 || !owner.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("IDENTITY");
    }
    let mut pipe = OpenOptions::new()
        .read(true)
        .write(true)
        .security_qos_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION)
        .open(format!(r"\\.\pipe\verge-mihomo-{channel}-{owner}"))
        .map_err(|e| match e.raw_os_error() {
            Some(5) => "ACCESS_DENIED",
            Some(2) => "UNAVAILABLE",
            _ => "PIPE_ERROR",
        })?;
    let mut server = 0u32;
    // Only the process already identified as the running core may receive a read.
    let ok = unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut server) };
    if ok == 0 || server == 0 || Some(server) != local.pid {
        return Err("WRONG_OWNER");
    }
    let path = match endpoint {
        Endpoint::Version => "/version",
        Endpoint::Config => "/configs",
    };
    write!(pipe,"GET {path} HTTP/1.0\r\nHost: localhost\r\nAccept: application/json\r\nConnection: close\r\n\r\n").map_err(|_|"REQUEST_ERROR")?;
    let mut buf = vec![];
    let mut chunk = [0u8; 4096];
    loop {
        match pipe.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if buf.len() + n > 262144 {
                    return Err("TOO_LARGE");
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => break,
            Err(_) => return Err("READ_ERROR"),
        }
    }
    serde_json::from_slice(decode(&buf)?).map_err(|_| "SCHEMA")
}
fn collect() -> Check<Value> {
    let ps = Command::new("pwsh.exe")
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("status.ps1"),
        ])
        .creation_flags(0x08000000)
        .output()
        .map_err(|_| "POWERSHELL_REQUIRED")?;
    if !ps.status.success() {
        return Err("OS_READ_FAILED");
    }
    let loc: Local = serde_json::from_slice(&ps.stdout).map_err(|_| "OS_SCHEMA")?;
    let mut v = loc.facts.clone();
    v["verification"] = json!("PARTIAL");
    let ver = match read::<Version>(&loc, Endpoint::Version) {
        Ok(s)
            if s.version.len() < 100
                && s.version
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-+_ ".contains(&b)) =>
        {
            s
        }
        Ok(_) => return Err("VERSION_SCHEMA"),
        Err(e) => {
            v["coreRead"] = json!(e);
            return Ok(v);
        }
    };
    v["matchedPipeProcess"] = json!(true);
    v["coreVersion"] = json!(ver.version);
    v["meta"] = json!(ver.meta);
    let c = match read::<Summary>(&loc, Endpoint::Config) {
        Ok(a) => a,
        Err(e) => {
            v["coreRead"] = json!(e);
            return Ok(v);
        }
    };
    let mode = c
        .mode
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| matches!(s.as_str(), "global" | "rule" | "direct"));
    let port_match = match (c.mixed_port, v["loopbackProxyPort"].as_u64()) {
        (Some(p), Some(w)) => Some(p as u64 == w),
        _ => None,
    };
    let tun = c.tun.and_then(|t| t.enable);
    v["coreRead"] = json!("OK");
    v["mode"] = json!(mode);
    v["mixedPort"] = json!(c.mixed_port);
    v["tunEnabled"] = json!(tun);
    v["allowLan"] = json!(c.allow_lan);
    v["ipv6"] = json!(c.ipv6);
    v["portsAgree"] = json!(port_match);
    if mode.is_some()
        && tun.is_some()
        && v["listenerOwnedByKernel"] == true
        && port_match == Some(true)
        && v["windowsManualProxy"] == true
    {
        v["verification"] = json!("LOCAL_STATUS_MATCHED")
    }
    Ok(v)
}
fn bounded() -> Check<Value> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = tx.send(collect());
    });
    rx.recv_timeout(Duration::from_secs(14))
        .unwrap_or(Err("READ_TIMEOUT"))
}
fn spec() -> Value {
    json!({"name":"clash_status","description":"Read only local Clash Verge and Mihomo status. No traffic, server lists, histories or settings changes. Partial results do not confirm connectivity.","inputSchema":{"type":"object","properties":{},"additionalProperties":false},"annotations":{"readOnlyHint":true,"destructiveHint":false,"openWorldHint":false}})
}
fn call(q: &Value) -> Result<Value, i64> {
    let params = &q["params"];
    match q["method"].as_str().unwrap_or("") {
        "initialize" => {
            let version = match params["protocolVersion"].as_str() {
                Some(s @ ("2025-11-25" | "2025-06-18" | "2025-03-26" | "2024-11-05")) => s,
                _ => "2025-11-25",
            };
            Ok(
                json!({"protocolVersion":version,"serverInfo":{"name":"agentos-clash-read","version":"0.1.0"},"capabilities":{"tools":{}}}),
            )
        }
        "tools/list" => Ok(json!({"tools":[spec()]})),
        "ping" => Ok(json!({})),
        "tools/call" => {
            if params["name"] != "clash_status"
                || params
                    .get("arguments")
                    .is_some_and(|x| !x.as_object().is_some_and(|a| a.is_empty()))
            {
                return Err(-32602);
            }
            Ok(match bounded() {
                Ok(x) => {
                    json!({"content":[{"type":"text","text":x.to_string()}],"structuredContent":x,"isError":false})
                }
                Err(e) => json!({"content":[{"type":"text","text":e}],"isError":true}),
            })
        }
        _ => Err(-32601),
    }
}
fn main() {
    if std::env::args().nth(1).as_deref() == Some("--status") {
        println!("{}", bounded().unwrap_or_else(|e| json!({"error":e})));
        return;
    }
    let mut stdout = std::io::stdout().lock();
    for s in std::io::stdin().lock().lines().map_while(Result::ok) {
        let v = serde_json::from_str::<Value>(&s);
        let res = match v {
            Err(_) => {
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"bad JSON"}})
            }
            Ok(v) if v.get("id").is_none() => continue,
            Ok(q) => match call(&q) {
                Ok(r) => json!({"jsonrpc":"2.0","id":q["id"],"result":r}),
                Err(e) => {
                    json!({"jsonrpc":"2.0","id":q["id"],"error":{"code":e,"message":"unsupported method or arguments"}})
                }
            },
        };
        if writeln!(stdout, "{res}").is_err() || stdout.flush().is_err() {
            break;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_changes() {
        for p in [
            json!({"name":"clash_status","arguments":{"mode":"rule"}}),
            json!({"name":"clash_set"}),
            json!({"name":"clash_status","arguments":{"path":"/"}}),
        ] {
            assert_eq!(
                call(&json!({"method":"tools/call","params":p})),
                Err(-32602)
            )
        }
    }
    #[test]
    fn unauthorized() {
        assert_eq!(
            decode(b"HTTP/1.0 401 Unauthorized\r\n\r\n"),
            Err("ACCESS_DENIED")
        )
    }
    #[test]
    fn incomplete() {
        assert_eq!(
            decode(b"HTTP/1.0 200 OK\r\nContent-Length: 6\r\n\r\n{}"),
            Err("INCOMPLETE")
        )
    }
    #[test]
    fn present() {
        assert_eq!(
            decode(b"HTTP/1.0 200 OK\r\nContent-Length: 2\r\n\r\n{}"),
            Ok(&b"{}"[..])
        )
    }
    #[test]
    fn missing_is_not_false() {
        let v: Summary =
            serde_json::from_str(r#"{"mixed-port":6789,"unrelated":"omitted"}"#).unwrap();
        assert_eq!(v.mixed_port, Some(6789));
        assert!(v.tun.is_none())
    }
}
