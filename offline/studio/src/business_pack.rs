//! Compile into a new user-selected file or inspect an existing local pack.
//! Neither action runs code, sends a request or modifies an MCP client.
use crate::{
    local_exec::{self, Result},
    release_bundle as bundle,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Storage::FileSystem::GetDriveTypeW,
    System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE},
    UI::Controls::Dialogs::{
        CommDlgExtendedError, GetOpenFileNameW, GetSaveFileNameW, OFN_DONTADDTORECENT,
        OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_NODEREFERENCELINKS,
        OFN_NOTESTFILECREATE, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    },
};

pub(crate) const EXE: &str = "AgentOS-Business.exe";
const LIMIT: u64 = 8 * 1024 * 1024;
const LOCAL: &str = "请选择本机磁盘上的 JSON 文件，或输入带盘符的完整路径。";
const READ: &str = "无法读取工具包。请检查文件及读取权限，路径中不能包含链接。";
const INVALID: &str =
    "工具包格式不完整，请选择 agentos.business.v1 或 agentos.observed.v1 的本机 JSON 文件。";

#[path = "../../../lab/business046/src/evidence.rs"]
mod evidence;
mod observed;

#[tauri::command]
pub async fn review_business_evidence(path: String) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || review(&path))
        .await
        .map_err(|_| "联合核验中断。")?
}
pub fn review(input: &str) -> Result<Value> {
    let file = local_path(input)?;
    let mut data = Vec::new();
    File::open(&file)
        .map_err(|_| READ)?
        .take(LIMIT + 1)
        .read_to_end(&mut data)
        .map_err(|_| READ)?;
    if data.len() as u64 > LIMIT {
        return Err("请选择小于 8 MiB 的记录。".into());
    }
    let v: Value = serde_json::from_slice(&data).map_err(|_| "无法解析 JSON 记录。")?;
    let digest = bundle::hex(&Sha256::digest(&data));
    if v["schema"] == "agentos.discovery.graph.v1" {
        contract::origin(strval(&v["origin"])?)?;
        let nodes = array(&v["nodes"])?;
        let edges = array(&v["edges"])?;
        let controls = array(&v["candidates"])?;
        let fields = array(&v["fields"])?;
        let effects = array(&v["effects"])?;
        let observed = controls
            .iter()
            .filter(|e| e["status"] == "observed")
            .count();
        let short = |x: &Value| {
            x.as_str()
                .unwrap_or("")
                .chars()
                .take(150)
                .collect::<String>()
        };
        let steps:Vec<_>=edges.iter().take(100).map(|e|json!({"op":short(&e["op"]),"from":short(&e["from"]),"to":short(&e["to"]),"target":short(&e["target"]["name"]),"outcome":short(&e["outcome"])})).collect();
        let calls:Vec<_>=effects.iter().take(50).map(|e|json!({"phase":short(&e["phase"]),"method":short(&e["method"]),"route":short(&e["route"]),"width":e["fields"].as_array().map_or(0,Vec::len)})).collect();
        return Ok(
            json!({"schema":"agentos.discovery.graph.v1","origin":v["origin"],"digest":digest,"nodes":nodes.len(),"edges":edges.len(),"candidates":controls.len(),"observed":observed,"fields":fields.len(),"steps":steps,"effects":calls,"ready":v["proposal"]["ready"]==true}),
        );
    }
    let mut result = evidence::summarize(&v)?;
    result["digest"] = json!(digest);
    if let Ok(root) = local_exec::root() {
        if bundle::Manifest::load(&root)
            .and_then(|m| m.verify_file(&root, EXE))
            .is_ok()
        {
            result["config"] = json!({"mcpServers":{"agentos-review":{"command":root.join(EXE),"args":["serve","--pack",file,"--digest",digest]}}});
        }
    }
    Ok(result)
}

// Share the standalone compiler's pure contract logic, never its transport.
type V = Value;
type R<T> = Result<T>;
fn strval(v: &V) -> R<&str> {
    v.as_str().ok_or_else(|| INVALID.into())
}
fn array(v: &V) -> R<&Vec<V>> {
    v.as_array().ok_or_else(|| INVALID.into())
}
#[allow(dead_code)]
#[path = "../../../lab/business046/src/contract.rs"]
mod contract;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    id: String,
    name: String,
    fields: Vec<String>,
    auth: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenerateRequest {
    digest: String,
    origin: String,
    prefix: String,
    selection: Vec<Selection>,
}

