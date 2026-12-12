use crate::{
    admin::{Admin, CARRIER, CATEGORY, INITIAL_STOCK, QUANTITY, UNIT_CENTS, cents, field, number},
    client::Config,
    journal::{Lease, Record},
    storefront,
};
use chrono::DateTime;
use serde_json::{Value, json};
use std::time::Instant;

pub async fn run(config: &Config, lease: &mut Lease) -> Result<Value, String> {
    let started = Instant::now();
    let run_id = lease.record.run_id.clone();
    let sku = format!("AGENTOS-MALL-{run_id}");
    let name = format!("AgentOS 自动化测试商品 {run_id}");
    let tracking = format!("AGENTOS-TRACK-{run_id}");
    let admin = Admin::login(config).await?;
    lease.record.evidence.extend([
        ("sku".into(), json!(sku)),
        ("product_name".into(), json!(name)),
        ("delivery_sn".into(), json!(tracking)),
    ]);
    lease.checkpoint("creating_product")?;
    let (product_id, recovered) = admin.create(&name, &sku).await?;
    if recovered {
        lease.recovered("product_create");
    }
    lease
        .record
        .evidence
        .insert("product_id".into(), json!(product_id));
    lease.checkpoint("approving_product")?;
    if let Err(error) = admin.approve(product_id).await {
        if !admin.reviewed(product_id, &sku).await? {
            return Err(error);
        }
        lease.recovered("product_approval");
    }
    lease.checkpoint("publishing_product")?;
    let publication = admin.publish(product_id).await;
    let product = admin.product(product_id, &sku, INITIAL_STOCK).await?;
    if publication.is_err() {
        lease.recovered("product_publication");
    }
    lease.record.evidence.extend([
        ("sku_id".into(), json!(product.sku_id)),
        ("category_id".into(), json!(product.category_id)),
    ]);
    lease.checkpoint("product_published")?;
    let checkout = storefront::buy(
        config,
        lease,
        product.id,
        product.sku_id,
        product.category_id,
        &sku,
        &name,
    )
    .await?;
    lease.record.evidence.extend([
        ("order_id".into(), json!(checkout.order_id)),
        ("order_sn".into(), json!(checkout.order_sn)),
        ("customer_username".into(), json!(checkout.username)),
        ("address_detail".into(), json!(checkout.address_detail)),
    ]);
    lease.checkpoint("payment_readback")?;
    let paid = admin.order(checkout.order_id).await?;
    let before = summarize(&lease.record, &paid)?;
    if before["status"] != 1
        || before["pay_type"] != 1
        || before["pay_amount_cents"] != UNIT_CENTS * QUANTITY
        || before["payment_time"].is_null()
    {
        return Err("paid order was not ready for shipment".into());
    }
    lease.checkpoint("shipping")?;
    let shipment = admin.ship(checkout.order_id, &tracking).await;
    let shipped = summarize(&lease.record, &admin.order(checkout.order_id).await?)?;
    if shipped["status"] != 2
        || shipped["delivery_sn"] != tracking
        || shipped["delivery_company"] != CARRIER
        || shipped["delivery_time"].is_null()
    {
        return Err("shipment status or explicit delivery fields did not read back".into());
    }
    if shipment.is_err() {
        lease.recovered("shipment");
    }
    lease.checkpoint("shipment_readback")?;
    let received = checkout.confirm_receive(lease).await?;
    let portal_lines = received["orderItemList"]
        .as_array()
        .ok_or("missing storefront order lines after receipt")?;
    let [portal_line] = portal_lines.as_slice() else {
        return Err("expected one storefront order line after receipt".into());
    };
    if number(&portal_line["productSkuId"]) != Some(product.sku_id)
        || portal_line["productSkuCode"] != sku
        || cents(&portal_line["realAmount"]) != Some(UNIT_CENTS)
    {
        return Err("storefront receipt SKU or effective unit price did not match".into());
    }
    lease.checkpoint("final_readback")?;
    let final_order = admin.order(checkout.order_id).await?;
    let mut receipt = summarize(&lease.record, &final_order)?;
    receipt["stock_after"] = stock_after(&admin, &lease.record).await?;
    if !confirmed(&lease.record, &receipt) {
        return Err(
            "completed order did not satisfy the expected synthetic business fields".into(),
        );
    }
    receipt["elapsed_ms"] = json!(started.elapsed().as_millis() as u64);
    receipt["recovered_responses"] = json!(lease.record.recovered_responses);
    Ok(receipt)
}

