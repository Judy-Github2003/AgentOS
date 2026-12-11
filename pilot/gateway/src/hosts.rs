use crate::{Profile, Result, atomic};
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    path::{Path, PathBuf},
};

fn configured(dir: &Path, profile: Profile, host: &str) -> Result<(PathBuf, String)> {
    if !matches!(host, "codex" | "deepseek" | "claude") {
        return Err("unsupported Host".into());
    }
    let relay = std::env::current_exe()?;
    let folder = dir.join("profiles").join(host);
    fs::create_dir_all(&folder)?;
    let mut args = vec!["relay", host];
    if profile == Profile::Mall {
        args.push("mall-lab");
    }
    let entry = match host {
        "codex" => (
            "config.toml",
            format!(
                "[mcp_servers.agentos]\nurl = \"{}\"\nbearer_token_env_var = \"AGENTOS_CODEX_TOKEN\"\n",
                profile.url()
            ),
        ),
        "deepseek" => (
            "cordis.patch.yml",
            serde_json::to_string_pretty(
                &json!([{"op":"insert","id":"mcp-agentos","name":"@deepseek-ai/dsh-mcp-client","config":{
                    "serverName":"agentos","transport":"stdio","command":relay,"args":args,"toolCallTimeoutMs":if profile == Profile::Mall { 50000 } else { 45000 },"failOnStartupError":true
                }}]),
            )? + "\n",
        ),
        "claude" => (
            ".mcp.json",
            serde_json::to_string_pretty(
                &json!({"mcpServers":{"agentos":{"type":"stdio","command":relay,"args":args}}}),
            )? + "\n",
        ),
        _ => return Err("unsupported Host".into()),
    };
    Ok((folder.join(entry.0), entry.1))
}

fn merge(host: &str, old: &str, desired: &str) -> Result<String> {
    if old.trim().is_empty() {
        return Ok(desired.into());
    }
    match host {
        "codex" => {
            let mut current = old.parse::<toml_edit::DocumentMut>()?;
            let template = desired.parse::<toml_edit::DocumentMut>()?;
            let servers = current
                .as_table_mut()
                .entry("mcp_servers")
                .or_insert(toml_edit::Item::Table(toml_edit::Table::new()));
            let servers = servers
                .as_table_mut()
                .ok_or("mcp_servers must be a TOML table")?;
            servers.insert("agentos", template["mcp_servers"]["agentos"].clone());
            Ok(current.to_string())
        }
        "deepseek" => {
            let mut current: Vec<Value> = serde_json::from_str(old)?;
            let next: Vec<Value> = serde_json::from_str(desired)?;
            if let Some(entry) = current.iter_mut().find(|v| v["id"] == "mcp-agentos") {
                *entry = next.into_iter().next().ok_or("empty MCP patch")?;
            } else {
                current.extend(next);
            }
            Ok(serde_json::to_string_pretty(&current)? + "\n")
        }
        "claude" => {
            let mut current: Value = serde_json::from_str(old)?;
            let next: Value = serde_json::from_str(desired)?;
            let obj = current
                .as_object_mut()
                .ok_or("Host configuration must be an object")?;
            let servers = obj
                .entry("mcpServers")
                .or_insert(json!({}))
                .as_object_mut()
                .ok_or("mcpServers must be an object")?;
            servers.insert("agentos".into(), next["mcpServers"]["agentos"].clone());
            Ok(serde_json::to_string_pretty(&current)? + "\n")
        }
        _ => Err("unsupported Host".into()),
    }
}

pub fn manage(dir: &Path, profile: Profile, host: &str, action: &str) -> Result<Value> {
    let (path, desired) = configured(dir, profile, host)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_extension("lock"))?;
    lock.try_lock()?;
    let old = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    let backup = path.with_extension("previous");
    let update = merge(host, &old, &desired)?;
    match action {
        "preview" => {}
        "apply" => {
            if old != update {
                if path.exists() {
                    atomic(&backup, old.as_bytes())?;
                }
                atomic(&path, update.as_bytes())?;
            }
        }
        "rollback" => {
            if !backup.is_file() {
                return Err("no prior pilot profile revision".into());
            }
            let before = fs::read_to_string(&backup)?;
            let _ = merge(host, &before, &desired)?;
            atomic(&path, before.as_bytes())?;
        }
        _ => return Err("unsupported profile operation".into()),
    }
    let diff = if old == update {
        String::new()
    } else {
        let added = desired
            .lines()
            .map(|l| format!("+{l}"))
            .collect::<Vec<_>>()
            .join("\n");
        if old.is_empty() {
            added
        } else {
            format!("- existing AgentOS registration (values redacted)\n{added}")
        }
    };
    Ok(
        json!({"host":host,"path":path,"changed":old!=update,"diff":diff,"preview":desired,
        "backup":backup.is_file(),"action":action,
        "scope":if profile == Profile::Mall { "isolated Mall lab profile" } else { "isolated pilot profile" }}),
    )
}

