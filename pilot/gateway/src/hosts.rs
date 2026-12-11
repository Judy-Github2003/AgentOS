use crate::{Result, URL, atomic};
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    path::{Path, PathBuf},
};

fn configured(dir: &Path, host: &str) -> Result<(PathBuf, String)> {
    let relay = std::env::current_exe()?;
    let folder = dir.join("profiles").join(host);
    fs::create_dir_all(&folder)?;
    let entry = match host {
        "codex" => (
            "config.toml",
            format!(
                "[mcp_servers.agentos]\nurl = \"{URL}\"\nbearer_token_env_var = \"AGENTOS_CODEX_TOKEN\"\n"
            ),
        ),
        "deepseek" => (
            "cordis.patch.yml",
            serde_json::to_string_pretty(
                &json!([{"op":"insert","id":"mcp-agentos","name":"@deepseek-ai/dsh-mcp-client","config":{
                    "serverName":"agentos","transport":"stdio","command":relay,"args":["relay","deepseek"],"toolCallTimeoutMs":45000,"failOnStartupError":true
                }}]),
            )? + "\n",
        ),
        "claude" => (
            ".mcp.json",
            serde_json::to_string_pretty(
                &json!({"mcpServers":{"agentos":{"type":"stdio","command":relay,"args":["relay","claude"]}}}),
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

pub fn manage(dir: &Path, host: &str, action: &str) -> Result<Value> {
    let (path, desired) = configured(dir, host)?;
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
        "backup":backup.is_file(),"action":action,"scope":"isolated pilot profile"}),
    )
}