pub async fn read_order(config: &Config, record: &Record) -> Result<Option<Value>, String> {
    observe(config, &mut record.clone()).await
}

pub async fn observe(config: &Config, record: &mut Record) -> Result<Option<Value>, String> {
    let portal = storefront::observe_order(config, record).await?;
    let admin = Admin::login(config).await?;
    let Some(portal) = portal else {
        if !record.evidence.contains_key("product_id")
            && let (Ok(name), Ok(sku)) = (evidence_string(record, "product_name"), evidence_string(record, "sku"))
            && let Ok((product_id, category_id)) = admin.find_product(name, sku).await
        {
            record.evidence.insert("product_id".into(), json!(product_id));
            record.evidence.insert("category_id".into(), json!(category_id));
        }
        return Ok(None);
    };
    let order_id = number(&portal["id"]).filter(|id| *id > 0).ok_or("invalid reconciled order ID")?;
    record.evidence.insert("order_id".into(), json!(order_id));
    record.evidence.insert("order_sn".into(), portal["orderSn"].clone());
    let detail = admin.order(order_id).await?;
    let mut receipt = summarize(record, &detail)?;
    if receipt["status"] != portal["status"] || receipt["confirm_status"] != portal["confirmStatus"] {
        return Err("business status differs between independent Mall views".into());
    }
    record.evidence.insert("observed_order_status".into(), receipt["status"].clone());
    if receipt["status"] == 3 {
        receipt["stock_after"] = stock_after(&admin, record).await?;
    }
    receipt["recovered_responses"] = json!(record.recovered_responses);
    Ok(Some(receipt))
}

async fn stock_after(admin: &Admin, record: &Record) -> Result<Value, String> {
    let product_id = evidence_number(record, "product_id")?;
    let sku = evidence_string(record, "sku")?;
    admin
        .product(product_id, sku, INITIAL_STOCK - QUANTITY)
        .await?;
    Ok(json!(INITIAL_STOCK - QUANTITY))
}

