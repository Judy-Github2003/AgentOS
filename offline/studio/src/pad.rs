//! Power Automate Desktop, local Store build. Only fixed, read-only operations.
//! Never install an agent, select an environment or execute a desktop flow.
use crate::local_exec::{self, Result};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const CLI: &str = "无法调用本机微软 PAD 命令行。请检查商店版安装或更新。";
const DOC: &str = "本机动作目录不完整或版本不匹配。请更新 Power Automate 后刷新。";
const INVALID: &str = "无效的 Windows 自动化参数。";
const FAIL: &str = "微软 MCP 未返回有效的状态。";
const PROBE: &str = r#"$ErrorActionPreference="Stop";[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false);Import-Module "$PSHOME\Modules\Appx\Appx.psd1";$p=Get-AppxPackage -Name Microsoft.PowerAutomateDesktop |Where-Object PackageFamilyName -eq Microsoft.PowerAutomateDesktop_8wekyb3d8bbwe|Select-Object -First 1;if($p){@{path=$p.InstallLocation;version=$p.Version.ToString();signature=$p.SignatureKind.ToString();healthy=($p.Status.ToString() -eq "Ok")}|ConvertTo-Json -Compress}else{"{}"}"#;
struct Package {
    exe: PathBuf,
    version: String,
}
fn locate() -> Result<Option<Package>> {
    let mut buf = [0u16; 32768];
    // SAFETY: the API receives the full writable buffer length in UTF-16 units.
    let n = unsafe {
        windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(
            buf.as_mut_ptr(),
            buf.len() as u32,
        )
    } as usize;
    if n == 0 || n >= buf.len() {
        return Err(CLI.into());
    }
    let sys = PathBuf::from(String::from_utf16(&buf[..n]).map_err(|_| CLI)?);
    let mut cmd = Command::new(sys.join(r"WindowsPowerShell\v1.0\powershell.exe"));
    cmd.current_dir(&sys).args([
        "-NoLogo",
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        PROBE,
    ]);
    let bytes = local_exec::run(
        &mut cmd,
        vec![],
        16,
        "Windows 未返回 Power Automate 软件包信息。",
    )?;
    let item: Value = serde_json::from_slice(&bytes).map_err(|_| CLI)?;
    if item == json!({}) {
        return Ok(None);
    }
    let path = PathBuf::from(item["path"].as_str().ok_or(CLI)?);
    let version = item["version"].as_str().ok_or(CLI)?.to_owned();
    if !path.is_absolute()
        || item["signature"] != "Store"
        || item["healthy"] != true
        || !path.file_name().and_then(|n| n.to_str()).is_some_and(|s| {
            s.starts_with(&format!("Microsoft.PowerAutomateDesktop_{version}_"))
                && s.ends_with("__8wekyb3d8bbwe")
        })
    {
        return Err(CLI.into());
    }
    Ok(Some(Package {
        exe: path.join(r"dotnet\pad-local.exe"),
        version,
    }))
}
fn command(exe: &Path) -> Command {
    let mut c = Command::new(exe);
    c.current_dir(exe.parent().unwrap())
        .creation_flags(0x08000000);
    c
}
fn doctor(exe: &Path) -> Result<Value> {
    let raw = local_exec::run(command(exe).args(["robin", "doctor"]), vec![], 20, CLI)?;
    let v: Value = serde_json::from_slice(&raw).map_err(|_| CLI)?;
    if v["kind"] != "doctor" || !v["cliVersion"].is_string() {
        return Err(CLI.into());
    }
    Ok(v)
}
fn receive(reader: &mut impl BufRead, id: u32) -> Result<Value> {
    for _ in 0..12 {
        let mut line = Vec::new();
        let count = reader
            .by_ref()
            .take(1024 * 1024 + 1)
            .read_until(b'\n', &mut line)
            .map_err(|_| FAIL)?;
        if count == 0 || count > 1024 * 1024 {
            return Err(FAIL.into());
        }
        let mut reply: Value = serde_json::from_slice(&line).map_err(|_| FAIL)?;
        if reply["jsonrpc"] != "2.0" {
            return Err(FAIL.into());
        }
        if reply["id"].is_null() && reply["method"].is_string() {
            continue;
        }
        if reply["id"] != id || !reply["result"].is_object() || reply["result"]["isError"] == true {
            return Err(FAIL.into());
        }
        return Ok(reply["result"].take());
    }
    Err(FAIL.into())
}
fn rpc(input: &mut impl Write, output: &mut impl BufRead) -> Result<(Value, usize)> {
    let mut send = |value: Value| -> Result<()> {
        writeln!(input, "{value}")
            .and_then(|_| input.flush())
            .map_err(|_| FAIL.into())
    };
    send(
        json!({"jsonrpc":"2.0","method":"initialize","id":1,"params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"AgentOS","version":env!("CARGO_PKG_VERSION")}}}),
    )?;
    let init = receive(output, 1)?;
    if init["serverInfo"]["name"] != "pad" || init["protocolVersion"] != "2025-06-18" {
        return Err(FAIL.into());
    }
    send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
    send(json!({"jsonrpc":"2.0","method":"tools/list","params":{},"id":2}))?;
    let list = receive(output, 2)?;
    let tools = list["tools"].as_array().ok_or(FAIL)?;
    if !list["nextCursor"].is_null() || tools.iter().filter(|t| t["name"] == "status").count() != 1
    {
        return Err(FAIL.into());
    }
    send(
        json!({"jsonrpc":"2.0","method":"tools/call","id":3,"params":{"name":"status","arguments":{}}}),
    )?;
    let mut msg = receive(output, 3)?;
    let v = msg["structuredContent"].take();
    if v["server"] != "pad"
        || !v["version"].is_string()
        || v["version"] != init["serverInfo"]["version"]
        || !v["integration"]["enabled"].is_boolean()
        || !v["integration"]["disabledByAdministrator"].is_boolean()
    {
        return Err(FAIL.into());
    }
    Ok((v, tools.len()))
}
fn mcp_status(exe: &Path) -> Result<(Value, usize)> {
    let mut child = command(exe)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| FAIL)?;
    let mut stdin = child.stdin.take().ok_or(FAIL)?;
    let stdout = child.stdout.take().ok_or(FAIL)?;
    let task = thread::spawn(move || rpc(&mut stdin, &mut BufReader::new(stdout)));
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(code)) if code.success() && task.is_finished() => {
                return task.join().map_err(|_| FAIL)?;
            }
            Ok(Some(code)) if !code.success() => return Err(FAIL.into()),
            Ok(_) if start.elapsed() < Duration::from_secs(20) => {
                thread::sleep(Duration::from_millis(25))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(FAIL.into());
            }
        }
    }
}
fn status(pkg: Option<&Package>) -> Result<Value> {
    let mut v = json!({"studioPath":std::env::current_exe().map_err(|_|CLI)?,"installed":pkg.is_some(),
        "path":"","packageVersion":"","cliVersion":"","mcpConnected":false,"mcpVersion":"","toolCount":0,
        "integrationEnabled":null,"disabledByAdministrator":null,"validatorReady":false,
        "actionCount":0,"connectorCount":0,"businessVerified":false,"executed":false,
        "advice":"未找到 Microsoft Store 版 Power Automate Desktop。此入口仅检测商店包。"});
    let Some(p) = pkg else { return Ok(v) };
    v["packageVersion"] = json!(p.version);
    if !p.exe.is_file() {
        v["advice"] = CLI.into();
        return Ok(v);
    }
    v["path"] = json!(p.exe);
    let d = doctor(&p.exe).unwrap_or_default();
    v["cliVersion"] = json!(d["cliVersion"].as_str().unwrap_or_default());
    v["validatorReady"] = json!(d["ready"] == true);
    v["actionCount"] = json!(d["actions"].as_u64().unwrap_or(0));
    v["connectorCount"] = json!(d["cloudConnectorContracts"].as_u64().unwrap_or(0));
    if let Ok((r, n)) = mcp_status(&p.exe) {
        v["mcpConnected"] = true.into();
        v["toolCount"] = n.into();
        v["mcpVersion"] = r["version"].clone();
        v["integrationEnabled"] = r["integration"]["enabled"].clone();
        v["disabledByAdministrator"] = r["integration"]["disabledByAdministrator"].clone();
    }
    v["advice"]=if v["validatorReady"]!=true{CLI}
    else if v["mcpConnected"]!=true{"本机文档可用，微软 MCP 连接失败。请检查版本并刷新。"}
    else if v["disabledByAdministrator"]==true{"管理员已禁用代理集成。仅使用本机文档及静态校验。"}
    else if v["integrationEnabled"]!=true{"当前环境未开启代理集成。仍可搜索本机动作并校验流程。若需操作设计器，请核对 Power Automate 账号及设置。"}
    else{"代理集成已开启。下方仅检索和校验，不会运行或保存桌面流。"}.into();
    Ok(v)
}

