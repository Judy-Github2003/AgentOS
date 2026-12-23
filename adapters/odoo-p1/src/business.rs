use crate::transport::Odoo;
use crate::{Context, ErrInfo, Res, hash, marker, validate_scope};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::fs::{File, OpenOptions};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

#[derive(Copy, Clone, PartialEq)]
enum Kind {
    Supplier,
    Product,
    Order,
    Attachment,
}
use Kind::*;
impl Kind {
    fn model(self) -> &'static str {
        match self {
            Supplier => "res.partner",
            Product => "product.product",
            Order => "purchase.order",
            Attachment => "ir.attachment",
        }
    }
    fn name(self) -> &'static str {
        match self {
            Supplier => "Supplier",
            Product => "Product",
            Order => "PurchaseOrder",
            Attachment => "Attachment",
        }
    }
    fn tag(self) -> &'static str {
        match self {
            Supplier => "ref",
            Product => "default_code",
            Order => "partner_ref",
            Attachment => "description",
        }
    }
    fn fields(self) -> &'static [&'static str] {
        match self {
            Supplier => &[
                "id",
                "name",
                "ref",
                "city",
                "supplier_rank",
                "create_date",
                "write_date",
            ],
            Product => &[
                "id",
                "name",
                "default_code",
                "purchase_ok",
                "uom_id",
                "create_date",
                "write_date",
            ],
            Order => &[
                "id",
                "name",
                "partner_ref",
                "origin",
                "state",
                "partner_id",
                "amount_total",
                "amount_tax",
                "amount_untaxed",
                "currency_id",
                "order_line",
                "create_date",
                "write_date",
            ],
            Attachment => &[
                "id",
                "name",
                "description",
                "res_model",
                "res_id",
                "file_size",
                "checksum",
                "create_date",
                "write_date",
            ],
        }
    }
    fn scope(self) -> Vec<Value> {
        let mut d = vec![json!([self.tag(), "=like", "AGOS-P1-%"])];
        if self == Attachment {
            d.push(json!(["res_model", "=", "purchase.order"]))
        }
        d
    }
}
fn keys(v: &Value, allowed: &[&str]) -> Res<()> {
    let m = v.as_object().ok_or(ErrInfo::bad())?;
    if m.keys().any(|k| !allowed.contains(&k.as_str())) {
        return Err(ErrInfo::bad());
    }
    Ok(())
}
fn text<'a>(v: &'a Value, k: &str, n: usize) -> Res<&'a str> {
    v[k].as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= n && !s.chars().any(char::is_control))
        .ok_or(ErrInfo::bad())
}
fn id(v: &Value, k: &str) -> Res<u64> {
    v[k].as_u64()
        .filter(|i| *i > 0 && *i <= i32::MAX as u64)
        .ok_or(ErrInfo::bad())
}
fn number(v: &Value, k: &str, min: f64, max: f64) -> Res<f64> {
    let x = v[k].as_f64().ok_or(ErrInfo::bad())?;
    if x.is_finite() && x >= min && x <= max && ((x * 100.0).round() - x * 100.0).abs() < 1e-6 {
        Ok(x)
    } else {
        Err(ErrInfo::rule())
    }
}
fn unique(mut rows: Vec<Value>) -> Res<Option<Value>> {
    match rows.len() {
        0 => Ok(None),
        1 => Ok(rows.pop()),
        _ => Err(ErrInfo::new(
            "AMBIGUOUS",
            "More than one matching business record",
        )),
    }
}
async fn by_id(db: &Odoo, k: Kind, oid: u64) -> Res<Value> {
    let mut domain = k.scope();
    domain.push(json!(["id", "=", oid]));
    unique(db.rows(k.model(), json!(domain), k.fields(), 2).await?)?.ok_or(ErrInfo::missing())
}
async fn by_tag(db: &Odoo, k: Kind, ctx: &Context) -> Res<Option<Value>> {
    let mut domain = k.scope();
    domain.push(json!([k.tag(), "=", marker(ctx)]));
    unique(db.rows(k.model(), json!(domain), k.fields(), 2).await?)
}