fn summarize(record: &Record, detail: &Value) -> Result<Value, String> {
    let order_id = evidence_number(record, "order_id")?;
    let order_sn = evidence_string(record, "order_sn")?;
    let username = evidence_string(record, "customer_username")?;
    let sku = evidence_string(record, "sku")?;
    let product_id = evidence_number(record, "product_id")?;
    let sku_id = evidence_number(record, "sku_id")?;
    if number(&detail["id"]) != Some(order_id)
        || detail["orderSn"] != order_sn
        || detail["memberUsername"] != username
        || detail["receiverDetailAddress"] != evidence_string(record, "address_detail")?
    {
        return Err("local order did not match its exact owner, address, and run identity".into());
    }
    let lines = detail["orderItemList"]
        .as_array()
        .ok_or("order lines unavailable")?;
    let [line] = lines.as_slice() else {
        return Err("expected one synthetic order line".into());
    };
    // The upstream admin projection does not include SKU ID, SKU code, or realAmount.
    // The authenticated storefront response supplies these fields for the same order.
    if number(&line["productId"]) != Some(product_id)
        || line["productSn"] != sku
        || number(&line["productQuantity"]) != Some(QUANTITY)
        || cents(&line["productPrice"]) != Some(UNIT_CENTS)
    {
        return Err("admin order line failed product, price, or quantity verification".into());
    }
    let history = detail["historyList"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut shipping_events = history.iter().filter(|event| event["orderStatus"] == 2);
    let shipment_history = shipping_events.next().filter(|_| shipping_events.next().is_none());
    Ok(json!({
        "run_id":record.run_id,
        "product_id":product_id, "product_name":evidence_string(record, "product_name")?,
        "sku_id":sku_id, "sku":sku, "product_sn":sku,
        "category_id":evidence_number(record, "category_id")?, "category":CATEGORY,
        "member_id":detail["memberId"], "customer_username":username,
        "cart_id":record.evidence.get("cart_id"), "address_detail":evidence_string(record,"address_detail")?,
        "order_id":order_id, "order_sn":order_sn, "quantity":QUANTITY,
        "unit_price":"19.90", "unit_price_cents":UNIT_CENTS,
        "pay_amount":cents(&detail["payAmount"]).map(money), "pay_amount_cents":cents(&detail["payAmount"]),
        "total_amount_cents":cents(&detail["totalAmount"]),
        "status":detail["status"], "confirm_status":detail["confirmStatus"],
        "pay_type":detail["payType"], "payment_mode":"local-simulation",
        "delivery_company":detail["deliveryCompany"], "delivery_sn":detail["deliverySn"],
        "create_time":detail["createTime"], "payment_time":detail["paymentTime"],
        "delivery_time":detail["deliveryTime"], "receive_time":detail["receiveTime"],
        "shipment_event_time":shipment_history.map(|event| &event["createTime"]),
        "stock_initial":INITIAL_STOCK
    }))
}

fn money(amount: i64) -> String {
    format!("{}.{:02}", amount / 100, amount % 100)
}

fn evidence_number(record: &Record, key: &str) -> Result<i64, String> {
    record
        .evidence
        .get(key)
        .and_then(number)
        .filter(|id| *id > 0)
        .ok_or_else(|| format!("operation is missing {key}"))
}

fn evidence_string<'a>(record: &'a Record, key: &str) -> Result<&'a str, String> {
    record
        .evidence
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| format!("operation is missing {key}"))
}

pub fn confirmed(record: &Record, receipt: &Value) -> bool {
    receipt["status"] == 3
        && receipt["confirm_status"] == 1
        && receipt["pay_type"] == 1
        && receipt["pay_amount_cents"] == UNIT_CENTS * QUANTITY
        && receipt["total_amount_cents"] == UNIT_CENTS * QUANTITY
        && receipt["delivery_company"] == CARRIER
        && record.evidence.get("delivery_sn") == Some(&receipt["delivery_sn"])
        && receipt["stock_after"] == INITIAL_STOCK - QUANTITY
        && observed_chronology(receipt)
}

fn observed_chronology(receipt: &Value) -> bool {
    let stamps = ["create_time", "payment_time", "shipment_event_time", "delivery_time", "receive_time"]
        .map(|key| field(receipt, key).ok().and_then(|value| DateTime::parse_from_rfc3339(value).ok())
            .map(|value| value.timestamp()));
    let [Some(created), Some(paid), Some(event), Some(dated), Some(received)] = stamps else {
        return false;
    };
    // Mall's application writes the shipment history on the application clock,
    // while its SQL dispatch update uses NOW() with one-second field precision.
    // Keep the persisted event in the ordered sequence and cross-check the
    // separately sourced dispatch date within one tick of that event.
    created <= paid && paid <= event && event <= received && dated.abs_diff(event) <= 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_tied_order_clocks_and_one_dispatch_tick() {
        let mut receipt = json!({
            "create_time": "2026-12-12T05:16:13.000+00:00",
            "payment_time": "2026-12-12T13:16:13+08:00",
            "shipment_event_time": "2026-12-12T05:16:13.000+00:00",
            "delivery_time": "2026-12-12T05:16:12.000+00:00",
            "receive_time": "2026-12-12T13:16:13+08:00",
        });
        assert!(observed_chronology(&receipt));
        receipt["delivery_time"] = json!("2026-12-12T05:16:11.000+00:00");
        assert!(!observed_chronology(&receipt));
        receipt["delivery_time"] = json!("2026-12-12T05:16:12.000+00:00");
        receipt["shipment_event_time"] = json!("2026-12-12T05:16:12.000+00:00");
        assert!(!observed_chronology(&receipt));
    }
}
