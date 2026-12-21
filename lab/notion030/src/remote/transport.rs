//! Host selection, pacing and secret handling live here, below response parsing.
//! curl reads its entire request from a private pipe. No shell, .curlrc, proxy
//! environment, client certificate selection, redirect, cookie jar, or body log.
use super::{
    MAX_WAIT, Request, Response, Result, TIMEOUT, Transport, cursor_ok, id_key, signed_url,
    token_ok, too_large,
};
#[cfg(windows)]
use std::os::windows::{ffi::OsStringExt, process::CommandExt};
use std::{
    io::{Read, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

pub(super) struct System;
const API: &str = "https://api.notion.com/v1/ai/plugins";
const HTTP_ERROR: &str = "未取得完整的 Notion 网络响应，请检查网络。";
const TOOL_ERROR: &str = "无法使用系统 curl，请检查 Windows 系统组件。";
const TRAILER: &str = "\x1e%header{retry-after}\x1e%{size_download}\x1e%{http_code}";
static NEXT: Mutex<Option<Instant>> = Mutex::new(None);

fn config(request: &Request<'_>) -> Result<Vec<u8>> {
    let (url, bearer) = match request {
        Request::Page {
            token,
            size,
            cursor,
        } => {
            if !(1..=100).contains(size) || cursor.is_some_and(|s| !cursor_ok(s)) {
                return Err(super::INVALID.into());
            }
            let mut url = format!("{API}?page_size={size}");
            if let Some(s) = cursor {
                url.push_str("&start_cursor=");
                url.push_str(s);
            }
            (url, Some(*token))
        }
        Request::Plugin { token, id } => {
            id_key(id)?;
            (format!("{API}/{id}"), Some(*token))
        }
        Request::Archive(url) => {
            if !signed_url(url) {
                return Err(super::BAD_URL.into());
            }
            ((*url).to_owned(), None)
        }
        #[cfg(test)]
        Request::AnonymousProbe => (format!("{API}?page_size=1"), None),
    };
    let mut content = format!("url = \"{url}\"\n");
    if !request.archive() {
        content.push_str(
            "header = \"Notion-Version: 2026-12-01\"\nheader = \"Accept: application/json\"\n",
        );
        if let Some(token) = bearer {
            if !token_ok(token) {
                return Err(super::BAD_TOKEN.into());
            }
            content.push_str("header = \"Authorization: Bearer ");
            content.push_str(token);
            content.push_str("\"\n");
        }
    }
    Ok(content.into_bytes())
}

#[cfg(windows)]
fn command(max: usize, seconds: u64) -> Result<Command> {
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut buf = [0u16; 32768];
    // SAFETY: buf covers the writable UTF-16 range supplied to Windows.
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return Err(TOOL_ERROR.into());
    }
    let dir = PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]));
    let mut c = Command::new(dir.join("curl.exe"));
    c.current_dir(&dir)
        .env_clear()
        .env("SystemRoot", dir.parent().ok_or(TOOL_ERROR)?)
        .creation_flags(0x08000000)
        .args([
            "-q",
            "--silent",
            "--globoff",
            "--noproxy",
            "*",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "0",
            "--no-ssl-auto-client-cert",
            "--connect-timeout",
            "6",
            "--max-time",
        ])
        .arg(seconds.to_string())
        .arg("--max-filesize")
        .arg(max.to_string())
        .args(["--output", "-", "--write-out", TRAILER, "--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    Ok(c)
}
#[cfg(not(windows))]
fn command(_: usize, _: u64) -> Result<Command> {
    Err(TOOL_ERROR.into())
}

fn decode(mut bytes: Vec<u8>, max: usize, archive: bool) -> Result<Response> {
    // Split from the right. A binary gzip may contain any sequence of bytes.
    // Validate curl's byte count independently before exposing the body.
    let mut parts = bytes.rsplitn(4, |b| *b == 0x1e);
    let code = parts.next().ok_or(HTTP_ERROR)?;
    if code.len() != 3 || !code.iter().all(u8::is_ascii_digit) {
        return Err(HTTP_ERROR.into());
    }
    let status = std::str::from_utf8(code)
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|s| (100..600).contains(s))
        .ok_or(HTTP_ERROR)?;
    let size = parts
        .next()
        .and_then(|p| std::str::from_utf8(p).ok())
        .and_then(|s| s.parse::<usize>().ok())
        .ok_or(HTTP_ERROR)?;
    let retry_after = parts
        .next()
        .and_then(|p| std::str::from_utf8(p).ok())
        .and_then(|s| s.trim().parse::<u64>().ok());
    if size > max {
        return Err(too_large(archive));
    }
    if parts.next().map(<[u8]>::len) != Some(size) {
        return Err(HTTP_ERROR.into());
    }
    bytes.truncate(size);
    Ok(Response {
        status,
        retry_after,
        body: bytes,
    })
}

