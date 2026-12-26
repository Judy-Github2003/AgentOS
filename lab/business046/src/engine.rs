use super::*;
use std::path::Path;
fn prepare(t: &V, a: &V) -> R<(String, V)> {
    let schema = &t["inputSchema"];
    for k in array(&schema["required"])? {
        if a.get(strval(k)?).is_none() {
            return Err(format!("missing {k}"));
        }
    }
    let mut path = strval(&t["path"])?.to_owned();
    let mut query = vec![];
    let mut body = json!({});
    for (k, v) in a.as_object().ok_or("object required")? {
        let typ = &schema["properties"][k]["type"];
        if !match typ.as_str() {
            Some("string") => v.as_str().is_some_and(|s| s.len() <= 16384),
            Some("integer") => v.is_i64() || v.is_u64(),
            Some("number") => v.is_number(),
            Some("boolean") => v.is_boolean(),
            _ => false,
        } {
            return Err(format!("invalid argument {k}"));
        }
        if k == "_execute" || k == "_operation" {
            continue;
        }
        let m = &t["parameters"][k];
        let field = strval(&m["field"])?;
        let val = v
            .as_str()
            .map(String::from)
            .unwrap_or_else(|| v.to_string());
        match strval(&m["in"])? {
            "path" => {
                if !contract::ident(&val) || val.contains("..") || val == "." {
                    return Err("invalid path value".into());
                }
                path = path.replace(&format!("{{{field}}}"), &val)
            }
            "query" => query.push(format!(
                "{}={}",
                transport::encode(field),
                transport::encode(&val)
            )),
            "body" => body[field] = v.clone(),
            _ => return Err("invalid mapping".into()),
        }
    }
    if path.contains(['{', '}']) || !contract::safe_path(&path) {
        return Err("path unresolved".into());
    }
    if !query.is_empty() {
        path.push('?');
        path.push_str(&query.join("&"))
    }
    if t["bodyRequired"] == true && body == json!({}) {
        return Err("body required".into());
    }
    Ok((path, body))
}
fn claim(root: &Path, scope: &str, op: &str, fingerprint: &str) -> R<Option<V>> {
    fs::create_dir_all(root).map_err(|_| "journal unavailable")?;
    let key = hash(format!("{scope}\n{op}").as_bytes());
    let base = root.join(&key);
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(base)
    {
        Ok(mut f) => {
            f.write_all(fingerprint.as_bytes())
                .and_then(|_| f.sync_all())
                .map_err(|_| "journal not durable")?;
            Ok(None)
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let old = fs::read_to_string(root.join(&key)).unwrap_or_default();
            let receipt = read(&root.join(format!("{key}.receipt")))
                .ok()
                .filter(|x| x["fingerprint"] == fingerprint);
            let state = if old != fingerprint {
                "CONFLICT"
            } else {
                receipt
                    .as_ref()
                    .and_then(|r| r["status"].as_str())
                    .unwrap_or("UNKNOWN")
            };
            Ok(Some(
                json!({"status":state,"duplicate":true,"sent":false,"operation":op,"receipt":receipt}),
            ))
        }
        _ => Err("journal unavailable".into()),
    }
}
pub fn call(pack: &V, t: &V, a: &V, root: &Path) -> R<V> {
    let host = strval(&pack["origin"])?;
    let port = contract::origin(host)?;
    let method = strval(&t["method"])?;
    let write = method != "GET";
    let (path, body) = prepare(t, a)?;
    let op = a["_operation"].as_str().unwrap_or("");
    if write && !contract::ident(op) {
        return Err("invalid operation key".into());
    }
    let fingerprint = hash(
        json!([t["name"], method, path, body])
            .to_string()
            .as_bytes(),
    );
    if write && a["_execute"] != true {
        return Ok(
            json!({"status":"PREVIEW","operation":op,"sent":false,"origin":host,"method":method,"path":path,"body":body,"requiresAuth":t["auth"],"effect":t["description"],"fingerprint":fingerprint}),
        );
    }
    let token = if t["auth"] == true {
        std::env::var("AGENTOS_BUSINESS_TOKEN")
            .ok()
            .filter(|x| !x.is_empty() && x.len() <= 8192 && x.bytes().all(|b| b.is_ascii_graphic()))
            .ok_or("AGENTOS_BUSINESS_TOKEN required")?
    } else {
        String::new()
    };
    if write {
        if let Some(previous) = claim(root, host, op, &fingerprint)? {
            return Ok(previous);
        }
    }
    let (status, http, data) = match transport::send(port, method, &path, &body, &token) {
        Ok((n, v)) if (200..300).contains(&n) => ("ACK", Some(n), v),
        Ok((n, v)) if matches!(n, 400 | 401 | 403 | 404 | 405 | 409 | 422) => {
            ("REJECTED", Some(n), v)
        }
        Ok((n, _)) => ("UNKNOWN", Some(n), V::Null),
        Err(_) => ("UNKNOWN", None, V::Null),
    };
    let mut result = json!({"status":status,"http":http,"operation":op,"fingerprint":fingerprint,"sent":true,"retries":0});
    if write {
        let key = hash(format!("{host}\n{op}").as_bytes());
        let saved = fs::File::create_new(root.join(format!("{key}.receipt"))).and_then(|mut f| {
            f.write_all(result.to_string().as_bytes())?;
            f.sync_all()
        });
        if saved.is_err() {
            result["status"] = json!("UNKNOWN");
            result["journalError"] = json!(true)
        }
    }
    result["data"] = data;
    Ok(result)
}
pub fn reply(p: &V, root: &Path, r: &V) -> Option<V> {
    let id = r.get("id")?;
    let error = |c, msg| json!({"jsonrpc":"2.0","id":id,"error":{"code":c,"message":msg}});
    let result = match r["method"].as_str()? {
        "initialize" => {
            json!({"protocolVersion":match r["params"]["protocolVersion"].as_str(){Some(v@"2024-11-05")|Some(v@"2025-03-26")|Some(v@"2025-11-25")=>v,_=>"2025-06-18"},"serverInfo":{"name":"agentos-business","version":env!("CARGO_PKG_VERSION")},"capabilities":{"tools":{}}})
        }
        "ping" => json!({}),
        "tools/list" if p["schema"] == "agentos.evidence.v1" => {
            json!({"tools":[{"name":"evidence.review","description":"按操作号核对本地事件。保留原始未知状态，不发送业务请求。","inputSchema":{"type":"object","properties":{"operation":{"type":"string"}},"additionalProperties":false},"annotations":{"readOnlyHint":true,"openWorldHint":false}}]})
        }
        "tools/call" if p["schema"] == "agentos.evidence.v1" => {
            let a = &r["params"]["arguments"];
            if r["params"]["name"] != "evidence.review"
                || a.as_object()
                    .is_none_or(|o| o.iter().any(|(k, v)| k != "operation" || !v.is_string()))
            {
                return Some(error(-32602, "invalid review input"));
            }
            let mut review = evidence::summarize(p).ok()?;
            if let Some(op) = a["operation"].as_str() {
                let row = review["rows"]
                    .as_array()?
                    .iter()
                    .find(|x| x["operation"] == op);
                let Some(row) = row else {
                    return Some(error(-32602, "unknown operation"));
                };
                review = json!({"row":row});
            }
            json!({"isError":false,"content":[{"type":"text","text":review.to_string()}],"structuredContent":review})
        }
        "tools/list" => json!({"tools":p["tools"].as_array()?.iter().map(|t|{
            let ro=t["method"]=="GET";
            let desc=format!("{} · {} {} · {} · {}",t["description"].as_str().unwrap_or(""),t["method"].as_str().unwrap(),t["path"].as_str().unwrap(),if t["auth"]==true{"需要认证"}else{"不发送认证"},if ro{"只读"}else{"默认预览，_execute=true 才执行，UNKNOWN 必须独立核验"});
            json!({"name":t["name"],"description":desc,"inputSchema":t["inputSchema"],"annotations":{"readOnlyHint":ro,"destructiveHint":!ro,"openWorldHint":true,"idempotentHint":ro}})
        }).collect::<Vec<_>>()}),
        "tools/call" => {
            let args = &r["params"];
            let Some(t) = p["tools"]
                .as_array()?
                .iter()
                .find(|t| t["name"] == args["name"])
            else {
                return Some(error(-32602, "unknown tool"));
            };
            let empty = json!({});
            let v = call(p, t, args.get("arguments").unwrap_or(&empty), root)
                .unwrap_or_else(|e| json!({"status":"INVALID","sent":false,"error":e}));
            json!({"isError":!matches!(v["status"].as_str(),Some("PREVIEW"|"ACK")),"content":[{"type":"text","text":v.to_string()}],"structuredContent":v})
        }
        _ => return Some(error(-32601, "unknown method")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}