// The business reference lock also serializes different operation keys for one PO.
// The lab installation creates the directory with mode 0700.
fn confirmation_lock(order_id: u64) -> Res<File> {
    let base = PathBuf::from(std::env::var_os("HOME").ok_or(ErrInfo::config())?)
        .join(".local/share/agentos-discovery-lab/p1-odoo/confirmation-locks");
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(base.join(order_id.to_string()))
        .map_err(|_| ErrInfo::config())?;
    lock.lock().map_err(|_| ErrInfo::uncertain())?;
    Ok(lock)
}

async fn confirm(db: &Odoo, ctx: &Context, order_id: u64) -> Res<Value> {
    let _lock = confirmation_lock(order_id)?;
    let row = by_id(db, Order, order_id).await?;
    if row["state"] != "draft" || row["origin"] != false {
        return Err(ErrInfo::rule());
    }
    db.call(
        Order.model(),
        "button_confirm",
        json!([[order_id]]),
        json!({}),
    )
    .await?;
    let row = by_id(db, Order, order_id)
        .await
        .map_err(|_| ErrInfo::uncertain())?;
    if row["state"] != "purchase" || row["origin"] != false {
        return Err(ErrInfo::uncertain());
    }
    // P1-generated orders reserve their otherwise empty source document field
    // for the confirmation receipt. A gap between the two RPCs stays UNKNOWN.
    let receipt = marker(ctx);
    db.call(
        Order.model(),
        "write",
        json!([[order_id], {"origin": &receipt}]),
        json!({}),
    )
    .await
    .map_err(|_| ErrInfo::uncertain())?;
    let row = by_id(db, Order, order_id)
        .await
        .map_err(|_| ErrInfo::uncertain())?;
    if row["origin"] != receipt || row["state"] != "purchase" {
        return Err(ErrInfo::uncertain());
    }
    get_order(db, row).await.map_err(|_| ErrInfo::uncertain())
}
fn record(k: Kind, mut row: Value) -> Value {
    let raw = row["id"].clone();
    row["standard_id"] = json!(format!("urn:agentos:lab:odoo-p1:{}:{}", k.name(), raw));
    row["raw_id"] = raw;
    row["entity"] = json!(k.name());
    row["erp_type"] = json!("odoo");
    row["erp_instance_id"] = json!("odoo-p1");
    row["erp_version"] = json!("19.0.20261203");
    row["source_evidence"] = json!({"method":"search_read","model":k.model()});
    row["created_at"] = row["create_date"].clone();
    row["updated_at"] = row["write_date"].clone();
    row["verification_status"] = json!("observed");
    row
}
fn content(v: &Value) -> Res<Vec<u8>> {
    let s = v["content_base64"]
        .as_str()
        .filter(|s| s.len() <= 87384 && !s.is_empty())
        .ok_or(ErrInfo::bad())?;
    let b = STANDARD.decode(s).map_err(|_| ErrInfo::bad())?;
    if b.is_empty() || b.len() > 65536 {
        return Err(ErrInfo::bad());
    }
    Ok(b)
}
async fn tax_id(db: &Odoo) -> Res<u64> {
    let tax = unique(
        db.rows(
            "account.tax",
            json!([
                ["name", "=", "AgentOS P1 Purchase 15%"],
                ["type_tax_use", "=", "purchase"],
                ["amount_type", "=", "percent"],
                ["amount", "=", 15]
            ]),
            &["id"],
            2,
        )
        .await?,
    )?
    .ok_or(ErrInfo::rule())?;
    id(&tax, "id")
}

async fn draft(db: &Odoo, ctx: &Context, a: &Value) -> Res<u64> {
    keys(a, &["supplier_id", "lines"])?;
    let sup = id(a, "supplier_id")?;
    let supplier = by_id(db, Supplier, sup).await?;
    if supplier["supplier_rank"].as_i64().unwrap_or(0) <= 0 {
        return Err(ErrInfo::rule());
    }
    let lines = a["lines"]
        .as_array()
        .filter(|x| !x.is_empty() && x.len() <= 25)
        .ok_or(ErrInfo::bad())?;
    let tax = tax_id(db).await?;
    let mut order_lines = Vec::new();
    for l in lines {
        keys(l, &["product_id", "quantity", "unit_price", "tax_rate"])?;
        let product_id = id(l, "product_id")?;
        let q = number(l, "quantity", 0.01, 100000.0)?;
        let p = number(l, "unit_price", 0.01, 100000.0)?;
        if number(l, "tax_rate", 0.0, 100.0)? != 15.0 {
            return Err(ErrInfo::rule());
        }
        let product = by_id(db, Product, product_id).await?;
        if product["purchase_ok"] != true {
            return Err(ErrInfo::rule());
        }
        let uom = product["uom_id"][0].as_u64().ok_or(ErrInfo::rule())?;
        order_lines.push(json!([0,0,{"product_id":product_id,"name":product["name"],"product_uom_id":uom,"product_qty":q,"price_unit":p,"tax_ids":[[6,0,[tax]]]}]));
    }
    db.create(
        Order.model(),
        json!({"partner_id":sup,"partner_ref":marker(ctx),"order_line":order_lines}),
    )
    .await
}

