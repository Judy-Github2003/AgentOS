//! Local, read-only MCP facade. The PAD command and its arguments are never
//! chosen by the MCP caller. No tool starts a flow or changes agent settings.
use serde_json::{Value, json};
use std::io::{self, BufRead, Read, Write};

const STATUS: &str = "pad_status";
const SEARCH: &str = "pad_search_actions";
const VALIDATE: &str = "pad_validate_robin";
const MAX_QUERY: usize = 100;
const MAX_SOURCE: usize = 128 * 1024;
// Worst-case JSON escaping of a valid source plus the RPC envelope.
const MAX_FRAME: u64 = (6 * MAX_SOURCE + 4096) as u64;

fn tools() -> Value {
    let hints = json!({"readOnlyHint":true,"destructiveHint":false,
                       "idempotentHint":true,"openWorldHint":false});
    json!({"tools":[
        {"name":STATUS,"description":"检查本机 Power Automate Desktop、MCP、代理集成和校验器状态。不会更改授权。",
         "annotations":hints,"inputSchema":{"type":"object","properties":{},"additionalProperties":false}},
        {"name":SEARCH,"description":"按名称或关键词查找本机 PAD 动作文档，最多 20 条。文档可见不能证明动作已获授权。",
         "annotations":hints,"inputSchema":{"type":"object","required":["query"],"additionalProperties":false,
         "properties":{"query":{"type":"string","minLength":1,"maxLength":MAX_QUERY}}}},
        {"name":VALIDATE,"description":"对脱敏的 Robin 流程文本做本地静态校验，最多 128 KiB UTF-8。只返回校验结果和诊断位置，不运行流程。",
         "annotations":hints,"inputSchema":{"type":"object","required":["source"],"additionalProperties":false,
         "properties":{"source":{"type":"string","minLength":1,"maxLength":MAX_SOURCE}}}}
    ]})
}

fn fields(value: &Value, names: &[&str]) -> bool {
    value
        .as_object()
        .is_some_and(|obj| obj.keys().all(|k| names.contains(&k.as_str())))
}

// Do not forward unknown keys, paths or arbitrary backend messages. Robin
// diagnostics can quote private literals and local paths even on valid flows.
fn project(action: &str, data: Value) -> Option<Value> {
    let mut out = json!({});
    match action {
        "status" => {
            for key in [
                "installed",
                "mcpConnected",
                "validatorReady",
                "businessVerified",
            ] {
                out[key] = data[key].as_bool()?.into();
            }
            for key in ["integrationEnabled", "disabledByAdministrator"] {
                if !data[key].is_null() {
                    out[key] = data[key].as_bool()?.into();
                } else {
                    out[key] = Value::Null;
                }
            }
            for key in ["toolCount", "actionCount", "connectorCount"] {
                out[key] = data[key].as_u64()?.into();
            }
            for key in ["cliVersion", "packageVersion", "mcpVersion"] {
                let version = data[key].as_str().unwrap_or_default();
                if version.len() <= 64
                    && version
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
                {
                    out[key] = version.into();
                }
            }
        }
        "search" => {
            let total = data["total"].as_u64()?;
            let rows = data["items"].as_array()?;
            if rows.len() > 20 || total < rows.len() as u64 {
                return None;
            }
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                items.push(json!({"name":row["name"].as_str()?,
                                  "description":row["description"].as_str()?,
                                  "syntax":row["syntax"].as_str()?}));
            }
            out = json!({"total":total,"items":items});
        }
        "validate" if data["executed"] == false => {
            let valid = data["valid"].as_bool()?;
            let rows = data["diagnostics"].as_array()?;
            let diagnostics = rows.iter().take(32).map(|row| {
                json!({"line":row["line"].as_u64(),"message":"请在本机校验器查看此处的诊断。"})
            }).collect::<Vec<_>>();
            out = json!({"valid":valid,"executed":false,"diagnostics":diagnostics,"truncated":rows.len()>32});
        }
        _ => return None,
    }
    Some(out)
}

