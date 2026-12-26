//! One bounded stdio session. Never forward untrusted response text into logs or UI.
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::Child;
use std::time::Duration;

const LIMIT: usize = 4 * 1024 * 1024;
const IO: &str = "远程连接已中断，检查 SSH 和远端程序。";
const CONTRACT: &str = "远端 MCP 响应与约定不符，检查服务和组件版本。";
const STALE: &str = "远端控件正在刷新。";
const AMBIGUOUS: &str = "找不到唯一的目标控件，请检查应用版本和启动状态。";
const SESSION: &str = "无法确认隔离会话归属，已停止验证。";
const UNKNOWN: &str = "已发出操作，结果未能核实。未重复执行写入。";
type Result<T> = std::result::Result<T, &'static str>;

fn require(ok: bool, detail: &'static str) -> Result<()> {
    if ok { Ok(()) } else { Err(detail) }
}

fn string(value: &V) -> Result<&str> {
    value
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 256)
        .ok_or(CONTRACT)
}

fn array(value: &V) -> Result<&[V]> {
    value.as_array().map(Vec::as_slice).ok_or(CONTRACT)
}

fn unique<'a>(mut items: impl Iterator<Item = &'a V>) -> Result<&'a V> {
    let first = items.next().ok_or(AMBIGUOUS)?;
    require(items.next().is_none(), AMBIGUOUS)?;
    Ok(first)
}

fn synthetic_document() -> String {
    json!({"openapi":"3.0.3","info":{"title":"synthetic","version":"1.0"},
        "paths":{"/work/{id}":{"get":{"operationId":"readWork",
        "parameters":[{"name":"id","in":"path","required":true,"schema":{"type":"integer"}}],
        "responses":{"200":{"description":"OK"}}}}}})
    .to_string()
}

struct Session<R, W> {
    reader: R,
    writer: W,
    budget: usize,
    seq: u64,
    version: Option<String>,
    tools: usize,
    workspaces: Option<V>,
    instance: String,
    write_started: bool,
}

impl<R: BufRead, W: Write> Session<R, W> {
    fn new(reader: R, writer: W) -> Self {
        Self {
            reader,
            writer,
            budget: LIMIT,
            seq: 0,
            version: None,
            tools: 0,
            workspaces: None,
            instance: String::new(),
            write_started: false,
        }
    }

    fn send(&mut self, message: V) -> Result<()> {
        serde_json::to_writer(&mut self.writer, &message).map_err(|_| IO)?;
        self.writer
            .write_all(b"\n")
            .and_then(|_| self.writer.flush())
            .map_err(|_| IO)
    }

    fn rpc(&mut self, method: &str, params: V) -> Result<V> {
        self.seq += 1;
        self.send(json!({"jsonrpc":"2.0","id":self.seq,"method":method,"params":params}))?;
        for _ in 0..32 {
            let mut line = Vec::new();
            let n = self
                .reader
                .by_ref()
                .take(self.budget as u64)
                .read_until(b'\n', &mut line)
                .map_err(|_| IO)?;
            self.budget -= n;
            require(n != 0, IO)?;
            require(line.ends_with(b"\n"), "远端响应超出限制或不完整。")?;
            let mut reply: V = serde_json::from_slice(&line).map_err(|_| CONTRACT)?;
            require(
                reply["jsonrpc"] == "2.0" && reply.get("error").is_none(),
                CONTRACT,
            )?;
            if reply.get("id").is_none()
                && reply["method"]
                    .as_str()
                    .is_some_and(|v| v.starts_with("notifications/"))
                && reply.get("result").is_none()
            {
                continue;
            }
            require(
                reply["id"].as_u64() == Some(self.seq)
                    && reply.get("method").is_none()
                    && reply["result"].is_object(),
                CONTRACT,
            )?;
            return Ok(reply["result"].take());
        }
        Err(CONTRACT)
    }

