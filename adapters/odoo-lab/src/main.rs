use std::env;
use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::sync::Arc;
use std::time::Duration;

use reqwest::{Client, redirect::Policy};
use rmcp::{
    Json, ServiceExt, handler::server::wrapper::Parameters, schemars, tool, tool_router,
    transport::stdio,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const RPC_URL: &str = "http://127.0.0.1:18069/jsonrpc";
const DATABASE: &str = "agentos_lab";
const NAME: &str = "AgentOS P0 Vendor 20261211";
const CITY: &str = "P0 Harbor";
const CONTACT_ID: u64 = 6;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Credentials {
    login: String,
    password: String,
}

fn credentials() -> Result<Credentials, &'static str> {
    let path =
        env::var_os("AGENTOS_ODOO_CREDENTIALS_FILE").ok_or("missing credentials file path")?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| "credentials file could not be opened")?;
    let meta = file
        .metadata()
        .map_err(|_| "credentials metadata unavailable")?;
    // geteuid takes no arguments and returns the current process's effective user.
    if !meta.is_file() || meta.mode() & 0o077 != 0 || meta.uid() != unsafe { libc::geteuid() } {
        return Err("credentials must be a private file owned by the service user");
    }
    let mut bytes = Vec::new();
    file.take(4097)
        .read_to_end(&mut bytes)
        .map_err(|_| "credentials could not be read")?;
    if bytes.len() > 4096 {
        return Err("credentials file exceeds the size limit");
    }
    let credentials: Credentials =
        serde_json::from_slice(&bytes).map_err(|_| "expected only login and password")?;
    if credentials.login.is_empty() || credentials.password.is_empty() {
        return Err("empty application credentials");
    }
    Ok(credentials)
}

async fn rpc(
    client: &Client,
    service: &str,
    method: &str,
    args: Value,
) -> Result<Value, &'static str> {
    let body = json!({"jsonrpc":"2.0", "id":1, "method":"call",
        "params":{"service":service, "method":method, "args":args}});
    let mut reply = client
        .post(RPC_URL)
        .json(&body)
        .send()
        .await
        .map_err(|_| "local Odoo request failed")?;
    if !reply.status().is_success() {
        return Err("local Odoo returned an HTTP error");
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = reply
        .chunk()
        .await
        .map_err(|_| "incomplete Odoo response")?
    {
        if bytes.len() + chunk.len() > 65536 {
            return Err("Odoo response exceeds the size limit");
        }
        bytes.extend_from_slice(&chunk);
    }
    let envelope: Value = serde_json::from_slice(&bytes).map_err(|_| "invalid Odoo response")?;
    if envelope["jsonrpc"] != "2.0" || envelope["id"] != 1 || envelope.get("error").is_some() {
        return Err("local Odoo rejected the operation");
    }
    envelope.get("result").cloned().ok_or("missing Odoo result")
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct FixedQuery {}

#[derive(Serialize, schemars::JsonSchema)]
struct VerifiedContact {
    id: u64,
    name: String,
    city: String,
    verified: bool,
}

#[derive(Deserialize)]
struct OdooContact {
    id: u64,
    name: String,
    city: String,
}

#[derive(Clone)]
struct OdooReader {
    client: Client,
    uid: u64,
    credentials: Arc<Credentials>,
}

#[tool_router(server_handler)]
impl OdooReader {
    /// Read and verify the one synthetic contact in the local AgentOS Odoo lab.
    #[tool(name = "odoo_lab_read_contact")]
    async fn read_contact(
        &self,
        Parameters(_): Parameters<FixedQuery>,
    ) -> Result<Json<VerifiedContact>, String> {
        let args = json!([DATABASE, self.uid, self.credentials.password, "res.partner", "search_read",
            [[["name", "=", NAME]]], {"fields":["id","name","city"], "limit":2}]);
        let result = rpc(&self.client, "object", "execute_kw", args).await?;
        let rows: Vec<OdooContact> =
            serde_json::from_value(result).map_err(|_| "invalid contact list")?;
        let [row]: [OdooContact; 1] = rows
            .try_into()
            .map_err(|_| "expected exactly one active synthetic contact")?;
        if row.id != CONTACT_ID || row.name != NAME || row.city != CITY {
            return Err("contact differs from the independently verified lab record".into());
        }
        Ok(Json(VerifiedContact {
            id: row.id,
            name: row.name,
            city: row.city,
            verified: true,
        }))
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), &'static str> {
    if env::args_os().len() != 1 {
        return Err("this server accepts no command-line arguments");
    }
    let credentials = Arc::new(credentials()?);
    let client = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(2))
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|_| "could not initialize HTTP client")?;
    let auth = rpc(
        &client,
        "common",
        "authenticate",
        json!([DATABASE, credentials.login, credentials.password, {}]),
    )
    .await?;
    let uid = auth
        .as_u64()
        .filter(|uid| *uid > 0)
        .ok_or("application login failed")?;
    let service = OdooReader {
        client,
        uid,
        credentials,
    }
    .serve(stdio())
    .await
    .map_err(|_| "MCP initialization failed")?;
    service.waiting().await.map_err(|_| "MCP session failed")?;
    Ok(())
}