// Normal client configurations are updated entry by entry. A rollback preserves
// other changes made by the client while Studio was closed.
pub fn manage_user(host: &str, action: &str) -> Result<Value> {
    let user = PathBuf::from(std::env::var_os("USERPROFILE").ok_or("Cannot locate Windows user profile")?);
    let relay = std::env::current_exe()?;
    let path = match host {
        "codex" => std::env::var_os("CODEX_HOME").map(PathBuf::from)
            .unwrap_or_else(|| user.join(".codex")).join("config.toml"),
        "claude" => user.join(".claude.json"),
        _ => return Err("This client uses a separate Studio configuration".into()),
    };
    let parent = path.parent().filter(|p| p.is_absolute()).ok_or("Invalid client directory")?;
    if action != "preview" { fs::create_dir_all(parent)?; }
    let _lock = if action == "preview" { None } else {
        let lock = OpenOptions::new().create(true).truncate(false).write(true)
            .open(path.with_extension("agentos-lock"))?;
        lock.try_lock()?;
        Some(lock)
    };
    let mut state = read_user_config(&path, host)?;
    let template = if host == "codex" {
        let mut doc = toml_edit::DocumentMut::new();
        doc["command"] = toml_edit::value(relay.to_string_lossy().as_ref());
        doc["args"] = toml_edit::value(["relay", host].into_iter().collect::<toml_edit::Array>());
        doc.to_string()
    } else {
        json!({"type":"stdio","command":relay,"args":["relay",host]}).to_string()
    };
    let mut current = state.entry()?;
    let backup = path.with_extension("agentos-backup");
    let old = match fs::read(&backup) {
        Ok(bytes) => Some(serde_json::from_slice::<Value>(&bytes)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    match action {
        "preview" => (),
        "apply" if current.as_deref() != Some(&template) => {
            let previous = json!({"entry":current,"applied":template});
            atomic(&backup, &serde_json::to_vec(&previous)?)?;
            state.set(Some(&template))?;
            atomic(&path, state.render().as_bytes())?;
            current = state.entry()?;
        }
        "apply" => (),
        "rollback" => {
            let old = old.as_ref().ok_or("No AgentOS entry backup is available")?;
            if current.as_deref() != old["applied"].as_str() {
                return Err("AgentOS entry differs from the last saved version; preview the current configuration".into());
            }
            state.set(old["entry"].as_str())?;
            atomic(&path, state.render().as_bytes())?;
            current = state.entry()?;
        }
        _ => return Err("Unsupported client configuration operation".into()),
    }
    let can_restore = fs::read(&backup).ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .is_some_and(|row| current.is_some() && current.as_deref() == row["applied"].as_str());
    let changed = current.as_deref() != Some(&template);
    let preview = if host == "codex" {
        format!("[mcp_servers.agentos]\n{template}")
    } else {
        serde_json::to_string_pretty(&json!({"mcpServers":{"agentos":serde_json::from_str::<Value>(&template)?}}))?
    };
    Ok(json!({"host":host,"path":path,"changed":changed,"configured":current.is_some(),
        "preview":preview,"backup":can_restore,"action":action,"scope":"user"}))
}

enum UserConfig {
    Codex(toml_edit::DocumentMut),
    Claude(Value),
}

impl UserConfig {
    fn entry(&self) -> Result<Option<String>> {
        match self {
            Self::Codex(doc) => {
                let Some(section) = doc.get("mcp_servers") else { return Ok(None) };
                let section = section.as_table_like().ok_or("mcp_servers must be a TOML table")?;
                let Some(entry) = section.get("agentos") else { return Ok(None) };
                let table = entry.as_table_like().ok_or("AgentOS configuration must be a TOML table")?;
                // Normalise syntax so equivalent tables compare correctly.
                let mut normalized = toml_edit::DocumentMut::new();
                for (key,item) in table.iter() { normalized[key] = item.clone(); }
                Ok(Some(normalized.to_string()))
            }
            Self::Claude(doc) => {
                let Some(section) = doc.get("mcpServers") else { return Ok(None) };
                let section = section.as_object().ok_or("mcpServers must be an object")?;
                Ok(section.get("agentos").map(Value::to_string))
            }
        }
    }
    fn set(&mut self, entry: Option<&str>) -> Result<()> {
        match self {
            Self::Codex(doc) => {
                let root = doc.as_table_mut();
                let section = root.entry("mcp_servers").or_insert(toml_edit::Item::Table(toml_edit::Table::new()));
                let section = section.as_table_like_mut().ok_or("mcp_servers must be a TOML table")?;
                if let Some(entry) = entry {
                    let row = entry.parse::<toml_edit::DocumentMut>()?;
                    section.insert("agentos", toml_edit::Item::Table(row.into_table()));
                } else { section.remove("agentos"); }
            }
            Self::Claude(doc) => {
                let root = doc.as_object_mut().ok_or("Client configuration must be an object")?;
                let section = root.entry("mcpServers").or_insert(json!({})).as_object_mut().ok_or("mcpServers must be an object")?;
                if let Some(entry) = entry { section.insert("agentos".into(), serde_json::from_str(entry)?); }
                else { section.remove("agentos"); }
            }
        }
        Ok(())
    }
    fn render(&self) -> String {
        match self {
            Self::Codex(doc) => doc.to_string(),
            Self::Claude(doc) => serde_json::to_string_pretty(doc).expect("JSON value can be serialized") + "\n",
        }
    }
}

fn read_user_config(path: &Path, host: &str) -> Result<UserConfig> {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    if host == "codex" { Ok(UserConfig::Codex(raw.parse()?)) }
    else { Ok(UserConfig::Claude(if raw.trim().is_empty() { json!({}) } else { serde_json::from_str(&raw)? })) }
}