fn compile(request: &GenerateRequest) -> Result<Vec<u8>> {
    let doc = crate::discovery_center::reparse(&request.digest)?;
    let mut ids = HashSet::new();
    if !(1..=64).contains(&request.selection.len())
        || request
            .selection
            .iter()
            .any(|s| !ids.insert(&s.id) || !contract::ident(&s.name) || s.fields.len() > 256)
    {
        return Err("请选择 1 至 64 个不同操作，检查工具名称与参数。".into());
    }
    contract::origin(&request.origin).map_err(|_| "请使用本机回环地址，端口为 1024 到 65535。")?;
    let pack = contract::build(
        &doc,
        &json!(request.selection),
        &request.origin,
        &request.prefix,
    )
    .map_err(|e| match e.as_str() {
        "bad prefix" => "路径前缀须以斜杠开头，末尾不带斜杠。".to_owned(),
        "duplicate name" => "工具名称重复，请分别命名。".to_owned(),
        _ => "所选操作或参数无法编译。请核对方法、路径和必填字段，排除敏感字段与复杂类型。"
            .to_owned(),
    })?;
    contract::check(&pack).map_err(|_| INVALID)?;
    for tool in array(&pack["tools"])? {
        if tool["bodyRequired"] == true
            && !tool["parameters"]
                .as_object()
                .is_some_and(|fields| fields.values().any(|b| b["in"] == "body"))
        {
            return Err(format!(
                "工具 {} 需要请求体，请至少选一个请求体字段。",
                strval(&tool["name"])?
            ));
        }
    }
    let bytes = serde_json::to_vec_pretty(&pack).map_err(|_| INVALID)?;
    if bytes.len() as u64 > LIMIT {
        return Err("工具包超过 8 MiB，请减少选择的操作。".into());
    }
    parse(&bytes)?;
    Ok(bytes)
}

fn save_new(root: &Path, target: &str, bytes: &[u8]) -> Result<Value> {
    let path = checked_path(target)?;
    let mut file = File::create_new(&path)
        .map_err(|_| "请指定新的本机 JSON 文件，已有文件或链接不会被覆盖。")?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| "未能完成保存，目标文件可能不完整。请检查磁盘空间。")?;
    drop(file);
    let preview = inspect(root, target)
        .map_err(|_| "文件已保存，但未能读回，请在「业务工具包」中手动核对。")?;
    if preview["digest"] != bundle::hex(&Sha256::digest(bytes)) {
        return Err("保存后文件发生变化，请核对文件内容。".into());
    }
    Ok(preview)
}

#[tauri::command]
pub async fn generate_business_pack(
    window: tauri::WebviewWindow,
    request: GenerateRequest,
) -> Result<Option<Value>> {
    let owner = window.hwnd().map_err(|_| "无法定位 Studio 窗口。")?.0 as usize;
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = compile(&request)?;
        let Some(path) = choose(owner, true)? else {
            return Ok(None);
        };
        save_new(&local_exec::root()?, &path, &bytes).map(Some)
    })
    .await
    .map_err(|_| "生成已中断，请先核对目标文件。")?
}

#[tauri::command]
pub async fn choose_business_pack(window: tauri::WebviewWindow) -> Result<Option<String>> {
    let owner = window.hwnd().map_err(|_| "无法定位 Studio 窗口。")?.0 as usize;
    tauri::async_runtime::spawn_blocking(move || choose(owner, false))
        .await
        .map_err(|_| "文件选择已中断。")?
}

