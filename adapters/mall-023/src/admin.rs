use crate::client::{Config, Session};
use serde_json::{Value, json};
use url::Url;

pub const UNIT_CENTS: i64 = 1990;
pub const QUANTITY: i64 = 2;
pub const INITIAL_STOCK: i64 = 50;
pub const CARRIER: &str = "顺丰快递";
pub const CATEGORY: &str = "T恤";

pub struct Admin {
    session: Session,
    image: String,
}

#[derive(Debug)]
pub struct Product {
    pub id: i64,
    pub sku_id: i64,
    pub category_id: i64,
    pub stock: i64,
    pub locked: i64,
}

impl Admin {
    pub async fn login(cfg: &Config) -> Result<Self, String> {
        let mut session = Session::local(&cfg.admin_base)?;
        let credentials = json!({"username":cfg.admin_username,"password":cfg.admin_password});
        let result = data(
            "admin login",
            session
                .post_json("admin login", "admin/login", &[], &credentials)
                .await?,
        )?;
        let token = field(&result, "token")?;
        let prefix = field(&result, "tokenHead")?;
        session.authenticate(format!("{prefix}{token}"));
        let image = Url::parse(&cfg.admin_base)
            .map_err(|_| "invalid local admin base URL")?
            .join("/lab-product.png")
            .map_err(|_| "invalid local fixture image URL")?
            .to_string();
        Ok(Self { session, image })
    }

