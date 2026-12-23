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
            && let (Ok(name), Ok(sku)) = (
                evidence_string(record, "product_name"),
                evidence_string(record, "sku"),
            )
            && let Ok((product_id, category_id)) = admin.find_product(name, sku).await
        {
            record
                .evidence
                .insert("product_id".into(), json!(product_id));
            record
                .evidence
                .insert("category_id".into(), json!(category_id));
        }
        return Ok(None);
    };
    let order_id = number(&portal["id"])
        .filter(|id| *id > 0)
        .ok_or("invalid reconciled order ID")?;
    record.evidence.insert("order_id".into(), json!(order_id));
    record
        .evidence
        .insert("order_sn".into(), portal["orderSn"].clone());
    let detail = admin.order(order_id).await?;
    let mut receipt = summarize(record, &detail)?;
    if receipt["status"] != portal["status"] || receipt["confirm_status"] != portal["confirmStatus"]
    {
        return Err("business status differs between independent Mall views".into());
    }
    if receipt["pay_type"] != portal["payType"] {
        return Err("payment type differs between independent Mall views".into());
    }
    record
        .evidence
        .insert("observed_order_status".into(), receipt["status"].clone());
    if receipt["status"] == 3 {
        receipt["stock_after"] = stock_after(&admin, record).await?;
    } else if receipt["status"] == 0 || receipt["status"] == 4 {
        if !blank(&portal["paymentTime"])
            || !blank(&portal["deliveryTime"])
            || !blank(&portal["receiveTime"])
            || !blank(&portal["deliverySn"])
            || !blank(&portal["deliveryCompany"])
        {
            return Err(
                "storefront order is marked unpaid/closed but has payment or fulfillment evidence"
                    .into(),
            );
        }
        let product = admin
            .inventory(
                evidence_number(record, "product_id")?,
                evidence_string(record, "sku")?,
            )
            .await?;
        if product.sku_id != evidence_number(record, "sku_id")? {
            return Err("inventory does not match the exact journal SKU".into());
        }
        receipt["stock_observed"] = json!(product.stock);
        receipt["lock_stock_observed"] = json!(product.locked);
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
    let shipment_history = shipping_events
        .next()
        .filter(|_| shipping_events.next().is_none());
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
        "shipment_event_count":history.iter().filter(|event| event["orderStatus"] == 2).count(),
        "history_statuses":history.iter().map(|event| &event["orderStatus"]).collect::<Vec<_>>(),
        "timestamp_sources":{"create_time":"mall_persisted_order","payment_time":"mall_java",
            "delivery_time":"mysql_now","receive_time":"mall_java","shipment_event_time":"mall_java"},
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

fn blank(value: &Value) -> bool {
    value.is_null() || value.as_str().is_some_and(|text| text.trim().is_empty())
}

/// A locally held lease excludes AgentOS duplicates. It cannot serialize Mall's
/// payment, delayed cancellation, and manual actions. This function only classifies.
pub fn manual_recovery(receipt: &Value) -> Option<Value> {
    let status = number(&receipt["status"])?;
    if !matches!(status, 0 | 4)
        || number(&receipt["confirm_status"]) != Some(0)
        || number(&receipt["pay_type"]) != Some(0)
        || number(&receipt["pay_amount_cents"]) != Some(UNIT_CENTS * QUANTITY)
        || number(&receipt["total_amount_cents"]) != Some(UNIT_CENTS * QUANTITY)
        || number(&receipt["stock_observed"]) != Some(INITIAL_STOCK)
        || number(&receipt["shipment_event_count"]) != Some(0)
        || receipt["history_statuses"]
            .as_array()?
            .iter()
            .any(|entry| !matches!(number(entry), Some(0 | 4)))
        || ![
            "payment_time",
            "delivery_time",
            "receive_time",
            "delivery_sn",
            "delivery_company",
        ]
        .iter()
        .all(|name| receipt.get(name).is_some_and(blank))
    {
        return None;
    }
    let (disposition, steps) = match (status, number(&receipt["lock_stock_observed"])) {
        (0, Some(QUANTITY)) => (
            "unpaid_locked_stock",
            vec![
                "在 Mall 后台「订单管理 → 订单列表」用回执订单号核对会员、商品和待付款状态。后台关闭订单只会改状态和流水。",
                "由业务负责人确认没有并行付款、发货或超时取消任务。若无法排除竞争，保留待处理并联系商城维护方。",
                "使用该订单原会员在 H5「我的订单 → 订单详情」核对同一订单号。经业务负责人批准后仅操作一次「取消订单」。应答不清楚时转为只读核对。",
                "在只读验收中再次核对同一订单已关闭、SKU 实物库存不变、锁库存归零、无支付和发货，并保留验收回执。",
            ],
        ),
        (4, Some(0)) => (
            "closed_lock_release_observed",
            vec![
                "应用只读回查已观察到同一订单已关闭且锁库存归零。用独立数据库只读快照确认库存、支付和发货状态，再由业务负责人归档。",
            ],
        ),
        (4, Some(QUANTITY)) => (
            "closed_but_stock_still_locked",
            vec![
                "后台状态已关闭，SKU 仍有锁库存。保留该订单和库存读回并交商城维护方处理，勿再次关闭、付款或手工改库。",
            ],
        ),
        _ => return None,
    };
    Some(json!({
        "disposition": disposition,
        "evidence_source": ["mall_authenticated_storefront", "mall_admin_order", "mall_admin_sku"],
        "latest_order":receipt,
        "authorization_required":true,
        "business_write_performed":false,
        "steps_zh":steps,
    }))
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
    let stamps = [
        "create_time",
        "payment_time",
        "shipment_event_time",
        "delivery_time",
        "receive_time",
    ]
    .map(|key| {
        field(receipt, key)
            .ok()
            .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
            .map(|value| value.timestamp())
    });
    let [
        Some(created),
        Some(paid),
        Some(event),
        Some(dated),
        Some(received),
    ] = stamps
    else {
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

    #[test]
    fn manual_recovery_requires_exact_unpaid_lock_and_no_fulfillment() {
        let mut order = json!({
            "status":0, "confirm_status":0, "pay_type":0, "pay_amount_cents":3980,
            "total_amount_cents":3980, "stock_observed":50, "lock_stock_observed":2,
            "shipment_event_count":0, "history_statuses":[], "payment_time":null,
            "delivery_time":null, "receive_time":null, "delivery_sn":null, "delivery_company":null,
        });
        assert_eq!(
            manual_recovery(&order).unwrap()["disposition"],
            "unpaid_locked_stock"
        );
        for (name, contradictory) in [
            ("status", json!(1)),
            ("stock_observed", json!(48)),
            ("lock_stock_observed", json!(0)),
            ("pay_type", json!(1)),
            ("history_statuses", json!([2])),
            ("shipment_event_count", json!(1)),
            ("payment_time", json!("2026-12-12T09:00:00+08:00")),
        ] {
            let mut invalid = order.clone();
            invalid[name] = contradictory;
            assert!(manual_recovery(&invalid).is_none(), "{name}");
        }
        order["status"] = json!(4);
        assert_eq!(
            manual_recovery(&order).unwrap()["disposition"],
            "closed_but_stock_still_locked"
        );
        order["lock_stock_observed"] = json!(0);
        assert_eq!(
            manual_recovery(&order).unwrap()["disposition"],
            "closed_lock_release_observed"
        );
    }
}
