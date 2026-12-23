//! AgentOS Notion mirror. Only the Studio entry point may contact Notion.
//! MCP reads enabled, version-pinned Markdown from the user's encrypted mirror.
mod archive;
mod builtin;
mod remote;
#[cfg(test)]
mod tests;
mod vault;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};
type Result<T> = std::result::Result<T, String>;
const MISSING: &str = "未找到此版本的技能，或未在本机授权读取。请刷新技能列表。";
const INVALID: &str = "未知操作或参数无效。";
const MAX_ENTRIES: usize = 4096;
const ACCESS: &str = "NOTION_ACCESS:";
const NEED_SYNC: &str = "Notion 授权已失效。请恢复权限后重新同步，本机 MCP 已暂停读取。";
const MAX_BODY: usize = 12 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plugin {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version_id: String,
}
#[derive(Clone, Serialize, Deserialize)]
struct Skill {
    id: String,
    name: String,
    description: String,
    version: String,
    markdown: String,
}
#[derive(Clone, Serialize, Deserialize)]
struct Group {
    plugin: Plugin,
    skills: Vec<Skill>,
}
#[derive(Default, Serialize, Deserialize)]
struct State {
    schema: u8,
    key: Vec<u8>,
    tested: Option<String>,
    synced: Option<String>,
    blocked: bool,
    groups: Vec<Group>,
    allowed: BTreeMap<String, String>,
}
fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}
fn digest(v: &str) -> String {
    Sha256::digest(v.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn builtin_groups() -> Result<Vec<Group>> {
    let mut out = Vec::new();
    for &(collection, slug, doc) in builtin::BUILTIN {
        let plugin = Plugin {
            id: format!("builtin/{collection}/{slug}"),
            name: format!("AgentOS · {collection}"),
            description: String::new(),
            version_id: digest(doc),
        };
        let skill = archive::parse(&plugin, slug, doc.as_bytes())?;
        out.push(Group {
            plugin,
            skills: vec![skill],
        });
    }
    Ok(out)
}
fn rows(groups: &[Group]) -> impl Iterator<Item = (&Plugin, &Skill)> {
    groups
        .iter()
        .flat_map(|g| g.skills.iter().map(|s| (&g.plugin, s)))
}
fn info(p: &Plugin, s: &Skill) -> Value {
    json!({"id":s.id,"version":s.version,"name":s.name,"description":s.description,"plugin":p.name})
}
fn enabled(state: &State, s: &Skill) -> bool {
    !state.blocked && !state.key.is_empty() && state.allowed.get(&s.id) == Some(&s.version)
}
fn valid_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub fn search(query: &str, offset: usize, limit: usize) -> Result<Value> {
    if !(1..=50).contains(&limit) || offset > MAX_ENTRIES || query.chars().count() > 256 {
        return Err(INVALID.into());
    }
    let state = vault::load(&vault::directory()?)?;
    if state.blocked {
        return Err(NEED_SYNC.into());
    }
    let query = query.trim().to_lowercase();
    let hits = rows(&state.groups)
        .filter(|(p, s)| {
            enabled(&state, s)
                && (query.is_empty()
                    || [&s.name, &s.description, &p.name]
                        .iter()
                        .any(|v| v.to_lowercase().contains(&query)))
        })
        .collect::<Vec<_>>();
    let items = hits
        .iter()
        .skip(offset)
        .take(limit)
        .map(|(p, s)| info(p, s))
        .collect::<Vec<_>>();
    Ok(json!({"total":hits.len(),"offset":offset,"items":items}))
}
pub fn read(id: &str, version: Option<&str>) -> Result<Value> {
    if !valid_id(id) || version.is_some_and(|v| !valid_id(v)) {
        return Err(MISSING.into());
    }
    let state = vault::load(&vault::directory()?)?;
    if state.blocked {
        return Err(NEED_SYNC.into());
    }
    let (p, s) = rows(&state.groups)
        .find(|(_, s)| enabled(&state, s) && s.id == id && version.is_none_or(|v| v == s.version))
        .ok_or(MISSING)?;
    let mut result = info(p, s);
    result["markdown"] = json!(s.markdown);
    Ok(result)
}

trait Source {
    fn list(&self, token: &str) -> Result<Vec<Plugin>>;
    fn download(&self, token: &str, p: &Plugin) -> Result<Vec<u8>>;
    fn probe(&self, token: &str) -> Result<()>;
}
struct Notion;
impl Source for Notion {
    fn list(&self, t: &str) -> Result<Vec<Plugin>> {
        remote::list(t)
    }
    fn download(&self, t: &str, p: &Plugin) -> Result<Vec<u8>> {
        remote::download(t, p)
    }
    fn probe(&self, t: &str) -> Result<()> {
        remote::probe(t)
    }
}
fn sync(state: &mut State, source: &dyn Source, token: &str) -> Result<String> {
    let plugins = source.list(token)?;
    let mut next = Vec::new();
    let mut seen = HashSet::new();
    let mut bytes = 0;
    let mut count = 0;
    let mut changed = 0;
    let mut allowed = BTreeMap::new();
    let mut at_limit = false;
    for plugin in plugins {
        if !seen.insert(plugin.id.clone()) {
            return Err("Notion 返回了重复的技能包，已保留上次同步结果。".into());
        }
        let cached = state
            .groups
            .iter()
            .find(|g| g.plugin.id == plugin.id && g.plugin.version_id == plugin.version_id);
        let skills = match cached {
            Some(group) => group.skills.clone(),
            None => {
                let data = source.download(token, &plugin)?;
                changed += 1;
                archive::inspect(&plugin, &data)?
            }
        };
        at_limit |= skills.len() >= 100;
        for s in &skills {
            bytes += s.markdown.len();
            count += 1;
            if bytes > MAX_BODY || count > MAX_ENTRIES {
                return Err("技能库超过 4096 条或 12 MiB，请缩小授权范围后重试。".into());
            }
            if state.allowed.get(&s.id) == Some(&s.version) {
                allowed.insert(s.id.clone(), s.version.clone());
            }
        }
        next.push(Group { plugin, skills });
    }
    // No partial results become visible until every page and changed archive was verified.
    state.groups = next;
    state.allowed = allowed;
    state.synced = Some(now());
    state.tested = state.synced.clone();
    state.blocked = false;
    let limit = if at_limit {
        "部分分组达到 100 项上限，可能只包含最近更新的技能。"
    } else {
        ""
    };
    if count == 0 {
        return Ok("连接正常，未发现可读取的技能。请确认已向连接共享 Notion 技能库。".into());
    }
    Ok(format!(
        "已同步 {count} 项技能，下载 {changed} 个有变化的分组。新增或变更的正文默认不向 MCP 开放。{limit}"
    ))
}
fn mcp_path() -> Result<PathBuf> {
    let exe = std::env::current_exe().map_err(|_| "找不到 Studio 目录。")?;
    Ok(exe
        .parent()
        .ok_or(INVALID)?
        .join("labs/notion/agentos-notion-mcp.exe"))
}
fn snapshot(
    state: &State,
    message: String,
    local: &[Group],
    detail: Option<Value>,
) -> Result<Value> {
    let path = mcp_path()?;
    let mut items = Vec::new();
    for (source, groups) in [("notion", state.groups.as_slice()), ("local", local)] {
        for (p, s) in rows(groups) {
            let mut item = info(p, s);
            item["source"] = json!(source);
            item["enabled"] = json!(source == "notion" && enabled(state, s));
            items.push(item);
        }
    }
    let mut v = json!({"configured":!state.key.is_empty(),"blocked":state.blocked,"lastSync":state.synced,
        "lastTest":state.tested,"items":items,"message":message,
        "mcpPath":path,"mcpInstalled":path.is_file()});
    if let Some(d) = detail {
        v["detail"] = d
    }
    Ok(v)
}
fn with_auth(
    root: &Path,
    state: &mut State,
    operation: impl FnOnce(&mut State, &str) -> Result<String>,
) -> Result<String> {
    let key = vault::token(state)?;
    match operation(state, &key) {
        Err(e) if e.starts_with(ACCESS) => {
            state.blocked = true;
            state.allowed.clear();
            state.tested = None;
            vault::save(root, state)?;
            Err(format!("{} {NEED_SYNC}", e.trim_start_matches(ACCESS)))
        }
        other => other,
    }
}
fn run(root: &Path, action: &str, input: Value, source: &dyn Source) -> Result<Value> {
    dispatch(root, action, input, source, false)
}

fn dispatch(
    root: &Path,
    action: &str,
    input: Value,
    source: &dyn Source,
    create_only: bool,
) -> Result<Value> {
    let keys = match action {
        "connect" => &["token"][..],
        "test" | "sync" | "status" | "disconnect" => &[],
        "detail" => &["id", "version"],
        "enable" => &["id", "version", "enabled"],
        _ => return Err(INVALID.into()),
    };
    if !input
        .as_object()
        .is_some_and(|o| o.len() == keys.len() && keys.iter().all(|k| o.contains_key(*k)))
    {
        return Err(INVALID.into());
    }
    let local = builtin_groups()?;
    // A missing connection is a read-only result. Don't create directories or
    // a lock file just because a client asked for a connectivity check.
    if matches!(action, "test" | "sync")
        && !root
            .join("library.dpapi")
            .try_exists()
            .map_err(|_| "无法检查本机连接。")?
    {
        return Err("请先连接 Notion。".into());
    }
    let write = !matches!(action, "status" | "detail");
    let _guard = if write {
        Some(vault::lock(root)?)
    } else {
        None
    };
    if create_only && !vault::load(root)?.key.is_empty() {
        return Err("已配置连接。如需更换，请显式使用 notion.replace 并确认清除原缓存。".into());
    }
    if action == "disconnect" {
        vault::clear(root)?;
        return snapshot(
            &State::default(),
            "已删除此设备上的 Notion 令牌和缓存，云端内容未变。".into(),
            &local,
            None,
        );
    }
    let mut state = if action == "connect" {
        State::default()
    } else {
        vault::load(root)?
    };
    let mut detail = None;
    let message = match action {
        "connect" => {
            let key = input["token"].as_str().ok_or(INVALID)?.trim();
            if !(12..=512).contains(&key.len())
                || !key
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            {
                return Err("请输入 Notion 连接令牌，请勿填写链接或 Bearer 前缀。".into());
            }
            source
                .probe(key)
                .map_err(|s| s.trim_start_matches(ACCESS).to_string())?;
            state = State {
                schema: 1,
                key: vault::credential(key)?,
                tested: Some(now()),
                ..State::default()
            };
            "连接已验证，请同步技能。".to_string()
        }
        "test" => with_auth(root, &mut state, |s, t| {
            source.probe(t)?;
            s.tested = Some(now());
            Ok(if s.blocked {
                "连接已恢复，请重新同步后使用。"
            } else {
                "Notion 可以访问，当前测试未下载正文。"
            }
            .to_string())
        })?,
        "sync" => with_auth(root, &mut state, |s, t| sync(s, source, t))?,
        "status" if state.blocked => NEED_SYNC.into(),
        "status" => "已读取本机状态。".into(),
        "enable" | "detail" => {
            let id = input["id"].as_str().ok_or(INVALID)?;
            let version = input["version"].as_str().ok_or(INVALID)?;
            if !valid_id(id) || !valid_id(version) {
                return Err(INVALID.into());
            }
            let remote = rows(&state.groups).find(|(_, s)| s.id == id && s.version == version);
            if action == "enable" {
                let on = input["enabled"].as_bool().ok_or(INVALID)?;
                if remote.is_none() {
                    return Err(MISSING.into());
                }
                if on && state.blocked {
                    return Err(NEED_SYNC.into());
                }
                if on {
                    state.allowed.insert(id.into(), version.into());
                } else {
                    state.allowed.remove(id);
                }
            }
            let (_, skill) = remote
                .or_else(|| rows(&local).find(|(_, s)| s.id == id && s.version == version))
                .ok_or(MISSING)?;
            detail = Some(json!({"id":id,"version":version,"markdown":skill.markdown}));
            match (action, input["enabled"].as_bool()) {
                ("enable", Some(true)) => "已允许本机 MCP 读取此版本。".into(),
                ("enable", _) => "已关闭此项 MCP 读取。".into(),
                _ => "已读取本机正文。".into(),
            }
        }
        _ => return Err(INVALID.into()),
    };
    if write {
        vault::save(root, &state)?;
    }
    snapshot(&state, message, &local, detail)
}
pub fn studio(action: &str, input: Value) -> Result<Value> {
    run(&vault::directory()?, action, input, &Notion)
}

// Management reports never expose credentials, local paths, skill names, IDs
// or Markdown. Timestamps describe the previous successful run, not liveness.
fn report(action: &str, snapshot: &Value) -> Result<Value> {
    let items = snapshot["items"].as_array().ok_or(INVALID)?;
    let remote = items.iter().filter(|s| s["source"] == "notion").count();
    let visible = items.iter().filter(|s| s["enabled"] == true).count();
    let configured = snapshot["configured"].as_bool().ok_or(INVALID)?;
    let blocked = snapshot["blocked"].as_bool().ok_or(INVALID)?;
    let state = if !configured {
        "unconfigured"
    } else if blocked {
        "blocked"
    } else if snapshot["lastSync"].is_null() {
        "not_synced"
    } else if remote == 0 {
        "empty"
    } else {
        "cached"
    };
    Ok(
        json!({"state":state,"configured":configured,"blocked":blocked,
        "checkedOnline":matches!(action,"connect" | "test" | "sync"),"syncedNow":action=="sync",
        "builtinCount":items.len()-remote,"cachedCount":remote,"enabledCount":visible,
        "lastSync":snapshot["lastSync"],"lastTest":snapshot["lastTest"],"message":snapshot["message"]}),
    )
}

pub fn management(action: &str) -> Result<Value> {
    if !matches!(action, "status" | "test" | "sync") {
        return Err(INVALID.into());
    }
    report(action, &studio(action, json!({}))?)
}

/// For local operators only. Never register this endpoint in an MCP server.
pub fn configure(token: String, replace: bool) -> Result<Value> {
    let snap = dispatch(
        &vault::directory()?,
        "connect",
        json!({"token":token}),
        &Notion,
        !replace,
    )?;
    report("connect", &snap)
}

pub fn local_change(action: &str, params: Value) -> Result<Value> {
    if !matches!(action, "enable" | "disconnect") {
        return Err(INVALID.into());
    }
    report(action, &studio(action, params)?)
}
pub fn verify_library() -> Result<usize> {
    let groups = builtin_groups()?;
    let ids = rows(&groups)
        .map(|(_, s)| s.id.as_str())
        .collect::<HashSet<_>>();
    if ids.len() != builtin::BUILTIN.len() {
        return Err("内置技能标识冲突。".into());
    }
    Ok(ids.len())
}