    async fn get(
        &self,
        action: &str,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<Value, String> {
        data(action, self.session.get(action, path, query).await?)
    }

    async fn form(&self, action: &str, path: &str, args: &[(&str, String)]) -> Result<(), String> {
        let response = data(action, self.session.post_form(action, path, args).await?)?;
        positive_count(action, &response)
    }

    pub async fn create(&self, name: &str, sku: &str) -> Result<(i64, bool), String> {
        let categories = self
            .get(
                "list category options",
                "productCategory/list/withChildren",
                &[],
            )
            .await?;
        let parents = categories.as_array().ok_or("invalid category list")?;
        let category = unique(
            parents
                .iter()
                .filter_map(|row| row["children"].as_array())
                .flatten(),
            "name",
            CATEGORY,
        )?;
        let category_id = required_id(category, "id")?;
        let brands = self
            .get("list synthetic brand options", "brand/listAll", &[])
            .await?;
        let brand = unique(
            brands.as_array().ok_or("invalid brand list")?.iter(),
            "name",
            "测试品牌",
        )?;
        let brand_id = required_id(brand, "id")?;
        let price = 19.90;
        let item = json!({
            "name":name, "productSn":sku, "brandId":brand_id, "brandName":"测试品牌",
            "productCategoryId":category_id, "productCategoryName":CATEGORY,
            "productAttributeCategoryId":1, "price":price, "originalPrice":price,
            "stock":INITIAL_STOCK, "lowStock":0, "unit":"件", "weight":0,
            "description":"AgentOS 合成电商验收商品", "subTitle":"仅供独立实验使用",
            "pic":self.image, "publishStatus":0, "verifyStatus":0, "deleteStatus":0,
            "previewStatus":0, "newStatus":0, "recommandStatus":0, "promotionType":0,
            "giftGrowth":0, "giftPoint":0, "usePointLimit":0, "sort":0, "sale":0,
            "skuStockList":[{
                "skuCode":sku,"price":price,"stock":INITIAL_STOCK,"lowStock":0,"lockStock":0,"sale":0,
                "spData":"[{\"key\":\"颜色\",\"value\":\"测试蓝\"},{\"key\":\"尺码\",\"value\":\"M\"}]"
            }],
            "productLadderList":[], "productFullReductionList":[], "memberPriceList":[],
            "productAttributeValueList":[], "subjectProductRelationList":[], "prefrenceAreaProductRelationList":[]
        });
        let action = "create product";
        let written = self
            .session
            .post_json(action, "product/create", &[], &item)
            .await
            .and_then(|reply| data(action, reply))
            .and_then(|count| positive_count(action, &count));
        let row = self.find_product(name, sku).await;
        match (written, row) {
            (Ok(()), Ok((id, cat))) if cat == category_id => Ok((id, false)),
            (Err(_), Ok((id, cat))) if cat == category_id => Ok((id, true)),
            (Err(error), _) | (_, Err(error)) => Err(error),
            _ => Err("new product did not match the assigned category".into()),
        }
    }

    pub async fn find_product(&self, name: &str, sku: &str) -> Result<(i64, i64), String> {
        let choices = self
            .get(
                "locate new product",
                "product/list",
                &[
                    ("productSn", sku.to_owned()),
                    ("pageNum", "1".into()),
                    ("pageSize", "30".into()),
                ],
            )
            .await?;
        let row = unique(
            choices["list"]
                .as_array()
                .ok_or("invalid product results")?
                .iter(),
            "productSn",
            sku,
        )?;
        if row["name"] != name {
            return Err("new product does not match its exact synthetic identity".into());
        }
        Ok((
            required_id(row, "id")?,
            required_id(row, "productCategoryId")?,
        ))
    }

    pub async fn approve(&self, product_id: i64) -> Result<(), String> {
        self.form(
            "approve product",
            "product/update/verifyStatus",
            &[
                ("ids", product_id.to_string()),
                ("verifyStatus", "1".into()),
                ("detail", "AgentOS 合成试点审核".into()),
            ],
        )
        .await
    }

    pub async fn reviewed(&self, product_id: i64, sku: &str) -> Result<bool, String> {
        let detail = self
            .get(
                "read audited product",
                &format!("product/updateInfo/{product_id}"),
                &[],
            )
            .await?;
        Ok(number(&detail["id"]) == Some(product_id)
            && detail["productSn"] == sku
            && number(&detail["verifyStatus"]) == Some(1))
    }

    pub async fn publish(&self, product_id: i64) -> Result<(), String> {
        self.form(
            "publish product",
            "product/update/publishStatus",
            &[
                ("ids", product_id.to_string()),
                ("publishStatus", "1".into()),
            ],
        )
        .await
    }

    pub async fn inventory(&self, product_id: i64, sku: &str) -> Result<Product, String> {
        let detail = self
            .get(
                "read product and SKU",
                &format!("product/updateInfo/{product_id}"),
                &[],
            )
            .await?;
        let row = unique(
            detail["skuStockList"]
                .as_array()
                .ok_or("missing SKU stock rows")?
                .iter(),
            "skuCode",
            sku,
        )?;
        if number(&detail["id"]) != Some(product_id)
            || detail["productSn"] != sku
            || detail["verifyStatus"] != 1
            || detail["publishStatus"] != 1
            || cents(&row["price"]) != Some(UNIT_CENTS)
            || cents(&detail["price"]) != Some(UNIT_CENTS)
        {
            return Err(
                "product review, publication, stock, or price did not match the run".into(),
            );
        }
        // updateInfo exposes sku_stock but omits sku_lock_stock at the pinned
        // version. The official SKU listing returns both fields via its mapper.
        let inventory = self
            .get(
                "read official SKU inventory",
                &format!("sku/{product_id}"),
                &[("keyword", sku.to_owned())],
            )
            .await?;
        let exact = unique(
            inventory
                .as_array()
                .ok_or("missing official SKU stock rows")?
                .iter(),
            "skuCode",
            sku,
        )?;
        let sku_id = required_id(row, "id")?;
        let stock = number(&exact["stock"])
            .filter(|value| *value >= 0)
            .ok_or("SKU stock is missing or invalid")?;
        if number(&exact["id"]) != Some(sku_id)
            || number(&exact["productId"]) != Some(product_id)
            || cents(&exact["price"]) != Some(UNIT_CENTS)
            || number(&row["stock"]) != Some(stock)
        {
            return Err("official SKU inventory does not match the product projection".into());
        }
        Ok(Product {
            id: product_id,
            sku_id,
            category_id: required_id(&detail, "productCategoryId")?,
            stock,
            locked: number(&exact["lockStock"])
                .filter(|value| *value >= 0)
                .ok_or("SKU locked stock is missing or invalid")?,
        })
    }
    pub async fn product(
        &self,
        product_id: i64,
        sku: &str,
        expected_stock: i64,
    ) -> Result<Product, String> {
        let product = self.inventory(product_id, sku).await?;
        if product.stock != expected_stock || product.locked != 0 {
            return Err("product stock or lock count did not match the completed stage".into());
        }
        Ok(product)
    }

    pub async fn order(&self, id: i64) -> Result<Value, String> {
        let detail = self
            .get("read order detail", &format!("order/{id}"), &[])
            .await?;
        if number(&detail["id"]) != Some(id) {
            return Err("Mall returned the wrong order".into());
        }
        Ok(detail)
    }

    pub async fn ship(&self, id: i64, tracking: &str) -> Result<(), String> {
        let request = json!([{"orderId":id,"deliveryCompany":CARRIER,"deliverySn":tracking}]);
        let result = data(
            "ship synthetic order",
            self.session
                .post_json(
                    "ship synthetic order",
                    "order/update/delivery",
                    &[],
                    &request,
                )
                .await?,
        )?;
        positive_count("ship synthetic order", &result)
    }
}

pub fn data(action: &str, reply: Value) -> Result<Value, String> {
    if reply["code"] == 200 {
        return Ok(reply["data"].clone());
    }
    let code = number(&reply["code"])
        .map(|code| code.to_string())
        .unwrap_or_else(|| "unknown".into());
    Err(format!("{action}: Mall code {code}"))
}

fn positive_count(action: &str, value: &Value) -> Result<(), String> {
    if number(value).is_some_and(|count| count > 0) {
        Ok(())
    } else {
        Err(format!("{action}: Mall confirmed no changed rows"))
    }
}

fn unique<'a>(
    rows: impl IntoIterator<Item = &'a Value>,
    key: &str,
    expected: &str,
) -> Result<&'a Value, String> {
    let mut matched = rows.into_iter().filter(|row| row[key] == expected);
    let first = matched
        .next()
        .ok_or_else(|| format!("required Mall field {key} was not found"))?;
    if matched.next().is_some() {
        return Err(format!("Mall field {key} was not unique"));
    }
    Ok(first)
}

pub fn number(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| value.as_str()?.parse().ok())
}

pub fn cents(value: &Value) -> Option<i64> {
    let amount = value.as_f64().or_else(|| value.as_str()?.parse().ok())? * 100.0;
    (amount.is_finite() && amount >= 0.0 && (amount - amount.round()).abs() < 0.0001)
        .then_some(amount.round() as i64)
}

pub fn required_id(value: &Value, key: &str) -> Result<i64, String> {
    number(&value[key])
        .filter(|id| *id > 0)
        .ok_or_else(|| format!("invalid Mall {key}"))
}

pub fn field<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value[key]
        .as_str()
        .filter(|text| !text.is_empty())
        .ok_or_else(|| format!("missing Mall {key}"))
}