    fn tool(&mut self, name: &str, mut arguments: V) -> Result<V> {
        if !self.instance.is_empty() {
            arguments["instance_id"] = json!(self.instance);
        }
        // From this point a disconnect may hide an accepted write. Never retry this call.
        self.write_started |= matches!(name, "element.invoke" | "element.set_value");
        let mut reply = self.rpc("tools/call", json!({"name":name,"arguments":arguments}))?;
        let mut doc = reply["structuredContent"].take();
        if !self.instance.is_empty() {
            require(doc["instance_id"] == self.instance, SESSION)?;
        }
        if reply["isError"] == true {
            return Err(match doc["error"]["code"].as_str() {
                Some("ELEMENT_NOT_FOUND" | "BACKEND_UNAVAILABLE") => STALE,
                _ => "远程工具拒绝了调用，请检查应用和权限。",
            });
        }
        require(
            reply.get("isError").is_none_or(|v| v == false)
                && doc.is_object()
                && doc.get("error").is_none(),
            CONTRACT,
        )?;
        if self.instance.is_empty() {
            Ok(doc)
        } else {
            require(doc["data"].is_object(), CONTRACT)?;
            Ok(doc["data"].take())
        }
    }

    fn verify(&mut self, service: &str) -> Result<&'static str> {
        let init = self.rpc(
            "initialize",
            json!({
                "protocolVersion":"2025-06-18","capabilities":{},
                "clientInfo":{"name":"agentos-remote-check","version":env!("CARGO_PKG_VERSION")}
            }),
        )?;
        let info = &init["serverInfo"];
        let server = string(&info["name"])?;
        let version = string(&info["version"])?;
        require(
            init["protocolVersion"] == "2025-06-18"
                && init["capabilities"]["tools"].is_object()
                && version.len() <= 32
                && version.split('.').count() == 3
                && version.split('.').all(|s| s.parse::<u32>().is_ok()),
            CONTRACT,
        )?;
        let expected: &[&str] = match (service, server) {
            ("openapi", "agentos-openapi-mcp") => &["discover_openapi", "describe_operation"],
            ("workspaces", "agentos-spaces") => &[
                "workspace.open",
                "workspace.list",
                "workspace.tools",
                "workspace.call",
                "workspace.close",
                "workspace.status",
            ],
            ("calculator", "agentos-fedora-desktop" | "agentos-p0") => &[
                "system.info",
                "window.list",
                "element.tree",
                "element.inspect",
                "element.invoke",
            ],
            ("editor", "agentos-fedora-desktop") => &[
                "system.info",
                "window.list",
                "element.tree",
                "element.inspect",
                "element.invoke",
                "element.set_value",
            ],
            _ => return Err(CONTRACT),
        };
        self.version = Some(version.to_owned());
        self.send(json!({"jsonrpc":"2.0","method":"notifications/initialized","params":{}}))?;
        let listing = self.rpc("tools/list", json!({}))?;
        let tools = array(&listing["tools"])?;
        self.tools = tools.len();
        require(
            listing["nextCursor"].is_null()
                && tools.len() == expected.len()
                && expected
                    .iter()
                    .all(|&name| tools.iter().any(|t| t["name"] == name)),
            CONTRACT,
        )?;
        if service == "openapi" {
            return self.openapi();
        }
        if service == "workspaces" {
            let status = self.tool("workspace.status", json!({}))?;
            require(
                super::valid_capacity(&status) && status["version"] == version,
                CONTRACT,
            )?;
            self.workspaces = Some(status);
            return Ok(if version == "0.4.2" || version == "0.4.6" {
                "已核对 6 个工作空间工具，读取容量及浏览器配置。未启动浏览器或访问网站。"
            } else {
                "已核对 6 个工作空间工具，并读取可用容量。此次检查未新建工作空间。"
            });
        }
        let id_path = "/inputSchema/properties/instance_id/const";
        let id = string(tools[0].pointer(id_path).ok_or(SESSION)?)?;
        let prefix = if service == "editor" {
            "edit-"
        } else {
            "calc-"
        };
        require(
            id.strip_prefix(prefix)
                .is_some_and(|s| s.len() == 8 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
                && tools
                    .iter()
                    .all(|t| t.pointer(id_path).and_then(V::as_str) == Some(id)),
            SESSION,
        )?;
        self.instance = id.into();
        let info = self.tool("system.info", json!({}))?;
        let caps = array(&info["capabilities"])?;
        require(
            info["backend"] == "Xvfb+AT-SPI2"
                && caps.len() == expected.len()
                && expected.iter().all(|&name| caps.iter().any(|v| v == name)),
            SESSION,
        )?;
        let windows = self.tool("window.list", json!({"include_hidden":true}))?;
        let windows = array(&windows["windows"])?;
        if service == "editor" {
            self.editor(windows)
        } else {
            let win = unique(windows.iter().filter(|w| w["title"] == "Calculator"))?;
            self.calculator(string(&win["window_id"])?)
        }
    }

