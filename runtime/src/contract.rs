use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const READ: &[&str] = &[
    "supplier.search",
    "supplier.verify",
    "supplier.get",
    "product.search",
    "product.get",
    "purchase_order.get",
    "purchase_order.verify",
    "attachment.get",
    "attachment.verify",
];
pub const WRITE: &[&str] = &[
    "supplier.create",
    "product.create",
    "purchase_order.create_draft",
    "purchase_order.confirm",
    "attachment.upload",
];
pub const LOCAL: &[&str] = &[
    "erp.capabilities",
    "system.discover",
    "system.map",
    "system.capabilities",
    "operation.status",
    "operation.reconcile",
    "event.subscribe",
    "event.read",
    "event.wait",
    "event.timeline",
    "workflow.execute",
    "workflow.status",
    "workflow.verify",
    "workflow.replay",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub tool: String,
    #[serde(default = "object")]
    pub arguments: Value,
    #[serde(default = "object")]
    pub context: Value,
}
fn object() -> Value {
    json!({})
}
pub fn err(code: &str, message: &str) -> Value {
    json!({"ok":false,"code":code,"message":message})
}
pub fn good(value: Value) -> Value {
    json!({"ok":true,"result":value})
}
pub fn hash(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
pub fn identifier(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| {
        !s.is_empty()
            && s.len() <= 120
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
    })
}
pub fn retain_args(v: &Value) -> Value {
    let mut out = v.clone();
    if let Some(o) = out.as_object_mut() {
        if let Some(raw) = o.remove("content_base64") {
            if let Some(bytes) = raw.as_str().and_then(|s| STANDARD.decode(s).ok()) {
                o.insert("content_sha256".into(), json!(hash(&bytes)));
            }
        }
    }
    out
}
pub fn schema(tool: &str, instance: &str) -> Value {
    if instance == "dolibarr-p1" {
        static DESCRIPTORS: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
        let manifest = DESCRIPTORS.get_or_init(|| {
            serde_json::from_str(include_str!(
                "../../adapters/dolibarr-p1/generated/mcp-tools.json"
            ))
            .expect("invalid generated MCP manifest")
        });
        if let Some(entry) = manifest["tools"]
            .as_array()
            .and_then(|tools| tools.iter().find(|entry| entry["name"] == tool))
        {
            return entry["inputSchema"].clone();
        }
    }
    let mut props = serde_json::Map::new();
    let mut required = Vec::new();
    let mut add = |key: &str, typ: &str, req: bool| {
        props.insert(key.into(), json!({"type":typ}));
        if req {
            required.push(key.to_string());
        }
    };
    match tool {
        "supplier.search" | "product.search" => add("query", "string", true),
        "supplier.create" => {
            add("name", "string", true);
            add("city", "string", false);
        }
        "product.create" => add("name", "string", true),
        "purchase_order.create_draft" => {
            add("supplier_id", "integer", true);
            add("lines", "array", true);
        }
        "purchase_order.verify" => {
            add("id", "integer", true);
            add("expected_total", "number", false);
            add("expected_state", "string", false);
        }
        "attachment.upload" => {
            add("order_id", "integer", true);
            add("name", "string", true);
            add("content_base64", "string", true);
        }
        "attachment.verify" => {
            add("id", "integer", true);
            add("content_base64", "string", true);
        }
        t if READ.contains(&t) || t == "purchase_order.confirm" => add("id", "integer", true),
        "workflow.execute" => {
            add("capability", "string", true);
            add("input", "object", true);
        }
        t if t.starts_with("operation.")
            || ["workflow.replay", "workflow.verify", "workflow.status"].contains(&t) =>
        {
            add("operation_id", "string", true)
        }
        "event.timeline" => add("operation_id", "string", true),
        t if t.starts_with("event.") => {
            add("operation_id", "string", true);
            add("after", "integer", false);
            add("limit", "integer", false);
            add("timeout_ms", "integer", false);
        }
        _ => (),
    }
    if tool == "purchase_order.create_draft" {
        props.insert("lines".into(),json!({"type":"array","maxItems":25,"items":{"type":"object",
            "properties":{"product_id":{"type":"integer"},"quantity":{"type":"number"},"unit_price":{"type":"number"},"tax_rate":{"type":"number"}},
            "required":["product_id","quantity","unit_price","tax_rate"],"additionalProperties":false}}));
    }
    let args = json!({"type":"object","properties":props,"required":required,"additionalProperties":false});
    json!({"type":"object","properties":{"arguments":args,"context":{"type":"object",
      "properties":{"tenant_id":{"type":"string"},"erp_instance_id":{"type":"string"},"role":{"type":"string"},
      "operation_id":{"type":"string"},"idempotency_key":{"type":"string"},"expected_state":{"type":"string"}},
      "additionalProperties":false}},"additionalProperties":false})
}
pub fn validate_args(tool: &str, args: &Value, instance: &str) -> bool {
    let s = schema(tool, instance);
    let rule = &s["properties"]["arguments"];
    let Some(map) = args.as_object() else {
        return false;
    };
    let valid = rule["required"]
        .as_array()
        .unwrap()
        .iter()
        .all(|k| map.contains_key(k.as_str().unwrap()));
    let valid_lines = tool != "purchase_order.create_draft"
        || args["lines"].as_array().is_some_and(|lines| {
            lines.len() <= 25
                && lines.iter().all(|line| {
                    line.as_object().is_some_and(|m| m.len() == 4)
                        && (line["product_id"].is_i64() || line["product_id"].is_u64())
                        && ["quantity", "unit_price", "tax_rate"]
                            .iter()
                            .all(|field| line[field].is_number())
                })
        });
    valid
        && valid_lines
        && map
            .iter()
            .all(|(k, v)| match rule["properties"][k]["type"].as_str() {
                Some("string") => v.is_string(),
                Some("integer") => v.is_i64() || v.is_u64(),
                Some("number") => v.is_number(),
                Some("array") => v.is_array(),
                Some("object") => v.is_object(),
                _ => false,
            })
}