fn read_limit(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    File::open(path)
        .and_then(|f| f.take(limit + 1).read_to_end(&mut buf))
        .map_err(|_| DOC)?;
    if buf.len() as u64 > limit {
        return Err(DOC.into());
    }
    Ok(buf)
}
fn verified_json(raw: &[u8], expected: &Value) -> Result<Value> {
    let hex = Sha256::digest(raw)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    if expected.as_str() != Some(hex.as_str()) {
        return Err(DOC.into());
    }
    serde_json::from_slice(raw).map_err(|_| DOC.into())
}
fn search(exe: &Path, query: &str) -> Result<Value> {
    let d = doctor(exe)?;
    if d["ready"] != true {
        return Err(DOC.into());
    }
    let dir = exe.parent().ok_or(DOC)?.join("documentation").join("robin");
    let manifest = verified_json(
        &read_limit(&dir.join("manifest.json"), 1024 * 1024)?,
        &d["manifestHash"],
    )?;
    let entry = manifest["files"]
        .as_array()
        .and_then(|files| files.iter().find(|f| f["path"] == "catalog.json"))
        .ok_or(DOC)?;
    let raw = read_limit(&dir.join("catalog.json"), 32 * 1024 * 1024)?;
    if entry["length"] != raw.len() {
        return Err(DOC.into());
    }
    let catalog = verified_json(&raw, &entry["sha256"])?;
    let rows = catalog["actions"].as_array().ok_or(DOC)?;
    if d["actions"] != rows.len() || catalog["sourceCommit"] != d["sourceCommit"] {
        return Err(DOC.into());
    }
    Ok(filter(rows, query))
}
fn filter(rows: &[Value], query: &str) -> Value {
    let mut q = query.trim().to_lowercase();
    for (zh, en) in [
        ("电子表格", "excel"),
        ("表格", "excel"),
        ("文件夹", "folder"),
        ("文件", "file"),
        ("读取", "read"),
        ("写入", "write"),
        ("文本", "text"),
        ("浏览器", "browser"),
        ("窗口", "window"),
        ("邮件", "email"),
        ("数据库", "database"),
        ("启动", "launch"),
        ("打开", "open"),
        ("创建", "create"),
        ("删除", "delete"),
        ("复制", "copy"),
        ("移动", "move"),
        ("保存", "save"),
        ("网页", "web"),
        ("等待", "wait"),
        ("点击", "click"),
        ("输入", "input"),
        ("鼠标", "mouse"),
        ("键盘", "keyboard"),
        ("时间", "time"),
    ] {
        q = q.replace(zh, &format!(" {en} "));
    }
    let mut found = rows
        .iter()
        .filter_map(|v| {
            let name = v["name"].as_str()?;
            let desc = v["description"].as_str().unwrap_or_default();
            let key = name.to_lowercase();
            let search = format!("{key} {}", desc.to_lowercase());
            if !q.split_whitespace().all(|w| search.contains(w)) {
                return None;
            }
            let rank = if key == q.trim() {
                0
            } else if key.starts_with(q.trim()) {
                1
            } else if q.split_whitespace().all(|w| key.contains(w)) {
                2
            } else {
                3
            };
            let syntax = v["markdown"]
                .as_str()
                .and_then(|m| m.split_once("```robin"))
                .and_then(|(_, s)| s.split_once("```"))
                .map(|(s, _)| s.trim())
                .unwrap_or("");
            Some((rank, name, desc, syntax))
        })
        .collect::<Vec<_>>();
    // Prefer compact direct actions (File.WriteText) over incidental substrings
    // such as an Overwrite option in a file-renaming action.
    found.sort_by_key(|r| (r.0, r.1.len(), r.1));
    let items=found.iter().take(20).map(|(_,name,desc,syntax)|json!({"name":name,"description":desc.chars().take(500).collect::<String>(),"syntax":syntax.chars().take(3000).collect::<String>()})).collect::<Vec<_>>();
    json!({"total":found.len(),"items":items})
}

