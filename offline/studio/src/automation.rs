//! Headless Studio interface. One call per process, no Tauri window, server or
//! background listener. The method table is also the machine-readable contract.
use crate::{discovery_center, environment, lab_center};
use serde_json::{Value, json};
use std::io::{self, IsTerminal, Read, Write};

const INVALID: &str = "未知操作或参数不符合声明。请先调用 --api capabilities。";
type Result<T> = std::result::Result<T, String>;

fn capabilities() -> Value {
    let ops = [
        (
            "remote.list",
            "",
            "none",
            "local",
            "列出远程设备和可复制的 MCP 启动参数，不含密码",
        ),
        (
            "remote.save",
            "--stdin",
            "json",
            "profile",
            "新增或修改本机设备配置，传入 node。连接目标改变会清除已保存的密码",
        ),
        (
            "remote.remove",
            "--stdin",
            "json",
            "revoke",
            "按 id 删除本机配置及凭据，不删除远端数据",
        ),
        (
            "remote.forget",
            "--stdin",
            "json",
            "revoke",
            "按 id 清除本机加密凭据",
        ),
        (
            "remote.probe",
            "--stdin",
            "json",
            "ssh",
            "按 id 检查 SSH 和资源，可提供 password；remember=true 且验证通过才在本机加密保存",
        ),
        (
            "remote.verify",
            "--stdin",
            "json",
            "ssh",
            "按 id 实调接口发现、隔离计算器、临时编辑器和可用的工作空间服务，写入未知时不重放",
        ),
        (
            "pad.settings",
            "",
            "none",
            "local",
            "只读查看已打开的 Power Automate 设置面板覆盖范围",
        ),
        (
            "desktop.status",
            "",
            "none",
            "local",
            "查看桌面助手状态和当前窗口授权",
        ),
        (
            "desktop.observe",
            "--stdin",
            "json",
            "local",
            "读取已选窗口的控件，传入 session",
        ),
        (
            "desktop.stop",
            "--stdin",
            "json",
            "revoke",
            "断开桌面助手当前窗口，传入 session",
        ),
        (
            "pad.status",
            "",
            "none",
            "local",
            "检查 Power Automate Desktop、MCP 和代理集成，不运行流程",
        ),
        (
            "pad.search",
            "query",
            "none",
            "local",
            "搜索本机 PAD 动作目录，最多返回 20 项语法，限 100 字",
        ),
        (
            "pad.validate",
            "--stdin",
            "robin",
            "local",
            "使用微软校验器检查 Robin 文本，限 128 KiB，临时文件用后删除，不运行流程",
        ),
        (
            "capabilities",
            "",
            "none",
            "local",
            "查看可调用的方法、参数与影响",
        ),
        (
            "tools.list",
            "",
            "none",
            "local",
            "列出打包的 MCP 和安装状态",
        ),
        (
            "tools.test",
            "id",
            "none",
            "probe",
            "校验并运行指定的本机 MCP 协议测试",
        ),
        (
            "environment.catalog",
            "[component]",
            "none",
            "local",
            "读取内置的组件目录",
        ),
        (
            "environment.dependencies",
            "component ...",
            "none",
            "local",
            "计算依赖顺序，不执行安装",
        ),
        (
            "openapi.inspect",
            "--stdin",
            "json",
            "local",
            "解析本地 OpenAPI JSON，不请求目标系统",
        ),
        (
            "business.review",
            "--stdin",
            "json",
            "local",
            "按操作号核对本机事件或读取已发现页面的关系图，不调用目标网站",
        ),
        (
            "business.preview",
            "--stdin",
            "json",
            "local",
            "传入 path 指定本机工具包 JSON 完整路径，预览工具和 MCP 配置，不执行或写入",
        ),
        (
            "notion.status",
            "",
            "none",
            "local",
            "返回配置状态、上次同步时间和数量，不联网",
        ),
        (
            "notion.test",
            "",
            "none",
            "notion",
            "在线验证已保存的连接，更新本机状态，失效时撤销本机授权",
        ),
        (
            "notion.sync",
            "",
            "none",
            "notion",
            "读取云端技能，原子更新本机缓存，变更版本需重新授权",
        ),
        (
            "notion.list",
            "local|notion",
            "none",
            "operator",
            "列出该来源的技能元数据，含未启用项",
        ),
        (
            "notion.preview",
            "id version",
            "none",
            "operator",
            "本机管理员预览指定版本，不执行正文",
        ),
        (
            "notion.enable",
            "id version",
            "none",
            "grant",
            "向本机接入此 MCP 的客户端开放指定版本",
        ),
        (
            "notion.disable",
            "id version",
            "none",
            "revoke",
            "停止 MCP 读取指定版本",
        ),
        (
            "notion.connect",
            "--stdin",
            "secret",
            "notion",
            "首次验证并加密保存令牌，已有连接不会被覆盖",
        ),
        (
            "notion.replace",
            "--stdin --confirm",
            "secret",
            "notion",
            "验证新令牌后替换本机连接，清空原缓存与授权",
        ),
        (
            "notion.disconnect",
            "--confirm",
            "none",
            "revoke",
            "删除本机缓存、令牌与授权，不变更 Notion",
        ),
    ];
    let methods: Vec<_> = ops
        .iter()
        .map(|(name, args, stdin, scope, effect)| {
            let link = matches!(*name, "notion.test" | "notion.sync");
            json!({"name":name, "args":args, "stdin":stdin, "scope":scope,"effect":effect,
            "requiresConnection":link || matches!(*name,"notion.enable"|"notion.disable"),
            "network":matches!(*scope,"notion"|"ssh"),"writesLocal":matches!(*scope,"notion"|"grant"|"revoke"|"profile"|"ssh") || *name=="pad.validate",
            "writesCloud":false, "requiresConfirmation":args.contains("--confirm")})
        })
        .collect();
    json!({"protocol":"agentos.studio/v1","methods":methods,
        "remoteMcp":{"args":["--remote-mcp","<device-id>","<service>"],"services":["openapi","calculator","editor","workspaces"],"authentication":"SSH key or local DPAPI credential. Harnesses can append --auth-stdin to supply an initial password JSON frame through a private pipe."},
        "desktopAgentMcp":{"args":["--desktop-agent-mcp"],"tools":agentos_desktop::mcp::agent_tools()},
        "desktopMcp":{"args":["--desktop-mcp"],"tools":["desktop_status","desktop_observe","desktop_guide","desktop_preview","desktop_recipes","desktop_resolve","desktop_progress","desktop_pause","desktop_resume","desktop_run","desktop_stop"]},
        "windowsMcp":{"args":["--pad-mcp"],"tools":["pad_status","pad_search_actions","pad_validate_robin"]},
        "notionMcp":{"args":["--manage"],"additionalTools":["notion_status","notion_test","notion_sync"]}})
}