fn choose(owner: usize, save: bool) -> Result<Option<String>> {
    let mut buffer = vec![0u16; 32768];
    let filter: Vec<_> = "JSON 工具包 (*.json)\0*.json\0\0".encode_utf16().collect();
    let title: Vec<_> = if save {
        "另存为新的业务工具包\0"
    } else {
        "选择本机业务工具包或核验记录\0"
    }
    .encode_utf16()
    .collect();
    let ext: Vec<_> = "json\0".encode_utf16().collect();
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner as _,
        lpstrFile: buffer.as_mut_ptr(),
        nMaxFile: buffer.len() as u32,
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrTitle: title.as_ptr(),
        lpstrDefExt: ext.as_ptr(),
        Flags: (if save {
            OFN_NOTESTFILECREATE
        } else {
            OFN_FILEMUSTEXIST
        }) | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_NODEREFERENCELINKS
            | OFN_DONTADDTORECENT
            | OFN_HIDEREADONLY,
        ..Default::default()
    };
    // SAFETY: the window handle is borrowed. All strings are NUL-terminated
    // and the caller owns the writable buffer for the entire synchronous call.
    let ok = unsafe {
        if save {
            GetSaveFileNameW(&mut dialog)
        } else {
            GetOpenFileNameW(&mut dialog)
        }
    };
    if ok == 0 {
        return if unsafe { CommDlgExtendedError() } == 0 {
            Ok(None)
        } else {
            Err("无法打开文件选择窗口，请检查 Windows 文件对话框。".into())
        };
    }
    let len = buffer.iter().position(|&n| n == 0).ok_or(LOCAL)?;
    String::from_utf16(&buffer[..len])
        .map(Some)
        .map_err(|_| LOCAL.into())
}

#[tauri::command]
pub async fn preview_business_pack(path: String) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || preview(&path))
        .await
        .map_err(|_| "读取工具包已中断。")?
}

pub fn preview(path: &str) -> Result<Value> {
    inspect(&local_exec::root()?, path)
}

fn local_path(input: &str) -> Result<PathBuf> {
    let path = checked_path(input)?;
    bundle::plain(&path).map_err(|_| READ)?;
    Ok(path)
}

fn checked_path(input: &str) -> Result<PathBuf> {
    let input = input.trim();
    let input = input
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(input);
    let path = input.replace('\\', "/");
    // Validate the suffix before touching the filesystem. Excludes UNC paths,
    // Windows device names, alternate streams and parent-directory components.
    let bytes = path.as_bytes();
    if !bytes.first().is_some_and(u8::is_ascii_alphabetic)
        || bytes.get(1..3) != Some(b":/")
        || !bundle::valid_path(&path[3..])
        || !path.to_ascii_lowercase().ends_with(".json")
    {
        return Err(LOCAL.into());
    }
    let root = [bytes[0] as u16, ':' as u16, '\\' as u16, 0];
    // SAFETY: root is a NUL-terminated UTF-16 drive root.
    if !matches!(
        unsafe { GetDriveTypeW(root.as_ptr()) },
        DRIVE_FIXED | DRIVE_REMOVABLE
    ) {
        return Err(LOCAL.into());
    }
    let mut file = PathBuf::from(path[..3].replace('/', "\\"));
    let mut parts = path[3..].split('/').peekable();
    while let Some(part) = parts.next() {
        file.push(part);
        if parts.peek().is_some() {
            bundle::plain(&file).map_err(|_| "请使用本机现有文件夹，路径中不能包含链接。")?;
        }
    }
    Ok(file)
}

// Only these fields are serialized back to the webview. In particular, never
// pass through arbitrary command, environment, default or example fields.
#[derive(Deserialize, Serialize)]
struct Pack {
    schema: String,
    title: String,
    version: String,
    origin: String,
    spec_sha256: String,
    tools: Vec<Tool>,
}

#[derive(Deserialize, Serialize)]
struct Tool {
    name: String,
    description: String,
    method: String,
    path: String,
    auth: bool,
    #[serde(skip_serializing)]
    parameters: BTreeMap<String, Binding>,
    #[serde(rename = "inputSchema")]
    input: Input,
}

#[derive(Deserialize)]
struct Binding {
    #[serde(rename = "in")]
    location: String,
    field: String,
}

#[derive(Deserialize, Serialize)]
struct Input {
    #[serde(rename = "type")]
    kind: String,
    properties: BTreeMap<String, Parameter>,
    required: Vec<String>,
}

#[derive(Deserialize, Serialize)]
struct Parameter {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    description: String,
}

fn valid_name(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
}

fn sensitive(s: &str) -> bool {
    let name = s.to_ascii_lowercase();
    [
        "password",
        "passwd",
        "secret",
        "token",
        "cookie",
        "api_key",
        "apikey",
        "authorization",
        "credential",
    ]
    .iter()
    .any(|part| name.contains(part))
}

