mod contract;
mod service;
mod store;

use contract::{LOCAL, READ, Request, WRITE, err, schema};
use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt, model::*, service::RequestContext,
    transport::stdio,
};
use serde_json::{Value, json};
use service::Runtime;
use std::io::{BufRead, Write};
use std::sync::Arc;

#[derive(Clone)]
struct Gateway(Arc<Runtime>);

impl ServerHandler for Gateway {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }
    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let mut result = ListToolsResult::default();
        let reply = self
            .0
            .run(Request {
                tool: "erp.capabilities".into(),
                arguments: json!({}),
                context: json!({}),
            })
            .await;
        let allowed = reply["result"]["tools"].as_array();
        result.tools = LOCAL
            .iter()
            .chain(READ.iter().chain(WRITE.iter()).filter(|t| {
                allowed.is_some_and(|items| items.iter().any(|x| x.as_str() == Some(**t)))
            }))
            .map(|name| {
                Tool::new(
                    *name,
                    format!("AgentOS P1 {name} on the bound lab instance"),
                    schema(name, &self.0.instance).as_object().unwrap().clone(),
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
        let mut p = Value::Object(req.arguments.unwrap_or_default());
        let name = req.name.to_string();
        if !LOCAL.contains(&name.as_str())
            && !READ.contains(&name.as_str())
            && !WRITE.contains(&name.as_str())
        {
            return Ok(CallToolResult::structured_error(err(
                "unsupported",
                "Capability is not available",
            ))
            .into());
        }
        let result = if p
            .as_object()
            .unwrap()
            .keys()
            .all(|k| k == "arguments" || k == "context")
        {
            self.0
                .run(Request {
                    tool: name,
                    arguments: p.get_mut("arguments").map(Value::take).unwrap_or(json!({})),
                    context: p.get_mut("context").map(Value::take).unwrap_or(json!({})),
                })
                .await
        } else {
            err("invalid_arguments", "Use the arguments/context envelope")
        };
        Ok(if result["ok"] == true {
            CallToolResult::structured(result)
        } else {
            CallToolResult::structured_error(result)
        }
        .into())
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    unsafe {
        libc::umask(0o077);
    }
    let runtime = Arc::new(Runtime::load()?);
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.is_empty() {
        Gateway(runtime).serve(stdio()).await?.waiting().await?;
    } else if args == ["--jsonl"] {
        let stdin = std::io::stdin();
        let mut input = stdin.lock();
        loop {
            let mut frame = Vec::new();
            let n = std::io::Read::take(&mut input, 4 * 1024 * 1024 + 1)
                .read_until(b'\n', &mut frame)?;
            if n == 0 {
                break;
            }
            if n > 4 * 1024 * 1024 {
                return Err("request exceeds 4 MiB limit".into());
            }
            let reply = match serde_json::from_slice::<Request>(&frame) {
                Ok(req) => runtime.run(req).await,
                Err(_) => err("invalid_request", "Invalid JSON request envelope"),
            };
            let mut stdout = std::io::stdout().lock();
            serde_json::to_writer(&mut stdout, &reply)?;
            writeln!(stdout)?;
            stdout.flush()?;
        }
    } else {
        return Err("use stdio MCP (default) or --jsonl".into());
    }
    Ok(())
}
