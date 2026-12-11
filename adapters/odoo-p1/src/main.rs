mod business;
mod transport;

use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{self, Read};
use transport::Odoo;

pub type Res<T> = Result<T, ErrInfo>;
#[derive(Clone, Copy, Debug)]
pub struct ErrInfo {
    pub code: &'static str,
    pub message: &'static str,
}
impl ErrInfo {
    pub fn new(code: &'static str, message: &'static str) -> Self {
        Self { code, message }
    }
    pub fn bad() -> Self {
        Self::new("INVALID_ARGUMENT", "Invalid or unsupported argument")
    }
    pub fn denied() -> Self {
        Self::new("PERMISSION_DENIED", "Business role lacks this permission")
    }
    pub fn rule() -> Self {
        Self::new(
            "BUSINESS_RULE",
            "Business state or value violates the operation contract",
        )
    }
    pub fn missing() -> Self {
        Self::new("NOT_FOUND", "No matching P1 business record")
    }
    pub fn config() -> Self {
        Self::new(
            "CONFIGURATION",
            "Private lab credentials or software configuration unavailable",
        )
    }
    pub fn uncertain() -> Self {
        Self::new(
            "UNKNOWN",
            "ERP outcome unavailable; reconcile before resubmission",
        )
    }
}
#[derive(Deserialize)]
struct Context {
    tenant_id: String,
    erp_instance_id: String,
    role: String,
    #[serde(default)]
    operation_id: Option<String>,
    #[serde(default)]
    idempotency_key: Option<String>,
    #[serde(default)]
    expected_state: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    tool: String,
    arguments: Value,
    context: Context,
}

const TOOLS: &[&str] = &[
    "erp.capabilities",
    "supplier.search",
    "supplier.verify",
    "supplier.create",
    "supplier.get",
    "product.search",
    "product.create",
    "product.get",
    "purchase_order.create_draft",
    "purchase_order.get",
    "purchase_order.confirm",
    "purchase_order.verify",
    "attachment.upload",
    "attachment.get",
    "attachment.verify",
];
fn writes(tool: &str) -> bool {
    matches!(
        tool,
        "supplier.create"
            | "product.create"
            | "purchase_order.create_draft"
            | "purchase_order.confirm"
            | "attachment.upload"
    )
}
fn validate_scope(ctx: &Context, op: &str) -> Res<()> {
    if ctx.tenant_id != "lab"
        || ctx.erp_instance_id != "odoo-p1"
        || !matches!(ctx.role.as_str(), "reader" | "buyer" | "approver")
    {
        return Err(ErrInfo::denied());
    }
    if writes(op) {
        if ctx.role == "reader" || op == "purchase_order.confirm" && ctx.role != "approver" {
            return Err(ErrInfo::denied());
        }
        for value in [&ctx.operation_id, &ctx.idempotency_key] {
            let v = value.as_deref().ok_or(ErrInfo::bad())?;
            if v.is_empty() || v.len() > 160 || v.chars().any(char::is_control) {
                return Err(ErrInfo::bad());
            }
        }
        if ctx.expected_state.as_deref()
            != Some(if op == "purchase_order.confirm" {
                "draft"
            } else {
                "absent"
            })
        {
            return Err(ErrInfo::rule());
        }
    }
    Ok(())
}
fn hash(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn marker(ctx: &Context) -> String {
    let s = json!([ctx.tenant_id, ctx.erp_instance_id, ctx.idempotency_key]).to_string();
    format!("AGOS-P1-{}", hash(s.as_bytes()))
}
async fn run(req: Request) -> Res<Value> {
    validate_scope(&req.context, &req.tool)?;
    let version = Odoo::version().await?;
    if req.tool == "erp.capabilities" {
        return Ok(
            json!({"erp":"odoo","erp_instance_id":"odoo-p1","erp_version":version,"contract":"agentos.p1.v1","tools":TOOLS,"tax_rates":[15],"max_attachment_bytes":65536,"max_lines":25}),
        );
    }
    if req.tool != "operation.lookup" && !TOOLS.contains(&req.tool.as_str()) {
        return Err(ErrInfo::new("UNSUPPORTED", "Unknown capability"));
    }
    if version != "19.0.20261203" {
        return Err(ErrInfo::new(
            "NEEDS_REVALIDATION",
            "ERP release differs from the validated contract",
        ));
    }
    let client = Odoo::connect(&req.context.role).await?;
    business::dispatch(&client, &req.context, &req.tool, &req.arguments).await
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let mut data = Vec::new();
    let parsed = if std::env::args_os().len() == 1
        && io::stdin()
            .lock()
            .take(300001)
            .read_to_end(&mut data)
            .is_ok()
        && data.len() <= 300000
    {
        serde_json::from_slice::<Request>(&data).ok()
    } else {
        None
    };
    let result = match parsed {
        Some(req) => run(req).await,
        None => Err(ErrInfo::bad()),
    };
    println!(
        "{}",
        match result {
            Ok(result) => json!({"ok":true,"result":result}),
            Err(e) => json!({"ok":false,"code":e.code,"message":e.message}),
        }
    );
}