impl Tool {
    fn valid_input(&self) -> bool {
        let fields = &self.input.properties;
        let required = &self.input.required;
        let write = self.method != "GET";
        if self.input.kind != "object"
            || fields.len() != self.parameters.len() + if write { 2 } else { 0 }
            || required.iter().any(|key| !fields.contains_key(key))
        {
            return false;
        }
        if write
            && (!fields.get("_execute").is_some_and(|p| p.kind == "boolean")
                || !fields.get("_operation").is_some_and(|p| p.kind == "string")
                || !required.iter().any(|key| key == "_operation"))
        {
            return false;
        }
        self.parameters.iter().all(|(key, b)| {
            valid_name(&b.field)
                && !sensitive(&b.field)
                && (matches!(b.location.as_str(), "path" | "query")
                    || (write && b.location == "body"))
                && *key == format!("{}_{}", b.location, b.field)
                && fields.get(key).is_some_and(|p| {
                    matches!(p.kind.as_str(), "string" | "integer" | "boolean" | "number")
                })
        })
    }
}

fn parse(bytes: &[u8]) -> Result<Value> {
    #[derive(Deserialize)]
    struct Header {
        schema: String,
        origin: String,
    }
    let header: Header = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    let port = header.origin.strip_prefix("http://127.0.0.1:");
    if !port.is_some_and(|s| {
        s.parse::<u16>()
            .is_ok_and(|p| p >= 1024 && p.to_string() == s)
    }) {
        return Err(
            "仅支持指向本机回环地址的工具包。请核对隔离实例或 SSH 隧道的地址和端口。".into(),
        );
    }
    match header.schema.as_str() {
        "agentos.observed.v1" => return observed::preview(bytes),
        "agentos.business.v1" => {}
        _ => return Err(INVALID.into()),
    }
    let pack: Pack = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    if !(1..=64).contains(&pack.tools.len()) || !bundle::is_digest(&pack.spec_sha256) {
        return Err(INVALID.into());
    }
    let mut seen = HashSet::new();
    for tool in &pack.tools {
        if !valid_name(&tool.name)
            || !seen.insert(&tool.name)
            || !matches!(tool.method.as_str(), "GET" | "POST" | "PUT" | "PATCH")
            || !tool.path.starts_with('/')
            || tool.path.contains("//")
            || tool.path.contains("..")
            || tool.path.len() >= 512
            || sensitive(&tool.path)
            || !tool
                .path
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/-._{}:".contains(&b))
            || !tool.valid_input()
        {
            return Err("发现重复的工具名称或无效的方法、路径、入参，请重新生成工具包。".into());
        }
    }
    serde_json::to_value(pack).map_err(|_| INVALID.into())
}

