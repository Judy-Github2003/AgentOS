//! Read-only Notion Agent Skills API (2026-12-01).
//! https://developers.notion.com/guides/agent-skills/overview
//! A listing is returned only when every page was accepted. Signed URLs stay
//! inside this module, and neither URLs nor error bodies go to the caller.
use crate::Plugin;
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};
use url::Url;

#[cfg(test)]
#[path = "remote/tests.rs"]
mod tests;
#[path = "remote/transport.rs"]
mod transport;

const MAX_PLUGINS: usize = 200;
const MAX_PAGES: usize = 200;
const MAX_ARCHIVE: usize = 8 * 1024 * 1024;
const INVALID: &str = "Notion 返回的插件数据不完整或格式异常，请重新获取。";
const BAD_URL: &str = "下载地址未通过 Notion 专用 S3 签名地址检查，已停止下载。";
const BAD_TOKEN: &str = "NOTION_ACCESS:请提供有效的 Notion 访问令牌。";
const TIMEOUT: &str = "Notion 请求超时，请检查网络后重试。";
const MAX_WAIT: u64 = 5;
type Result<T> = std::result::Result<T, String>;

// No Debug implementation: these values can contain a credential.
enum Request<'a> {
    Page {
        token: &'a str,
        size: u8,
        cursor: Option<&'a str>,
    },
    Plugin {
        token: &'a str,
        id: &'a str,
    },
    Archive(&'a str),
    #[cfg(test)]
    AnonymousProbe,
}
impl Request<'_> {
    fn max_bytes(&self) -> usize {
        match self {
            Self::Archive(_) => MAX_ARCHIVE,
            Self::Plugin { .. } => 64 * 1024,
            _ => 2 * 1024 * 1024,
        }
    }
    fn archive(&self) -> bool {
        matches!(self, Self::Archive(_))
    }
}
struct Response {
    status: u16,
    retry_after: Option<u64>,
    body: Vec<u8>,
}
trait Transport {
    fn get(&mut self, request: &Request<'_>, deadline: Instant) -> Result<Response>;
    fn pause(&mut self, seconds: u64);
}

fn token_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 4096
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b))
}
fn cursor_ok(s: &str) -> bool {
    (1..=200).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

// Only remove hyphens from canonical UUIDs. Other opaque IDs never alias.
fn id_key(s: &str) -> Result<String> {
    if s.is_empty()
        || s.len() > 200
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    {
        return Err(INVALID.into());
    }
    let uuid = (s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        || (s.len() == 36
            && s.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    b == b'-'
                } else {
                    b.is_ascii_hexdigit()
                }
            }));
    Ok(if uuid {
        s.replace('-', "").to_ascii_lowercase()
    } else {
        s.to_owned()
    })
}
fn version_ok(s: &str) -> bool {
    s.chars().count() == 64 && !s.chars().any(char::is_control)
}

// Accept both S3 regional path-style and virtual-hosted style but never a
// different bucket on the same public cloud. Keep the signed query verbatim.
fn signed_url(s: &str) -> bool {
    if s.len() > 16384
        || !s
            .bytes()
            .all(|c| c.is_ascii_graphic() && !matches!(c, b'"' | b'\\' | b'#'))
    {
        return false;
    }
    let Ok(url) = Url::parse(s) else { return false };
    let Some(host) = url.host_str() else {
        return false;
    };
    if url.as_str() != s
        || !s
            .strip_prefix("https://")
            .is_some_and(|rest| rest.split('/').next() == Some(host))
    {
        return false;
    }
    const BUCKET: &str = "notion-temporary-files";
    // The live Notion API also issues a dedicated Japan-region bucket.
    // Pin the exact host and the archive namespace. Never wildcard other S3 tenants.
    const APNE1: &str = "prod-notion-temporary-files-apne1.s3.ap-northeast-1.amazonaws.com";
    let (service, key) = if host == APNE1 {
        let Some(key) = url.path().strip_prefix("/public-api/plugin-directories/") else {
            return false;
        };
        if !key.ends_with(".tar.gz") || key.split('/').any(str::is_empty) {
            return false;
        }
        ("s3.ap-northeast-1.amazonaws.com", key)
    } else if let Some(rest) = host.strip_prefix("notion-temporary-files.") {
        (rest, url.path().trim_start_matches('/'))
    } else {
        let Some(path) = url
            .path()
            .strip_prefix('/')
            .and_then(|p| p.strip_prefix(BUCKET))
            .and_then(|p| p.strip_prefix('/'))
        else {
            return false;
        };
        (host, path)
    };
    let Some(endpoint) = service.strip_suffix(".amazonaws.com") else {
        return false;
    };
    let regional = endpoint
        .strip_prefix("s3.")
        .or_else(|| endpoint.strip_prefix("s3-"))
        .is_some_and(|region| {
            region.len() <= 40
                && region.split('-').count() >= 3
                && region
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                && region.ends_with(|c: char| c.is_ascii_digit())
        });
    if key.is_empty() || (endpoint != "s3" && !regional) {
        return false;
    }
    let mut signature = false;
    let mut algorithm = false;
    for (k, v) in url.query_pairs() {
        match k.as_ref() {
            "X-Amz-Signature"
                if !signature && v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()) =>
            {
                signature = true
            }
            "X-Amz-Algorithm" if !algorithm && v == "AWS4-HMAC-SHA256" => algorithm = true,
            "X-Amz-Signature" | "X-Amz-Algorithm" => return false,
            _ => {}
        }
    }
    algorithm && signature
}