    fn openapi(&mut self) -> Result<&'static str> {
        let input = synthetic_document();
        let hash: String = Sha256::digest(input.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let catalog = self.tool("discover_openapi", json!({"input":input}))?;
        let [item] = array(&catalog["operations"])? else {
            return Err(CONTRACT);
        };
        let param = &item["params"][0];
        require(
            catalog["sourceSha256"] == hash
                && catalog["executionAllowed"] == false
                && item["id"] == "readWork"
                && item["method"] == "GET"
                && item["path"] == "/work/{id}"
                && param["name"] == "id"
                && param["location"] == "path"
                && param["required"] == true
                && param["kind"] == "integer",
            CONTRACT,
        )?;
        let detail = self.tool(
            "describe_operation",
            json!({"input":input,"operationId":item["id"]}),
        )?;
        require(
            detail["operation"] == *item
                && detail["sourceSha256"] == hash
                && detail["executionAllowed"] == false,
            CONTRACT,
        )?;
        let bad = self.rpc(
            "tools/call",
            json!({"name":"discover_openapi",
            "arguments":{"input":"https://example.invalid/a"}}),
        )?;
        require(
            bad["isError"] == true && bad["structuredContent"].is_null(),
            CONTRACT,
        )?;
        Ok("合成接口的摘要、必填参数及操作详情一致，已拒绝网址输入。未调用业务接口。")
    }

    fn tree(&mut self, window: &str) -> Result<Vec<V>> {
        let mut tree = self.tool(
            "element.tree",
            json!({
                "window_id":window, "max_depth":32, "max_nodes":1024
            }),
        )?;
        require(tree["truncated"] == false, "控件树不完整，已停止验证。")?;
        let mut pending = vec![tree["root"].take()];
        let mut items = Vec::new();
        while let Some(mut node) = pending.pop() {
            require(
                node.is_object() && node["window_id"] == window && items.len() < 1024,
                SESSION,
            )?;
            let V::Array(children) = node["children"].take() else {
                return Err(CONTRACT);
            };
            pending.extend(children);
            items.push(node);
        }
        Ok(items)
    }

    fn inspect(&mut self, window: &str, id: &str) -> Result<V> {
        let mut reply = self.tool("element.inspect", json!({"element_id":id}))?;
        let node = reply["element"].take();
        require(
            node["window_id"] == window && node["element_id"] == id,
            SESSION,
        )?;
        Ok(node)
    }

    // Only re-read after an action. A stale element is not permission to replay the action.
    fn readback(&mut self, mut read: impl FnMut(&mut Self) -> Result<bool>) -> Result<()> {
        for _ in 0..6 {
            std::thread::sleep(Duration::from_millis(200));
            match read(self) {
                Ok(true) => return Ok(()),
                Ok(false) | Err(STALE) => continue,
                Err(e) => return Err(e),
            }
        }
        Err(UNKNOWN)
    }

    fn calculator_text(&mut self, window: &str, tree: &[V]) -> Result<Vec<String>> {
        let mut values = Vec::new();
        for field in tree.iter().filter(|n| n["role"] == "text") {
            require(values.len() < 8, AMBIGUOUS)?;
            let node = self.inspect(window, string(&field["element_id"])?)?;
            values.push(node["text"].as_str().ok_or(CONTRACT)?.trim().to_owned());
        }
        require(!values.is_empty(), AMBIGUOUS)?;
        Ok(values)
    }