fn inspect(root: &Path, input: &str) -> Result<Value> {
    let file = local_path(input)?;
    let info = fs::metadata(&file).map_err(|_| READ)?;
    if !info.is_file() {
        return Err(LOCAL.into());
    }
    let mut bytes = Vec::new();
    File::open(&file)
        .map_err(|_| READ)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| READ)?;
    if bytes.len() as u64 > LIMIT {
        return Err("工具包超过 8 MiB，请缩小操作范围后重新生成。".into());
    }
    let pack = parse(&bytes)?;
    let digest = bundle::hex(&Sha256::digest(&bytes));
    let command = root.join(EXE);
    let config = if bundle::Manifest::load(root)
        .and_then(|m| m.verify_file(root, EXE))
        .is_ok()
    {
        Some(json!({"mcpServers":{"agentos-business":{
            "command":command.to_str().ok_or(LOCAL)?,
            "args":["serve","--pack",file,"--digest",digest]
        }}}))
    } else {
        None
    };
    Ok(json!({"file":file,"digest":digest,"pack":pack,"config":config}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compile_from_original_selects_optional_fields_and_never_overwrites() {
        let original = json!({
            "openapi":"3.0.3", "info":{"title":"本机检查","version":"1"},
            "paths":{
                "/jobs/{id}":{"get":{"operationId":"list","parameters":[
                    {"name":"id","in":"path","required":true,"schema":{"type":"integer"}},
                    {"name":"limit","in":"query","schema":{"type":"integer"}},
                    {"name":"other","in":"query","schema":{"type":"string"}}
                ]}},
                "/jobs":{"post":{"operationId":"add","security":[{"bearer":[]}],
                    "requestBody":{"required":true,"content":{"application/json":{"schema":{
                        "type":"object","properties":{"name":{"type":"string"}}
                    }}}}
                }}
            }
        })
        .to_string();
        let imported = crate::discovery_center::import(original.clone()).unwrap();
        let mut req = GenerateRequest {
            digest: imported["sourceSha256"].as_str().unwrap().to_owned(),
            origin: "http://127.0.0.1:3456".into(),
            prefix: "/api".into(),
            selection: vec![
                Selection {
                    id: "list".into(),
                    name: "job.read".into(),
                    fields: vec!["query_limit".into()],
                    auth: false,
                },
                Selection {
                    id: "add".into(),
                    name: "job.add".into(),
                    fields: vec!["body_name".into()],
                    auth: false,
                },
            ],
        };
        let data = compile(&req).unwrap();
        let pack: Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(pack["spec_sha256"], imported["sourceSha256"]);
        assert_eq!(pack["tools"][0]["path"], "/api/jobs/{id}");
        assert_eq!(
            pack["tools"][0]["inputSchema"]["required"],
            json!(["path_id"])
        );
        assert_eq!(
            pack["tools"][0]["parameters"]["query_limit"]["field"],
            "limit"
        );
        assert!(pack["tools"][0]["parameters"].get("query_other").is_none());
        assert_eq!(pack["tools"][1]["auth"], true);
        assert_eq!(
            pack["tools"][1]["inputSchema"]["properties"]["_execute"]["default"],
            false
        );
        let root = std::env::temp_dir().join(local_exec::nonce().unwrap());
        fs::create_dir(&root).unwrap();
        let out = root.join("新文件.json");
        let name = out.to_str().unwrap();
        let result = save_new(&root, name, &data).unwrap();
        assert_eq!(result["digest"], bundle::hash(&out).unwrap());
        assert!(save_new(&root, name, b"new").is_err());
        assert_eq!(fs::read(&out).unwrap(), data);
        assert!(save_new(&root, root.join("bad.exe").to_str().unwrap(), &data).is_err());
        fs::remove_dir_all(root).unwrap();
        req.selection[1].fields.clear();
        assert!(compile(&req).is_err());
        req.selection.pop();
        req.selection[0].fields.push("query_undeclared".into());
        assert!(compile(&req).is_err());
        req.selection[0].fields.clear();
        req.origin = "http://host.invalid:4444".into();
        assert!(compile(&req).is_err());
        req.origin = "http://127.0.0.1:4444".into();
        crate::discovery_center::import(original.replace("本机检查", "其他文档")).unwrap();
        assert!(compile(&req).is_err());
    }

    fn document() -> Value {
        json!({
            "schema":"agentos.business.v1", "origin":"http://127.0.0.1:12345",
            "title":"合成测试", "version":"1.0", "spec_sha256":"a".repeat(64),
            "env":{"AGENTOS_BUSINESS_TOKEN":"must-never-appear"},
            "command":"must-never-appear",
            "tools":[
                {
                    "method":"GET", "name":"lookup", "description":"查看", "auth":false,
                    "path":"/records/{id}", "parameters":{"path_id":{"in":"path","field":"id"}},
                    "inputSchema":{"type":"object","properties":{
                        "path_id":{"type":"integer","example":"must-never-appear"}
                    },"required":["path_id"]}
                },
                {
                    "method":"PATCH", "name":"change", "description":"修改", "auth":true,
                    "path":"/records", "parameters":{"body_text":{"in":"body","field":"text"}},
                    "inputSchema":{"type":"object","properties":{
                        "_execute":{"type":"boolean","default":false},
                        "_operation":{"type":"string"}, "body_text":{"type":"string"}
                    },"required":["_operation","body_text"]}
                }
            ]
        })
    }

    fn observed_document() -> Value {
        json!({
            "schema":"agentos.observed.v1", "origin":"http://127.0.0.1:12345",
            "title":"页面观察", "version":"0.5.0", "evidence_sha256":"b".repeat(64),
            "command":"must-never-appear", "network":{"details":"must-never-appear"},
            "login":[
                {"op":"home"},
                {"op":"fill","credential":"user","target":{"name":"must-never-appear"}},
                {"op":"fill","credential":"password","target":{"role":"textbox"}},
                {"op":"activate","target":{"role":"button"}}
            ],
            "tools":[
                {
                    "name":"record.read","description":"读取","write":false,
                    "steps":[{"op":"read","target":{"name":"must-never-appear"}}],
                    "inputSchema":{"type":"object","properties":{},"required":[],"additionalProperties":false}
                },
                {
                    "name":"record.add","description":"新增","write":true,
                    "steps":[{"op":"fill","value":"must-never-appear"},{"op":"activate"}],
                    "inputSchema":{"type":"object","properties":{
                        "_execute":{"type":"boolean","default":false},
                        "_operation":{"type":"string"},
                        "title":{"type":"string","description":"标题","example":"must-never-appear"}
                    },"required":["_operation","title"],"additionalProperties":false}
                }
            ]
        })
    }

    #[test]
    fn observed_preview_counts_steps_and_omits_execution_data() {
        let data = observed_document();
        let bytes = serde_json::to_vec(&data).unwrap();
        let output = parse(&bytes).unwrap();
        assert_eq!(output["schema"], data["schema"]);
        assert_eq!(output["evidence_sha256"], data["evidence_sha256"]);
        assert_eq!(output["loginStepCount"], 4);
        assert_eq!(output["tools"][0]["stepCount"], 1);
        assert_eq!(output["tools"][1]["stepCount"], 2);
        assert_eq!(output["tools"][0]["write"], false);
        assert_eq!(output["tools"][1]["write"], true);
        assert_eq!(
            output["tools"][1]["inputSchema"]["properties"]["title"],
            json!({"type":"string","description":"标题"})
        );
        assert_eq!(
            output["tools"][1]["inputSchema"]["required"],
            json!(["_operation", "title"])
        );
        assert!(!output.to_string().contains("must-never-appear"));
        for key in ["login", "network", "command", "spec_sha256"] {
            assert!(output.get(key).is_none(), "{key}");
        }
        assert!(
            array(&output["tools"])
                .unwrap()
                .iter()
                .all(|t| t.get("steps").is_none())
        );
    }

    #[test]
    fn observed_preview_rejects_plain_login_secrets_bad_steps_and_ambiguous_writes() {
        for (pointer, value) in [
            ("/origin", json!("http://127.0.0.1:8080/other")),
            ("/origin", json!("http://127.0.0.1:443")),
            ("/version", json!("0.4.6")),
            ("/evidence_sha256", json!("A".repeat(64))),
            ("/login", json!([])),
            ("/login/2/credential", json!("must-never-appear")),
            ("/login/2/credential", json!("user")),
            (
                "/login/2",
                json!({"op":"fill","credential":"password","target":{},"value":"must-never-appear"}),
            ),
            ("/login/1/target", json!({"Password":"must-never-appear"})),
            (
                "/network",
                json!({"nested":[{"apiToken":"must-never-appear"}]}),
            ),
            ("/tools/0/name", json!("record.add")),
            ("/tools/0/steps", json!([])),
            ("/tools/0/steps/0", json!({"op":"fill","credential":"user"})),
            ("/tools/0/steps/0/op", json!("shell")),
            (
                "/tools/0/inputSchema/properties",
                json!({"secret":{"type":"string"}}),
            ),
            (
                "/tools/1/inputSchema/properties/_execute/default",
                json!(true),
            ),
            (
                "/tools/1/inputSchema/properties/_execute/type",
                json!("string"),
            ),
            (
                "/tools/1/inputSchema/properties/_operation/type",
                json!("boolean"),
            ),
            ("/tools/1/inputSchema/additionalProperties", json!(true)),
            ("/tools/1/inputSchema/required", json!(["title"])),
            (
                "/tools/1/inputSchema/required",
                json!(["_operation", "_execute"]),
            ),
            (
                "/tools/1/inputSchema/required",
                json!(["_operation", "missing"]),
            ),
            (
                "/tools/1/inputSchema/required",
                json!(["_operation", "_operation"]),
            ),
            ("/tools/1/write", json!(false)),
        ] {
            let mut data = observed_document();
            *data.pointer_mut(pointer).unwrap() = value;
            let error = parse(&serde_json::to_vec(&data).unwrap()).expect_err(pointer);
            assert!(!error.contains("must-never-appear"), "{pointer}");
        }
    }

    #[test]
    fn rejects_non_local_and_non_file_paths_before_reading() {
        for input in [
            "",
            "a.json",
            r"C:relative.json",
            "https://example.invalid/x.json",
            r"\\server\share\x.json",
            r"\\?\C:\x.json",
            r"C:\CON.json",
            r"C:\parent\..\x.json",
            r"C:\a.txt:other.json",
            r"C:\x.exe",
        ] {
            assert_eq!(local_path(input).unwrap_err(), LOCAL, "{input}");
        }
    }

    #[test]
    fn rejects_wrong_schema_remote_origin_and_inconsistent_tool_descriptors() {
        for (pointer, value) in [
            ("/schema", json!("unknown")),
            ("/origin", json!("http://127.0.0.1:80")),
            ("/origin", json!("http://127.0.0.1:01024")),
            ("/origin", json!("http://127.0.0.1:2048@host")),
            ("/origin", json!("http://example.invalid:8080")),
            ("/spec_sha256", json!("wrong")),
            ("/tools/0/name", json!("change")),
            ("/tools/0/method", json!("DELETE")),
            ("/tools/0/path", json!("/records/../other")),
            ("/tools/0/path", json!("/records?token=must-never-appear")),
            ("/tools/0/inputSchema/required", json!(["missing"])),
            ("/tools/0/parameters/path_id/field", json!("password")),
            (
                "/tools/1/inputSchema/properties/_execute/type",
                json!("string"),
            ),
            ("/tools/1/inputSchema/required", json!([])),
            ("/tools", json!([])),
        ] {
            let mut data = document();
            *data.pointer_mut(pointer).unwrap() = value;
            assert!(
                parse(&serde_json::to_vec(&data).unwrap()).is_err(),
                "{pointer}"
            );
        }
        assert!(parse(b"not json").is_err());
    }

    #[test]
    fn fixed_companion_and_hash_of_exact_bytes_are_used_without_execution() {
        let root = std::env::temp_dir().join(local_exec::nonce().unwrap());
        fs::create_dir(&root).unwrap();
        let file = root.join("工具 包.json");
        let quoted = format!("\"{}\"", file.display());
        let bytes = serde_json::to_vec_pretty(&document()).unwrap();
        fs::write(&file, &bytes).unwrap();
        assert!(inspect(&root, &quoted).unwrap()["config"].is_null());

        // An inert regular file is enough for this check. No subprocess may run.
        let exe = root.join(EXE);
        fs::write(&exe, b"inert test file").unwrap();
        let manifest = format!("{}  {EXE}\n", bundle::hash(&exe).unwrap());
        fs::write(root.join("SHA256SUMS.txt"), manifest).unwrap();
        let result = inspect(&root, &quoted).unwrap();
        assert!(!result.to_string().contains("must-never-appear"));
        assert_eq!(result["pack"]["tools"][1]["auth"], true);
        assert_eq!(result["file"], json!(file));
        assert_eq!(result["digest"], bundle::hash(&file).unwrap());
        let entry = &result["config"]["mcpServers"]["agentos-business"];
        assert_eq!(
            entry,
            &json!({
                "command":exe, "args":["serve","--pack",file,"--digest",result["digest"]]
            })
        );
        assert_eq!(fs::read(&file).unwrap(), bytes);
        fs::write(&file, serde_json::to_vec(&document()).unwrap()).unwrap();
        assert_ne!(inspect(&root, &quoted).unwrap()["digest"], result["digest"]);
        let observed = serde_json::to_vec(&observed_document()).unwrap();
        fs::write(&file, &observed).unwrap();
        let preview = inspect(&root, &quoted).unwrap();
        let entry = &preview["config"]["mcpServers"]["agentos-business"];
        assert_eq!(
            entry,
            &json!({
                "command":exe, "args":["serve","--pack",file,"--digest",bundle::hash(&file).unwrap()]
            })
        );
        assert!(!preview.to_string().contains("must-never-appear"));
        assert_eq!(fs::read(&file).unwrap(), observed);
        fs::write(&exe, b"changed test file").unwrap();
        assert!(inspect(&root, &quoted).unwrap()["config"].is_null());
        fs::remove_dir_all(root).unwrap();
    }
}