#[derive(Deserialize)]
struct Page {
    object: String,
    #[serde(rename = "type")]
    kind: String,
    results: Vec<Plugin>,
    has_more: bool,
    next_cursor: Value,
}
#[derive(Deserialize)]
struct Directory {
    id: String,
    version_id: String,
    url: String,
}

struct Client<'a, T> {
    token: &'a str,
    transport: T,
    deadline: Instant,
}

impl<'a, T: Transport> Client<'a, T> {
    fn new(token: &'a str, transport: T, seconds: u64) -> Result<Self> {
        if !token_ok(token) {
            return Err(BAD_TOKEN.into());
        }
        Ok(Self {
            token,
            transport,
            deadline: Instant::now() + Duration::from_secs(seconds),
        })
    }

    fn fetch(&mut self, request: Request<'_>) -> Result<Vec<u8>> {
        let archive = request.archive();
        // Only idempotent Notion reads can be retried, at most once. Never
        // retry a blocked request, or use an expired/failed signed URL again.
        for attempt in 0..=1 {
            if Instant::now() >= self.deadline {
                return Err(TIMEOUT.into());
            }
            let r = self.transport.get(&request, self.deadline)?;
            if r.body.len() > request.max_bytes() {
                return Err(too_large(archive));
            }
            match r.status {
                200 => return Ok(r.body),
                300..=399 => return Err("已拒绝重定向，未向其他地址转发请求。".into()),
                _ if archive => {
                    return Err(match r.status {
                        401 | 403 | 404 => "下载签名失效或归档不可用，请重新获取插件目录。".into(),
                        _ => format!("S3 下载失败（HTTP {}），请稍后重新获取插件目录。", r.status),
                    });
                }
                401 => {
                    return Err(
                        "NOTION_ACCESS:Notion 令牌无效、已过期或已被撤销（401），请重新授权。"
                            .into(),
                    );
                }
                403 => return Err(
                    "NOTION_ACCESS:Notion 拒绝访问（403），请检查 Read content 权限及工作区限制。"
                        .into(),
                ),
                404 => return Err("Notion 未找到插件或没有向此连接共享该插件（404）。".into()),
                429 | 529 => {
                    let wait = retry_delay(&r)?;
                    self.transport.pause(wait);
                    let remaining = self.deadline.saturating_duration_since(Instant::now());
                    if attempt == 1 || wait > MAX_WAIT || remaining <= Duration::from_secs(wait) {
                        return Err(format!(
                            "Notion 请求受限或服务繁忙（HTTP {}），请至少等待 {wait} 秒再试。",
                            r.status
                        ));
                    }
                }
                code => {
                    return Err(format!(
                        "Notion 请求失败（HTTP {code}），请检查连接与服务状态。"
                    ));
                }
            }
        }
        Err(TIMEOUT.into())
    }

