//! Local diagnostics only. No arguments, no app contents or input automation in MCP.
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

fn tool(name: &str, purpose: &str) -> Value {
    json!({"name":name,"description":purpose,"inputSchema":{"type":"object","properties":{},"additionalProperties":false},"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}})
}
fn reply(v: &Value) -> Option<Value> {
    let id = v.get("id")?;
    let err = |code, message| {
        Some(json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}}))
    };
    let p = &v["params"];
    let payload = match v["method"].as_str()? {
        "initialize" => {
            let protocol = match p["protocolVersion"].as_str() {
                Some(v @ ("2025-11-25" | "2025-06-18" | "2025-03-26" | "2024-11-05")) => v,
                _ => "2025-11-25",
            };
            json!({"protocolVersion":protocol,"capabilities":{"tools":{"listChanged":false}},"serverInfo":{"name":"agentos-win-signals-lab","version":"0.1.0"}})
        }
        "ping" => json!({}),
        "tools/list" => {
            json!({"tools":[tool("desktop_notification_status","Live local Windows notification listener access status. No message data."),tool("desktop_signal_evidence","No user evidence packaged. Reports unknown values, not live messages.")] })
        }
        "tools/call" => {
            if p.get("arguments")
                .is_some_and(|a| !a.as_object().is_some_and(|x| x.is_empty()))
            {
                return err(-32602, "No arguments permitted");
            }
            let r = match p["name"].as_str() {
                Some("desktop_notification_status") => {
                    json!({"mode":"live_permission_only","status":crate::access()})
                }
                Some("desktop_signal_evidence") => {
                    json!({"mode":"no_receipts_packaged","weixin":{"unreadCount":null,"messageContent":"UNVERIFIED"}})
                }
                _ => return err(-32602, "Unknown tool"),
            };
            json!({"content":[{"type":"text","text":r.to_string()}],"structuredContent":r,"isError":false})
        }
        _ => return err(-32601, "Method not found"),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":payload}))
}
pub fn serve() {
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        let answer = match serde_json::from_str::<Value>(&line) {
            Ok(request) => reply(&request),
            Err(_) => Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Invalid JSON"}}),
            ),
        };
        if let Some(data) = answer {
            if writeln!(out, "{data}").and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn call(n: &str, args: Value) -> Value {
        reply(&json!({"id":1,"method":"tools/call","params":{"name":n,"arguments":args}})).unwrap()
    }
    #[test]
    fn no_content_access() {
        assert_eq!(call("messages", json!({}))["error"]["code"], -32602);
    }
    #[test]
    fn unknown_is_not_zero() {
        let val = call("desktop_signal_evidence", json!({}));
        let s = &val["result"]["structuredContent"];
        assert_eq!(s["mode"], "no_receipts_packaged");
        assert_eq!(s["weixin"].get("unreadCount"), Some(&Value::Null));
        assert_eq!(s["weixin"]["messageContent"], "UNVERIFIED");
    }
    #[test]
    fn parameters_rejected() {
        assert_eq!(
            call("desktop_notification_status", json!({"content":true}))["error"]["code"],
            -32602
        );
    }
    #[test]
    fn no_side_effect_tools() {
        let v = reply(&json!({"id":2,"method":"tools/list"})).unwrap();
        let tools = v["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 2);
        assert!(tools
            .iter()
            .all(|x| x["annotations"]["readOnlyHint"] == true));
    }
}
