mod pilot;

use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt, model::*, service::RequestContext,
    transport::stdio,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, BufRead, Read, Write},
    path::Path,
    time::Duration,
};

const DATA: &str = "/var/lib/agentos/journal.sqlite3";
const TOOLS: [&str; 3] = ["runtime.health", "journal.append", "journal.read"];
const RELEASE: &str = match option_env!("AGENTOS_CORE_RELEASE") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};
fn database() -> rusqlite::Result<Connection> {
    let c = Connection::open(DATA)?;
    c.busy_timeout(Duration::from_secs(4))?;
    c.execute_batch("CREATE TABLE IF NOT EXISTS journal(operation_id TEXT PRIMARY KEY,note TEXT NOT NULL,created_utc TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);")?;
    Ok(c)
}
fn fail(code: &str) -> Value {
    json!({"ok":false,"code":code})
}
fn schema(name: &str) -> Value {
    if pilot::TOOLS.contains(&name) {
        return pilot::schema(name);
    }
    let mut props = json!({});
    let mut required = Vec::new();
    if name != "runtime.health" {
        props["operation_id"] = json!({"type":"string","minLength":1,"maxLength":96});
        required.push("operation_id");
    }
    if name == "journal.append" {
        props["note"] = json!({"type":"string","maxLength":1024});
        required.push("note");
    }
    json!({"type":"object","additionalProperties":false,"properties":props,"required":required})
}
fn call(name: &str, args: &Value) -> rusqlite::Result<Value> {
    if !TOOLS.contains(&name) {
        return Ok(fail("unsupported"));
    }
    let Some(map) = args.as_object() else {
        return Ok(fail("invalid_arguments"));
    };
    let rules = schema(name);
    if map.len() != rules["properties"].as_object().unwrap().len()
        || map.keys().any(|k| rules["properties"].get(k).is_none())
    {
        return Ok(fail("invalid_arguments"));
    }
    let db = database()?;
    if name == "runtime.health" {
        let integrity: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        let uid = unsafe { libc::geteuid() };
        if integrity != "ok" || uid == 0 {
            return Ok(fail("health_check_failed"));
        }
        return Ok(
            json!({"ok":true,"result":{"product":"AgentOS Core","version":RELEASE,"contract":"agentos.core.v1",
            "debian":fs::read_to_string("/etc/debian_version").unwrap_or_default().trim(),"uid":uid,
            "sqlite":rusqlite::version(),"schema_version":1,"journal":integrity,"tools":TOOLS}}),
        );
    }
    let Some(id) = args["operation_id"].as_str().filter(|s| {
        !s.is_empty()
            && s.len() <= 96
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    }) else {
        return Ok(fail("invalid_operation_id"));
    };
    if name == "journal.append" {
        let Some(note) = args["note"].as_str().filter(|n| n.len() <= 1024) else {
            return Ok(fail("invalid_note"));
        };
        db.execute("INSERT INTO journal(operation_id,note) VALUES(?1,?2) ON CONFLICT(operation_id) DO NOTHING",params![id,note])?;
    }
    let row: Option<(String, String)> = db
        .query_row(
            "SELECT note,created_utc FROM journal WHERE operation_id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(match row {
        Some((note, _)) if name == "journal.append" && args["note"] != note => {
            fail("operation_conflict")
        }
        Some((note, ts)) => {
            json!({"ok":true,"result":{"operation_id":id,"note":note,"created_utc":ts}})
        }
        None => fail("not_found"),
    })
}
fn outcome(name: &str, args: &Value) -> Value {
    if pilot::TOOLS.contains(&name) {
        return pilot::invoke(name, args);
    }
    call(name, args).unwrap_or_else(|_| fail("journal_unavailable"))
}
#[derive(Clone)]
struct Core;
impl ServerHandler for Core {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }
    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let mut result = ListToolsResult::default();
        result.tools = TOOLS
            .iter()
            .chain(pilot::TOOLS.iter())
            .map(|n| {
                Tool::new(
                    *n,
                    match *n {
                        "runtime.health" => "Check installed runtime and SQLite health",
                        "journal.append" => "Store a local note once per operation ID",
                        "journal.read" => "Read a local note by operation ID",
                        _ => "AgentOS 0.2 pilot task or capability management",
                    },
                    schema(n).as_object().unwrap().clone(),
                )
            })
            .collect();
        Ok(result)
    }
    async fn call_tool(
        &self,
        req: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let out = outcome(&req.name, &Value::Object(req.arguments.unwrap_or_default()));
        Ok(if out["ok"] == true {
            CallToolResult::structured(out)
        } else {
            CallToolResult::structured_error(out)
        }
        .into())
    }
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    unsafe { libc::umask(0o077) };
    if unsafe { libc::geteuid() } == 0 || !Path::new("/etc/agentos-install").is_file() {
        return Err("A provisioned, unprivileged AgentOS runtime is required".into());
    }
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--worker"] {
        return pilot::worker();
    }
    if args == ["--health"] {
        let out = outcome("runtime.health", &json!({}));
        println!("{out}");
        if out["ok"] != true {
            return Err("unhealthy".into());
        }
    } else if args == ["--jsonl"] {
        let mut input = io::stdin().lock();
        loop {
            let mut buf = Vec::new();
            let size = Read::take(&mut input, 65537).read_until(b'\n', &mut buf)?;
            if size == 0 {
                break;
            }
            if size > 65536 {
                return Err("request too large".into());
            }
            let reply = match serde_json::from_slice::<Value>(&buf) {
                Ok(req) => outcome(
                    req["tool"].as_str().unwrap_or(""),
                    req.get("arguments").unwrap_or(&json!({})),
                ),
                Err(_) => fail("invalid_json"),
            };
            let mut out = io::stdout().lock();
            writeln!(out, "{reply}")?;
            out.flush()?;
        }
    } else if args.is_empty() {
        Core.serve(stdio()).await?.waiting().await?;
    } else {
        return Err("use --health, --jsonl or stdio MCP".into());
    }
    Ok(())
}
