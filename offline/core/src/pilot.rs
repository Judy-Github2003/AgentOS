use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde_json::{Value, json};
use std::{
    env,
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

pub const TOOLS: &[&str] = &[
    "acp.list",
    "task.list",
    "task.start",
    "task.status",
    "task.events",
    "task.wait",
    "task.result",
    "task.cancel",
    "operation.get",
    "operation.reconcile",
];
const DB: &str = "/var/lib/agentos/pilot.sqlite3";
const MANIFEST: &str = "/etc/agentos-pilot/acp.json";

fn db() -> rusqlite::Result<Connection> {
    let c = Connection::open(DB)?;
    c.busy_timeout(Duration::from_secs(5))?;
    c.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS tasks(
      id TEXT PRIMARY KEY, actor TEXT NOT NULL, instance TEXT NOT NULL, key TEXT NOT NULL,
      input TEXT NOT NULL, state TEXT NOT NULL, result TEXT, created TEXT DEFAULT CURRENT_TIMESTAMP, UNIQUE(instance,key));
      CREATE TABLE IF NOT EXISTS events(seq INTEGER PRIMARY KEY, task TEXT NOT NULL, state TEXT NOT NULL,
      detail TEXT NOT NULL, at TEXT DEFAULT CURRENT_TIMESTAMP);")?;
    Ok(c)
}

fn reply(v: Value) -> Value {
    json!({"ok":true,"result":v})
}
fn fail(code: &str) -> Value {
    json!({"ok":false,"code":code})
}

pub fn schema(name: &str) -> Value {
    let ident = json!({"type":"string","maxLength":72,"pattern":"^[A-Za-z0-9_.-]+$"});
    let (props, required) = match name {
        "acp.list" | "task.list" => (json!({}), json!([])),
        "task.start" => (
            json!({"workflow":{"const":"purchase-order-create"},"instance_id":{"enum":["odoo-p1","dolibarr-p1"]},
            "idempotency_key":ident,"input":{"type":"object","properties":{"supplier_id":{"type":"integer","minimum":1},
                "lines":{"type":"array","minItems":1,"maxItems":20,"items":{"type":"object"}},
                "expected_total":{"type":"number","minimum":0},"attachment_base64":{"type":"string","minLength":4,"maxLength":49152}},
                "required":["supplier_id","lines","expected_total","attachment_base64"],"additionalProperties":false}}),
            json!(["workflow", "instance_id", "idempotency_key", "input"]),
        ),
        _ => (json!({"task_id":ident}), json!(["task_id"])),
    };
    json!({"type":"object","properties":props,"required":required,"additionalProperties":false})
}

fn acps() -> Value {
    fs::read(MANIFEST)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(json!([]))
}
fn authorized() -> bool {
    env::var("AGENTOS_PILOT_WRITE").as_deref() == Ok("1")
}
fn actor() -> String {
    env::var("AGENTOS_PILOT_ACTOR").unwrap_or_else(|_| "local".into())
}
fn event(c: &Connection, id: &str, state: &str, detail: &str) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO events(task,state,detail) VALUES(?1,?2,?3)",
        params![id, state, detail],
    )?;
    Ok(())
}
fn transition(
    tx: &Transaction,
    id: &str,
    state: &str,
    detail: &str,
    result: Option<Value>,
) -> rusqlite::Result<()> {
    tx.execute(
        "UPDATE tasks SET state=?2,result=?3 WHERE id=?1",
        params![id, state, result.map(|v| v.to_string())],
    )?;
    event(tx, id, state, detail)
}
fn task(c: &Connection, id: &str) -> rusqlite::Result<Option<Value>> {
    c.query_row("SELECT actor,instance,state,result,created FROM tasks WHERE id=?1",[id],|r|{
        let result:Option<String>=r.get(3)?;
        Ok(json!({"task_id":id,"actor":r.get::<_,String>(0)?,"instance_id":r.get::<_,String>(1)?,
            "state":r.get::<_,String>(2)?,"output":result.and_then(|s|serde_json::from_str::<Value>(&s).ok()),"created_utc":r.get::<_,String>(4)?}))
    }).optional()
}
fn valid_id(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 72
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}
fn valid_input(v: &Value) -> bool {
    v.as_object().is_some_and(|o| o.len() == 4)
        && v["supplier_id"].as_u64().is_some_and(|n| n > 0)
        && v["expected_total"].as_f64().is_some_and(|n| n >= 0.0)
        && v["attachment_base64"].as_str().is_some_and(|s| {
            s.len() >= 4
                && s.len() <= 49152
                && s.len() % 4 == 0
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b))
        })
        && v["lines"].as_array().is_some_and(|xs| {
            !xs.is_empty()
                && xs.len() <= 20
                && xs.iter().all(|x| {
                    x.as_object().is_some_and(|o| o.len() == 4)
                        && x["product_id"].as_u64().is_some_and(|n| n > 0)
                        && x["quantity"].as_f64().is_some_and(|n| n > 0.0)
                        && x["unit_price"].as_f64().is_some_and(|n| n >= 0.0)
                        && x["tax_rate"]
                            .as_f64()
                            .is_some_and(|n| (0.0..=100.0).contains(&n))
                })
        })
}