// curl enforces max-time, and the parent also bounds the process and pipe.
// Draining and writing concurrently avoids deadlock with long S3 query strings.
fn exchange(
    mut c: Command,
    input: Vec<u8>,
    request: &Request<'_>,
    deadline: Instant,
) -> Result<Response> {
    let max = request.max_bytes();
    let mut child = c.spawn().map_err(|_| TOOL_ERROR)?;
    let mut stdin = child.stdin.take().ok_or(TOOL_ERROR)?;
    let stdout = child.stdout.take().ok_or(TOOL_ERROR)?;
    let writer = thread::spawn(move || stdin.write_all(&input));
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.take((max + 1025) as u64).read_to_end(&mut bytes)?;
        Ok::<_, std::io::Error>(bytes)
    });
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(15)),
            other => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(if other.is_err() { HTTP_ERROR } else { TIMEOUT }.into());
            }
        }
    };
    let bytes = reader
        .join()
        .ok()
        .and_then(std::result::Result::ok)
        .ok_or(HTTP_ERROR)?;
    let wrote = matches!(writer.join(), Ok(Ok(())));
    if bytes.len() > max + 1024 || status.code() == Some(63) {
        return Err(too_large(request.archive()));
    }
    if !status.success() || !wrote {
        return Err(match status.code() {
            Some(28) => TIMEOUT,
            Some(35 | 51 | 60 | 77) => "HTTPS 证书或 TLS 验证未通过，请检查系统证书与网络。",
            Some(2 | 4) => TOOL_ERROR,
            _ => HTTP_ERROR,
        }
        .into());
    }
    decode(bytes, max, request.archive())
}