async fn get_order(db: &Odoo, row: Value) -> Res<Value> {
    let mut order = record(Order, row);
    let fields = [
        "id",
        "order_id",
        "product_id",
        "product_qty",
        "price_unit",
        "price_subtotal",
        "price_total",
        "tax_ids",
        "create_date",
        "write_date",
    ];
    let lines = db
        .rows(
            "purchase.order.line",
            json!([["order_id", "=", order["id"]]]),
            &fields,
            26,
        )
        .await?;
    if lines.len() > 25 || Some(lines.len()) != order["order_line"].as_array().map(Vec::len) {
        return Err(ErrInfo::rule());
    }
    order["lines"]=json!(lines.iter().map(|row|json!({"id":row["id"],"raw_id":row["id"],"standard_id":format!("urn:agentos:lab:odoo-p1:PurchaseOrderLine:{}",row["id"]),"erp_type":"odoo","erp_instance_id":"odoo-p1","erp_version":"19.0.20261203","product_id":row["product_id"][0],"quantity":row["product_qty"],"unit_price":row["price_unit"],"subtotal":row["price_subtotal"],"total":row["price_total"],"tax_ids":row["tax_ids"],"created_at":row["create_date"],"updated_at":row["write_date"],"source_evidence":{"model":"purchase.order.line","method":"search_read"},"verification_status":"observed"})).collect::<Vec<_>>());
    Ok(order)
}
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.00501
}
fn cents(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
async fn verify_order(db: &Odoo, mut order: Value, a: &Value) -> Res<Value> {
    let lines = order["lines"]
        .as_array()
        .filter(|x| !x.is_empty())
        .ok_or(ErrInfo::rule())?;
    let tax = tax_id(db).await?;
    let mut net = 0.0;
    let mut gross = 0.0;
    for l in lines {
        let subtotal = cents(
            l["quantity"].as_f64().ok_or(ErrInfo::rule())?
                * l["unit_price"].as_f64().ok_or(ErrInfo::rule())?,
        );
        let total = subtotal + cents(subtotal * 0.15);
        if l["tax_ids"] != json!([tax])
            || !close(subtotal, l["subtotal"].as_f64().ok_or(ErrInfo::rule())?)
            || !close(total, l["total"].as_f64().ok_or(ErrInfo::rule())?)
        {
            return Err(ErrInfo::rule());
        }
        net += subtotal;
        gross += total;
    }
    for (field, want) in [
        ("amount_total", gross),
        ("amount_tax", gross - net),
        ("amount_untaxed", net),
    ] {
        if !close(order[field].as_f64().ok_or(ErrInfo::rule())?, want) {
            return Err(ErrInfo::rule());
        }
    }
    if a.get("expected_total").is_some() && !close(number(a, "expected_total", 0.0, 1e12)?, gross) {
        return Err(ErrInfo::rule());
    }
    if let Some(s) = a.get("expected_state") {
        if s != &order["state"] {
            return Err(ErrInfo::rule());
        }
    }
    order["verification_status"] = json!("verified");
    Ok(order)
}
async fn attachment_bytes(db: &Odoo, oid: u64) -> Res<Vec<u8>> {
    let r = unique(
        db.rows(
            Attachment.model(),
            json!([
                ["id", "=", oid],
                ["res_model", "=", "purchase.order"],
                ["description", "=like", "AGOS-P1-%"]
            ]),
            &["datas"],
            2,
        )
        .await?,
    )?
    .ok_or(ErrInfo::missing())?;
    STANDARD
        .decode(r["datas"].as_str().ok_or(ErrInfo::uncertain())?)
        .map_err(|_| ErrInfo::uncertain())
}

fn creation_kind(tool: &str) -> Res<Kind> {
    match tool {
        "supplier.create" => Ok(Supplier),
        "product.create" => Ok(Product),
        "purchase_order.create_draft" | "purchase_order.confirm" => Ok(Order),
        "attachment.upload" => Ok(Attachment),
        _ => Err(ErrInfo::bad()),
    }
}
async fn lookup(db: &Odoo, c: &Context, a: &Value) -> Res<Value> {
    keys(a, &["original_tool", "original_arguments"])?;
    let op = text(a, "original_tool", 64)?;
    validate_scope(c, op)?;
    let k = creation_kind(op)?;
    let orig = &a["original_arguments"];
    let found = if op == "purchase_order.confirm" {
        let row = by_id(db, Order, id(orig, "id")?).await?;
        if row["state"] == "purchase" && row["origin"] == marker(c) {
            Some(row)
        } else {
            None
        }
    } else {
        by_tag(db, k, c).await?
    };
    let Some(raw) = found else {
        return Ok(json!({"found":false}));
    };
    let mut result = if k == Order {
        get_order(db, raw).await?
    } else {
        record(k, raw)
    };
    match op {
        "supplier.create" | "product.create" => {
            if orig["name"] != result["name"]
                || (k == Supplier
                    && (result["supplier_rank"].as_i64().unwrap_or(0) < 1
                        || result["city"].as_str().unwrap_or("")
                            != orig["city"].as_str().unwrap_or("")))
            {
                return Err(ErrInfo::rule());
            }
        }
        "purchase_order.create_draft" => {
            let wanted = orig["lines"].as_array().ok_or(ErrInfo::bad())?;
            let actual = result["lines"].as_array().ok_or(ErrInfo::rule())?;
            if orig["supplier_id"] != result["partner_id"][0]
                || wanted.len() != actual.len()
                || !matches!(
                    result["state"].as_str(),
                    Some("draft" | "sent" | "to approve" | "purchase" | "done")
                )
            {
                return Err(ErrInfo::rule());
            }
            if wanted.iter().zip(actual).any(|(l, r)| {
                l["product_id"] != r["product_id"]
                    || l["quantity"].as_f64() != r["quantity"].as_f64()
                    || l["unit_price"].as_f64() != r["unit_price"].as_f64()
                    || l["tax_rate"].as_f64() != Some(15.0)
            }) {
                return Err(ErrInfo::rule());
            }
            result = verify_order(db, result, &json!({})).await?;
        }
        _ => {}
    }
    if op == "attachment.upload" {
        let got = attachment_bytes(db, id(&result, "id")?).await?;
        let expected = if orig.get("content_base64").is_some() {
            hash(&content(orig)?)
        } else {
            orig.get("content_sha256")
                .and_then(Value::as_str)
                .ok_or(ErrInfo::bad())?
                .to_owned()
        };
        if hash(&got) != expected
            || result["name"] != orig["name"]
            || result["res_id"] != orig["order_id"]
        {
            return Err(ErrInfo::rule());
        }
        result["sha256"] = json!(expected);
        result["verification_status"] = json!("verified");
    }
    Ok(json!({"found":true,"result":result}))
}

pub async fn dispatch(db: &Odoo, c: &Context, tool: &str, a: &Value) -> Res<Value> {
    match tool {
        "operation.lookup" => lookup(db, c, a).await,
        "supplier.search" | "product.search" => {
            keys(a, &["query"])?;
            let k = if tool == "supplier.search" {
                Supplier
            } else {
                Product
            };
            let q = text(a, "query", 140)?;
            let mut domain = k.scope();
            domain.push(json!(["name", "=", q]));
            if k == Supplier {
                domain.push(json!(["supplier_rank", ">", 0]))
            }
            let rows = db.rows(k.model(), json!(domain), k.fields(), 51).await?;
            Ok(
                json!({"items":rows.iter().take(50).map(|r|record(k,r.clone())).collect::<Vec<_>>(),"truncated":rows.len()>50}),
            )
        }
        "supplier.create" | "product.create" => {
            let k = creation_kind(tool)?;
            keys(
                a,
                if k == Supplier {
                    &["name", "city"]
                } else {
                    &["name"]
                },
            )?;
            let name = text(a, "name", 140)?;
            let values = if k == Supplier {
                let city = if a.get("city").is_some() {
                    text(a, "city", 100)?
                } else {
                    ""
                };
                json!({"name":name,"city":city,"is_company":true,"supplier_rank":1,"ref":marker(c)})
            } else {
                json!({"name":name,"purchase_ok":true,"default_code":marker(c),"type":"consu"})
            };
            let oid = db.create(k.model(), values).await?;
            Ok(record(
                k,
                by_id(db, k, oid).await.map_err(|_| ErrInfo::uncertain())?,
            ))
        }
        "product.get" | "supplier.get" | "supplier.verify" => {
            keys(a, &["id"])?;
            let k = if tool == "product.get" {
                Product
            } else {
                Supplier
            };
            let mut row = record(k, by_id(db, k, id(a, "id")?).await?);
            if tool == "supplier.verify" {
                if row["supplier_rank"].as_i64().unwrap_or(0) < 1 {
                    return Err(ErrInfo::rule());
                }
                row["verification_status"] = json!("verified");
            }
            Ok(row)
        }
        "purchase_order.create_draft" => {
            let oid = draft(db, c, a).await?;
            let row = by_id(db, Order, oid)
                .await
                .map_err(|_| ErrInfo::uncertain())?;
            if row["state"] != "draft" {
                return Err(ErrInfo::uncertain());
            }
            get_order(db, row).await.map_err(|_| ErrInfo::uncertain())
        }
        "purchase_order.get" | "purchase_order.confirm" | "purchase_order.verify" => {
            keys(
                a,
                if tool == "purchase_order.verify" {
                    &["id", "expected_state", "expected_total"]
                } else {
                    &["id"]
                },
            )?;
            let oid = id(a, "id")?;
            if tool == "purchase_order.confirm" {
                return confirm(db, c, oid).await;
            }
            let order = get_order(db, by_id(db, Order, oid).await?).await?;
            if tool == "purchase_order.verify" {
                verify_order(db, order, a).await
            } else {
                Ok(order)
            }
        }
        "attachment.upload" => {
            keys(a, &["order_id", "name", "content_base64"])?;
            let oid = id(a, "order_id")?;
            by_id(db, Order, oid).await?;
            let name = text(a, "name", 100)?;
            if name.contains(['/', '\\']) {
                return Err(ErrInfo::bad());
            }
            let bytes = content(a)?;
            let aid=db.create(Attachment.model(),json!({"name":name,"description":marker(c),"res_model":Order.model(),"res_id":oid,"type":"binary","datas":STANDARD.encode(&bytes)})).await?;
            let mut row = record(
                Attachment,
                by_id(db, Attachment, aid)
                    .await
                    .map_err(|_| ErrInfo::uncertain())?,
            );
            let reread = attachment_bytes(db, aid)
                .await
                .map_err(|_| ErrInfo::uncertain())?;
            if bytes != reread {
                return Err(ErrInfo::uncertain());
            }
            row["sha256"] = json!(hash(&reread));
            row["verification_status"] = json!("verified");
            Ok(row)
        }
        "attachment.get" | "attachment.verify" => {
            keys(
                a,
                if tool == "attachment.verify" {
                    &["id", "content_base64"]
                } else {
                    &["id"]
                },
            )?;
            let oid = id(a, "id")?;
            let mut row = record(Attachment, by_id(db, Attachment, oid).await?);
            let bytes = attachment_bytes(db, oid).await?;
            row["sha256"] = json!(hash(&bytes));
            if tool == "attachment.verify" {
                if bytes != content(a)? {
                    return Err(ErrInfo::new(
                        "VERIFICATION_FAILED",
                        "Attachment differs from expected bytes",
                    ));
                }
                row["verification_status"] = json!("verified");
            } else {
                row["content_base64"] = json!(STANDARD.encode(bytes))
            }
            Ok(row)
        }
        _ => Err(ErrInfo::new("UNSUPPORTED", "Unknown capability")),
    }
}
