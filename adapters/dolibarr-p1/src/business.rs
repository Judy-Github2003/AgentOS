use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};

fn number_field(k: &str) -> bool {
    matches!(
        k,
        "id" | "product_id"
            | "supplier_id"
            | "amount_tax"
            | "amount_total"
            | "amount_untaxed"
            | "quantity"
            | "unit_price"
            | "tax_rate"
            | "subtotal"
            | "total"
    )
}
fn record(raw: &Value, map: &[(&str, &str)], entity: &str, source: &str) -> R<Value> {
    let mut v = json!({});
    for &(dest, field) in map {
        v[dest] = if number_field(dest) {
            if dest == "id" || dest.ends_with("_id") {
                let val = raw[field]
                    .as_i64()
                    .or_else(|| raw[field].as_str()?.parse().ok())
                    .filter(|v| *v > 0)
                    .ok_or(VERIFY)?;
                json!(val)
            } else {
                json!(num(&raw[field])?)
            }
        } else {
            json!(raw[field].as_str().ok_or(VERIFY)?)
        };
    }
    v["raw_id"] = v["id"].clone();
    v["standard_id"] = json!(format!("urn:agentos:lab:dolibarr-p1:{entity}:{}", v["id"]));
    v["entity"] = json!(entity);
    v["erp_type"] = json!("dolibarr");
    v["erp_instance_id"] = json!("dolibarr-p1");
    v["erp_version"] = json!(generated::VERSION);
    v["source_evidence"] = json!({"method":"official_rest_get","resource":source});
    v["created_at"] = raw
        .get("date_creation")
        .filter(|x| !x.is_null())
        .cloned()
        .unwrap_or(json!("unavailable"));
    v["updated_at"] = raw
        .get("date_modification")
        .filter(|x| !x.is_null())
        .cloned()
        .unwrap_or(json!("unavailable"));
    v["source_evidence"]["timestamps"] = json!({"created_at":"date_creation when exposed","updated_at":"date_modification when exposed"});
    v["verification_status"] = json!("observed");
    Ok(v)
}
fn catalog(raw: &Value, supplier: bool) -> R<Value> {
    if supplier {
        if num(&raw["fournisseur"])? != 1.0 {
            return Err(MISSING);
        }
        record(raw, generated::SUPPLIER, "Supplier", "thirdparties")
    } else {
        if num(&raw["status_buy"])? != 1.0 {
            return Err(MISSING);
        }
        record(raw, generated::PRODUCT, "Product", "products")
    }
}
async fn search(db: &Rest, a: &Value, sup: bool) -> R<Value> {
    keys(a, &["query"])?;
    let query = text(a, "query", 140)?.to_lowercase();
    let mut items = Vec::new();
    let endpoint = if sup { "thirdparties" } else { "products" };
    for page in 0..10 {
        let mut q = vec![("limit", "100".into()), ("page", page.to_string())];
        if sup {
            q.push(("mode", "3".into()))
        }
        let raw = db.send(Method::GET, endpoint, &q, None).await?;
        let rows = raw.as_array().ok_or(VERIFY)?;
        for row in rows {
            let rec = match catalog(row, sup) {
                Ok(v) => v,
                Err(MISSING) => continue,
                Err(e) => return Err(e),
            };
            if ["name", "sku", "code"]
                .iter()
                .any(|k| rec[*k].as_str().is_some_and(|v| v.to_lowercase() == query))
            {
                if items.len() == 50 {
                    return Ok(json!({"items":items,"truncated":true}));
                }
                items.push(rec);
            }
        }
        if rows.len() < 100 {
            return Ok(json!({"items":items,"truncated":false}));
        }
    }
    Ok(json!({"items":items,"truncated":true}))
}
fn order(raw: &Value) -> R<Value> {
    let mut r = record(raw, generated::ORDER, "PurchaseOrder", "supplierorders")?;
    let state = num(&raw["status"])? as i64;
    r["raw_state"] = json!(state);
    r["state"] = json!(match state {
        0 => "draft",
        1 => "validated",
        2 => "approved",
        _ => "outside_profile",
    });
    let mut ordered = raw["lines"]
        .as_array()
        .ok_or(VERIFY)?
        .iter()
        .map(|line| {
            record(
                line,
                generated::LINE,
                "PurchaseOrderLine",
                "supplierorders.lines",
            )
        })
        .collect::<R<Vec<_>>>()?;
    ordered.sort_by_key(|line| line["id"].as_i64());
    r["lines"] = json!(ordered);
    r["source_evidence"]["line_order"] = json!("native line creation ID ascending");
    Ok(r)
}
fn verified(mut r: Value, a: &Value) -> R<Value> {
    let mut total = 0i64;
    let cents = |n: f64| (n * 100.0).round() as i64;
    let rows = r["lines"]
        .as_array()
        .filter(|xs| !xs.is_empty())
        .ok_or(VERIFY)?;
    for line in rows {
        let net = cents(num(&line["quantity"])? * num(&line["unit_price"])?);
        if num(&line["tax_rate"])? != 0.0
            || net != cents(num(&line["subtotal"])?)
            || net != cents(num(&line["total"])?)
        {
            return Err(VERIFY);
        }
        total += net;
    }
    if cents(num(&r["amount_untaxed"])?) != total
        || cents(num(&r["amount_tax"])?) != 0
        || cents(num(&r["amount_total"])?) != total
    {
        return Err(VERIFY);
    }
    if let Some(w) = a.get("expected_total") {
        if !w.is_number() || cents(num(w)?) != total {
            return Err(VERIFY);
        }
    }
    if let Some(w) = a.get("expected_state") {
        if w != &r["state"] {
            return Err(VERIFY);
        }
    }
    r["verification_status"] = json!("verified");
    Ok(r)
}
fn draft_args(a: &Value) -> R<(i64, Vec<Value>)> {
    keys(a, &["supplier_id", "lines"])?;
    let supplier = id(a, "supplier_id")?;
    let items = a["lines"]
        .as_array()
        .filter(|v| !v.is_empty() && v.len() <= 25)
        .ok_or(INVALID)?;
    let mut out = Vec::new();
    for line in items {
        keys(line, &["product_id", "quantity", "unit_price", "tax_rate"])?;
        let pid = id(line, "product_id")?;
        let qty = line["quantity"]
            .as_f64()
            .filter(|n| *n > 0.0 && *n <= 100000.0 && (*n * 1000.0).fract().abs() < 1e-7)
            .ok_or(INVALID)?;
        let price = line["unit_price"]
            .as_f64()
            .filter(|n| *n >= 0.0 && *n <= 1e6 && (*n * 100.0 - (*n * 100.0).round()).abs() < 1e-7)
            .ok_or(INVALID)?;
        if line["tax_rate"].as_f64() != Some(0.0) {
            return Err(RULE);
        }
        out.push(json!({"fk_product":pid,"qty":qty,"subprice":price,"tva_tx":0,"desc":"","rang":out.len()+1}));
    }
    Ok((supplier, out))
}
fn compare_draft(raw: &Value, a: &Value) -> R<Value> {
    let (sup, lines) = draft_args(a)?;
    let r = verified(order(raw)?, &json!({}))?;
    let got = r["lines"].as_array().ok_or(VERIFY)?;
    if r["supplier_id"] != sup || lines.len() != got.len() {
        return Err(VERIFY);
    }
    for (i, j) in lines.iter().zip(got) {
        if i["fk_product"] != j["product_id"]
            || num(&i["qty"])? != num(&j["quantity"])?
            || num(&i["subprice"])? != num(&j["unit_price"])?
            || num(&j["tax_rate"])? != 0.0
        {
            return Err(VERIFY);
        }
    }
    Ok(r)
}
async fn find_draft(db: &Rest, m: &str, a: &Value) -> R<Option<Value>> {
    // The only filter value comes from a fixed prefix and a local SHA-256 digest.
    let q = [
        ("sqlfilters", format!("(t.ref_supplier:=:'{m}')")),
        ("limit", "2".into()),
    ];
    let raw = db.send(Method::GET, "supplierorders", &q, None).await?;
    let rows = raw.as_array().ok_or(UNKNOWN)?;
    match rows.as_slice() {
        [] => Ok(None),
        [one] if one["ref_supplier"] == m => {
            let oid = one["id"]
                .as_str()
                .and_then(|s| s.parse::<u64>().ok())
                .ok_or(UNKNOWN)?;
            let stored = db.get(&format!("supplierorders/{oid}")).await?;
            if stored["ref_supplier"] != m {
                return Err(UNKNOWN);
            }
            compare_draft(&stored, a).map(Some)
        }
        _ => Err(UNKNOWN),
    }
}
fn bytes(a: &Value) -> R<Vec<u8>> {
    let data = text(a, "content_base64", 90000)?;
    STANDARD
        .decode(data)
        .ok()
        .filter(|v| !v.is_empty() && v.len() <= 65536)
        .ok_or(INVALID)
}
fn name(a: &Value) -> R<&str> {
    let n = text(a, "name", 100)?;
    if !n.as_bytes()[0].is_ascii_alphanumeric()
        || !n
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
        || n.contains("..")
    {
        return Err(INVALID);
    }
    Ok(n)
}
async fn stored_attachment(db: &Rest, raw: &Value, n: &str) -> R<Option<(Value, Vec<u8>)>> {
    let oid = raw["id"].as_str().ok_or(VERIFY)?;
    let reference = raw["ref"].as_str().ok_or(VERIFY)?;
    let list = match db
        .send(
            Method::GET,
            "documents",
            &[
                ("modulepart", "supplier_order".into()),
                ("id", oid.to_owned()),
            ],
            None,
        )
        .await
    {
        Err(MISSING) => return Ok(None),
        other => other?,
    };
    let files = list.as_array().ok_or(VERIFY)?;
    let Some(file) = files.iter().find(|v| v["filename"] == n) else {
        return Ok(None);
    };
    let info = db
        .send(
            Method::GET,
            "documents/download",
            &[
                ("modulepart", "supplier_order".into()),
                ("original_file", format!("{reference}/{n}")),
            ],
            None,
        )
        .await?;
    if info["filename"] != n {
        return Err(VERIFY);
    }
    let bytes = STANDARD
        .decode(info["content"].as_str().ok_or(VERIFY)?)
        .map_err(|_| VERIFY)?;
    if bytes.len() > 65536 || num(&info["filesize"])? != bytes.len() as f64 {
        return Err(VERIFY);
    }
    let rec = json!({"entity":"Attachment","id":format!("{oid}/{n}"),"raw_id":format!("{oid}/{n}"),"standard_id":format!("urn:agentos:lab:dolibarr-p1:Attachment:{oid}/{n}"),"erp_type":"dolibarr","erp_instance_id":"dolibarr-p1","erp_version":generated::VERSION,"order_id":oid.parse::<i64>().map_err(|_|VERIFY)?,"name":n,"sha256":sha(&bytes),"size":bytes.len(),"created_at":file.get("date_c").filter(|v|!v.is_null()).cloned().unwrap_or(json!("unavailable")),"updated_at":file.get("date").filter(|v|!v.is_null()).cloned().unwrap_or(json!("unavailable")),"source_evidence":{"method":"official_rest_download","timestamps":{"created_at":"documents.date_c","updated_at":"documents.date"}},"verification_status":"observed"});
    Ok(Some((rec, bytes)))
}
fn lookup(v: Option<Value>) -> Value {
    match v {
        Some(r) => json!({"found":true,"result":r}),
        None => json!({"found":false}),
    }
}
fn tagged(raw: &Value, stamp: &str) -> bool {
    raw["note_private"]
        .as_str()
        .is_some_and(|s| s.lines().any(|l| l == stamp))
}
async fn append_stamp(db: &Rest, path: &str, stamp: &str) -> R<()> {
    let old = db.get(path).await.map_err(|_| UNKNOWN)?;
    if tagged(&old, stamp) {
        return Ok(());
    }
    let note = old["note_private"].as_str().unwrap_or("");
    let updated = if note.is_empty() {
        stamp.to_owned()
    } else {
        format!("{note}\n{stamp}")
    };
    db.send(
        Method::PUT,
        path,
        &[],
        Some(json!({"note_private":updated})),
    )
    .await
    .map_err(|_| UNKNOWN)?;
    if !tagged(&db.get(path).await.map_err(|_| UNKNOWN)?, stamp) {
        return Err(UNKNOWN);
    }
    Ok(())
}
async fn attachment(db: &Rest, c: &Value, op: Op, a: &Value, look: bool) -> R<Value> {
    let has_content = op != Op::AttachmentGet;
    let redacted = look && op == Op::Upload && a.get("content_sha256").is_some();
    keys(
        a,
        if redacted {
            &["order_id", "name", "content_sha256"]
        } else if has_content {
            &["order_id", "name", "content_base64"]
        } else {
            &["order_id", "name"]
        },
    )?;
    let n = name(a)?;
    let oid = id(a, "order_id")?;
    let want = if has_content && !redacted {
        Some(bytes(a)?)
    } else {
        None
    };
    let expected_hash = if redacted {
        let digest = text(a, "content_sha256", 64)?;
        if digest.len() != 64
            || !digest
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            return Err(INVALID);
        }
        Some(digest.to_owned())
    } else {
        want.as_ref().map(|bytes| sha(bytes))
    };
    let raw = db.get(&format!("supplierorders/{oid}")).await?;
    let mut existing = stored_attachment(db, &raw, n).await?;
    if op == Op::Upload {
        // Scope writes to P1-created purchase orders and bind the stored business file to this operation.
        if !raw["ref_supplier"]
            .as_str()
            .is_some_and(|s| s.starts_with("AGOS-P1-"))
        {
            return Err(RULE);
        }
        let path = format!("supplierorders/{oid}");
        let done = format!(
            "AGOS-DONE-ATT-{} {n} {}",
            marker(c)?,
            expected_hash.as_deref().ok_or(INVALID)?
        );
        if !tagged(&raw, &done) {
            if look {
                return Ok(lookup(None));
            }
            if existing.is_some() {
                return Err(RULE);
            }
            db.post("documents/upload",json!({"filename":n,"modulepart":"supplier_order","ref":raw["ref"],"filecontent":a["content_base64"],"fileencoding":"base64","overwriteifexists":0})).await.map_err(|_|UNKNOWN)?;
            existing = stored_attachment(db, &raw, n).await.map_err(|_| UNKNOWN)?;
            if existing.as_ref().map(|(_, data)| data) != want.as_ref() {
                return Err(UNKNOWN);
            }
            // Write attribution only after this invocation received an ERP acknowledgement and verified the bytes.
            append_stamp(db, &path, &done).await?;
        } else if existing.is_none() {
            return Err(UNKNOWN);
        }
    }
    let Some((mut rec, data)) = existing else {
        return if look { Ok(lookup(None)) } else { Err(MISSING) };
    };
    if let Some(w) = want {
        if w != data {
            return Err(VERIFY);
        }
        rec["verification_status"] = json!("verified");
    } else if let Some(digest) = expected_hash {
        if rec["sha256"] != digest {
            return Err(VERIFY);
        }
        rec["verification_status"] = json!("verified");
    } else {
        rec["content_base64"] = json!(STANDARD.encode(data))
    }
    Ok(if look { lookup(Some(rec)) } else { rec })
}
pub(super) async fn dispatch(db: &Rest, c: &Value, op: Op, a: &Value, look: bool) -> R<Value> {
    use Op::*;
    match op {
        SupplierSearch | ProductSearch => search(db, a, op == SupplierSearch).await,
        SupplierGet | SupplierVerify | ProductGet => {
            keys(a, &["id"])?;
            let sup = op != ProductGet;
            let path = if sup { "thirdparties" } else { "products" };
            let mut v = catalog(&db.get(&format!("{path}/{}", id(a, "id")?)).await?, sup)?;
            if op == SupplierVerify {
                v["verification_status"] = json!("verified")
            }
            Ok(v)
        }
        OrderGet | OrderVerify => {
            keys(
                a,
                if op == OrderVerify {
                    &["id", "expected_state", "expected_total"]
                } else {
                    &["id"]
                },
            )?;
            let r = order(&db.get(&format!("supplierorders/{}", id(a, "id")?)).await?)?;
            if op == OrderVerify {
                verified(r, a)
            } else {
                Ok(r)
            }
        }
        Draft => {
            let (sup, lines) = draft_args(a)?;
            let m = marker(c)?;
            let old = find_draft(db, &m, a).await?;
            if look {
                return Ok(lookup(old));
            }
            if let Some(old) = old {
                return Ok(old);
            }
            catalog(&db.get(&format!("thirdparties/{sup}")).await?, true)?;
            for line in &lines {
                catalog(
                    &db.get(&format!("products/{}", line["fk_product"])).await?,
                    false,
                )?;
            }
            let created = db
                .post(
                    "supplierorders",
                    json!({"socid":sup,"ref_supplier":m,"lines":lines}),
                )
                .await?;
            let oid = created
                .as_i64()
                .or_else(|| created.as_str()?.parse().ok())
                .filter(|v| *v > 0)
                .ok_or(UNKNOWN)?;
            let raw = db
                .get(&format!("supplierorders/{oid}"))
                .await
                .map_err(|_| UNKNOWN)?;
            if raw["ref_supplier"] != m || num(&raw["status"])? != 0.0 {
                return Err(UNKNOWN);
            }
            compare_draft(&raw, a).map_err(|_| UNKNOWN)
        }
        Confirm => {
            keys(a, &["id"])?;
            let path = format!("supplierorders/{}", id(a, "id")?);
            let raw = db.get(&path).await?;
            if !raw["ref_supplier"]
                .as_str()
                .is_some_and(|s| s.starts_with("AGOS-P1-"))
            {
                return Err(RULE);
            }
            let stamp = format!("AGOS-CONFIRM-{}", marker(c)?);
            let note = raw["note_private"].as_str().unwrap_or("");
            let prepared = tagged(&raw, &stamp);
            let done = format!("AGOS-DONE-CONFIRM-{}", marker(c)?);
            let s = num(&raw["status"])?;
            if look {
                return Ok(lookup(if tagged(&raw, &done) && s == 2.0 {
                    Some(verified(order(&raw)?, &json!({}))?)
                } else {
                    None
                }));
            }
            if s != 0.0
                || note
                    .lines()
                    .any(|l| l.starts_with("AGOS-CONFIRM-") && l != stamp)
            {
                return Err(RULE);
            }
            verified(order(&raw)?, &json!({}))?;
            if !prepared {
                append_stamp(db, &path, &stamp).await?;
            }
            db.post(&format!("{path}/validate"), json!({"idwarehouse":0}))
                .await
                .map_err(|_| UNKNOWN)?;
            db.post(
                &format!("{path}/approve"),
                json!({"idwarehouse":0,"secondlevel":0}),
            )
            .await
            .map_err(|_| UNKNOWN)?;
            let after = db.get(&path).await.map_err(|_| UNKNOWN)?;
            if num(&after["status"])? != 2.0
                || !after["note_private"]
                    .as_str()
                    .is_some_and(|s| s.lines().any(|l| l == stamp))
            {
                return Err(UNKNOWN);
            }
            let approved =
                verified(order(&after).map_err(|_| UNKNOWN)?, &json!({})).map_err(|_| UNKNOWN)?;
            append_stamp(db, &path, &done).await?;
            Ok(approved)
        }
        Upload | AttachmentGet | AttachmentVerify => attachment(db, c, op, a, look).await,
        Capability => Err(INVALID),
    }
}
