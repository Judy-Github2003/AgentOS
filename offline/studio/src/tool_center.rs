//! Tool Center uses the Environment Manager's bounded processes, host paths
//! and decoders. A tested artifact never substitutes for a live connection.
#[cfg(test)]
#[path = "tool_center_tests.rs"]
mod tests;
use super::{HIDDEN, bounded, powershell, small_json, system32};
use serde::Deserialize;
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{Read, Write},
    net::TcpStream,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};
#[derive(Deserialize)]
struct Spec {
    id: String,
    name: String,
    category: String,
    purpose: String,
    file: String,
    kind: String,
    business: String,
    note: String,
}
fn specs() -> Vec<Spec> {
    serde_json::from_str(include_str!("tools.json")).unwrap()
}
fn receipts() -> V {
    serde_json::from_str(include_str!("tool_receipts.json")).unwrap()
}
fn base() -> PathBuf {
    PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_default())
        .join("AgentOS-Discovery-Lab/integration-028")
}
fn default_path(s: &Spec, r: &V) -> PathBuf {
    let rel = &s.file;
    for (key, v) in [
        ("@home/", "USERPROFILE"),
        ("@pf/", "ProgramFiles"),
        ("@sdk/", "ProgramFiles(x86)"),
    ] {
        if let Some(x) = rel.strip_prefix(key) {
            return PathBuf::from(env::var_os(v).unwrap_or_default()).join(x);
        }
    }
    if let Some(x) = rel.strip_prefix("@system/") {
        return system32().join(x);
    }
    if rel.starts_with("@ps/") {
        return PathBuf::from(r["runtime"].as_str().unwrap_or("coreclr.dll"));
    }
    base().join(rel)
}
fn normalized(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\")
}
fn fingerprint(path: &Path) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let mut hash = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n])
    }
    Some(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
fn node() -> Command {
    let mut c = Command::new(
        PathBuf::from(env::var_os("ProgramFiles").unwrap_or_default()).join("nodejs/node.exe"),
    );
    c.env_remove("NODE_OPTIONS")
        .env_remove("NODE_PATH")
        .env_remove("MCP_CATALOG_PATH");
    c
}
fn response(mut c: Command, input: Option<Vec<u8>>, sec: u64) -> Result<String, String> {
    c.current_dir(base());
    bounded(c, input, Duration::from_secs(sec))
        .map_err(|_| "未启动或检测超时".to_string())
        .and_then(|o| {
            if o.success {
                Ok(o.text)
            } else {
                Err("调用未成功".into())
            }
        })
}
fn http(port: u16, path: &str) -> Option<String> {
    let t = Duration::from_millis(900);
    let mut socket = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), t).ok()?;
    socket.set_read_timeout(Some(t)).ok()?;
    socket.set_write_timeout(Some(t)).ok()?;
    write!(
        socket,
        "GET {path} HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    )
    .ok()?;
    let mut s = String::new();
    socket.take(32768).read_to_string(&mut s).ok()?;
    let (h, b) = s.split_once("\r\n\r\n")?;
    if h.split_whitespace().nth(1) != Some("200") {
        return None;
    }
    Some(b.to_string())
}
fn healthy(id: &str) -> bool {
    let (port, path, marker) = match id {
        "preview" => (18286, "/health", "agentos-kanboard-preview"),
        "kanboard" => (18285, "/healthcheck.php", "Database connection is OK"),
        "otel" => (49938, "/", "Server available"),
        "jaeger" => (49940, "/api/services", "\"data\""),
        _ => return false,
    };
    http(port, path).is_some_and(|s| s.contains(marker))
}
fn status_mcp(c: Command, calls: &[(&str, V)]) -> Result<(String, Vec<V>), String> {
    let mut req = vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{},"clientInfo":{"name":"studio","version":"0.2.8"},"protocolVersion":"2025-06-18"}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
    ];
    for (i, (name, a)) in calls.iter().enumerate() {
        req.push(json!({"jsonrpc":"2.0","id":3+i,"method":"tools/call","params":{"name":name,"arguments":a}}))
    }
    let input = req
        .iter()
        .map(|v| format!("{v}\n"))
        .collect::<String>()
        .into_bytes();
    let lines = response(c, Some(input), 24)?;
    let reply: Vec<V> = lines
        .lines()
        .filter_map(|s| serde_json::from_str(s).ok())
        .collect();
    let get = |id: usize| -> Result<V, String> {
        let rows: Vec<_> = reply
            .iter()
            .filter(|r| r["id"] == id && r["jsonrpc"] == "2.0")
            .collect();
        if rows.len() != 1 || !rows[0]["result"].is_object() {
            return Err("MCP 回执不完整或请求号不符".into());
        }
        Ok(rows[0]["result"].clone())
    };
    let ver = safe_version(&get(1)?["serverInfo"]["version"]);
    let listed = get(2)?;
    let mut out = vec![];
    for (i, (name, _)) in calls.iter().enumerate() {
        if !listed["tools"]
            .as_array()
            .is_some_and(|l| l.iter().any(|t| t["name"] == *name))
        {
            return Err("MCP 未注册对应工具".into());
        }
        let r = get(i + 3)?;
        let data = if r["structuredContent"].is_object() {
            r["structuredContent"].clone()
        } else {
            serde_json::from_str(r["content"][0]["text"].as_str().unwrap_or("")).unwrap_or(V::Null)
        };
        if data.is_null() && r["isError"] == true {
            return Err("MCP 调用失败".into());
        }
        out.push(data);
    }
    Ok((ver, out))
}
fn safe_version(v: &V) -> String {
    let s = v.as_str().unwrap_or("");
    if !s.is_empty()
        && s.len() <= 48
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-+".contains(c))
    {
        s.into()
    } else {
        "未知".into()
    }
}
fn details(t: &mut V, line: impl Into<String>) {
    t["details"]
        .as_array_mut()
        .unwrap()
        .push(json!(line.into()))
}
fn bridge(t: &mut V, data: &V, ver: &str, hours: bool) {
    let allow = data["authorized"] == true;
    let healthy = allow
        && data["status"] == "OK"
        && if hours {
            data["page"] == "PERSONAL_HOURS"
        } else {
            data["expected"].is_u64() && data["observed"] == data["expected"]
        };
    t["connection"] = json!(if data["paused"] == true {
        "已停用"
    } else if allow {
        "已连接"
    } else {
        "未授权"
    });
    t["mcp"] = json!(if hours || data["mcp"] == true {
        "已通过"
    } else {
        "未实调"
    });
    t["business"] = json!(if hours {
        "部分核验"
    } else if healthy && data["mcp"] == true {
        "已通过"
    } else if allow {
        "部分核验"
    } else {
        "未验证"
    });
    t["running"] = json!(if hours && data["connection"] == "connected" {
        "运行中"
    } else if hours {
        "未连接"
    } else {
        "不适用"
    });
    let (worker, reader, ext) = (
        safe_version(&data["worker"]),
        safe_version(&data["reader"]),
        safe_version(&data["extension"]),
    );
    if hours {
        t["version"] = json!(ver)
    }
    if reader != worker || worker != ext || reader == "未知" || (hours && ext != ver) {
        t["business"] = json!("部分核验");
        t["advice"] = json!("请核对浏览器扩展、后台和页面脚本是否同时更新。")
    }
    details(
        t,
        format!("扩展 {ext} · 后台 {worker} · 阅读器 {reader} · MCP {ver}"),
    );
    if !hours {
        details(
            t,
            format!(
                "本次临时浏览器已关闭。读回 {} 条，页面显示 {} 条。",
                data["observed"].as_u64().unwrap_or(0),
                data["expected"].as_u64().unwrap_or(0)
            ),
        )
    }
}
fn live(s: &Spec, p: &Path, t: &mut V) -> Result<(), String> {
    let id = s.id.as_str();
    if s.kind == "service" {
        if healthy(id) {
            t["connection"] = json!("已连接");
            t["running"] = json!("运行中");
            return Ok(());
        }
        return Err("健康检查未通过。请检查本机测试实例和对应端口。".into());
    }
    if id == "adapter" {
        let mut cmd = Command::new(p);
        cmd.arg("mcp");
        let (v, r) = status_mcp(
            cmd,
            &[
                ("board_status", json!({})),
                ("task_lookup", json!({"operationId":"kb-028-01"})),
                ("task_lookup", json!({"operationId":"kb-028-02"})),
            ],
        )?;
        t["version"] = json!(v);
        t["mcp"] = json!("已通过");
        if r[0]["status"] != "OK" {
            return Err("适配器已响应，项目不可访问。检查本地 PHP 实例和合成成员权限。".into());
        }
        t["connection"] = json!("已连接");
        let n = r
            .iter()
            .skip(1)
            .enumerate()
            .filter(|(i, x)| {
                x["status"] == "VERIFIED"
                    && x["apiMatch"] == true
                    && x["dbRows"] == 1
                    && x["task"]["reference"] == format!("kb-028-0{}", i + 1)
            })
            .count();
        t["business"] = json!(if n == 2 { "已通过" } else { "部分核验" });
        details(t, format!("本次 API 与只读数据库核对 {n}/2。未发送写入。"));
        return Ok(());
    }
    if id == "board" {
        let mut c = node();
        c.arg(p);
        let result: V =
            serde_json::from_str(&response(c, None, 55)?).map_err(|_| "扩展回执不可解析")?;
        if result["status"] == "UNAVAILABLE" {
            return Err("请检查 Kanboard 只读看板、专用浏览器和本地扩展文件。".into());
        }
        let ver = safe_version(&result["mcpVersion"]);
        bridge(t, &result, &ver, false);
        details(
            t,
            format!(
                "Chrome {} · MCP 协议 {}",
                safe_version(&result["chrome"]),
                safe_version(&result["protocol"])
            ),
        );
        if ver == "未知" || result["chrome"].as_str().unwrap_or("").is_empty() {
            t["business"] = json!("部分核验");
        }
        return Ok(());
    }
    if id == "hours" {
        let mut c = Command::new(p);
        c.args([
            "-d",
            "AgentOS-Browser-Debian-20261213",
            "-u",
            "bridge",
            "--cd",
            "/home/bridge",
            "--",
            "/home/bridge/.local/bin/agentos-bridge",
            "mcp",
        ]);
        let (v, r) = status_mcp(c, &[("browser_status", json!({}))])?;
        bridge(t, &r[0], &v, true);
        if r[0]["status"] == "DISCONNECTED" {
            t["connection"] = json!("未连接");
            t["advice"] = json!("请检查独立 Debian 浏览器是否已打开。")
        }
        return Ok(());
    }
    if id == "cemcp" {
        let d = base().join("ce-check");
        fs::create_dir_all(&d).map_err(|_| "无权限建立隔离目录")?;
        let mut c = Command::new(p);
        c.arg("--stdio")
            .env_clear()
            .env("SystemRoot", env::var_os("SystemRoot").unwrap_or_default());
        for k in ["APPDATA", "LOCALAPPDATA", "USERPROFILE", "TMP", "TEMP"] {
            c.env(k, &d);
        }
        let (v, r) = status_mcp(c, &[("ce_status", json!({}))])?;
        t["version"] = json!(v);
        t["mcp"] = json!("已通过");
        t["connection"] = json!(if r[0]["bridge"]["verifiedLiveSession"] == true {
            "已连接"
        } else {
            "未连接"
        });
        details(
            t,
            "MCP 能响应并不能证明已连接 CE 宿主。此检查只使用工具中心的空白目录。",
        );
        return Ok(());
    }
    if id == "playwright" {
        // Inspector keeps the stream open for the handshake and the async browser call.
        let inspector=base().join("browser/inspect/node_modules/@modelcontextprotocol/inspector/clients/launcher/build/index.js");
        if fingerprint(&inspector).as_deref() != receipts()["inspector"]["hash"].as_str() {
            return Err("请校验 Inspector CLI。".into());
        }
        let dir = base().join("browser/inspector-check");
        fs::create_dir_all(&dir).map_err(|_| "无法建立隔离浏览器目录")?;
        let config = dir.join("playwright.json");
        let cli = dir.join("client.json");
        let pf = PathBuf::from(env::var_os("ProgramFiles").unwrap_or_default());
        fs::write(&config,json!({"browser":{"browserName":"chromium","isolated":true,
         "launchOptions":{"headless":true,"executablePath":pf.join("Google/Chrome/Application/chrome.exe"),"chromiumSandbox":true,
         "args":["--disable-background-networking","--disable-component-update","--disable-sync","--no-proxy-server"]}}}).to_string()).map_err(|_|"无法创建专用浏览器配置")?;
        fs::write(&cli,json!({"mcpServers":{"pw":{"command":pf.join("nodejs/node.exe"),
          "env":{"TEMP":dir,"TMP":dir,"SystemRoot":env::var("SystemRoot").unwrap_or_default(),"USERPROFILE":env::var("USERPROFILE").unwrap_or_default(),"LOCALAPPDATA":env::var("LOCALAPPDATA").unwrap_or_default(),"APPDATA":dir},
          "args":[p,"--config",config,"--allowed-origins","http://127.0.0.1:18285","--output-dir",dir,"--image-responses","omit"]}}}).to_string()).map_err(|_|"无法创建临时客户端配置")?;
        let mut c = node();
        c.arg(inspector)
            .args(["--cli", "--config"])
            .arg(cli)
            .args([
                "--server",
                "pw",
                "--method",
                "tools/call",
                "--tool-name",
                "browser_tabs",
                "--tool-arg",
                "action=list",
            ])
            .env("USERPROFILE", &dir)
            .env("HOME", &dir);
        let out: V =
            serde_json::from_str(&response(c, None, 30)?).map_err(|_| "没有收到浏览器 MCP 回执")?;
        let msg = out["content"][0]["text"].as_str().unwrap_or("");
        if out["isError"] == true || !(msg.contains("about:blank") || msg.contains("No open tabs"))
        {
            return Err("隔离空白标签检查未通过。".into());
        }
        t["mcp"] = json!("已通过");
        t["connection"] = json!("可调用");
        details(t, "Inspector 已调用 browser_tabs 并确认独立空白会话。");
        return Ok(());
    }
    if id == "inspector" {
        let cfg = base().join("inspector-center.json");
        let exe = base().join("bin/agentos-kanboard.exe");
        if fingerprint(&exe).as_deref() != receipts()["adapter"]["hash"].as_str() {
            return Err("需要已核验的合成看板适配器。".into());
        }
        let env = json!({"LOCALAPPDATA":env::var("LOCALAPPDATA").unwrap_or_default(),"SystemRoot":env::var("SystemRoot").unwrap_or_default()});
        fs::write(
            &cfg,
            json!({"mcpServers":{"kb":{"command":exe,"args":["mcp"],"env":env}}}).to_string(),
        )
        .map_err(|_| "无权限保存临时配置")?;
        let mut c = node();
        c.arg(p)
            .args(["--cli", "--config"])
            .arg(&cfg)
            .args([
                "--server",
                "kb",
                "--method",
                "tools/call",
                "--tool-name",
                "board_status",
            ])
            .env("USERPROFILE", base())
            .env("HOME", base());
        let out: V =
            serde_json::from_str(&response(c, None, 28)?).map_err(|_| "Inspector 回执不可解析")?;
        if out["structuredContent"]["status"] != "OK" {
            return Err("Inspector 未确认本地看板连接。".into());
        }
        t["mcp"] = json!("已通过");
        t["connection"] = json!("已连接");
        return Ok(());
    }
    if s.kind == "cli" || s.kind == "node" {
        let mut c = if s.kind == "node" {
            let mut cmd = node();
            cmd.arg(p);
            cmd
        } else {
            Command::new(p)
        };
        match id {
            "progenitor" => {
                c.args(["progenitor", "--help"]);
            }
            "jfr" => {
                c.arg("version");
            }
            "duckdb" => {
                c.args(["-no-agent", "-no-init", "-version"]);
            }
            _ => {
                c.arg("--version");
            }
        }
        let text = response(c, None, 15)?;
        if text.is_empty() {
            return Err("未收到版本或帮助输出。".into());
        }
        if id != "progenitor" {
            if let Some(token) = text.split_whitespace().find(|v| {
                v.trim_start_matches('v')
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_digit())
                    && v.contains('.')
            }) {
                t["version"] = json!(safe_version(&json!(token.trim_start_matches('v'))));
            }
        }
        t["connection"] = json!("可调用");
        return Ok(());
    }
    if id == "jab" && !p.with_file_name("javaaccessbridge.dll").is_file() {
        return Err("同一 JDK 中缺少 javaaccessbridge.dll。".into());
    }
    if id == "webmcp" {
        t["connection"] = json!("未验证");
        details(
            t,
            "仅检测浏览器文件。默认浏览器对页面开放接口的状态未验证。",
        )
    } else {
        t["connection"] = json!("不适用");
        details(t, "此项检查文件及其版本，不会打开个人程序或附加进程。")
    }
    Ok(())
}

