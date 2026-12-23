use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs::OpenOptions,
    io::{BufRead, Read, Write},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle, process::CommandExt},
    process::Command,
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
    tun: Option<Tun>,
}

#[derive(Copy, Clone)]
enum Endpoint {
    Version,
    Config,
    Connections,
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
        Endpoint::Connections => "/connections",
    };
    write!(pipe,"GET {path} HTTP/1.0\r\nHost: localhost\r\nAccept: application/json\r\nConnection: close\r\n\r\n").map_err(|_|"REQUEST_ERROR")?;
    let mut buf = vec![];
    let mut chunk = [0u8; 4096];
    loop {
        match pipe.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if buf.len() + n > 8388608 {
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

    let ver: Version = read(&loc, Endpoint::Version)?;
    let config: Summary = read(&loc, Endpoint::Config)?;
    if loc.facts["listenerOwnedByKernel"] != true || config.mixed_port != Some(7897) {
        return Err("CHANGED");
    }
    #[derive(Deserialize)]
    struct Meta {
        #[serde(default, rename = "sourcePort")]
        port: Value,
        #[serde(default)]
        process: Option<String>,
    }
    #[derive(Deserialize)]
    struct Connection {
        metadata: Meta,
        download: u64,
        chains: Option<Vec<String>>,
        id: String,
    }
    #[derive(Deserialize)]
    struct Stats {
        #[serde(rename = "downloadTotal")]
        total: u64,
        connections: Option<Vec<Connection>>,
    }
    let mut previous = std::collections::HashMap::<String, u64>::new();
    let mut baseline = None;
    println!(
        "{}",
        json!({"mode":config.mode,"tun":config.tun.map(|c|c.enable),"version":ver.version})
    );
    std::io::stdout().flush().ok();
    for line in std::io::stdin()
        .lock()
        .lines()
        .map_while(Result::ok)
        .take(35)
    {
        if line == "exit" {
            break;
        }
        let targets: std::collections::HashMap<String, String> =
            serde_json::from_str(&line).map_err(|_| "BAD_DATA")?;
        let stats: Stats = read(&loc, Endpoint::Connections)?;
        let mut counts = [0; 3];
        let mut bytes = [0u64; 3];
        let mut delta = [0u64; 3];
        let mut direct = [0; 3];
        let mut relayed = [0; 3];
        let mut next = std::collections::HashMap::new();
        for c in stats.connections.into_iter().flatten() {
            let port = match c.metadata.port {
                Value::String(s) => s,
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            };
            let pname = c.metadata.process.unwrap_or_default().to_ascii_lowercase();
            let group = match targets.get(&port).map(|s| s.as_str()) {
                Some("main") => 0,
                Some("browser") => 1,
                Some("helper") => 2,
                _ if pname == "wegame.exe" => 0,
                _ if matches!(
                    pname.as_str(),
                    "wegame_env.exe"
                        | "tcls_core.exe"
                        | "teniodl.exe"
                        | "pallas.exe"
                        | "rail.exe"
                        | "qqdownload.exe"
                ) =>
                {
                    2
                }
                _ => continue,
            };
            counts[group] += 1;
            bytes[group] += c.download;
            if let Some(old) = previous.get(&c.id) {
                delta[group] += c.download.saturating_sub(*old);
            }
            if let Some(ch) = c.chains {
                if ch.iter().any(|s| s.eq_ignore_ascii_case("DIRECT")) {
                    direct[group] += 1
                } else if !ch.is_empty() {
                    relayed[group] += 1
                }
            }
            next.insert(c.id, c.download);
        }
        let clash_delta = baseline.map(|b| stats.total.saturating_sub(b));
        baseline = Some(stats.total);
        println!(
            "{}",
            json!({"active":counts,"direct":direct,"otherRoute":relayed,"liveBytes":bytes,"matchedDelta":delta,"allClashDelta":clash_delta})
        );
        std::io::stdout().flush().ok();
        previous = next;
    }
    Ok(Value::Null)
}
fn main() {
    if let Err(e) = collect() {
        println!("{}", json!({"error":e}))
    }
}

#[cfg(test)]
mod tests {
    use super::decode;

    #[test]
    fn accepts_only_the_complete_body() {
        assert_eq!(
            decode(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}"),
            Ok(&b"{}"[..])
        );
        assert_eq!(
            decode(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n{}"),
            Err("INCOMPLETE")
        );
    }
    #[test]
    fn denied_is_not_empty_traffic() {
        for code in [401, 403] {
            let response = format!("HTTP/1.1 {code} Denied\r\n\r\n");
            assert_eq!(decode(response.as_bytes()), Err("ACCESS_DENIED"));
        }
    }
    #[test]
    fn missing_or_failed_response() {
        assert_eq!(decode(b""), Err("NO_HTTP"));
        assert_eq!(decode(b"HTTP/1.1 503 Unavailable\r\n\r\n"), Err("NOT_OK"));
    }
}