    fn calculator(&mut self, window: &str) -> Result<&'static str> {
        let items = self.tree(window)?;
        require(
            self.calculator_text(window, &items)?
                .iter()
                .all(String::is_empty),
            "计算器已有输入，未执行操作。",
        )?;
        // Resolve the whole expression before issuing the first action.
        let mut commands = Vec::new();
        for key in ["5", "3", "×", "1", "6", "="] {
            let button = unique(
                items
                    .iter()
                    .filter(|n| n["role"] == "button" && n["name"] == key),
            )?;
            let id = string(&button["element_id"])?;
            let node = self.inspect(window, id)?;
            require(node["name"] == key && node["role"] == "button", AMBIGUOUS)?;
            let action = unique(
                array(&node["actions"])?
                    .iter()
                    .filter(|a| a["name"] == "click"),
            )?;
            commands.push(json!({"element_id":id,"action_id":string(&action["action_id"])?}));
        }
        for args in commands {
            let ack = self.tool("element.invoke", args.clone())?;
            require(
                ack["accepted"] == true
                    && ack["element_id"] == args["element_id"]
                    && ack["action_id"] == args["action_id"],
                UNKNOWN,
            )?;
        }
        self.readback(|s| {
            let fresh = s.tree(window)?;
            let values = s.calculator_text(window, &fresh)?;
            Ok(values.iter().any(|v| v == "848"))
        })?;
        Ok("GNOME 计算器按控件名称完成 53 × 16，已回读 848。")
    }

    fn editor(&mut self, windows: &[V]) -> Result<&'static str> {
        require(windows.len() <= 8, AMBIGUOUS)?;
        let mut fields = Vec::new();
        for w in windows {
            for n in self.tree(string(&w["window_id"])?)? {
                if editor_field(&n) {
                    fields.push(n);
                }
            }
        }
        let field = unique(fields.iter())?;
        let window = string(&field["window_id"])?;
        let id = string(&field["element_id"])?;
        let before = self.inspect(window, id)?;
        require(
            editor_field(&before) && before["text"] == "",
            "编辑器没有唯一空白文档，未写入。",
        )?;
        let text = format!(
            "AgentOS · Fedora\n文本回读 {:016x}",
            getrandom::u64().map_err(|_| "无法生成验证标识。")?
        );
        let ack = self.tool("element.set_value", json!({"element_id":id,"value":text}))?;
        require(
            ack["before"] == "" && ack["after"] == text && ack["changed"] == true,
            UNKNOWN,
        )?;
        self.readback(|s| {
            let node = s.inspect(window, id)?;
            Ok(editor_field(&node) && node["text"] == text)
        })?;
        Ok("在隔离编辑器中写入临时中文文本并独立回读一致，未保存文件。")
    }

    fn report(&mut self, service: &str) -> V {
        let (status, detail) = match self.verify(service) {
            Ok(msg) => ("PASS", msg),
            Err(_) if self.write_started => ("UNKNOWN", UNKNOWN),
            Err(msg) => ("FAILED", msg),
        };
        let mut result =
            json!({"service":service,"tools":self.tools,"status":status,"detail":detail});
        if let Some(v) = &self.version {
            result["version"] = json!(v);
        }
        if let Some(status) = self.workspaces.take() {
            result["workspaces"] = status;
        }
        result
    }
}

fn editor_field(n: &V) -> bool {
    n["role"] == "text"
        && n["states"]
            .as_array()
            .is_some_and(|s| s.iter().any(|v| v == "multi-line"))
        && n["capabilities"]
            .as_array()
            .is_some_and(|s| s.iter().any(|v| v == "EditableText"))
}

