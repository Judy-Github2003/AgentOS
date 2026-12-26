//! Single attempt, no proxy, redirects, redirects to credentials, or automatic retry.
use super::*;
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    time::Duration,
};
pub fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char)
        } else {
            out.push_str(&format!("%{b:02X}"))
        }
    }
    out
}
fn chunks(mut b: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let end = b.windows(2).position(|w| w == b"\r\n")?;
        let n = usize::from_str_radix(std::str::from_utf8(&b[..end]).ok()?.split(';').next()?, 16)
            .ok()?;
        b = &b[end + 2..];
        if n == 0 {
            return b.starts_with(b"\r\n").then_some(out);
        }
        out.extend_from_slice(b.get(..n)?);
        b = b[n..].strip_prefix(b"\r\n")?;
    }
}
pub fn send(port: u16, method: &str, path: &str, body: &V, token: &str) -> R<(u16, V)> {
    if !token.bytes().all(|b| b.is_ascii_graphic()) || token.len() > 8192 {
        return Err("bad token".into());
    }
    let data = if method == "GET" {
        String::new()
    } else {
        body.to_string()
    };
    let auth = if token.is_empty() {
        String::new()
    } else {
        format!("Authorization: Bearer {token}\r\n")
    };
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\n{auth}Connection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{data}",
        data.len()
    );
    let timeout = Duration::from_secs(10);
    let mut s = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), timeout)
        .map_err(|_| "connect")?;
    s.set_read_timeout(Some(timeout)).map_err(|_| "timeout")?;
    s.set_write_timeout(Some(timeout)).map_err(|_| "timeout")?;
    s.write_all(req.as_bytes()).map_err(|_| "write")?;
    let mut buf = vec![];
    s.take(2097153).read_to_end(&mut buf).map_err(|_| "read")?;
    if buf.len() > 2097152 {
        return Err("response limit".into());
    }
    let i = buf
        .windows(4)
        .position(|x| x == b"\r\n\r\n")
        .ok_or("no reply")?;
    let headers = std::str::from_utf8(&buf[..i])
        .map_err(|_| "bad response")?
        .to_ascii_lowercase();
    let status = headers
        .lines()
        .next()
        .and_then(|h| h.split_whitespace().nth(1))
        .and_then(|n| n.parse::<u16>().ok())
        .ok_or("invalid status")?;
    let mut data = buf[i + 4..].to_vec();
    for h in headers.lines().skip(1) {
        if let Some(n) = h.strip_prefix("content-length:") {
            if n.trim().parse::<usize>().ok() != Some(data.len()) {
                return Err("partial".into());
            }
        }
        if let Some(v) = h.strip_prefix("transfer-encoding:") {
            if v.trim() != "chunked" {
                return Err("encoding".into());
            }
            data = chunks(&data).ok_or("partial")?
        }
    }
    if data.is_empty() && matches!(status, 204 | 205) {
        return Ok((status, V::Null));
    }
    let mut v = serde_json::from_slice(&data).map_err(|_| "non JSON response")?;
    redact(&mut v, token);
    Ok((status, v))
}
fn redact(v: &mut V, token: &str) {
    match v {
        V::Object(o) => {
            o.retain(|key, _| {
                ![
                    "secret",
                    "cookie",
                    "password",
                    "token",
                    "email",
                    "authorization",
                    "api_key",
                    "avatar",
                    "salt",
                    "totp",
                ]
                .iter()
                .any(|x| key.to_lowercase().contains(x))
            });
            for x in o.values_mut() {
                redact(x, token)
            }
        }
        V::Array(a) => {
            for x in a {
                redact(x, token)
            }
        }
        V::String(x) if !token.is_empty() && x.contains(token) => *v = json!("[redacted]"),
        _ => {}
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn framing() {
        assert_eq!(chunks(b"2\r\nok\r\n0\r\n\r\n").unwrap(), b"ok");
        assert!(chunks(b"4\r\no").is_none());
        assert_eq!(encode("A /"), "A%20%2F")
    }
    #[test]
    fn sensitive() {
        let mut d = json!({"token":"x","owner":[{"email":"other","title":"A"}],"note":"thiskey"});
        redact(&mut d, "thiskey");
        assert_eq!(d, json!({"owner":[{"title":"A"}],"note":"[redacted]"}))
    }
}