    fn page(&mut self, size: u8, cursor: Option<&str>) -> Result<(Vec<Plugin>, Option<String>)> {
        let body = self.fetch(Request::Page {
            token: self.token,
            size,
            cursor,
        })?;
        let page: Page = serde_json::from_slice(&body).map_err(|_| INVALID)?;
        if page.object != "list" || page.kind != "plugin" || page.results.len() > size as usize {
            return Err(INVALID.into());
        }
        let next = match (page.has_more, page.next_cursor) {
            (true, Value::String(s)) if cursor_ok(&s) => Some(s),
            (false, Value::Null) => None,
            _ => return Err(INVALID.into()),
        };
        for p in &page.results {
            id_key(&p.id)?;
            if !version_ok(&p.version_id)
                || p.name.trim().is_empty()
                || p.name.len() > 4096
                || p.description.len() > 65536
                || [&p.name, &p.description, &p.id, &p.version_id]
                    .iter()
                    .any(|s| {
                        s.contains("X-Amz-Signature=")
                            || (self.token.len() >= 8 && s.contains(self.token))
                    })
            {
                return Err(INVALID.into());
            }
        }
        Ok((page.results, next))
    }

    fn all(&mut self) -> Result<Vec<Plugin>> {
        let mut visited = HashSet::new();
        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut rows: Vec<Plugin> = Vec::new();
        let mut cursor = None::<String>;
        for _ in 0..MAX_PAGES {
            let (items, next) = self.page(100, cursor.as_deref())?;
            for item in items {
                let key = id_key(&item.id)?;
                if let Some(&index) = seen.get(&key) {
                    let prev = &rows[index];
                    if prev.version_id != item.version_id
                        || prev.name != item.name
                        || prev.description != item.description
                    {
                        return Err("分页期间插件数据已变更，请重新获取完整列表。".into());
                    }
                    continue;
                }
                if rows.len() >= MAX_PLUGINS {
                    return Err("插件超过 200 个，未返回不完整列表。请缩小连接的共享范围。".into());
                }
                seen.insert(key, rows.len());
                rows.push(item);
            }
            let Some(next) = next else { return Ok(rows) };
            if !visited.insert(next.clone()) {
                return Err("Notion 返回了重复的分页游标，已停止读取。".into());
            }
            cursor = Some(next);
        }
        Err("Notion 分页数量超出上限，未返回不完整列表。".into())
    }

    fn package(&mut self, p: &Plugin) -> Result<Vec<u8>> {
        let requested = id_key(&p.id)?;
        if !version_ok(&p.version_id) {
            return Err(INVALID.into());
        }
        let body = self.fetch(Request::Plugin {
            token: self.token,
            id: &p.id,
        })?;
        let directory: Directory = serde_json::from_slice(&body).map_err(|_| INVALID)?;
        if id_key(&directory.id)? != requested || directory.version_id != p.version_id {
            return Err("插件编号或版本已变更，请先刷新插件列表。".into());
        }
        if !signed_url(&directory.url)
            || (self.token.len() >= 8 && directory.url.contains(self.token))
        {
            return Err(BAD_URL.into());
        }
        let bytes = self.fetch(Request::Archive(&directory.url))?;
        if !bytes.starts_with(&[0x1f, 0x8b, 0x08]) {
            return Err("插件响应不是 gzip 归档，已停止处理。".into());
        }
        Ok(bytes)
    }
}

fn retry_delay(response: &Response) -> Result<u64> {
    let info = serde_json::from_slice::<Value>(&response.body).ok();
    let extra = info.as_ref().and_then(|v| v.get("additional_data"));
    if extra.is_some_and(|v| v["rate_limit_reason"] == "public_api_request_blocked") {
        return Err("Notion 已限制此连接的 API 访问（429），请联系工作区管理员。".into());
    }
    let fallback = || {
        let seconds = extra?.get("retry_after")?;
        seconds.as_u64().or_else(|| seconds.as_str()?.parse().ok())
    };
    Ok(response.retry_after.or_else(fallback).unwrap_or(1).max(1))
}

fn too_large(archive: bool) -> String {
    if archive {
        "插件压缩包超过 8 MiB，已停止下载。"
    } else {
        "Notion 返回的插件元数据过大，已停止读取。"
    }
    .into()
}

pub fn list(token: &str) -> Result<Vec<Plugin>> {
    Client::new(token, transport::System, 90)?.all()
}
pub fn download(token: &str, plugin: &Plugin) -> Result<Vec<u8>> {
    Client::new(token, transport::System, 55)?.package(plugin)
}
pub fn probe(token: &str) -> Result<()> {
    Client::new(token, transport::System, 20)?
        .page(1, None)
        .map(|_| ())
}
