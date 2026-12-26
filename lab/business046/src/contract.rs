use super::*;
use std::collections::BTreeSet;
pub fn origin(s: &str) -> R<u16> {
    let p = s.strip_prefix("http://127.0.0.1:").ok_or("loopback only")?;
    let n = p.parse::<u16>().map_err(|_| "bad port")?;
    if n < 1024 || n.to_string() != p {
        return Err("non-canonical origin".into());
    }
    Ok(n)
}
pub fn ident(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
}
pub fn safe_path(p: &str) -> bool {
    p.starts_with('/')
        && p.len() < 512
        && !p.contains("//")
        && !p.contains("..")
        && p.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/-._{}:".contains(&b))
}
fn secret(s: &str) -> bool {
    let l = s.to_lowercase();
    [
        "password",
        "passwd",
        "secret",
        "token",
        "cookie",
        "api_key",
        "apikey",
        "authorization",
        "credential",
    ]
    .iter()
    .any(|v| l.contains(v))
}
fn bind(op: &V, sel: &V, prefix: &str) -> R<V> {
    let name = strval(&sel["name"])?;
    let method = strval(&op["method"])?;
    let write = method != "GET";
    let path = format!("{}{}", prefix, strval(&op["path"])?);
    if !ident(name)
        || !matches!(method, "GET" | "PUT" | "POST" | "PATCH")
        || op["deprecated"] == true
        || !safe_path(&path)
        || secret(&path)
    {
        return Err(format!("unsupported operation: {name}"));
    }
    let mut props = json!({});
    let mut req = BTreeSet::<String>::new();
    let mut params = json!({});
    let mut template = path.clone();
    let mut wanted: BTreeSet<String> = array(&sel["fields"])?
        .iter()
        .map(|x| strval(x).map(|v| v.to_owned()))
        .collect::<R<_>>()?;
    for p in array(&op["params"])? {
        let loc = strval(&p["location"])?;
        let field = strval(&p["name"])?;
        let key = format!("{loc}_{field}");
        let must = loc == "path" || p["required"] == true;
        if !wanted.remove(&key) && !must {
            continue;
        }
        if !matches!(loc, "path" | "body" | "query")
            || !ident(field)
            || secret(field)
            || (loc == "body" && !write)
        {
            return Err(format!("unsupported parameter: {key}"));
        }
        let kind = strval(&p["kind"])?;
        if !matches!(kind, "string" | "number" | "boolean" | "integer") {
            return Err(format!("unsupported type: {key} {kind}"));
        }
        if loc == "path" {
            let pat = format!("{{{field}}}");
            if !template.contains(&pat) {
                return Err("path mismatch".into());
            }
            template = template.replace(&pat, "x")
        }
        props[&key] = json!({"type":kind,"description":format!("{loc} · {field}")});
        params[&key] = json!({"in":loc,"field":field});
        if must {
            req.insert(key);
        }
    }
    if !wanted.is_empty() || template.contains(['{', '}']) {
        return Err(format!("unbound input {wanted:?}"));
    }
    if let Some(keys) = sel.get("required") {
        for k in array(keys)? {
            let s = strval(k)?;
            if params.get(s).is_none() {
                return Err("required field missing".into());
            }
            req.insert(s.to_owned());
        }
    }
    if write {
        props["_execute"] = json!({"type":"boolean","default":false,"description":"只有 true 才发送写请求。省略时仅返回预览。"});
        props["_operation"] = json!({"type":"string","description":"业务操作号，同号最多提交一次。结果未知时先核验，不换号重试。","maxLength":64});
        req.insert("_operation".into());
    }
    let auth =
        op["authState"] == "required" || !array(&op["auth"])?.is_empty() || sel["auth"] == true;
    let desc = sel["description"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| op["summary"].as_str().filter(|s| !s.is_empty()))
        .unwrap_or(name);
    Ok(
        json!({"name":name,"description":desc,"method":method,"path":path,"auth":auth,"sourceId":op["id"],"summary":op["summary"],"authState":op["authState"],"authSchemes":op["auth"],"parameters":params,"bodyRequired":op["bodyRequired"],"inputSchema":{"type":"object","properties":props,"required":req,"additionalProperties":false}}),
    )
}
pub fn build(cat: &V, selection: &V, host: &str, prefix: &str) -> R<V> {
    origin(host)?;
    if !prefix.is_empty()
        && (!safe_path(prefix) || prefix.contains(['{', '}']) || prefix.ends_with('/'))
    {
        return Err("bad prefix".into());
    }
    let mut tools = vec![];
    let mut names = BTreeSet::new();
    for sel in array(selection)? {
        let matches: Vec<_> = array(&cat["operations"])?
            .iter()
            .filter(|op| op["id"] == sel["id"])
            .collect();
        if matches.len() != 1 {
            return Err(format!("unresolved operation {}", sel["id"]));
        }
        let t = bind(matches[0], sel, prefix)?;
        if !names.insert(strval(&t["name"])?.to_owned()) {
            return Err("duplicate name".into());
        }
        tools.push(t);
    }
    if tools.is_empty() || tools.len() > 64 {
        return Err("select 1..64 tools".into());
    }
    Ok(
        json!({"schema":"agentos.business.v1","title":cat["title"],"version":cat["version"],"origin":host,"prefix":prefix,"spec_sha256":cat["sourceSha256"],"tools":tools}),
    )
}
pub fn recover(old: &V, cat: &V) -> R<V> {
    if old["title"] != cat["title"] {
        return Err("changed identity".into());
    }
    let mut sels = vec![];
    let mut changes = vec![];
    for t in array(&old["tools"])? {
        let mut sel = json!({"name":t["name"],"description":t["description"],"auth":t["auth"],"fields":t["parameters"].as_object().ok_or("bad bindings")?.keys().collect::<Vec<_>>(),"required":array(&t["inputSchema"]["required"])?.iter().filter(|k|**k!="_operation").collect::<Vec<_>>()});
        let candidates: Vec<_> = array(&cat["operations"])?
            .iter()
            .filter(|op| {
                op["method"] == t["method"]
                    && op["summary"] == t["summary"]
                    && (op["id"] == t["sourceId"]
                        || (strval(&t["sourceId"]).is_ok_and(|id| id.contains(' '))
                            && op["summary"].as_str().is_some_and(|s| !s.is_empty())))
            })
            .collect();
        if candidates.len() != 1 {
            return Err(format!("missing or ambiguous {}", t["name"]));
        }
        let op = candidates[0];
        sel["id"] = op["id"].clone();
        let next = bind(op, &sel, strval(&old["prefix"])?)?;
        for k in [
            "method",
            "auth",
            "authState",
            "authSchemes",
            "parameters",
            "inputSchema",
            "bodyRequired",
        ] {
            if next[k] != t[k] {
                return Err(format!("incompatible {k}"));
            }
        }
        if next["path"] != t["path"] {
            changes.push(json!({"name":t["name"],"old":t["path"],"new":next["path"]}))
        }
        sels.push(sel);
    }
    let mut result = build(
        cat,
        &json!(sels),
        strval(&old["origin"])?,
        strval(&old["prefix"])?,
    )?;
    result["changes"] = json!(changes);
    result["previousSpec"] = old["spec_sha256"].clone();
    Ok(result)
}
pub fn check(p: &V) -> R<()> {
    origin(strval(&p["origin"])?)?;
    if p["schema"] != "agentos.business.v1" {
        return Err("wrong schema".into());
    }
    let mut names = BTreeSet::new();
    let tools = array(&p["tools"])?;
    if tools.is_empty() || tools.len() > 64 {
        return Err("invalid tool count".into());
    }
    for t in tools {
        let name = strval(&t["name"])?;
        if !names.insert(name)
            || !ident(name)
            || !matches!(strval(&t["method"])?, "GET" | "POST" | "PUT" | "PATCH")
            || !safe_path(strval(&t["path"])?)
            || secret(strval(&t["path"])?)
            || !t["auth"].is_boolean()
            || !t["parameters"].is_object()
        {
            return Err("invalid tool".into());
        }
        for (k, m) in t["parameters"].as_object().unwrap() {
            let f = strval(&m["field"])?;
            let l = strval(&m["in"])?;
            if !ident(f)
                || secret(f)
                || !matches!(l, "path" | "query" | "body")
                || *k != format!("{l}_{f}")
            {
                return Err("invalid parameter".into());
            }
        }
    }
    Ok(())
}