// Share one conservative process-level gate across callers without retaining
// any token or workspace identifier. Never sleep beyond the caller's budget.
fn throttle(deadline: Instant) -> Result<()> {
    loop {
        let delay = {
            let mut gate = NEXT.lock().map_err(|_| HTTP_ERROR)?;
            let now = Instant::now();
            if now >= deadline {
                return Err(TIMEOUT.into());
            }
            match gate.and_then(|at| at.checked_duration_since(now)) {
                Some(d) if d > Duration::from_secs(MAX_WAIT) || now + d >= deadline => {
                    return Err(format!(
                        "Notion 请求暂受限，请等待 {} 秒后重试。",
                        d.as_secs() + 1
                    ));
                }
                Some(d) => d,
                None => {
                    *gate = Some(now + Duration::from_millis(350));
                    return Ok(());
                }
            }
        };
        thread::sleep(delay);
    }
}
impl Transport for System {
    fn get(&mut self, req: &Request<'_>, deadline: Instant) -> Result<Response> {
        let config = config(req)?;
        if !req.archive() {
            throttle(deadline)?;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        let seconds = remaining.as_secs().min(if req.archive() { 30 } else { 15 });
        if seconds == 0 {
            return Err(TIMEOUT.into());
        }
        let cmd = command(req.max_bytes(), seconds)?;
        exchange(
            cmd,
            config,
            req,
            deadline.min(Instant::now() + Duration::from_secs(seconds + 1)),
        )
    }
    fn pause(&mut self, seconds: u64) {
        if let Ok(mut gate) = NEXT.lock() {
            let wait = Duration::from_secs(seconds.min(86_400));
            let next = Instant::now() + wait;
            *gate = Some(gate.map_or(next, |t| next.max(t)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separates_credentials_and_blocks_config_injection() {
        let token = "ntn_Test-Only-1234";
        let api = config(&Request::Page {
            token,
            size: 1,
            cursor: None,
        })
        .unwrap();
        assert_eq!(
            String::from_utf8(api).unwrap(),
            format!(
                "url = \"{API}?page_size=1\"\nheader = \"Notion-Version: 2026-12-01\"\nheader = \"Accept: application/json\"\nheader = \"Authorization: Bearer {token}\"\n"
            )
        );
        let url = format!(
            "https://s3.us-west-2.amazonaws.com/notion-temporary-files/public-api/blob?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Signature={}",
            "f".repeat(64)
        );
        assert_eq!(
            config(&Request::Archive(&url)).unwrap(),
            format!("url = \"{url}\"\n").as_bytes()
        );
        for bad in [
            "",
            "a\r\nheader = value",
            "a\"",
            "z\\path",
            " a:b",
            "a\nurl=x",
        ] {
            assert!(
                config(&Request::Page {
                    token: bad,
                    size: 100,
                    cursor: None
                })
                .is_err()
            );
        }
        assert!(
            config(&Request::Page {
                token,
                size: 100,
                cursor: Some("a&url=x")
            })
            .is_err()
        );
        assert!(
            config(&Request::Plugin {
                token,
                id: "../plugins"
            })
            .is_err()
        );
        assert!(config(&Request::Archive("https://api.notion.com/")).is_err());
    }

    #[test]
    fn binary_framing_and_download_limit() {
        let result = decode(
            b"\x1f\x8b\x08\x1e\x00\xff\x1e7\x1e6\x1e200".to_vec(),
            6,
            true,
        )
        .unwrap();
        assert_eq!(result.body, [31, 139, 8, 30, 0, 255]);
        assert_eq!(result.retry_after, Some(7));
        assert_eq!(result.status, 200);
        for fake in [
            b"a\x1e\x1e0\x1e200".as_slice(),
            b"\x1e12\x1e0\x1e000",
            b"no_trailer",
            b"ab\x1e\x1e2\x1e200",
        ] {
            assert!(decode(fake.to_vec(), 1, true).is_err());
        }
    }
    #[cfg(windows)]
    #[test]
    fn fixed_curl_has_no_secrets_or_user_configuration() {
        let c = command(99, 7).unwrap();
        let args: Vec<_> = c.get_args().map(|s| s.to_string_lossy()).collect();
        assert_eq!(args[0], "-q");
        assert_eq!(args.last().unwrap(), "-");
        assert!(c.get_current_dir().unwrap().is_absolute());
        assert!(c.get_envs().all(|(key, _)| key == "SystemRoot"));
        assert!(!args.iter().any(|s| s.contains("://")
            || s.contains("Bearer")
            || s == "--location"
            || s == "--insecure"));
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "Explicit network check. Sends no bearer, expects 401 from api.notion.com."]
    fn unauthenticated_notion_connectivity() {
        let response = System
            .get(
                &Request::AnonymousProbe,
                Instant::now() + Duration::from_secs(20),
            )
            .unwrap();
        assert_eq!(response.status, 401);
        let body: serde_json::Value = serde_json::from_slice(&response.body)
            .map_err(|_| "Expected JSON")
            .unwrap();
        assert!(
            body["code"] == "unauthorized",
            "Expected Notion to reject anonymous access"
        );
        println!(
            "GET /v1/ai/plugins?page_size=1 · HTTP 401 unauthorized · no authorization header"
        );
    }
}