#[derive(Default)]
struct State {
    service: Option<Child>,
    last: BTreeMap<String, V>,
    hashes: BTreeMap<PathBuf, (std::time::SystemTime, u64, String)>,
    logs: Vec<String>,
}
impl Drop for State {
    fn drop(&mut self) {
        if let Some(mut child) = self.service.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
#[derive(Clone, Default)]
pub(crate) struct Center(Arc<Mutex<State>>);
fn files_info(paths: &BTreeMap<String, String>) -> V {
    let mut cmd = powershell();
    cmd.args(["-Command",r#"[Console]::InputEncoding=[Text.Encoding]::UTF8;[Console]::OutputEncoding=[Text.Encoding]::UTF8;$inputPaths=([Console]::In.ReadToEnd()|ConvertFrom-Json);$result=@{};foreach($e in $inputPaths.psobject.Properties){$f=Get-Item -LiteralPath $e.Value -ErrorAction SilentlyContinue;if($null -eq $f){continue};$active=$false;if($f.Extension -eq '.exe'){$active=[bool](Get-Process -Name $f.BaseName -ErrorAction SilentlyContinue|Where-Object {$_.Path -eq $f.FullName})};$result[$e.Name]=@{active=$active;version=([string]$f.VersionInfo.ProductVersion -split ' ')[0]}};$result|ConvertTo-Json -Compress -Depth 4"#]);
    bounded(cmd, serde_json::to_vec(paths).ok(), Duration::from_secs(7))
        .ok()
        .and_then(|o| serde_json::from_str(&o.text).ok())
        .unwrap_or(V::Null)
}
fn safe_path(spec: &Spec, path: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(path);
    let filename = Path::new(&spec.file).file_name();
    if !p.is_absolute()
        || path.starts_with("\\\\")
        || path.starts_with("//")
        || path.len() > 512
        || path.chars().any(char::is_control)
        || p.file_name() != filename
        || p.components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("请使用本地绝对路径，文件名应与原始入口一致。".into());
    }
    Ok(p)
}
fn can_configure(spec: &Spec) -> bool {
    !matches!(spec.id.as_str(), "hours" | "board" | "preview")
}
fn configs(cfg: &Path) -> Result<BTreeMap<String, String>, String> {
    if !cfg.exists() {
        return Ok(BTreeMap::new());
    }
    serde_json::from_value(small_json(cfg).map_err(|_| "路径配置不可读，请检查权限。")?)
        .map_err(|_| "配置格式不正确。".into())
}
fn save(cfg: &Path, values: &BTreeMap<String, String>) -> Result<(), String> {
    if cfg.metadata().is_ok_and(|m| m.permissions().readonly()) {
        return Err("权限不足，配置文件只读。".into());
    }
    let tmp = cfg.with_extension("new");
    let data = serde_json::to_vec_pretty(values).map_err(|_| "配置格式无效")?;
    fs::write(&tmp, data)
        .and_then(|_| fs::rename(&tmp, cfg))
        .map_err(|_| "权限不足或目录不可写，未改变原配置。".into())
}
fn dispatch(
    state: &mut State,
    dir: &Path,
    action: &str,
    id: &str,
    input: &str,
) -> Result<V, String> {
    let registry = specs();
    let known = receipts();
    let cfg = dir.join("tool-paths.json");
    let mut prefs = configs(&cfg)?;
    let time = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    if !matches!(
        action,
        "scan" | "test" | "save" | "reset" | "start" | "stop"
    ) {
        return Err("未知操作".into());
    }
    let mut message = String::from("已刷新安装和服务状态。");
    if action != "scan" {
        let spec = registry.iter().find(|r| r.id == id).ok_or("未知工具")?;
        if matches!(action, "save" | "reset") {
            if !can_configure(spec) {
                return Err("专用连接使用固定入口。".into());
            }
            if action == "save" {
                let p = safe_path(spec, input.trim())?;
                prefs.insert(id.into(), normalized(&p));
            } else {
                prefs.remove(id);
            }
            fs::create_dir_all(dir).map_err(|_| "权限不足，无法创建配置目录")?;
            save(&cfg, &prefs)?;
            state.last.remove(id);
            message = "路径已更新，请点击「测试连接」。".into();
        }
        if matches!(action, "start" | "stop") && id != "preview" {
            return Err("不能控制外部进程。".into());
        }
    }
    if let Some(c) = state.service.as_mut() {
        if c.try_wait().ok().flatten().is_some() {
            state.service = None
        }
    }
    if action == "stop" {
        let mut c = state
            .service
            .take()
            .ok_or("当前窗口未持有该进程，不能停止。")?;
        if c.kill().is_err() {
            state.service = Some(c);
            return Err("实例无法停止，已保留进程句柄。".into());
        }
        let _ = c.wait();
        message = "已停止本窗口创建的预览服务。".into();
    }
    let paths: BTreeMap<String, String> = registry
        .iter()
        .map(|s| {
            let p = prefs
                .get(&s.id)
                .and_then(|p| safe_path(s, p).ok())
                .unwrap_or_else(|| default_path(s, &known[&s.id]));
            (s.id.clone(), normalized(&p))
        })
        .collect();
    let services: Vec<_> = ["kanboard", "preview", "otel", "jaeger"]
        .into_iter()
        .map(|key| (key, std::thread::spawn(move || healthy(key))))
        .collect();
    let meta = files_info(&paths);
    let live_services: BTreeMap<_, _> = services
        .into_iter()
        .map(|(key, thread)| (key, thread.join().unwrap_or(false)))
        .collect();
    let mut items = vec![];
    for s in &registry {
        let k = s.id.as_str();
        let p = PathBuf::from(&paths[k]);
        let r = &known[k];
        let file = p.metadata().ok().filter(|m| m.is_file());
        let exists = file.is_some();
        let mut pinned = false;
        if let Some(m) = &file {
            if r["length"] == m.len() && r["hash"].is_string() {
                let stamp = m.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                if !state
                    .hashes
                    .get(&p)
                    .is_some_and(|(d, l, _)| *d == stamp && *l == m.len())
                {
                    if let Some(h) = fingerprint(&p) {
                        state.hashes.insert(p.clone(), (stamp, m.len(), h));
                    }
                }
                pinned = state
                    .hashes
                    .get(&p)
                    .is_some_and(|(d, l, h)| *d == stamp && *l == m.len() && r["hash"] == *h);
            }
        }
        let mut version = if pinned {
            r["version"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or("未知")
                .to_string()
        } else {
            safe_version(&meta[k]["version"])
        };
        if !exists {
            version = "—".into()
        }
        let is_service = s.kind == "service";
        if action == "start" && k == "preview" {
            if !pinned || fingerprint(&p).as_deref() != r["hash"].as_str() {
                return Err("仅能启动当前版本已核验的本机预览程序。".into());
            }
            if state.service.is_some()
                || TcpStream::connect_timeout(
                    &([127, 0, 0, 1], 18286).into(),
                    Duration::from_millis(350),
                )
                .is_ok()
            {
                return Err("端口正在使用，不会接管其他实例。".into());
            }
            let mut c = Command::new(&p)
                .arg("preview-server")
                .creation_flags(HIDDEN)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|_| "无法启动专用预览进程。")?;
            for _ in 0..16 {
                if healthy(k) || c.try_wait().ok().flatten().is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100))
            }
            if !healthy(k) || !matches!(c.try_wait(), Ok(None)) {
                let _ = c.kill();
                let _ = c.wait();
                return Err("新实例未通过健康检查，已退出。".into());
            }
            state.service = Some(c);
            message = "预览服务已启动，健康检查通过。".into();
        }
        let owned = k == "preview" && state.service.is_some();
        let health = if k == "preview" && action == "start" {
            owned
        } else {
            live_services.get(k).copied().unwrap_or(false)
        };
        let running = if health || owned {
            "运行中"
        } else if s.kind == "desktop" || is_service {
            if meta[k]["active"] == true && k != "preview" {
                "运行中"
            } else if meta[k].is_object() || !exists {
                "未运行"
            } else {
                "未知"
            }
        } else {
            "不适用"
        };
        let connection = if is_service {
            if health { "已连接" } else { "未连接" }
        } else if matches!(s.kind.as_str(), "file" | "desktop") {
            "不适用"
        } else {
            "未验证"
        };
        let mcp = if matches!(
            k,
            "adapter" | "cemcp" | "playwright" | "inspector" | "board" | "hours"
        ) {
            "未实调"
        } else {
            "不适用"
        };
        let business = if pinned || k == "hours" {
            s.business.as_str()
        } else {
            "未验证"
        };
        let environment = match s.kind.as_str() {
            "wsl" => "Debian 13 · WSL",
            "node" => "Windows · Node.js",
            "bridge" | "feature" => "Windows · Chromium",
            "service" => "Windows · 本机服务",
            _ => "Windows",
        };
        let display = if k == "hours" {
            format!(
                "{} · AgentOS-Browser-Debian-20261213 · /home/bridge/.local/bin/agentos-bridge",
                normalized(&p)
            )
        } else {
            normalized(&p)
        };
        let advice = if !exists {
            "找不到入口，请核对安装目录和文件名。"
        } else if is_service && !health {
            "请检查本机服务，停止时不会自动重启。"
        } else if !pinned && k != "hours" {
            "文件与上次验收不同，需重新核验。"
        } else {
            "如状态有疑问，可重新测试连接。"
        };
        let mut t = json!({"id":k,"name":s.name,"category":s.category,"purpose":s.purpose,"environment":environment,"path":display,
 "version":version,"installed":if !exists{"未找到"}else if k=="hours"{"未验证"}else{"已安装"},"running":running,"connection":connection,"mcp":mcp,
 "business":business,"details":[s.note],"advice":advice,"managed":k=="preview"&&pinned,"owned":owned,"configurable":can_configure(s)});
        if k == "hours" {
            details(
                &mut t,
                "刷新只核对 Windows 启动器。选择测试后才会查询独立发行版的浏览器状态。",
            )
        } else if pinned {
            details(
                &mut t,
                "入口与本轮验收文件哈希一致。业务列为合成环境最近核验，并不代表服务当前在线。",
            )
        }
        if !is_service
            && action != "scan"
            && !(k == id && matches!(action, "test" | "reset" | "save"))
        {
            if let Some(prev) = state.last.get(k) {
                if prev["path"] == t["path"] && exists && prev["installed"] == t["installed"] {
                    for f in [
                        "version",
                        "connection",
                        "mcp",
                        "business",
                        "details",
                        "advice",
                    ] {
                        t[f] = prev[f].clone()
                    }
                }
            }
        }
        if action == "test" && k == id {
            let check = if !exists {
                Err("指定的工具文件不存在。".to_string())
            } else if !pinned
                && matches!(
                    k,
                    "board" | "adapter" | "cemcp" | "inspector" | "playwright"
                )
            {
                Err("版本与受控测试入口不一致，未运行。请恢复已验证版本。".into())
            } else {
                live(s, &p, &mut t)
            };
            let mark = if let Err(e) = check {
                t["connection"] = json!("不可用");
                t["advice"] = json!(e);
                if mcp != "不适用" && t["mcp"] != "已通过" {
                    t["mcp"] = json!("未通过")
                }
                "检测未通过"
            } else {
                if k == "hours" {
                    t["installed"] = json!("已安装")
                }
                "检查完成"
            };
            message = format!("{} · {mark}", s.name);
            details(&mut t, format!("最近检测 {time}"));
        }
        if k == "preview" && action == "stop" {
            t["owned"] = json!(false)
        }
        items.push(t);
    }
    state.last = items
        .iter()
        .map(|t| (t["id"].as_str().unwrap().to_owned(), t.clone()))
        .collect();
    let line = format!(
        "{}  {}  {}  {}",
        time,
        action,
        if action == "scan" { "目录" } else { id },
        message
    );
    state.logs.insert(0, line);
    state.logs.truncate(24);
    Ok(json!({"updated":time,"items":items,"logs":state.logs,"message":message}))
}
#[tauri::command]
pub(crate) async fn tool_center(
    state: tauri::State<'_, Center>,
    action: String,
    id: String,
    path: String,
) -> Result<V, String> {
    let shared = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut lock = shared.0.lock().map_err(|_| "工具管理不可用。")?;
        match dispatch(&mut lock, &base().join("studio"), &action, &id, &path) {
            Ok(report) => Ok(report),
            Err(e) => {
                lock.logs.insert(
                    0,
                    format!("{}  {}", chrono::Local::now().format("%H:%M:%S"), e),
                );
                lock.logs.truncate(24);
                Err(e)
            }
        }
    })
    .await
    .map_err(|_| "工具检查未完成。".to_string())?
}
