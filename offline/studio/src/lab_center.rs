use crate::{
    local_exec::{self, Result},
    release_bundle::Manifest,
};
use serde_json::{Value, json};
use std::{path::Path, process::Command};
struct Tool {
    id: &'static str,
    name: &'static str,
    purpose: &'static str,
    exe: &'static str,
    args: &'static [&'static str],
    methods: &'static [&'static str],
}
pub fn count() -> usize {
    ITEMS.len()
}
const ITEMS: [Tool; 6] = [
    Tool {
        id: "notion-skills",
        name: "Notion 技能库",
        purpose: "只读查找和阅读本机已授权的技能。在「Notion 技能库」里管理同步和授权。",
        exe: "labs/notion/agentos-notion-mcp.exe",
        args: &[],
        methods: &["notion_skill_search", "notion_skill_read"],
    },
    Tool {
        id: "agentos-openapi",
        name: "接口发现",
        purpose: "从接口文档提取能力和调用条件，只读取传入的 JSON。",
        exe: "labs/openapi/agentos-openapi-mcp.exe",
        args: &[],
        methods: &["discover_openapi", "describe_operation"],
    },
    Tool {
        id: "agentos-catalog",
        name: "4399 目录查询",
        purpose: "按名称查询公开游戏目录。",
        exe: "labs/catalog/agentos-4399.exe",
        args: &[],
        methods: &["catalog_lookup"],
    },
    Tool {
        id: "agentos-stock",
        name: "库存查询",
        purpose: "从公开的 Northwind 数据中查找库存不足的商品。",
        exe: "labs/stock/agentos-online-stock.exe",
        args: &[],
        methods: &["inventory_shortage"],
    },
    Tool {
        id: "agentos-clash",
        name: "Clash 状态",
        purpose: "只读查看本机代理运行状态。",
        exe: "labs/clash/agentos-clash-read.exe",
        args: &[],
        methods: &["clash_status"],
    },
    Tool {
        id: "agentos-signals",
        name: "Windows 通知",
        purpose: "检查通知与可用证据，无法确认时保留未知状态。",
        exe: "labs/signals/agentos-win-signals.exe",
        args: &["mcp"],
        methods: &["desktop_notification_status", "desktop_signal_evidence"],
    },
];
fn probe(root: &Path, tool: &Tool) -> Result<String> {
    let fail = "MCP 返回结果与工具声明不一致，请重新安装完整版本";
    Manifest::load(root)?.verify_file(root, tool.exe)?;
    let mut batch = vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"AgentOS-Studio","version":env!("CARGO_PKG_VERSION")}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":tool.methods[0],"arguments":{"invalidInput":true}}}),
    ];
    let api = tool.id == "agentos-openapi";
    if api {
        let input=json!({"openapi":"3.0.3","info":{"title":"self-check","version":"1"},"paths":{"/audit":{"get":{"operationId":"readAudit","responses":{"200":{"description":"OK"}}}}}}).to_string();
        for (id, name, args) in [
            (4, tool.methods[0], json!({"input":input})),
            (
                5,
                tool.methods[1],
                json!({"input":input,"operationId":"readAudit"}),
            ),
        ] {
            batch.push(json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":args}}));
        }
    }
    let input = batch.iter().map(|v| format!("{v}\n")).collect::<String>();
    let exe = root.join(tool.exe);
    let bytes = local_exec::run(
        Command::new(&exe)
            .current_dir(exe.parent().ok_or(fail)?)
            .args(tool.args),
        input.into_bytes(),
        20,
        "无法启动 MCP，请核对安装文件和本机运行权限",
    )?;
    let rows = std::str::from_utf8(&bytes)
        .map_err(|_| fail)?
        .lines()
        .map(serde_json::from_str::<Value>)
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| fail)?;
    if rows.len() != batch.len() - 1
        || rows
            .iter()
            .enumerate()
            .any(|(i, v)| v["id"] != i + 1 || v["jsonrpc"] != "2.0")
        || rows[0]["result"]["protocolVersion"] != "2025-06-18"
        || (rows[2]["error"]["code"] != -32602 && !(api && rows[2]["result"]["isError"] == true))
        || !rows[1]["result"]["tools"]
            .as_array()
            .ok_or(fail)?
            .iter()
            .map(|t| t["name"].as_str().unwrap_or(""))
            .eq(tool.methods.iter().copied())
    {
        return Err(fail.into());
    }
    if api {
        let list = &rows[3]["result"]["structuredContent"];
        let one = &rows[4]["result"]["structuredContent"];
        if list["operations"][0]["id"] != "readAudit"
            || one["operation"]["path"] != "/audit"
            || one["executionAllowed"] != false
        {
            return Err(fail.into());
        }
        Ok("已用本地文档调用两个接口发现工具，并逐项核对结果。未向目标系统发送业务请求。".into())
    } else {
        Ok("已核对协议、工具名称和无效参数拒绝。未访问真实业务数据。".into())
    }
}
pub fn verify(root: &Path) -> Result<()> {
    for t in &ITEMS {
        probe(root, t).map_err(|e| format!("{} · {e}", t.name))?;
    }
    Ok(())
}
pub fn request(action: &str, id: &str) -> Result<Value> {
    let root = local_exec::root()?;
    let items=ITEMS.iter().map(|t|{let path=root.join(t.exe);json!({"id":t.id,"name":t.name,"purpose":t.purpose,"path":path,"args":t.args,"tools":t.methods,"installed":path.is_file()})}).collect::<Vec<_>>();
    let (message, detail, verified) = match action {
        "status" => ("已检查本机文件".to_string(), String::new(), false),
        "test" => {
            let t = ITEMS
                .iter()
                .find(|t| t.id == id)
                .ok_or("未识别的 MCP 工具")?;
            (format!("{} · 连接正常", t.name), probe(&root, t)?, true)
        }
        "trial" => (
            "Gitea 业务核验通过".into(),
            crate::gitea_trial::trial(&root)?,
            true,
        ),
        _ => return Err("未知的工具操作".into()),
    };
    Ok(json!({"items":items,"message":message,"detail":detail,"verified":verified}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_arbitrary_tool() {
        assert!(request("test", "../../other.exe").is_err());
        assert!(request("run", "agentos-openapi").is_err());
        assert_eq!(request("status", "").unwrap()["verified"], false);
    }
}