fn from_stdin(input: &mut dyn Read, max: usize) -> Result<String> {
    let mut raw = String::new();
    input
        .take((max + 1) as u64)
        .read_to_string(&mut raw)
        .map_err(|_| "无法读取 UTF-8 输入。")?;
    if raw.len() > max || raw.is_empty() {
        return Err("标准输入为空或超出长度限制。".into());
    }
    Ok(raw.trim_start_matches('\u{feff}').trim().to_owned())
}

fn invoke(args: &[&str], input: &mut dyn Read) -> Result<Value> {
    match args {
        [] | ["capabilities"] => Ok(capabilities()),
        ["remote.list"] => crate::remote::request(json!({"action":"list"})),
        [
            op @ ("remote.save" | "remote.remove" | "remote.forget" | "remote.probe"
            | "remote.verify"),
            "--stdin",
        ] => {
            let mut req: Value =
                serde_json::from_str(&from_stdin(input, 8192)?).map_err(|_| INVALID)?;
            if !req.is_object() || req.get("action").is_some() {
                return Err(INVALID.into());
            }
            req["action"] = json!(&op[7..]);
            crate::remote::request(req)
        }
        ["pad.settings"] => agentos_desktop::request("pad", json!({}), false),
        ["desktop.status"] => agentos_desktop::request("status", json!({}), false),
        [method @ ("desktop.observe" | "desktop.stop"), "--stdin"] => {
            let args: Value =
                serde_json::from_str(&from_stdin(input, 1024)?).map_err(|_| INVALID)?;
            agentos_desktop::request(&method["desktop.".len()..], args, true)
        }
        ["pad.status"] => crate::pad::request("status", ""),
        ["pad.search", query] if !query.trim().is_empty() && query.chars().count() <= 100 => {
            crate::pad::request("search", query)
        }
        ["pad.validate", "--stdin"] => {
            let mut source = String::new();
            input
                .take(128 * 1024 + 1)
                .read_to_string(&mut source)
                .map_err(|_| "仅接受 UTF-8 流程文本。")?;
            crate::pad::request("validate", &source)
        }
        ["tools.list"] => lab_center::request("status", ""),
        ["tools.test", id] => lab_center::request("test", id),
        ["environment.catalog"] => environment::catalog(None),
        ["environment.catalog", id] => environment::catalog(Some(id)),
        ["environment.dependencies", ids @ ..] if !ids.is_empty() && ids.len() <= 128 => {
            let requested = ids.iter().map(|s| s.to_string()).collect::<Vec<_>>();
            Ok(json!({"order":environment::dependency_order(&requested)?}))
        }
        ["openapi.inspect", "--stdin"] => {
            let text = from_stdin(input, 2 * 1024 * 1024)?;
            if !text.starts_with('{') {
                return Err("只接受本地 JSON 文档。".into());
            }
            discovery_center::discover(&text)
        }
        [method @ ("business.preview" | "business.review"), "--stdin"] => {
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Request {
                path: String,
            }
            let request: Request =
                serde_json::from_str(&from_stdin(input, 8192)?).map_err(|_| INVALID)?;
            if *method == "business.review" {
                crate::business_pack::review(&request.path)
            } else {
                crate::business_pack::preview(&request.path)
            }
        }
        [method @ ("notion.status" | "notion.test" | "notion.sync")] => {
            notion030::management(&method[7..])
        }
        ["notion.list", source @ ("local" | "notion")] => {
            let snapshot = notion030::studio("status", json!({}))?;
            let entries = snapshot["items"]
                .as_array()
                .ok_or(INVALID)?
                .iter()
                .filter(|s| s["source"] == *source)
                .collect::<Vec<_>>();
            Ok(json!({"source":source,"count":entries.len(),"items":entries}))
        }
        ["notion.preview", id, version] => {
            let snapshot = notion030::studio("detail", json!({"id":id,"version":version}))?;
            Ok(json!({"skill":snapshot["detail"],"referenceOnly":true,"executionAllowed":false}))
        }
        [op @ ("notion.enable" | "notion.disable"), id, version] => notion030::local_change(
            "enable",
            json!({"id":id,"version":version,"enabled":*op=="notion.enable"}),
        ),
        ["notion.disconnect", "--confirm"] => notion030::local_change("disconnect", json!({})),
        ["notion.connect", "--stdin"] | ["notion.replace", "--stdin", "--confirm"] => {
            let secret = from_stdin(input, 1024)?;
            notion030::configure(secret, args[0] == "notion.replace")
        }
        _ => Err(INVALID.into()),
    }
}

