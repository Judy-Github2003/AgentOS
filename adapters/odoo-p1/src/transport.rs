use crate::{ErrInfo, Res};
use reqwest::{Client, redirect::Policy};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    env,
    fs::OpenOptions,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::PathBuf,
    time::Duration,
};

const URL: &str = "http://127.0.0.1:18189/jsonrpc";
const DB: &str = "agentos_p1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Credentials {
    login: String,
    password: String,
}

pub struct Odoo {
    client: Client,
    uid: u64,
    creds: Credentials,
}

impl Odoo {
    fn http() -> Res<Client> {
        Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|_| ErrInfo::config())
    }
    pub async fn version() -> Res<String> {
        let version = Self::rpc(&Self::http()?, "common", "version", json!([])).await?;
        let server = version["server_version"]
            .as_str()
            .ok_or(ErrInfo::uncertain())?;
        Ok(server.replace('-', "."))
    }
    pub async fn connect(role: &str) -> Res<Self> {
        if !matches!(role, "reader" | "buyer" | "approver") {
            return Err(ErrInfo::denied());
        }
        let dir = env::var_os("AGENTOS_P1_ODOO_PROFILES")
            .map(PathBuf::from)
            .or_else(|| {
                env::var_os("HOME").map(|p| {
                    PathBuf::from(p).join(".local/share/agentos-discovery-lab/p1-odoo/private")
                })
            })
            .ok_or(ErrInfo::config())?;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(dir.join(format!("{role}.json")))
            .map_err(|_| ErrInfo::config())?;
        let meta = file.metadata().map_err(|_| ErrInfo::config())?;
        if !meta.is_file() || meta.mode() & 0o077 != 0 || meta.uid() != unsafe { libc::geteuid() } {
            return Err(ErrInfo::config());
        }
        let mut bytes = Vec::new();
        file.take(4097)
            .read_to_end(&mut bytes)
            .map_err(|_| ErrInfo::config())?;
        if bytes.len() > 4096 {
            return Err(ErrInfo::config());
        }
        let creds: Credentials = serde_json::from_slice(&bytes).map_err(|_| ErrInfo::config())?;
        if creds.login != format!("p1.{role}@example.invalid") || creds.password.is_empty() {
            return Err(ErrInfo::config());
        }
        let client = Self::http()?;
        let uid = Self::rpc(
            &client,
            "common",
            "authenticate",
            json!([DB, creds.login, creds.password, {}]),
        )
        .await?
        .as_u64()
        .filter(|v| *v > 0)
        .ok_or(ErrInfo::denied())?;
        Ok(Self { client, uid, creds })
    }
    async fn rpc(client: &Client, service: &str, method: &str, args: Value) -> Res<Value> {
        let body = json!({"jsonrpc":"2.0","id":1,"method":"call","params":{"service":service,"method":method,"args":args}});
        let mut resp = client
            .post(URL)
            .json(&body)
            .send()
            .await
            .map_err(|_| ErrInfo::uncertain())?;
        if !resp.status().is_success() {
            return Err(ErrInfo::uncertain());
        }
        let mut buf = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(|_| ErrInfo::uncertain())? {
            if buf.len() + chunk.len() > 1024 * 1024 {
                return Err(ErrInfo::uncertain());
            }
            buf.extend_from_slice(&chunk);
        }
        let v: Value = serde_json::from_slice(&buf).map_err(|_| ErrInfo::uncertain())?;
        if v["id"] != 1 || v["jsonrpc"] != "2.0" {
            return Err(ErrInfo::uncertain());
        }
        if let Some(e) = v.get("error") {
            let code = e
                .pointer("/data/name")
                .and_then(Value::as_str)
                .unwrap_or("");
            return Err(match code {
                "odoo.exceptions.AccessError" | "odoo.exceptions.AccessDenied" => ErrInfo::denied(),
                "odoo.exceptions.MissingError" => ErrInfo::missing(),
                "odoo.exceptions.ValidationError" | "odoo.exceptions.UserError" => ErrInfo::rule(),
                _ => ErrInfo::new("ERP_ERROR", "ERP rejected this request"),
            });
        }
        v.get("result").cloned().ok_or(ErrInfo::uncertain())
    }
    pub async fn call(&self, model: &str, method: &str, args: Value, kwargs: Value) -> Res<Value> {
        Self::rpc(
            &self.client,
            "object",
            "execute_kw",
            json!([
                DB,
                self.uid,
                self.creds.password,
                model,
                method,
                args,
                kwargs
            ]),
        )
        .await
    }
    pub async fn rows(
        &self,
        model: &str,
        domain: Value,
        fields: &[&str],
        limit: u8,
    ) -> Res<Vec<Value>> {
        serde_json::from_value(
            self.call(
                model,
                "search_read",
                json!([domain]),
                json!({"fields":fields,"limit":limit,"order":"id"}),
            )
            .await?,
        )
        .map_err(|_| ErrInfo::uncertain())
    }
    pub async fn create(&self, model: &str, values: Value) -> Res<u64> {
        self.call(model, "create", json!([values]), json!({}))
            .await?
            .as_u64()
            .ok_or(ErrInfo::uncertain())
    }
}
