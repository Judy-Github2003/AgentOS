use crate::{Result, atomic};
use rmcp::transport::streamable_http_client::{
    StreamableHttpClientTransport, StreamableHttpClientTransportConfig,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs::{self, OpenOptions},
    path::Path,
};

#[derive(Deserialize, Serialize)]
pub struct Connection {
    pub id: String,
    pub url: String,
    #[serde(default)]
    pub exports: Vec<String>,
}

pub fn read(dir: &Path) -> Result<Vec<Connection>> {
    match fs::read(dir.join("connections.json")) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.into()),
    }
}

fn check(row: &Connection) -> Result<()> {
    if !valid_id(&row.id)
        || row.url.len() > 512
        || row.exports.len() > 32
        || row.exports.iter().any(|t| !valid_tool(t))
    {
        return Err("invalid connection name, endpoint or allowlist".into());
    }
    let url = url::Url::parse(&row.url)?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("put authentication in the Host credentials, not in endpoint URLs".into());
    }
    match (url.scheme(), url.host_str(), url.port()) {
        ("https", Some(_), _) | ("http", Some("127.0.0.1"), Some(1..=8764 | 8766..=65535)) => {
            Ok(())
        }
        _ => Err("the endpoint must use HTTPS or an explicit loopback port".into()),
    }
}
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 24
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}
fn valid_tool(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

pub fn manage(dir: &Path, action: &str, data: &str) -> Result<Value> {
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("connections.lock"))?;
    lock.try_lock()?;
    let mut rows = read(dir)?;
    if action == "save" {
        let row: Connection = serde_json::from_str(data)?;
        check(&row)?;
        rows.retain(|v| v.id != row.id);
        if rows.len() >= 12 {
            return Err("connection table is full".into());
        }
        rows.push(row);
    } else if action == "remove" {
        if !valid_id(data) {
            return Err("unknown connection name".into());
        }
        rows.retain(|v| v.id != data);
    } else {
        return Err("unknown connection operation".into());
    }
    atomic(
        &dir.join("connections.json"),
        &serde_json::to_vec_pretty(&rows)?,
    )?;
    Ok(serde_json::to_value(rows)?)
}

pub fn transport(row: &Connection) -> Result<StreamableHttpClientTransport<reqwest::Client>> {
    check(row)?;
    let builder = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none());
    let builder = if row.url.starts_with("http://127.0.0.1:") {
        builder.no_proxy()
    } else {
        builder
    };
    let opts =
        StreamableHttpClientTransportConfig::with_uri(row.url.clone()).max_concurrent_requests(4);
    Ok(StreamableHttpClientTransport::with_client(
        builder.build()?,
        opts,
    ))
}
