//! Compile reviewed, successful HTTP observations into the existing Rust adapter.
//! Selection may reference samples and scalar field names, not arbitrary routes.
use super::*;
use std::collections::BTreeSet;
pub fn build(data: &[u8], plan: &V) -> R<V> {
    let trace: V = serde_json::from_slice(data).map_err(|_| "invalid trace")?;
    let digest = hash(data);
    if trace["schema"] != "agentos.observation.v1" || plan["traceSha256"] != digest {
        return Err("expected reviewed trace digest".into());
    }
    let origin = strval(&trace["origin"])?;
    contract::origin(origin)?;
    let actions = array(&trace["actions"])?;
    let mut operations = vec![];
    let mut choices = vec![];
    for row in array(&plan["select"])? {
        let get = |k: &str| {
            row[k]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or("invalid step")
        };
        let step = get("step")?;
        let network = get("network")?;
        let a = actions.get(step).ok_or("step missing")?;
        let n = array(&a["network"])?
            .get(network)
            .ok_or("network event missing")?;
        if a["index"] != step
            || a["ok"] != true
            || a["phase"] != "business"
            || n["phase"] != "business"
            || !matches!(n["status"].as_u64(), Some(200..=299))
        {
            return Err("successful business observations only".into());
        }
        let method = strval(&n["method"])?;
        let path = strval(&n["path"])?;
        if method != strval(&row["method"])?
            || !matches!(method, "GET" | "POST")
            || !contract::safe_path(path)
            || path.contains([':', '{', '}'])
            || path.to_ascii_lowercase().split('/').any(|s| {
                [
                    "login", "auth", "token", "logout", "signin", "register", "session", "reset",
                    "password", "settings", "users",
                ]
                .contains(&s)
            })
        {
            return Err("unresolved, sensitive or unreviewed route".into());
        }
        let write = method != "GET";
        if write && row["allowWrite"] != true {
            return Err("write review required".into());
        }
        let mut params = vec![];
        let mut fields = BTreeSet::<String>::new();
        for k in array(&row["fields"])? {
            let key = strval(k)?;
            let (loc, f) = key.split_once('_').ok_or("parameter location")?;
            if !contract::ident(f) || !fields.insert(key.into()) {
                return Err("bad or duplicate field".into());
            }
            let kind = match loc {
                "query" if array(&n["query"])?.iter().any(|q| q == f) => "string",
                "body" if write && array(&n["fields"])?.iter().any(|q| q == f) => {
                    strval(&n["types"][f])?
                }
                _ => return Err("unobserved field".into()),
            };
            if !matches!(kind, "integer" | "boolean" | "string" | "number") {
                return Err("only observed scalars supported".into());
            }
            params.push(json!({"name":f,"kind":kind,"location":loc,"required":true}))
        }
        if write && !fields.iter().any(|k| k.starts_with("body_")) {
            return Err("body must be explicit".into());
        }
        let id = format!("sample_{step}_{network}");
        let auth = row["auth"].as_bool().ok_or("declare authentication")?;
        operations.push(json!({"id":id,"method":method,"path":path,"params":params,"auth":[],"authState":if auth{"required"}else{"none"},"bodyRequired":write,"summary":strval(&row["description"])?}));
        choices.push(json!({"name":row["name"],"id":id,"auth":auth,"fields":fields}));
    }
    let catalog = json!({"title":"网页观察生成的 API","version":"0.5.4","sourceSha256":digest,"operations":operations});
    let p = contract::build(&catalog, &json!(choices), origin, "")?;
    contract::check(&p)?;
    Ok(p)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> (Vec<u8>, V) {
        let b=serde_json::to_vec(&json!({"schema":"agentos.observation.v1","origin":"http://127.0.0.1:5150","actions":[{"phase":"business","index":0,"ok":true,"network":[{"method":"POST","path":"/records","phase":"business","status":201,"fields":["total","lines"],"types":{"total":"integer","lines":"array"}}]}]})).unwrap();
        let p = json!({"traceSha256":hash(&b),"select":[{"step":0,"network":0,"auth":true,"name":"add","description":"新增","method":"POST","allowWrite":true,"fields":["body_total"]}]});
        (b, p)
    }
    #[test]
    fn types_from_real_step() {
        let (b, p) = sample();
        let v = build(&b, &p).unwrap();
        assert_eq!(
            v["tools"][0]["inputSchema"]["properties"]["body_total"]["type"],
            "integer"
        );
        assert_eq!(v["tools"][0]["auth"], true)
    }
    #[test]
    fn no_invented_effects() {
        for (k, x) in [
            ("allowWrite", json!(false)),
            ("method", json!("GET")),
            ("fields", json!(["body_bad"])),
            ("fields", json!(["body_lines"])),
            ("step", json!(99)),
        ] {
            let (b, mut p) = sample();
            p["select"][0][k] = x;
            assert!(build(&b, &p).is_err())
        }
        let (b, mut p) = sample();
        p["traceSha256"] = json!("bad");
        assert!(build(&b, &p).is_err())
    }
}