fn call(
    params: &Value,
    request: impl FnOnce(&str, &str) -> Result<Value, String>,
) -> Option<Value> {
    if !fields(params, &["name", "arguments", "_meta"]) {
        return None;
    }
    let empty = json!({});
    let args = params.get("arguments").unwrap_or(&empty);
    let (action, input) = match params["name"].as_str()? {
        STATUS if fields(args, &[]) => ("status", ""),
        SEARCH if fields(args, &["query"]) => {
            let s = args["query"].as_str()?;
            if s.trim().is_empty()
                || s.chars().count() > MAX_QUERY
                || s.chars().any(char::is_control)
            {
                return None;
            }
            ("search", s)
        }
        VALIDATE if fields(args, &["source"]) => {
            let s = args["source"].as_str()?;
            if s.trim().is_empty() || s.len() > MAX_SOURCE || s.contains('\0') {
                return None;
            }
            ("validate", s)
        }
        _ => return None,
    };
    Some(
        match request(action, input)
            .ok()
            .and_then(|data| project(action, data))
        {
            Some(report) => {
                json!({"isError":false,"content":[{"type":"text","text":report.to_string()}],
                               "structuredContent":report})
            }
            None => {
                json!({"isError":true,"content":[{"type":"text","text":"本机 PAD 检查未完成，请在 Studio 的 Windows 自动化页核对安装与连接状态。"}]})
            }
        },
    )
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn reply(req: Value) -> Option<Value> {
    if req["jsonrpc"] != "2.0"
        || !req["method"].is_string()
        || !fields(&req, &["jsonrpc", "id", "method", "params"])
    {
        return Some(error(&Value::Null, -32600, "Invalid request"));
    }
    // In particular notifications/initialized and any id-less tools/call
    // produce neither output nor a call to the PAD backend.
    let id = req.get("id")?;
    if !(id.is_string() || id.is_u64() || id.is_i64()) {
        return Some(error(&Value::Null, -32600, "Invalid ID"));
    }
    let empty = json!({});
    let params = req.get("params").unwrap_or(&empty);
    let invalid = || Some(error(id, -32602, "未知工具或参数不符合声明。"));
    if !params.is_object()
        || params.get("_meta").is_some_and(|m| {
            !fields(m, &["progressToken"])
                || m.get("progressToken")
                    .is_some_and(|v| !v.is_string() && !v.is_number())
        })
    {
        return invalid();
    }
    let result = match req["method"].as_str()? {
        "initialize" => {
            if !fields(
                params,
                &["protocolVersion", "capabilities", "clientInfo", "_meta"],
            ) || params.get("capabilities").is_some_and(|v| !v.is_object())
                || params.get("clientInfo").is_some_and(|v| !v.is_object())
            {
                return invalid();
            }
            let protocol = match params["protocolVersion"].as_str() {
                Some(v @ ("2025-11-25" | "2025-06-18" | "2025-03-26" | "2024-11-05")) => v,
                Some(_) => "2025-11-25",
                None => return invalid(),
            };
            json!({"protocolVersion":protocol,"capabilities":{"tools":{"listChanged":false}},
                   "serverInfo":{"name":"agentos-windows","version":env!("CARGO_PKG_VERSION")},
                   "instructions":"本机状态、动作参考和静态校验。任何结果均不授予执行权限。请勿提交密钥或业务数据。"})
        }
        "ping" if fields(params, &["_meta"]) => json!({}),
        "tools/list" if fields(params, &["_meta"]) => tools(),
        "ping" | "tools/list" => return invalid(),
        "tools/call" => match call(params, crate::pad::request) {
            Some(result) => result,
            None => return invalid(),
        },
        _ => return Some(error(id, -32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

fn run(mut input: impl BufRead, mut output: impl Write) -> io::Result<()> {
    let mut buf = Vec::new();
    loop {
        buf.clear();
        if input
            .by_ref()
            .take(MAX_FRAME + 2)
            .read_until(b'\n', &mut buf)?
            == 0
        {
            return Ok(());
        }
        let terminated = buf.ends_with(b"\n");
        if terminated {
            buf.pop();
            if buf.ends_with(b"\r") {
                buf.pop();
            }
        }
        let response = if buf.len() as u64 > MAX_FRAME {
            if !terminated {
                input.skip_until(b'\n')?;
            }
            Some(error(&Value::Null, -32600, "Request too large"))
        } else {
            match serde_json::from_slice(&buf) {
                Ok(req) => reply(req),
                Err(_) => Some(error(&Value::Null, -32700, "Invalid JSON")),
            }
        };
        if let Some(row) = response {
            writeln!(output, "{row}")?;
            output.flush()?;
        }
    }
}

pub fn serve() -> i32 {
    i32::from(run(io::stdin().lock(), io::stdout().lock()).is_err())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handshake_and_exact_tool_set() {
        let init = reply(json!({"jsonrpc":"2.0","id":1,"method":"initialize",
            "params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"local","version":"1"},"capabilities":{}}})).unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        assert!(reply(json!({"jsonrpc":"2.0","method":"notifications/initialized"})).is_none());
        assert!(
            reply(json!({"jsonrpc":"2.0","method":"tools/call","params":{"name":STATUS}}))
                .is_none()
        );
        let list = reply(json!({"jsonrpc":"2.0","method":"tools/list","id":"a"})).unwrap();
        let names = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| {
                assert_eq!(t["annotations"]["readOnlyHint"], true);
                assert_eq!(t["inputSchema"]["additionalProperties"], false);
                t["name"].as_str().unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(names, [STATUS, SEARCH, VALIDATE]);
    }

    #[test]
    fn invalid_requests_never_reach_backend() {
        for p in [
            json!({"name":STATUS,"arguments":{"path":"C:/override"}}),
            json!({"name":STATUS,"arguments":null}),
            json!({"name":STATUS,"run":true}),
            json!({"name":"designer_open"}),
            json!({"name":SEARCH,"arguments":{"query":false}}),
            json!({"name":SEARCH,"arguments":{"query":"X".repeat(MAX_QUERY+1)}}),
            json!({"name":VALIDATE,"arguments":{"source":"SET Total TO 1","execute":true}}),
            json!({"name":VALIDATE,"arguments":{"source":"  "}}),
            json!({"name":VALIDATE,"arguments":{"source":"文".repeat(MAX_SOURCE/3+1)}}),
        ] {
            assert!(call(&p, |_, _| panic!("unexpected dispatch")).is_none());
        }
        let invalid = reply(json!({"jsonrpc":"2.0","id":9,"method":"tools/call",
            "params":{"name":STATUS,"_meta":{"path":"bad"}}}))
        .unwrap();
        assert_eq!(invalid["error"]["code"], -32602);
    }

    #[test]
    fn filters_paths_diagnostics_and_unexpected_fields() {
        let status = call(&json!({"name":STATUS}), |action, input| {
            assert_eq!((action, input), ("status", ""));
            Ok(
                json!({"path":"private","studioPath":"private","advice":"private",
                "installed":true,"mcpConnected":true,"validatorReady":true,"businessVerified":false,
                "integrationEnabled":false,"disabledByAdministrator":false,"actionCount":1448,
                "toolCount":23,"connectorCount":186,"mcpVersion":"2.75.152.26342"}),
            )
        })
        .unwrap();
        assert_eq!(status["structuredContent"]["integrationEnabled"], false);
        assert!(!status.to_string().contains("private"));
        let docs = call(&json!({"name":SEARCH,"arguments":{"query":"Excel"}}),|action,input| {
            assert_eq!((action,input),("search","Excel"));
            Ok(json!({"total":1,"items":[{"name":"Excel","description":"desc","syntax":"flow","path":"private"}]}))
        }).unwrap();
        assert_eq!(docs["structuredContent"]["total"], 1);
        assert!(!docs.to_string().contains("private"));
        let params = json!({"name":VALIDATE,"arguments":{"source":"private"}});
        let invalid = call(&params, |action, input| {
            assert_eq!((action, input), ("validate", "private"));
            Ok(json!({"valid":false,"executed":false,"source":input,
                "diagnostics":[{"line":1,"message":"private"}]}))
        })
        .unwrap();
        assert_eq!(invalid["structuredContent"]["diagnostics"][0]["line"], 1);
        assert!(!invalid.to_string().contains("private"));
        for outcome in [
            Err("private".to_string()),
            Ok(json!({"valid":true,"executed":true,"diagnostics":[]})),
        ] {
            let failure = call(&params, |_, _| outcome).unwrap();
            assert_eq!(failure["isError"], true);
            assert!(!failure.to_string().contains("private"));
        }
    }

    #[test]
    fn damaged_and_oversize_frames_do_not_break_next_ping() {
        let ping = json!({"jsonrpc":"2.0","id":3,"method":"ping"});
        let input = format!(
            "{{bad\n{}{ping}\n{ping}\r\n",
            "x".repeat(MAX_FRAME as usize + 2)
        );
        let mut out = Vec::new();
        run(input.as_bytes(), &mut out).unwrap();
        let lines = String::from_utf8(out).unwrap();
        let rows = lines
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["error"]["code"], -32700);
        assert_eq!(rows[1]["error"]["code"], -32600);
        assert_eq!(rows[2]["result"], json!({}));
    }
}