pub(super) fn check(child: &mut Child, service: &str) -> V {
    match (child.stdin.take(), child.stdout.take()) {
        (Some(input), Some(output)) => Session::new(BufReader::new(output), input).report(service),
        _ => json!({"service":service,"tools":0,"status":"FAILED","detail":IO}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn session(replies: Vec<V>) -> Session<Cursor<Vec<u8>>, Vec<u8>> {
        let mut bytes = Vec::new();
        for (index, result) in replies.into_iter().enumerate() {
            let msg = json!({"jsonrpc":"2.0","id":index+1,"result":result});
            writeln!(bytes, "{msg}").unwrap();
        }
        Session::new(Cursor::new(bytes), Vec::new())
    }

    #[test]
    fn workspace_probe_calls_only_status_and_checks_identity_and_capacity() {
        let tools: Vec<_> = ["open", "list", "tools", "call", "close", "status"]
            .iter()
            .map(|verb| json!({"name":format!("workspace.{verb}")}))
            .collect();
        let status = json!({"version":"0.4.1","capacity":4,"active":4,"available":0});
        let replies = vec![
            json!({"protocolVersion":"2025-06-18","capabilities":{"tools":{}},
                "serverInfo":{"name":"agentos-spaces","version":"0.4.1"}}),
            json!({"tools": tools}),
            json!({"isError":false,"structuredContent":status}),
        ];
        let mut s = session(replies.clone());
        let report = s.report("workspaces");
        assert_eq!(report["status"], "PASS");
        assert_eq!(report["workspaces"], status);
        let sent = String::from_utf8(s.writer).unwrap();
        assert_eq!(sent.matches("tools/call").count(), 1);
        assert!(sent.contains("workspace.status"));
        assert!(!sent.contains("workspace.open"));
        let mut browser = replies.clone();
        browser[0]["serverInfo"]["version"] = json!("0.4.2");
        browser[2]["structuredContent"]["version"] = json!("0.4.2");
        browser[2]["structuredContent"]["browser"] =
            json!({"version":"0.4.2","installed":true,"configuredOrigins":0});
        let mut current = session(browser.clone());
        let current_report = current.report("workspaces");
        assert_eq!(current_report["status"], "PASS");
        assert_eq!(
            current_report["workspaces"],
            browser[2]["structuredContent"]
        );
        assert!(
            !String::from_utf8(current.writer)
                .unwrap()
                .contains("workspace.open")
        );
        browser[2]["structuredContent"]["browser"]["origin"] = json!("private-site");
        let malformed = session(browser).report("workspaces");
        assert_eq!(malformed["status"], "FAILED");
        assert!(!malformed.to_string().contains("private-site"));
        for (index, path, value) in [
            (0, "/serverInfo/name", json!("other")),
            (0, "/serverInfo/version", json!("0.4.0")),
            (1, "/tools/0/name", json!("workspace.list")),
            (2, "/structuredContent/active", json!(5)),
            (2, "/structuredContent", json!(null)),
            (2, "/isError", json!(true)),
        ] {
            let mut invalid = replies.clone();
            *invalid[index].pointer_mut(path).unwrap() = value;
            let failed = session(invalid).report("workspaces");
            assert_eq!(failed["status"], "FAILED");
            assert!(failed.get("workspaces").is_none());
        }
    }

    #[test]
    fn rejects_invalid_frames_without_disclosing_them() {
        for frame in [
            json!({"jsonrpc":"2.0","id":3,"result":{"secret":"forbidden"}}),
            json!({"jsonrpc":"2.0","id":1,"error":{"message":"forbidden"},"result":{}}),
            json!({"jsonrpc":"2.0","id":1,"method":"server_request","result":{}}),
            json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18",
                "capabilities":{"tools":{}},"serverInfo":{"name":"agentos-openapi-mcp","version":"forbidden"}}}),
        ] {
            let mut s = Session::new(Cursor::new(format!("{frame}\n")), Vec::new());
            let report = s.report("openapi");
            assert_eq!(report["status"], "FAILED");
            assert!(!report.to_string().contains("forbidden"));
        }
    }

    #[test]
    fn bounds_input_even_without_terminator() {
        let mut s = Session::new(Cursor::new(vec![b'x'; LIMIT + 1]), Vec::new());
        assert_eq!(s.report("openapi")["status"], "FAILED");
        assert_eq!(s.reader.position(), LIMIT as u64);
    }

    #[test]
    fn stale_session_is_not_accepted_as_readback() {
        let mut s = session(vec![json!({"structuredContent":{
            "instance_id":"other","data":{"element":{"text":"848"}}
        }})]);
        s.instance = "calc-01234567".to_owned();
        assert_eq!(s.tool("element.inspect", json!({})), Err(SESSION));
    }

    #[test]
    fn discovery_requires_matching_details_and_url_rejection() {
        let digest: String = Sha256::digest(synthetic_document().as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let item = json!({"id":"readWork","path":"/work/{id}","method":"GET",
            "params":[{"name":"id","location":"path","kind":"integer","required":true}]});
        let replies = vec![
            json!({"structuredContent":{"operations":[item],"sourceSha256":digest,"executionAllowed":false}}),
            json!({"structuredContent":{"operation":item,"sourceSha256":digest,"executionAllowed":false}}),
            json!({"isError":true}),
        ];
        assert!(session(replies.clone()).openapi().is_ok());
        let mut wrong = replies.clone();
        wrong[1]["structuredContent"]["operation"]["path"] = json!("/wrong");
        assert!(session(wrong).openapi().is_err());
        let mut accepted = replies;
        accepted[2]["isError"] = json!(false);
        assert!(session(accepted).openapi().is_err());
    }

    #[test]
    fn calculator_refreshes_only_reads_when_a_control_disappears() {
        let id = "calc-a123b456";
        let keys = ["5", "3", "×", "1", "6", "="];
        let wrap = |data: V| json!({"structuredContent":{"instance_id":id,"data":data}});
        let field = json!({"element_id":"display","window_id":"w","role":"text","children":[]});
        let mut children = vec![field.clone()];
        for key in keys {
            children.push(
                json!({"element_id":key,"name":key,"role":"button","window_id":"w","children":[]}),
            );
        }
        let tree = wrap(json!({"root":{"window_id":"w","children":children},"truncated":false}));
        let mut replies = vec![
            tree.clone(),
            wrap(json!({"element":{
            "window_id":"w","element_id":"display","text":""}})),
        ];
        for key in keys {
            replies.push(wrap(
                json!({"element":{"element_id":key,"window_id":"w","role":"button",
                "name":key,"actions":[{"name":"click","action_id":"0"}]}}),
            ));
        }
        for key in keys {
            replies.push(wrap(
                json!({"element_id":key,"action_id":"0","accepted":true}),
            ));
        }
        replies.push(json!({"isError":true,"structuredContent":{
            "instance_id":id,"error":{"code":"ELEMENT_NOT_FOUND"}}}));
        replies.push(tree);
        replies.push(wrap(
            json!({"element":{"window_id":"w","element_id":"display","text":"848"}}),
        ));
        let mut s = session(replies);
        s.instance = id.to_owned();
        assert!(s.calculator("w").is_ok());
        let requests = String::from_utf8(s.writer).unwrap();
        assert_eq!(requests.matches("element.invoke").count(), 6);
        assert_eq!(requests.matches("element.tree").count(), 3);
    }

    fn editor_replies(before: &str) -> Vec<V> {
        let id = "edit-01234567";
        let names = [
            "system.info",
            "window.list",
            "element.tree",
            "element.inspect",
            "element.invoke",
            "element.set_value",
        ];
        let tools: Vec<_> = names
            .iter()
            .map(|name| {
                json!({
                    "name":name,"inputSchema":{"properties":{"instance_id":{"const":id}}}
                })
            })
            .collect();
        let envelope = |data: V| json!({"structuredContent":{"instance_id":id,"data":data}});
        let doc = json!({"window_id":"w","element_id":"entry","role":"text","children":[],
            "states":["multi-line"],"capabilities":["EditableText","Text"],"text":before});
        vec![
            json!({"protocolVersion":"2025-06-18","capabilities":{"tools":{}},
                "serverInfo":{"name":"agentos-fedora-desktop","version":"0.4.0"}}),
            json!({"tools":tools}),
            envelope(json!({"backend":"Xvfb+AT-SPI2","capabilities":names})),
            envelope(json!({"windows":[{"window_id":"w"}]})),
            envelope(json!({"root":doc,"truncated":false})),
            envelope(json!({"element":doc})),
        ]
    }

    #[test]
    fn nonempty_editor_is_never_modified() {
        let mut s = session(editor_replies("private contents"));
        let result = s.report("editor");
        assert_eq!(result["status"], "FAILED");
        assert!(!s.write_started);
        assert!(!result.to_string().contains("private contents"));
    }

    #[test]
    fn lost_editor_ack_is_unknown_and_never_replayed() {
        let mut s = session(editor_replies(""));
        let report = s.report("editor");
        assert_eq!(report["status"], "UNKNOWN");
        assert_eq!(report["tools"], 6);
        let requests: Vec<V> = String::from_utf8(s.writer)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(
            requests
                .iter()
                .filter(|v| v["params"]["name"] == "element.set_value")
                .count(),
            1
        );
        assert!(
            requests
                .iter()
                .all(|v| v["params"]["name"] != "element.invoke")
        );
    }
}