const BAD_FLOW: &str = "请提供最多 128 KiB 的 UTF-8 Robin 文本，不能包含空字符。";
const TEMP: &str = "无法创建或移除本机校验临时文件。";
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn validation(code: i32, bytes: &[u8]) -> Result<Value> {
    let raw: Value = serde_json::from_slice(bytes).map_err(|_| CLI)?;
    let valid = raw["isValid"].as_bool().ok_or(CLI)?;
    if !matches!((code, valid), (0, true) | (3, false)) {
        return Err(CLI.into());
    }
    let diagnostics = raw["diagnostics"]
        .as_array()
        .ok_or(CLI)?
        .iter()
        .take(64)
        .map(|d| {
            // PAD can echo arbitrary input literals in errors. Only return a controlled category.
            let m = match d["code"].as_str() {
                Some("Validation") => "检查变量是否已定义、动作参数及类型是否匹配。",
                Some("Syntax") | Some("Parser") | Some("Parse") => "请检查此处的 Robin 语法。",
                _ => "请核对此处的表达式、动作名称或语法。",
            };
            json!({"line":d["line"].as_u64(),"message":m})
        })
        .collect::<Vec<_>>();
    Ok(json!({"valid":valid,"diagnostics":diagnostics,"executed":false}))
}
fn validate(exe: &Path, source: &str) -> Result<Value> {
    let dir = local_exec::storage()?
        .parent()
        .ok_or(TEMP)?
        .join("pad-validation");
    fs::create_dir_all(&dir).map_err(|_| TEMP)?;
    let path = dir.join(format!("{}.robin", local_exec::nonce()?));
    let mut f = File::create_new(&path).map_err(|_| TEMP)?;
    let guard = Scratch(path);
    let written = f.write_all(source.as_bytes());
    drop(f);
    written.map_err(|_| TEMP)?;
    let res = local_exec::capture(
        command(exe)
            .args(["robin", "validate", "--file"])
            .arg(&guard.0),
        vec![],
        30,
        CLI,
        &[0, 3],
    );
    fs::remove_file(&guard.0).map_err(|_| TEMP)?;
    let (code, bytes) = res?;
    validation(code, &bytes)
}
pub fn request(action: &str, input: &str) -> Result<Value> {
    match action {
        "status" if input.is_empty() => return status(locate()?.as_ref()),
        "search"
            if !input.trim().is_empty()
                && input.chars().count() <= 100
                && !input.chars().any(char::is_control) => {}
        "validate"
            if input.len() > 128 * 1024
                || input.trim_start_matches('\u{feff}').trim().is_empty()
                || input.contains('\0') =>
        {
            return Err(BAD_FLOW.into());
        }
        "validate" => {}
        _ => return Err(INVALID.into()),
    }
    let pkg = locate()?.filter(|p| p.exe.is_file()).ok_or(CLI)?;
    if action == "search" {
        search(&pkg.exe, input)
    } else {
        validate(&pkg.exe, input.trim_start_matches('\u{feff}'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn state_when_missing() {
        let s = status(None).unwrap();
        assert_eq!(s["installed"], false);
        assert_eq!(s["mcpConnected"], false);
        assert_eq!(s["businessVerified"], false);
        assert!(s["integrationEnabled"].is_null());
    }
    #[test]
    fn fail_closed() {
        for (action, query) in [
            ("run", ""),
            ("status", "x"),
            ("search", "\n"),
            ("validate", " "),
            ("validate", "\0"),
            ("validate", &"a".repeat(131073)),
            ("search", &"x".repeat(101)),
        ] {
            assert!(request(action, query).is_err())
        }
        assert!(verified_json(b"{}", &json!("unmatched")).is_err());
    }
    #[test]
    fn syntax_and_privacy() {
        let source=br#"{"isValid":false,"diagnostics":[{"code":"Validation","message":"REDACTME","line":7}]}"#;
        assert!(validation(0, source).is_err());
        let out = validation(3, source).unwrap();
        assert!(!out.to_string().contains("REDACTME"));
        assert_eq!(out["diagnostics"][0]["line"], 7);
        assert_eq!(out["valid"], false);
        assert_eq!(out["executed"], false)
    }
    #[test]
    fn direct_write_beats_incidental_overwrite() {
        let rows = [
            json!({"name":"File.RenameFiles.OverwriteWithSequentialSuffix"}),
            json!({"name":"File.WriteText"}),
        ];
        assert_eq!(
            filter(&rows, "写入文件")["items"][0]["name"],
            "File.WriteText"
        );
    }
    #[test]
    fn names_are_ranked_and_capped() {
        let mut items = vec![json!({"name":"File.read","description":"read file"}); 40];
        items.push(json!({"name":"Excel.Open","description":"Open workbook"}));
        assert_eq!(
            filter(&items, "读取文件")["items"]
                .as_array()
                .unwrap()
                .len(),
            20
        );
        assert_eq!(filter(&items, "打开表格")["items"][0]["name"], "Excel.Open");
    }
    #[test]
    fn local_only_rpc() {
        let mut out = Vec::new();
        let lines = concat!(
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"protocolVersion\":\"2025-06-18\",\"serverInfo\":{\"name\":\"pad\",\"version\":\"2.7\"}}}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[{\"name\":\"status\"},{\"name\":\"designer_open\"}]}}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{\"structuredContent\":{\"server\":\"pad\",\"version\":\"2.7\",\"integration\":{\"enabled\":false,\"disabledByAdministrator\":true}}}}\n"
        );
        let (state, n) = rpc(&mut out, &mut &lines.as_bytes()[..]).unwrap();
        assert_eq!(n, 2);
        assert_eq!(state["integration"]["enabled"], false);
        let sent = String::from_utf8(out).unwrap();
        assert!(!sent.contains("designer_open"));
        assert!(!sent.contains("account"));
        assert!(
            rpc(
                &mut Vec::new(),
                &mut lines.replace("\"id\":2", "\"id\":5").as_bytes()
            )
            .is_err()
        );
        assert!(
            rpc(
                &mut Vec::new(),
                &mut lines.replace("status", "none").as_bytes()
            )
            .is_err()
        );
    }
}
