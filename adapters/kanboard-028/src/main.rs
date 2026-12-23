use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, BufRead, Read, Write},
    net::{TcpListener, TcpStream},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};
const MAX: usize = 65536;
fn root() -> PathBuf {
    PathBuf::from(env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA"))
        .join("AgentOS-Discovery-Lab/integration-028")
}
fn good_id(id: &str) -> bool {
    (3..=48).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}
fn key(p: &V) -> Option<&str> {
    p["operationId"].as_str().filter(|s| good_id(s))
}
fn preview(p: &V) -> Option<V> {
    let id = key(p)?;
    let t = p["title"].as_str()?;
    if p.as_object()?.len() != 2
        || t.trim() != t
        || t.is_empty()
        || t.chars().count() > 100
        || t.chars().any(char::is_control)
    {
        return None;
    }
    Some(
        json!({"operationId":id,"title":t,"action":"createTask","projectId":1,"requires":"project_member","effect":"insert_one_task","willWrite":false}),
    )
}
fn rpc(method: &str, params: V) -> Result<V, &'static str> {
    let auth = fs::read_to_string(root().join("lab.auth")).map_err(|_| "NO_LAB_IDENTITY")?;
    if auth.len() > 160
        || auth.is_empty()
        || !auth
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"+/=".contains(&c))
    {
        return Err("BAD_LAB_IDENTITY");
    }
    let mut s =
        TcpStream::connect_timeout(&"127.0.0.1:18285".parse().unwrap(), Duration::from_secs(2))
            .map_err(|_| "OFFLINE")?;
    s.set_read_timeout(Some(Duration::from_secs(4))).ok();
    s.set_write_timeout(Some(Duration::from_secs(3))).ok();
    let req = json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}).to_string();
    write!(s,"POST /jsonrpc.php HTTP/1.0\r\nHost: 127.0.0.1:18285\r\nConnection: close\r\nContent-Type: application/json\r\nAuthorization: Basic {auth}\r\nContent-Length: {}\r\n\r\n{req}",req.len()).map_err(|_|"SEND")?;
    let mut data = String::new();
    s.take(MAX as u64)
        .read_to_string(&mut data)
        .map_err(|_| "IO")?;
    let (head, body) = data.split_once("\r\n\r\n").ok_or("NO_REPLY")?;
    if head.starts_with("HTTP/1.0 401") || head.starts_with("HTTP/1.1 401") {
        return Err("UNAUTHORIZED");
    }
    let v: V = serde_json::from_str(body).map_err(|_| "BAD_RESPONSE")?;
    if !v["error"].is_null() {
        return Err("API_DENIED");
    }
    if v["id"] != 1 || v.get("result").is_none() {
        return Err("MISMATCH");
    }
    Ok(v["result"].clone())
}
fn identity() -> Result<(), &'static str> {
    let v = rpc("getProjectById", json!({"project_id":1}))?;
    if v["identifier"] != "AGENTOS028" || v["name"] != "AgentOS Synthetic Queue" {
        return Err("WRONG_PROJECT");
    }
    Ok(())
}
fn db(id: &str) -> Option<Vec<V>> {
    let exe = env::current_exe().ok()?.parent()?.join("verify-row.cjs");
    let out = Command::new(r"C:\Program Files\nodejs\node.exe")
        .args(["--no-warnings"])
        .arg(exe)
        .arg(id)
        .creation_flags(0x08000000)
        .env_remove("NODE_OPTIONS")
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    serde_json::from_slice(&out.stdout).ok()
}
fn verify(id: &str) -> V {
    let Some(rows) = db(id) else {
        return json!({"status":"UNKNOWN","reason":"SQLITE_UNAVAILABLE"});
    };
    let api = rpc("getTaskByReference", json!({"project_id":1,"reference":id}));
    if rows.len() == 1 {
        if let Ok(ref task) = api {
            if task["reference"] == id
                && task["title"] == rows[0]["title"]
                && task["id"].to_string().trim_matches('"') == rows[0]["id"].to_string()
            {
                return json!({"status":"VERIFIED","operationId":id,"task":rows[0],"apiMatch":true,"dbRows":1});
            }
        }
    }
    let status = if rows.is_empty() && matches!(api, Ok(V::Null) | Ok(V::Bool(false))) {
        "NOT_FOUND"
    } else {
        "UNKNOWN"
    };
    json!({"status":status,"operationId":id,"dbRows":rows.len()})
}
fn token(plan: &V) -> String {
    Sha256::digest(plan.to_string().as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn create(p: &V, drop_reply: bool) -> V {
    let mut args = p.clone();
    let supplied = args.as_object_mut().and_then(|o| o.remove("previewId"));
    let Some(plan) = preview(&args) else {
        return json!({"status":"INVALID"});
    };
    let id = key(&args).unwrap();
    let digest = token(&plan);
    if supplied != Some(json!(digest)) {
        return json!({"status":"REJECTED","reason":"PREVIEW_MISMATCH"});
    }
    if let Err(e) = identity() {
        return json!({"status":"BLOCKED","reason":e});
    }
    let dir = root().join("ledger");
    if fs::create_dir_all(&dir).is_err() {
        return json!({"status":"BLOCKED","reason":"NO_LEDGER"});
    }
    let file = dir.join(format!("op-{id}.json"));
    let mut guard = match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&file)
    {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let Ok(prev) = fs::read_to_string(&file) else {
                return json!({"status":"UNKNOWN","retry":false});
            };
            let prior: V = serde_json::from_str(&prev).unwrap_or(V::Null);
            if prior["digest"] != digest {
                return json!({"status":if prior.is_null(){"UNKNOWN"}else{"CONFLICT"},"retry":false});
            }
            let r = verify(id);
            return json!({"status":if r["status"]=="VERIFIED"&&r["task"]["title"]==args["title"]{"DUPLICATE"}else{"UNKNOWN"},"retry":false,"verification":r});
        }
        Err(_) => return json!({"status":"BLOCKED","reason":"LEDGER_READONLY"}),
    };
    let marker = json!({"operationId":id,"digest":digest,"state":"RESERVED","retry":false});
    if guard
        .write_all(marker.to_string().as_bytes())
        .and_then(|_| guard.sync_all())
        .is_err()
    {
        return json!({"status":"BLOCKED","reason":"LEDGER_IO"});
    }
    if !db(id).is_some_and(|rows| rows.is_empty()) {
        return json!({"status":"BLOCKED","reason":"REFERENCE_PRESENT_OR_DB_UNAVAILABLE"});
    }
    let reply = rpc(
        "createTask",
        json!({"project_id":1,"title":args["title"],"reference":id}),
    );
    if drop_reply || !matches!(reply, Ok(V::Number(_))) {
        return json!({"status":"UNKNOWN","operationId":id,"retry":false,"reason":if drop_reply{"CONTROLLED_REPLY_DISCARD"}else{"WRITE_UNCONFIRMED"}});
    }
    let r = verify(id);
    if r["status"] == "VERIFIED"
        && r["task"]["title"] == args["title"]
        && r["task"]["id"] == reply.unwrap()
    {
        json!({"status":"VERIFIED","operationId":id,"verification":r})
    } else {
        json!({"status":"UNKNOWN","operationId":id,"retry":false})
    }
}
fn tools() -> V {
    let mut out = vec![];
    for (name, desc, params) in [
        (
            "board_status",
            "Check local synthetic Kanboard and project access. No writes.",
            0,
        ),
        (
            "task_lookup",
            "Read by operationId. Compare API with a read-only SQLite connection.",
            1,
        ),
        (
            "task_preview",
            "Validate one task. Requires project membership. No writes. Returns previewId.",
            2,
        ),
        (
            "task_create",
            "Create one local synthetic task only with the matching previewId. UNKNOWN: use task_lookup, never retry.",
            3,
        ),
    ] {
        let mut props = json!({});
        let mut req = vec![];
        for field in ["operationId", "title", "previewId"]
            .into_iter()
            .take(params)
        {
            props[field] = match field {
                "operationId" => json!({"type":"string","pattern":"^[a-zA-Z0-9-]{3,48}$"}),
                "title" => json!({"type":"string","minLength":1,"maxLength":100}),
                _ => json!({"type":"string","pattern":"^[a-f0-9]{64}$"}),
            };
            req.push(field);
        }
        out.push(json!({"name":name,"description":desc,"inputSchema":{"type":"object","properties":props,"required":req,"additionalProperties":false},"annotations":{"readOnlyHint":params<3,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}}));
    }
    json!({"tools":out})
}
fn call(n: &str, a: &V) -> V {
    match n {
        "board_status" if a == &json!({}) => match identity() {
            Ok(()) => json!({"status":"OK","projectId":1,"scope":"synthetic","server":"kanboard"}),
            Err(e) => json!({"status":"BLOCKED","reason":e}),
        },
        "task_lookup" if key(a).is_some() && a.as_object().unwrap().len() == 1 => {
            verify(key(a).unwrap())
        }
        "task_preview" => match preview(a) {
            Some(plan) => json!({"status":"OK","previewId":token(&plan),"plan":plan}),
            None => json!({"status":"INVALID"}),
        },
        "task_create" => create(a, false),
        _ => json!({"status":"INVALID"}),
    }
}
fn mcp() {
    let mut input = io::stdin().lock();
    loop {
        let mut line = String::new();
        if !matches!(
            input.by_ref().take(MAX as u64 + 1).read_line(&mut line),
            Ok(1..)
        ) || line.len() > MAX
        {
            break;
        }
        let Ok(v) = serde_json::from_str::<V>(&line) else {
            continue;
        };
        if v.get("id").is_none() || v["jsonrpc"] != "2.0" {
            continue;
        }
        let id = &v["id"];
        let p = &v["params"];
        let data = match v["method"].as_str().unwrap_or("") {
            "initialize" => {
                json!({"protocolVersion":p.get("protocolVersion").and_then(V::as_str).filter(|s|matches!(*s,"2024-11-05"|"2025-03-26"|"2025-06-18"|"2025-11-25")).unwrap_or("2025-11-25"),"serverInfo":{"name":"agentos-kanboard","version":"0.2.8"},"capabilities":{"tools":{}}})
            }
            "ping" => json!({}),
            "tools/list" => tools(),
            "tools/call" => {
                let r = call(
                    p["name"].as_str().unwrap_or(""),
                    p.get("arguments").unwrap_or(&json!({})),
                );
                json!({"structuredContent":r,"content":[{"type":"text","text":r.to_string()}],"isError":!matches!(r["status"].as_str(),Some("OK"|"VERIFIED"|"NOT_FOUND"|"DUPLICATE"))})
            }
            _ => {
                println!(
                    "{}",
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Unknown method"}})
                );
                continue;
            }
        };
        println!("{}", json!({"jsonrpc":"2.0","id":id,"result":data}));
    }
}
fn serve() -> io::Result<()> {
    let l = TcpListener::bind("127.0.0.1:18286")?;
    for mut s in l.incoming().flatten() {
        s.set_read_timeout(Some(Duration::from_secs(2)))?;
        let mut reader = io::BufReader::new((&s).take(MAX as u64));
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() {
            continue;
        }
        let route = line.clone();
        let mut len = 0;
        loop {
            line.clear();
            if !matches!(reader.read_line(&mut line), Ok(1..)) || line.trim().is_empty() {
                break;
            }
            if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                len = v.trim().parse::<usize>().unwrap_or(0).min(MAX)
            }
        }
        let mut buf = vec![0; len];
        if reader.read_exact(&mut buf).is_err() {
            continue;
        }
        let value: V = serde_json::from_slice(&buf).unwrap_or(V::Null);
        let (status, res) = if route.starts_with("GET /health ") {
            (
                "200 OK",
                json!({"service":"agentos-kanboard-preview","version":"0.2.8"}),
            )
        } else if route.starts_with("POST /preview ") {
            match preview(&value) {
                Some(r) => ("200 OK", r),
                None => (
                    "422 Unprocessable Entity",
                    json!({"error":"invalid request"}),
                ),
            }
        } else {
            ("404 Not Found", json!({"error":"unknown route"}))
        };
        let body = res.to_string();
        let _ = write!(
            s,
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
    }
    Ok(())
}
fn main() {
    match env::args().nth(1).as_deref() {
        Some("mcp") => mcp(),
        Some("--version") => println!("agentos-kanboard 0.2.8"),
        Some("preview-server") => serve().expect("preview port unavailable"),
        Some("lab-discard-reply") => {
            let p: V = serde_json::from_reader(io::stdin()).unwrap_or(V::Null);
            println!("{}", create(&p, true))
        }
        _ => std::process::exit(2),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_inputs() {
        for a in [
            json!({}),
            json!({"operationId":"../foo","title":"no"}),
            json!({"operationId":"abc","title":"ok","extra":true}),
        ] {
            assert!(preview(&a).is_none())
        }
    }
    #[test]
    fn preview_binding() {
        let mut a = json!({"operationId":"kb-123","title":"A"});
        let h = token(&preview(&a).unwrap());
        a["title"] = json!("B");
        assert_ne!(h, token(&preview(&a).unwrap()));
        a["previewId"] = json!(h);
        assert_eq!(create(&a, false)["status"], "REJECTED");
    }
}