fn envelope(result: Result<Value>) -> (Value, i32) {
    let mut out = json!({"version":env!("CARGO_PKG_VERSION"),"ok":result.is_ok()});
    match result {
        Ok(value) => {
            out["result"] = value;
            (out, 0)
        }
        Err(e) => {
            let (code, exit) = match e.as_str() {
                INVALID => ("INVALID_REQUEST", 2),
                "请先连接 Notion。" => ("NOT_CONFIGURED", 3),
                _ => ("OPERATION_FAILED", 1),
            };
            out["error"] = json!({"code":code,"message":e});
            (out, exit)
        }
    }
}
pub fn command_line() -> i32 {
    let args = std::env::args_os()
        .skip(2)
        .map(|s| s.into_string().unwrap_or_default())
        .collect::<Vec<_>>();
    let params = args.iter().map(String::as_str).collect::<Vec<_>>();
    let stdin = io::stdin();
    let result = if params.contains(&"--stdin") && stdin.is_terminal() {
        Err("请通过管道提供输入，请勿在控制台明文键入令牌。".into())
    } else {
        invoke(&params, &mut stdin.lock())
    };
    let (response, code) = envelope(result);
    if writeln!(io::stdout().lock(), "{response}").is_err() {
        return 1;
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(args: &[&str], bytes: &[u8]) -> Result<Value> {
        invoke(args, &mut &*bytes)
    }
    #[test]
    fn static_contract_and_local_parser() {
        let value = run(&[], b"").unwrap();
        let methods = value["methods"].as_array().unwrap();
        assert_eq!(methods.len(), 31);
        let preview = methods
            .iter()
            .find(|m| m["name"] == "business.preview")
            .unwrap();
        assert!(preview["writesLocal"] == false && preview["network"] == false);
        assert_eq!(
            run(
                &["business.preview", "--stdin"],
                br#"{"path":"x","command":"y"}"#
            )
            .unwrap_err(),
            INVALID
        );
        assert!(methods.iter().all(|m| m["writesCloud"] == false));
        let catalog = run(&["environment.catalog"], b"").unwrap();
        let id = catalog[0]["id"].as_str().unwrap();
        assert_eq!(run(&["environment.catalog", id], b"").unwrap()["id"], id);
        assert!(
            run(&["environment.dependencies", id], b"").unwrap()["order"]
                .as_array()
                .unwrap()
                .contains(&json!(id))
        );
        assert!(run(&["openapi.inspect", "--stdin"], b"https://example.invalid").is_err());
        assert!(run(&["openapi.inspect","--stdin"],br#"{"openapi":"3.0.3","info":{"title":"a","version":"1"},"paths":{"/check":{"get":{"operationId":"audit","responses":{"200":{"description":"OK"}}}}}}"#).is_ok());
    }
    #[test]
    fn no_generic_dispatch_or_credentials_in_args() {
        let secret = "do-not-echo-this-string";
        for args in [
            &["notion.connect", secret][..],
            &["notion.replace", "--stdin"],
            &["notion.disconnect"],
            &["notion.sync", secret],
            &["notion.status", secret],
            &["notion.preview", "a"],
            &["tools.test", "../../user.exe"],
            &["tools.run"],
            &["business.preview", secret],
            &["pad.run"],
            &["pad.status", "extra"],
            &["pad.validate", "file"],
            &["pad.search", ""],
            &["install"],
            &["notion.list", "any"],
        ] {
            let (value, exit) = envelope(run(args, secret.as_bytes()));
            assert_ne!(exit, 0);
            assert!(!value.to_string().contains(secret));
        }
        for bytes in [b"\xff".to_vec(), vec![b'x'; 1025], vec![]] {
            assert!(from_stdin(&mut &bytes[..], 1024).is_err());
        }
    }
}
