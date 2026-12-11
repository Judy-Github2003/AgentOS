mod business;
#[rustfmt::skip]
mod generated;

use generated::{Op, operation};
use reqwest::{Client, Method};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, Read},
    path::PathBuf,
    time::Duration,
};

type R<T> = Result<T, &'static str>;
const BASE: &str = "http://127.0.0.1:18181";
const INVALID: &str = "INVALID_ARGUMENT";
const RULE: &str = "BUSINESS_RULE";
const UNKNOWN: &str = "UNKNOWN";
const VERIFY: &str = "VERIFICATION_FAILED";
const MISSING: &str = "NOT_FOUND";
const DENIED: &str = "PERMISSION_DENIED";
fn keys(v: &Value, allowed: &[&str]) -> R<()> {
    if v.as_object()
        .is_some_and(|m| m.keys().all(|k| allowed.contains(&k.as_str())))
    {
        Ok(())
    } else {
        Err(INVALID)
    }
}
fn text<'a>(v: &'a Value, k: &str, max: usize) -> R<&'a str> {
    v[k].as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control))
        .ok_or(INVALID)
}
fn id(v: &Value, k: &str) -> R<i64> {
    v[k].as_i64()
        .filter(|x| *x > 0 && *x <= i32::MAX as i64)
        .ok_or(INVALID)
}
fn num(v: &Value) -> R<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse::<f64>().ok())
        .filter(|x| x.is_finite())
        .ok_or(VERIFY)
}
fn sha(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn marker(ctx: &Value) -> R<String> {
    text(ctx, "operation_id", 160)?;
    let k = text(ctx, "idempotency_key", 160)?;
    Ok(format!(
        "AGOS-P1-{}",
        sha(json!([ctx["tenant_id"], ctx["erp_instance_id"], k])
            .to_string()
            .as_bytes())
    ))
}
fn is_write(op: Op) -> bool {
    matches!(op, Op::Draft | Op::Confirm | Op::Upload)
}
fn scope(ctx: &Value, op: Op) -> R<()> {
    if ctx["tenant_id"] != "lab"
        || ctx["erp_instance_id"] != "dolibarr-p1"
        || !matches!(ctx["role"].as_str(), Some("reader" | "buyer" | "approver"))
    {
        return Err(DENIED);
    }
    if is_write(op) {
        if ctx["role"] == "reader" || op == Op::Confirm && ctx["role"] != "approver" {
            return Err(DENIED);
        }
        marker(ctx)?;
        if ctx["expected_state"] != if op == Op::Confirm { "draft" } else { "absent" } {
            return Err(RULE);
        }
    }
    Ok(())
}
struct Rest {
    client: Client,
    key: String,
}
impl Rest {
    fn new(role: &str) -> R<Self> {
        let file = PathBuf::from(env::var_os("HOME").ok_or("CONFIGURATION")?)
            .join(".local/share/agentos-discovery-lab/p1-dolibarr/private")
            .join(format!("{role}.key"));
        let key = fs::read_to_string(file).map_err(|_| "CONFIGURATION")?;
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|_| "CONFIGURATION")?;
        Ok(Self { client, key })
    }
    async fn send(
        &self,
        method: Method,
        path: &str,
        q: &[(&str, String)],
        data: Option<Value>,
    ) -> R<Value> {
        let mut url =
            reqwest::Url::parse(&format!("{BASE}/api/index.php/{path}")).map_err(|_| INVALID)?;
        if !q.is_empty() {
            url.query_pairs_mut()
                .extend_pairs(q.iter().map(|(k, v)| (*k, v)));
        }
        let mut req = self
            .client
            .request(method, url)
            .header("DOLAPIKEY", &self.key);
        if let Some(v) = data {
            req = req.json(&v)
        }
        let res = req.send().await.map_err(|_| UNKNOWN)?;
        match res.status().as_u16() {
            200..=299 => res.json().await.map_err(|_| UNKNOWN),
            401 | 403 => Err(DENIED),
            404 => Err(MISSING),
            400 => Err(RULE),
            _ => Err(UNKNOWN),
        }
    }
    async fn get(&self, path: &str) -> R<Value> {
        self.send(Method::GET, path, &[], None).await
    }
    async fn post(&self, path: &str, v: Value) -> R<Value> {
        self.send(Method::POST, path, &[], Some(v)).await
    }
    async fn version(&self) -> R<String> {
        let html = self
            .client
            .get(BASE)
            .send()
            .await
            .map_err(|_| UNKNOWN)?
            .text()
            .await
            .map_err(|_| UNKNOWN)?;
        let version = html
            .split_once("\"DOL_VERSION\":\"")
            .and_then(|(_, v)| v.split('"').next())
            .filter(|v| {
                !v.is_empty() && v.len() <= 32 && v.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            })
            .ok_or("NEEDS_REVALIDATION")?;
        let major = num(&self.get("status").await?["success"]["dolibarr_version"])? as u64;
        if version.split('.').next() != Some(&major.to_string()) {
            return Err("NEEDS_REVALIDATION");
        }
        Ok(version.to_owned())
    }
}
async fn run(v: Value) -> R<Value> {
    keys(&v, &["tool", "arguments", "context"])?;
    let tool = text(&v, "tool", 80)?;
    let lookup = tool == "operation.lookup";
    let a = &v["arguments"];
    let c = &v["context"];
    let (op, args) = if lookup {
        keys(a, &["original_tool", "original_arguments"])?;
        let op = operation(text(a, "original_tool", 80)?)
            .filter(|o| is_write(*o))
            .ok_or(INVALID)?;
        (op, &a["original_arguments"])
    } else {
        (operation(tool).ok_or("UNSUPPORTED")?, a)
    };
    scope(c, op)?;
    let db = Rest::new(c["role"].as_str().ok_or(DENIED)?)?;
    let version = db.version().await?;
    if op == Op::Capability {
        keys(args, &[])?;
        return Ok(
            json!({"erp":"dolibarr","erp_instance_id":"dolibarr-p1","erp_version":version,"contract":"agentos.p1.v1","tools":generated::TOOLS,"tax_rates":[0],"max_lines":25,"max_attachment_bytes":65536,"production_approved":false}),
        );
    }
    if version != generated::VERSION {
        return Err("NEEDS_REVALIDATION");
    }
    // Serialize local adapter mutations, including the business receipt update and the ERP transition.
    // A process exit releases this OS lock. The gateway ledger retains the durable operation outcome.
    let _lock = if is_write(op) && !lookup {
        let file = PathBuf::from(env::var_os("HOME").ok_or("CONFIGURATION")?)
            .join(".local/share/agentos-discovery-lab/p1-dolibarr/private/adapter-write.lock");
        let f = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(file)
            .map_err(|_| "CONFIGURATION")?;
        f.lock().map_err(|_| UNKNOWN)?;
        Some(f)
    } else {
        None
    };
    business::dispatch(&db, c, op, args, lookup).await
}
#[tokio::main(flavor = "current_thread")]
async fn main() {
    let mut b = Vec::new();
    let parsed = if env::args_os().len() == 1
        && io::stdin().take(300001).read_to_end(&mut b).is_ok()
        && b.len() <= 300000
    {
        serde_json::from_slice(&b).ok()
    } else {
        None
    };
    let result = match parsed {
        Some(v) => run(v).await,
        None => Err(INVALID),
    };
    println!(
        "{}",
        match result {
            Ok(v) => json!({"ok":true,"result":v}),
            Err(code) =>
                json!({"ok":false,"code":code,"message":match code{DENIED=>"Role or context does not permit this operation",INVALID=>"Invalid or unsupported argument",MISSING=>"Business record not found",RULE=>"Business precondition failed",VERIFY=>"Readback differs from expected business content",UNKNOWN=>"Outcome unavailable; reconcile before retry",_=>"Capability or environment unavailable"}}),
        }
    );
}
