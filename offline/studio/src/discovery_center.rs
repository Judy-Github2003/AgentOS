//! Studio is the only caller allowed to retrieve a document over the network.
//! The standalone MCP links discovery_parser.rs directly and cannot fetch URLs.
#[path = "discovery_parser.rs"]
mod parser;
use serde_json::Value;
use std::{
    io::Read,
    net::{Ipv4Addr, ToSocketAddrs},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{Mutex, mpsc},
    thread,
    time::Duration,
};

fn source(input: String) -> Result<String, String> {
    let url = input.trim();
    if url.starts_with("https://") || url.starts_with("http://") {
        return download(url);
    }
    Ok(input)
}

pub fn discover(input: &str) -> Result<Value, String> {
    parser::parse(&source(input.to_owned())?)
}

// Keep one in-memory source for the current Studio window only. Generation
// must never re-fetch an address or trust a catalogue supplied by the webview.
static CURRENT: Mutex<Option<String>> = Mutex::new(None);
const REIMPORT: &str = "接口描述已变化，请重新导入后再选择操作。";

pub fn import(input: String) -> Result<Value, String> {
    let raw = source(input)?;
    let result = parser::parse(&raw)?;
    *CURRENT.lock().map_err(|_| REIMPORT)? = Some(raw);
    Ok(result)
}

pub fn reparse(digest: &str) -> Result<Value, String> {
    let source = CURRENT.lock().map_err(|_| REIMPORT)?;
    let doc = parser::parse(source.as_deref().ok_or(REIMPORT)?)?;
    if doc["sourceSha256"] != digest {
        return Err(REIMPORT.into());
    }
    Ok(doc)
}

fn public(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || a == 0
        || a >= 224
        || (a == 100 && (64..=127).contains(&b))
        || (a == 192 && ((b == 0 && c == 0) || (b == 88 && c == 99)))
        || (a == 198 && matches!(b, 18 | 19))
        || ip == Ipv4Addr::new(168, 63, 129, 16))
}

fn resolve(host: &str) -> Result<Ipv4Addr, String> {
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        return public(ip)
            .then_some(ip)
            .ok_or_else(|| "仅支持公网 HTTPS 文档。".into());
    }
    if host.len() > 253
        || !host.contains('.')
        || !host
            .rsplit('.')
            .next()
            .is_some_and(|label| label.bytes().any(|c| c.is_ascii_alphabetic()))
        || host.split('.').any(|s| {
            s.is_empty()
                || s.len() > 63
                || s.starts_with('-')
                || s.ends_with('-')
                || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        || [
            ".local",
            ".localhost",
            ".internal",
            ".lan",
            ".home",
            ".localdomain",
        ]
        .iter()
        .any(|suffix| host.ends_with(suffix))
    {
        return Err("请输入规范的公网域名。".into());
    }
    let host = host.to_owned();
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let addresses = (host.as_str(), 443).to_socket_addrs().map(|list| {
            list.filter_map(|addr| match addr.ip() {
                std::net::IpAddr::V4(ip) => Some(ip),
                _ => None,
            })
            .collect::<Vec<_>>()
        });
        let _ = tx.send(addresses);
    });
    let ips = rx
        .recv_timeout(Duration::from_secs(4))
        .map_err(|_| "域名解析超时。")?
        .map_err(|_| "无法解析域名。")?;
    if ips.iter().any(|ip| !public(*ip)) {
        return Err("该域名解析到非公网地址，已拒绝访问。".into());
    }
    ips.first()
        .copied()
        .ok_or_else(|| "无可用的公网 IPv4 地址，请粘贴 JSON。".into())
}

fn target(url: &str) -> Result<(String, Option<String>), String> {
    if url.len() > 2048
        || !url
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b":/.-_~[]".contains(&c))
    {
        return Err("文档地址不能包含凭据、查询、片段、转义或特殊字符。".into());
    }
    let (scheme, rest) = url.split_once("://").ok_or("请输入完整的文档地址。")?;
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    if path.starts_with('/') || path.split('/').any(|s| s == "." || s == "..") {
        return Err("文档路径不规范。".into());
    }
    let (host, port) = if authority == "[::1]" {
        (authority, None)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        (h, Some(p))
    } else {
        (authority, None)
    };
    let host = host.to_ascii_lowercase();
    let port = match port {
        None if scheme == "http" => 80,
        None => 443,
        Some(s) => s
            .parse::<u16>()
            .ok()
            .filter(|p| *p > 0 && s == p.to_string())
            .ok_or("端口无效。")?,
    };
    match scheme {
        "http" if matches!(host.as_str(), "127.0.0.1" | "localhost" | "[::1]") => {
            let ip = if host == "[::1]" {
                "[::1]"
            } else {
                "127.0.0.1"
            };
            Ok((format!("http://{ip}:{port}/{path}"), None))
        }
        "https" => {
            let ip = resolve(&host)?;
            // Force a single vetted IPv4 address while preserving hostname-based TLS validation.
            Ok((
                format!("https://{host}:{port}/{path}"),
                Some(format!("::{ip}:{port}")),
            ))
        }
        _ => Err("仅允许公开 HTTPS 文档，HTTP 仅限本机回环地址。".into()),
    }
}