pub fn invoke(name: &str, p: &Value) -> Value {
    match handle(name, p) {
        Ok(v) => v,
        Err(_) => fail("pilot_store_unavailable"),
    }
}
fn handle(name: &str, p: &Value) -> rusqlite::Result<Value> {
    if name == "acp.list" {
        return Ok(reply(acps()));
    }
    if p.as_object().is_none_or(|obj| {
        obj.keys()
            .any(|k| schema(name)["properties"].get(k).is_none())
    }) {
        return Ok(fail("invalid_arguments"));
    }
    let mut c = db()?;
    if name == "task.list" {
        let ids = c
            .prepare("SELECT id FROM tasks ORDER BY rowid DESC LIMIT 50")?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        return Ok(reply(json!(
            ids.iter()
                .map(|id| task(&c, id))
                .collect::<rusqlite::Result<Vec<_>>>()?
        )));
    }
    if name == "task.start" {
        if !authorized() {
            return Ok(fail("write_permission_required"));
        }
        let site = p["instance_id"].as_str().unwrap_or("");
        let key = p["idempotency_key"].as_str().unwrap_or("");
        let input = &p["input"];
        if p["workflow"] != "purchase-order-create" || !valid_id(key) || !valid_input(input) {
            return Ok(fail("invalid_workflow_input"));
        }
        if !acps().as_array().is_some_and(|xs| {
            xs.iter()
                .any(|x| x["instance_id"] == site && x["enabled"] == true)
        }) {
            return Ok(fail("acp_disabled"));
        }
        let id = format!("{site}.{key}");
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let old = tx
            .query_row("SELECT input FROM tasks WHERE id=?1", [&id], |r| {
                r.get::<_, String>(0)
            })
            .optional()?;
        if let Some(old) = old {
            if old != input.to_string() {
                return Ok(fail("idempotency_conflict"));
            }
        } else {
            tx.execute("INSERT INTO tasks(id,actor,instance,key,input,state) VALUES(?1,?2,?3,?4,?5,'ACCEPTED')",params![id,actor(),site,key,input.to_string()])?;
            event(&tx, &id, "CREATED", "purchase-order-create")?;
            event(&tx, &id, "ACCEPTED", "queued")?;
        }
        let r = task(&tx, &id)?;
        tx.commit()?;
        return Ok(reply(json!(r)));
    }
    let id = p["task_id"].as_str().unwrap_or("");
    if id.len() > 90 || id.is_empty() {
        return Ok(fail("invalid_task_id"));
    }
    if name == "task.events" {
        let mut stmt = c.prepare(
            "SELECT seq,state,detail,at FROM events WHERE task=?1 ORDER BY seq LIMIT 300",
        )?;
        let rows=stmt.query_map([id],|r|Ok(json!({"seq":r.get::<_,i64>(0)?,"state":r.get::<_,String>(1)?,"step":r.get::<_,String>(2)?,"at":r.get::<_,String>(3)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
        return Ok(reply(json!(rows)));
    }
    if !matches!(name, "task.cancel" | "operation.reconcile") {
        return Ok(task(&c, id)?.map(reply).unwrap_or(fail("task_not_found")));
    }
    if !authorized() {
        return Ok(fail("write_permission_required"));
    }
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let Some(row) = task(&tx, id)? else {
        return Ok(fail("task_not_found"));
    };
    let (old, new, detail) = if name == "task.cancel" {
        ("ACCEPTED", "CANCELLED", "cancelled before write")
    } else {
        ("UNKNOWN", "ACCEPTED", "resume with original operation keys")
    };
    if row["state"] != old {
        return Ok(fail("invalid_task_transition"));
    }
    transition(&tx, id, new, detail, None)?;
    tx.commit()?;
    Ok(task(&c, id)?.map(reply).unwrap_or(fail("task_not_found")))
}

fn erp(
    site: &str,
    role: &str,
    tool: &str,
    args: Value,
    key: &str,
    expected: &str,
) -> Result<Value, String> {
    let run = |name: &str, arguments: Value| -> Result<Value, String> {
        let mut child = Command::new("/usr/bin/timeout")
            .args(["65", "/usr/local/libexec/agentos-p1-pilot", site, role])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "upstream_unavailable")?;
        let ctx = if key.is_empty() {
            json!({})
        } else {
            json!({"operation_id":key,"idempotency_key":key,"expected_state":expected})
        };
        if let Some(mut stdin) = child.stdin.take() {
            writeln!(
                stdin,
                "{}",
                json!({"tool":name,"arguments":arguments,"context":ctx})
            )
            .map_err(|_| "upstream_unavailable")?;
        }
        let mut bytes = Vec::new();
        child
            .stdout
            .take()
            .ok_or("upstream_unavailable")?
            .take(4 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "upstream_unavailable")?;
        if bytes.len() > 4 * 1024 * 1024 {
            let _ = child.kill();
            let _ = child.wait();
            return Err("upstream_oversize".into());
        }
        if !child.wait().is_ok_and(|s| s.success()) {
            return Err("unknown".into());
        }
        serde_json::from_slice(&bytes).map_err(|_| "unknown".into())
    };
    let mut res = run(tool, args)?;
    if !key.is_empty()
        && res["ok"] != true
        && res["code"].as_str().is_some_and(|v| {
            matches!(
                v.to_ascii_lowercase().as_str(),
                "unknown" | "pending" | "timeout"
            )
        })
    {
        res = run("operation.reconcile", json!({"operation_id":key}))?;
    }
    if res["ok"] == true {
        Ok(res["result"].clone())
    } else {
        Err(res["code"]
            .as_str()
            .unwrap_or("unknown")
            .to_ascii_lowercase())
    }
}

fn purchase(c: &Connection, id: &str, site: &str, input: &Value) -> Result<Value, String> {
    let report = |state, detail| {
        event(c, id, state, detail).map_err(|_| "pilot_store_unavailable".to_owned())
    };
    let op = |suffix| format!("{id}.{suffix}");
    let supplier = input["supplier_id"].clone();
    let caps = erp(site, "reader", "erp.capabilities", json!({}), "", "")?;
    let version = if site == "odoo-p1" {
        "19.0.20261203"
    } else {
        "24.0.4"
    };
    if caps["erp_version"] != version {
        return Err("erp_version_mismatch".into());
    }
    let vendor = erp(
        site,
        "reader",
        "supplier.verify",
        json!({"id":supplier}),
        "",
        "",
    )?;
    if vendor["verification_result"]["verification_status"] != "verified" {
        return Err("supplier_unverified".into());
    }
    for line in input["lines"].as_array().ok_or("invalid_lines")? {
        let item = erp(
            site,
            "reader",
            "product.get",
            json!({"id":line["product_id"]}),
            "",
            "",
        )?;
        if item["id"] != line["product_id"] {
            return Err("product_mismatch".into());
        }
    }
    report("RUNNING", "supplier_and_products_verified")?;
    let draft = erp(
        site,
        "buyer",
        "purchase_order.create_draft",
        json!({"supplier_id":supplier,"lines":input["lines"]}),
        &op("draft"),
        "absent",
    )?;
    let oid = &draft["id"];
    if oid.is_null() {
        return Err("unknown".into());
    }
    report("RUNNING", "draft_recorded")?;
    let file = format!("{id}.txt");
    let attachment = erp(
        site,
        "buyer",
        "attachment.upload",
        json!({"order_id":oid,"name":file,"content_base64":input["attachment_base64"]}),
        &op("file"),
        "absent",
    )?;
    let mut addr = if site == "odoo-p1" {
        json!({"id":attachment["id"]})
    } else {
        json!({"order_id":oid,"name":file})
    };
    addr["content_base64"] = input["attachment_base64"].clone();
    let bytes = erp(site, "reader", "attachment.verify", addr, "", "")?;
    report("VERIFYING", "attachment_readback")?;
    let confirmed = erp(
        site,
        "approver",
        "purchase_order.confirm",
        json!({"id":oid}),
        &op("confirm"),
        "draft",
    )?;
    let expected = if site == "odoo-p1" {
        "purchase"
    } else {
        "approved"
    };
    if confirmed["state"] != expected {
        return Err("unknown".into());
    }
    let verified = erp(
        site,
        "reader",
        "purchase_order.verify",
        json!({"id":oid,"expected_state":expected,"expected_total":input["expected_total"]}),
        "",
        "",
    )?;
    report("VERIFYING", "purchase_order_readback")?;
    Ok(
        json!({"order_id":oid,"attachment_name":file,"attachment_sha256":bytes["sha256"],"erp_version":version,
        "state":expected,"order":verified,"operations":{"draft":op("draft"),"attachment":op("file"),"confirm":op("confirm")}}),
    )
}

pub fn worker() -> Result<(), Box<dyn std::error::Error>> {
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(Path::new(DB).with_extension("worker.lock"))?;
    lock.try_lock()?;
    let mut c = db()?;
    {
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let ids = tx
            .prepare("SELECT id FROM tasks WHERE state='RUNNING'")?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for id in ids {
            transition(
                &tx,
                &id,
                "UNKNOWN",
                "worker restarted; verify before replay",
                None,
            )?;
        }
        tx.commit()?;
    }
    loop {
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let next = tx
            .query_row(
                "SELECT id,instance,input FROM tasks WHERE state='ACCEPTED' ORDER BY rowid LIMIT 1",
                [],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()?;
        if let Some((id, site, input)) = next {
            transition(&tx, &id, "RUNNING", "worker claimed", None)?;
            tx.commit()?;
            let input = serde_json::from_str(&input)?;
            let result = purchase(&c, &id, &site, &input);
            let (state, detail, out) = match result {
                Ok(v) => (
                    "SUCCEEDED",
                    "ERP and attachment readback passed".to_owned(),
                    v,
                ),
                Err(code) => (
                    "UNKNOWN",
                    code.clone(),
                    json!({"code":code,"reconcile":"Preserve operation keys and verify prior writes"}),
                ),
            };
            let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            transition(&tx, &id, state, &detail, Some(out))?;
            tx.commit()?;
        } else {
            tx.commit()?;
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}
