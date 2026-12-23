//! Local storefront workflow for one synthetic customer and one checked order.
use crate::{
    client::{Config, Session},
    journal::{Lease, Record},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const QUANTITY: i64 = 2;
const LOCAL_SIMULATION_PAY_TYPE: i64 = 1;

pub struct Checkout {
    pub order_id: i64,
    pub order_sn: String,
    pub username: String,
    pub address_detail: String,
    session: Session,
    member_id: i64,
    pay_amount_cents: i64,
}

impl Checkout {
    async fn detail(&self, operation: &str) -> Result<Value, String> {
        let route = format!("order/detail/{}", self.order_id);
        let order = data(self.session.get(operation, &route, &[]).await?, operation)?;
        if number(&order["id"]) != Some(self.order_id)
            || order["orderSn"].as_str() != Some(self.order_sn.as_str())
            || number(&order["memberId"]) != Some(self.member_id)
            || order["memberUsername"].as_str() != Some(self.username.as_str())
            || order["receiverDetailAddress"].as_str() != Some(self.address_detail.as_str())
            || amount(&order["payAmount"]) != Some(self.pay_amount_cents)
        {
            return Err(format!(
                "{operation}: order ownership or amount readback did not match"
            ));
        }
        Ok(order)
    }

    pub async fn confirm_receive(&self, lease: &mut Lease) -> Result<Value, String> {
        let shipped = self.detail("read shipment before receipt").await?;
        if number(&shipped["status"]) != Some(2)
            || number(&shipped["confirmStatus"]) != Some(0)
            || !present_text(&shipped["deliveryCompany"])
            || !present_text(&shipped["deliverySn"])
        {
            return Err("shipment must be present on the synthetic customer's order".into());
        }
        lease.checkpoint("confirming_receipt")?;
        let confirmation = self
            .session
            .post_form(
                "confirm receipt",
                "order/confirmReceiveOrder",
                &[("orderId", self.order_id.to_string())],
            )
            .await
            .and_then(|reply| data(reply, "confirm receipt"));
        let received = self.detail("read order after receipt").await?;
        if number(&received["status"]) != Some(3)
            || number(&received["confirmStatus"]) != Some(1)
            || received["receiveTime"].is_null()
        {
            return Err("receipt confirmation did not read back as completed".into());
        }
        if confirmation.is_err() {
            lease.recovered("receipt");
        }
        lease
            .record
            .evidence
            .insert("confirm_status".into(), json!(1));
        lease
            .record
            .evidence
            .insert("order_status".into(), json!(3));
        lease
            .record
            .evidence
            .insert("receive_time".into(), received["receiveTime"].clone());
        lease.checkpoint("receipt_confirmed")?;
        Ok(received)
    }
}

pub async fn buy(
    cfg: &Config,
    lease: &mut Lease,
    product_id: i64,
    sku_id: i64,
    category_id: i64,
    sku: &str,
    product_name: &str,
) -> Result<Checkout, String> {
    let mut session = Session::local(&cfg.store_base)?;
    let product_route = format!("product/detail/{product_id}");
    let product_detail = data(
        session
            .get("read storefront product", &product_route, &[])
            .await?,
        "read storefront product",
    )?;
    let product = &product_detail["product"];
    if number(&product["id"]) != Some(product_id)
        || number(&product["productCategoryId"]) != Some(category_id)
        || number(&product["publishStatus"]) != Some(1)
        || product["name"].as_str() != Some(product_name)
    {
        return Err("published storefront product did not match the synthetic product".into());
    }
    let stock = product_detail["skuStockList"]
        .as_array()
        .and_then(|stocks| {
            stocks.iter().find(|item| {
                number(&item["id"]) == Some(sku_id) && item["skuCode"].as_str() == Some(sku)
            })
        })
        .ok_or("synthetic SKU was not visible in the storefront product")?;
    let unit_price = amount(&product["price"])
        .filter(|price| *price > 0)
        .ok_or("synthetic product price is invalid")?;
    let expected_total = unit_price
        .checked_mul(QUANTITY)
        .ok_or("synthetic amount overflow")?;

    let run = &lease.record.run_id;
    let (username, password, phone) = member_credentials(cfg, &lease.record);
    let address_detail = format!("AgentOS 合成收货点 {run}");
    lease
        .record
        .evidence
        .insert("customer_username".into(), json!(username));
    lease.checkpoint("registering_customer")?;

    let response = data(
        session
            .get(
                "obtain local registration code",
                "sso/getAuthCode",
                &[("telephone", phone.clone())],
            )
            .await?,
        "obtain local registration code",
    )?;
    let code = response
        .as_str()
        .filter(|code| code.len() == 6 && code.bytes().all(|byte| byte.is_ascii_digit()))
        .ok_or("the local registration service did not return a six-digit test code")?;
    let login = [("username", username.clone()), ("password", password)];
    data(
        session
            .post_form(
                "register synthetic customer",
                "sso/register",
                &[
                    login[0].clone(),
                    login[1].clone(),
                    ("telephone", phone.clone()),
                    ("authCode", code.into()),
                ],
            )
            .await?,
        "register synthetic customer",
    )?;
    let member_id = login_member(&mut session, &login).await?;
    lease
        .record
        .evidence
        .insert("member_id".into(), json!(member_id));
    lease
        .record
        .evidence
        .insert("address_detail".into(), json!(address_detail));
    lease.checkpoint("creating_address")?;
    data(
        session
            .post_json(
                "save synthetic address",
                "member/address/add",
                &[],
                &json!({
                    "name": "AgentOS 合成收件人", "phoneNumber": phone, "postCode": "100000",
                    "province": "北京市", "city": "北京市", "region": "海淀区",
                    "detailAddress": address_detail, "defaultStatus": 1,
                }),
            )
            .await?,
        "save synthetic address",
    )?;
    let addresses = data(
        session
            .get("read synthetic address", "member/address/list", &[])
            .await?,
        "read synthetic address",
    )?;
    let address = only_row(&addresses, "customer address")?;
    let address_id = positive(&address["id"]).ok_or("synthetic address identifier is missing")?;
    if address["detailAddress"].as_str() != Some(address_detail.as_str())
        || number(&address["defaultStatus"]) != Some(1)
    {
        return Err("synthetic address did not read back as the default".into());
    }

    lease
        .record
        .evidence
        .insert("address_id".into(), json!(address_id));
    lease.checkpoint("adding_cart_item")?;
    let cart_write = session
        .post_json(
            "add synthetic SKU to cart",
            "cart/add",
            &[],
            &json!({
                "productId": product_id, "productSkuId": sku_id, "productSkuCode": sku,
                "productCategoryId": category_id, "productName": product_name,
                "productSn": product["productSn"], "productBrand": product["brandName"],
                "productPic": product["pic"], "productSubTitle": product["subTitle"],
                "productAttr": stock["spData"], "price": product["price"], "quantity": 1,
            }),
        )
        .await
        .and_then(|reply| data(reply, "add synthetic SKU to cart"));
    let cart = data(
        session.get("read cart item", "cart/list", &[]).await?,
        "read cart item",
    )?;
    let item = only_row(&cart, "cart item")?;
    if number(&item["productId"]) != Some(product_id)
        || number(&item["productSkuId"]) != Some(sku_id)
        || number(&item["quantity"]) != Some(1)
        || amount(&item["price"]) != Some(unit_price)
    {
        return Err("new cart item did not match the selected SKU, quantity or price".into());
    }
    if cart_write.is_err() {
        lease.recovered("cart_add");
    }
    let cart_id = positive(&item["id"]).ok_or("cart item identifier is missing")?;
    lease
        .record
        .evidence
        .insert("cart_id".into(), json!(cart_id));
    lease.checkpoint("updating_cart_quantity")?;
    // The pinned storefront exposes this quantity change as GET.
    data(
        session
            .get(
                "update cart quantity",
                "cart/update/quantity",
                &[
                    ("id", cart_id.to_string()),
                    ("quantity", QUANTITY.to_string()),
                ],
            )
            .await?,
        "update cart quantity",
    )?;

    let quote = data(
        session
            .post_json(
                "quote cart and verify amount",
                "order/generateConfirmOrder",
                &[],
                &[cart_id],
            )
            .await?,
        "quote cart and verify amount",
    )?;
    let quoted = only_row(&quote["cartPromotionItemList"], "checkout quote item")?;
    if number(&quoted["id"]) != Some(cart_id)
        || number(&quoted["productSkuId"]) != Some(sku_id)
        || number(&quoted["quantity"]) != Some(QUANTITY)
        || amount(&quoted["price"]) != Some(unit_price)
        || amount(&quote["calcAmount"]["payAmount"]) != Some(expected_total)
    {
        return Err("checkout quantity or price did not match the synthetic test case".into());
    }
    lease
        .record
        .evidence
        .insert("quantity".into(), json!(QUANTITY));
    lease
        .record
        .evidence
        .insert("unit_price_cents".into(), json!(unit_price));
    lease
        .record
        .evidence
        .insert("pay_amount_cents".into(), json!(expected_total));
    lease.checkpoint("creating_order")?;

    let placed = session
        .post_json(
            "place synthetic order",
            "order/generateOrder",
            &[],
            &json!({
                "memberReceiveAddressId": address_id, "cartIds": [cart_id], "payType": 0,
            }),
        )
        .await
        .and_then(|reply| data(reply, "place synthetic order"))
        .and_then(|reply| order_identity(&reply["order"]));
    let (order_id, order_sn) = match placed {
        Ok(pair) => pair,
        Err(_) => {
            let pair = unique_owner_order(&session).await?;
            lease.recovered("order_create");
            pair
        }
    };

    let checkout = Checkout {
        order_id,
        order_sn,
        username,
        address_detail,
        session,
        member_id,
        pay_amount_cents: expected_total,
    };
    let order = checkout
        .detail("read unpaid order before local simulation")
        .await?;
    let order_item = only_row(&order["orderItemList"], "synthetic order item")?;
    if number(&order["status"]) != Some(0)
        || number(&order["payType"]) != Some(0)
        || number(&order_item["productId"]) != Some(product_id)
        || number(&order_item["productSkuId"]) != Some(sku_id)
        || order_item["productSkuCode"] != sku
        || number(&order_item["productQuantity"]) != Some(QUANTITY)
        || amount(&order_item["productPrice"]) != Some(unit_price)
    {
        return Err("the unpaid order did not match the checked cart".into());
    }
    lease
        .record
        .evidence
        .insert("order_id".into(), json!(order_id));
    lease
        .record
        .evidence
        .insert("order_sn".into(), json!(checkout.order_sn));
    lease.checkpoint("order_created")?;
    lease
        .record
        .evidence
        .insert("payment_mode".into(), json!("local_simulation"));
    lease.checkpoint("simulating_payment")?;
    let payment = checkout
        .session
        .post_form(
            "simulate payment in the local lab",
            "order/paySuccess",
            &[
                ("orderId", order_id.to_string()),
                ("payType", LOCAL_SIMULATION_PAY_TYPE.to_string()),
            ],
        )
        .await
        .and_then(|reply| data(reply, "simulate payment in the local lab"));
    let paid = checkout.detail("read paid order").await?;
    if number(&paid["status"]) != Some(1)
        || number(&paid["payType"]) != Some(LOCAL_SIMULATION_PAY_TYPE)
        || paid["paymentTime"].is_null()
    {
        return Err("local simulated payment did not read back as awaiting shipment".into());
    }
    if payment.is_err() {
        lease.recovered("simulated_payment");
    }
    lease
        .record
        .evidence
        .insert("order_status".into(), json!(1));
    lease
        .record
        .evidence
        .insert("pay_type".into(), json!(LOCAL_SIMULATION_PAY_TYPE));
    lease
        .record
        .evidence
        .insert("payment_time".into(), paid["paymentTime"].clone());
    lease.checkpoint("payment_simulated")?;
    Ok(checkout)
}

// Credentials are deterministic per owned synthetic run. Only the identity,
// never the login material, is written to the operation journal.
fn member_credentials(cfg: &Config, record: &Record) -> (String, String, String) {
    let identity = Sha256::digest(format!(
        "agentos-mall-member\0{}\0{}\0{}",
        record.actor, record.run_id, record.idempotency_key
    ));
    let identity_text = hex::encode(identity);
    let password = hex::encode(Sha256::digest(format!(
        "agentos-mall-password\0{}\0{identity_text}",
        cfg.admin_password
    )));
    let suffix =
        u32::from_be_bytes([identity[0], identity[1], identity[2], identity[3]]) % 100_000_000;
    (
        format!("agmall_{}", &identity_text[..13]),
        password[..20].to_owned(),
        format!("199{suffix:08}"),
    )
}

async fn login_member(session: &mut Session, login: &[(&str, String); 2]) -> Result<i64, String> {
    let credentials = data(
        session
            .post_form("sign in synthetic customer", "sso/login", login)
            .await?,
        "sign in synthetic customer",
    )?;
    let token = credentials["token"]
        .as_str()
        .filter(|token| !token.is_empty())
        .ok_or("local customer sign-in did not return an authorization token")?;
    let prefix = credentials["tokenHead"]
        .as_str()
        .ok_or("local customer token prefix is missing")?;
    session.authenticate(format!("{prefix}{token}"));
    let member = data(
        session
            .get("read signed-in customer", "sso/info", &[])
            .await?,
        "read signed-in customer",
    )?;
    if member["username"].as_str() != Some(login[0].1.as_str()) {
        return Err("the authenticated customer was not the synthetic account".into());
    }
    positive(&member["id"]).ok_or("local customer identifier is missing".into())
}

async fn unique_owner_order(session: &Session) -> Result<(i64, String), String> {
    let action = "list synthetic customer's orders for readback";
    let list = data(
        session
            .get(
                action,
                "order/list",
                &[
                    ("status", "-1".into()),
                    ("pageNum", "1".into()),
                    ("pageSize", "2".into()),
                ],
            )
            .await?,
        action,
    )?;
    if number(&list["total"]) != Some(1) {
        return Err(
            "the synthetic customer must own exactly one order to recover an order reply".into(),
        );
    }
    order_identity(only_row(&list["list"], action)?)
}

fn order_identity(order: &Value) -> Result<(i64, String), String> {
    let id = positive(&order["id"]).ok_or("checkout returned no order ID")?;
    let serial = order["orderSn"]
        .as_str()
        .filter(|sn| !sn.is_empty())
        .ok_or("checkout returned no order number")?;
    Ok((id, serial.into()))
}

pub async fn observe_order(cfg: &Config, record: &Record) -> Result<Option<Value>, String> {
    let evidence = &record.evidence;
    let Some(amount) = evidence.get("pay_amount_cents").and_then(positive) else {
        return Ok(None);
    };
    let Some(expected_member) = evidence.get("member_id").and_then(positive) else {
        return Ok(None);
    };
    let address_detail = evidence
        .get("address_detail")
        .and_then(Value::as_str)
        .ok_or("journal does not contain the synthetic address")?
        .to_owned();
    let (username, password, _) = member_credentials(cfg, record);
    if evidence.get("customer_username").and_then(Value::as_str) != Some(username.as_str()) {
        return Err("journal and deterministic synthetic user do not match".into());
    }
    let mut session = Session::local(&cfg.store_base)?;
    let member_id = login_member(
        &mut session,
        &[("username", username.clone()), ("password", password)],
    )
    .await?;
    if member_id != expected_member {
        return Err(
            "reconciliation customer is different from the original checkout customer".into(),
        );
    }
    let (order_id, order_sn) = unique_owner_order(&session).await?;
    if evidence
        .get("order_id")
        .and_then(positive)
        .is_some_and(|id| id != order_id)
        || evidence
            .get("order_sn")
            .and_then(Value::as_str)
            .is_some_and(|sn| sn != order_sn)
    {
        return Err("the uniquely owned storefront order differs from the checkpoint".into());
    }
    let checkout = Checkout {
        order_id,
        order_sn,
        username,
        address_detail,
        session,
        member_id,
        pay_amount_cents: amount,
    };
    let order = checkout
        .detail("reconcile exact synthetic storefront order")
        .await?;
    let line = only_row(&order["orderItemList"], "reconciled order item")?;
    if positive(&line["productId"]) != evidence.get("product_id").and_then(positive)
        || positive(&line["productSkuId"]) != evidence.get("sku_id").and_then(positive)
        || line["productSkuCode"].as_str() != evidence.get("sku").and_then(Value::as_str)
        || positive(&line["productQuantity"]) != Some(QUANTITY)
        || self::amount(&line["realAmount"]) != evidence.get("unit_price_cents").and_then(positive)
    {
        return Err(
            "reconciliation storefront line did not match the recorded SKU, amount, or quantity"
                .into(),
        );
    }
    Ok(Some(order))
}

fn data(reply: Value, operation: &str) -> Result<Value, String> {
    match number(&reply["code"]) {
        Some(200) => {}
        Some(code) => return Err(format!("{operation}: Mall response code {code}")),
        None => return Err(format!("{operation}: invalid Mall application response")),
    }
    Ok(reply.get("data").cloned().unwrap_or(Value::Null))
}

fn number(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| value.as_str()?.parse().ok())
}

fn positive(value: &Value) -> Option<i64> {
    number(value).filter(|value| *value > 0)
}

fn present_text(value: &Value) -> bool {
    value.as_str().is_some_and(|text| !text.trim().is_empty())
}

fn only_row<'a>(value: &'a Value, operation: &str) -> Result<&'a Value, String> {
    match value.as_array().map(Vec::as_slice) {
        Some([row]) => Ok(row),
        _ => Err(format!("{operation}: expected exactly one row")),
    }
}

fn amount(value: &Value) -> Option<i64> {
    let text = if let Some(number) = value.as_number() {
        number.to_string()
    } else {
        value.as_str()?.to_owned()
    };
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let fraction = fraction.trim_end_matches('0');
    let cents = match fraction.len() {
        0 => 0,
        1 => fraction.parse::<i64>().ok()?.checked_mul(10)?,
        2 => fraction.parse::<i64>().ok()?,
        _ => return None,
    };
    whole
        .parse::<i64>()
        .ok()?
        .checked_mul(100)?
        .checked_add(cents)
}