fn download(url: &str) -> Result<String, String> {
    static ACTIVE: Mutex<()> = Mutex::new(());
    let _guard = ACTIVE
        .try_lock()
        .map_err(|_| "正在导入其他文档，请稍后再试。")?;
    let (url, pin) = target(url)?;
    let system = PathBuf::from(std::env::var_os("SystemRoot").ok_or("找不到 Windows 系统目录。")?);
    let mut curl = Command::new(system.join("System32/curl.exe"));
    curl.env_clear()
        .env("SystemRoot", &system)
        .creation_flags(0x08000000)
        .args([
            "-q",
            "--silent",
            "--globoff",
            "--proto",
            "=http,https",
            "--noproxy",
            "*",
            "--max-redirs",
            "0",
            "--connect-timeout",
            "4",
            "--max-time",
            "12",
            "--no-ssl-auto-client-cert",
            "--header",
            "Accept: application/json",
            "--write-out",
            "\n%{http_code}",
            "--max-filesize",
        ])
        .arg(parser::LIMIT.to_string());
    if let Some(pin) = pin {
        curl.arg("--connect-to").arg(pin);
    }
    let mut proc = curl
        .arg("--url")
        .arg(url)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "系统 curl 不可用，请粘贴 JSON 文本。")?;
    let mut raw = Vec::new();
    let read = proc
        .stdout
        .take()
        .ok_or("读取管道不可用。")?
        .take((parser::LIMIT + 5) as u64)
        .read_to_end(&mut raw);
    if read.is_err() || raw.len() > parser::LIMIT + 4 {
        let _ = proc.kill();
        let _ = proc.wait();
        return Err("读取失败或文档超过 2 MiB。".into());
    }
    let status = proc.wait().map_err(|_| "无法确认文档请求结果。")?;
    if !status.success() {
        return Err(match status.code() {
            Some(63) => "文档超过 2 MiB，请缩小范围。",
            Some(28) => "请求文档超时，请检查地址。",
            Some(35 | 60) => "TLS 连接或证书验证失败。",
            _ => "无法读取文档，请检查网络、地址和证书，或直接粘贴 JSON。",
        }
        .into());
    }
    let payload = raw
        .strip_suffix(b"\n200")
        .ok_or("文档服务未返回 HTTP 200，不跟随重定向。")?;
    String::from_utf8(payload.to_vec()).map_err(|_| "请提供 UTF-8 JSON 文档。".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, net::TcpListener};

    #[test]
    fn rejects_unsafe_addresses_before_connect() {
        for bad in [
            "http://example.org/openapi.json",
            "http://localhost:0/doc",
            "http://localhost@evil/doc",
            "http://127.1/doc",
            "http://127.0.0.1/doc?token=abc",
            "http://127.0.0.1/doc#x",
            "http://127.0.0.1/%2f",
            "http://127.0.0.1/../doc",
            "http://127.0.0.1/doc\r\nHeader",
            "https://10.0.0.1/doc",
            "https://169.254.169.254/latest",
            "https://192.168.1.1",
            "https://127.0.0.1",
            "https://2130706433",
            "https://[::ffff:127.0.0.1]/doc",
            "https://100.64.0.1",
            "https://224.0.0.3",
            "https://x.internal/doc",
            "https://user:secret@example.org/doc",
            "file:///secret.json",
        ] {
            assert!(target(bad).is_err(), "{bad}");
        }
        assert_eq!(
            target("https://8.8.8.8/doc").unwrap().1.as_deref(),
            Some("::8.8.8.8:443")
        );
        assert_eq!(
            target("http://localhost:14567/doc").unwrap().0,
            "http://127.0.0.1:14567/doc"
        );
        assert!(target("http://[::1]/openapi.json").is_ok());
    }

    fn served(status: &str, body: &str) -> Result<Value, String> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/openapi.json", listener.local_addr().unwrap());
        let res = format!(
            "HTTP/1.1 {status}\r\nLocation: /more\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buffer = [0u8; 4096];
            let n = s.read(&mut buffer).unwrap();
            let request = String::from_utf8_lossy(&buffer[..n]).to_ascii_lowercase();
            assert!(request.starts_with("get /openapi.json "));
            assert!(!request.contains("authorization:") && !request.contains("cookie:"));
            let _ = s.write_all(res.as_bytes());
        });
        discover(&url)
    }
    #[test]
    fn local_get_rejects_redirect_and_oversize() {
        let doc = r#"{"openapi":"3.0.3","paths":{"/item":{"get":{}}}}"#;
        assert_eq!(
            served("200 OK", doc).unwrap()["operations"][0]["risk"],
            "read"
        );
        assert!(served("302 Found", doc).unwrap_err().contains("重定向"));
        assert!(served("200 OK", &" ".repeat(parser::LIMIT + 1)).is_err());
    }
}
