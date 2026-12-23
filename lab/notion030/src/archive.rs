//! Read only SKILL.md entries, entirely in memory. Never unpack files to disk.
use crate::{Plugin, Result, Skill};
use flate2::bufread::GzDecoder;
use std::{
    collections::HashSet,
    io::{Cursor, Read},
};

const MAX_GZIP: usize = 8 * 1024 * 1024;
const MAX_TAR: usize = 32 * 1024 * 1024;
const MAX_MD: usize = 128 * 1024;
const BAD: &str = "Notion 返回的技能包不完整或格式不支持，本次未更新缓存。";

fn field(yaml: &str, key: &str) -> Option<String> {
    let mut lines = yaml.lines();
    let prefix = format!("{key}:");
    let value = lines.find_map(|s| s.strip_prefix(&prefix))?.trim();
    let text = match value {
        "|" | ">" | "|-" | ">-" | "|+" | ">+" => lines
            .take_while(|s| s.starts_with([' ', '\t']) || s.is_empty())
            .map(str::trim)
            .collect::<Vec<_>>()
            .join(" "),
        s if s.starts_with('"') => serde_json::from_str::<String>(s).ok()?,
        s if s.starts_with('\'') => s.strip_prefix('\'')?.strip_suffix('\'')?.replace("''", "'"),
        s => s.to_string(),
    };
    let clean = text.trim().to_string();
    (!clean.is_empty() && !clean.chars().any(char::is_control)).then_some(clean)
}

pub(crate) fn parse(plugin: &Plugin, slug: &str, bytes: &[u8]) -> Result<Skill> {
    if bytes.is_empty() || bytes.len() > MAX_MD || bytes.contains(&0) {
        return Err("单份技能正文为空或超过 128 KiB。".into());
    }
    let markdown = std::str::from_utf8(bytes)
        .map_err(|_| BAD)?
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n");
    let yaml = markdown
        .strip_prefix("---\n")
        .and_then(|s| s.split_once("\n---\n"))
        .map(|(s, _)| s)
        .ok_or("技能文件缺少 Markdown 信息头。")?;
    let name = field(yaml, "name").ok_or("技能文件缺少有效的 name。")?;
    let description = field(yaml, "description").ok_or("技能文件缺少有效的 description。")?;
    if name.chars().count() > 200 || description.chars().count() > 2048 {
        return Err("技能名称或说明过长。".into());
    }
    let id = crate::digest(&format!("{}\n{slug}", plugin.id));
    let version = crate::digest(&format!("{id}\n{markdown}"));
    Ok(Skill {
        id,
        version,
        name,
        description,
        markdown,
    })
}
pub(crate) fn inspect(plugin: &Plugin, bytes: &[u8]) -> Result<Vec<Skill>> {
    if bytes.is_empty() || bytes.len() > MAX_GZIP {
        return Err(BAD.into());
    }
    let mut decoder = GzDecoder::new(Cursor::new(bytes));
    let mut tar_bytes = Vec::new();
    decoder
        .by_ref()
        .take((MAX_TAR + 1) as u64)
        .read_to_end(&mut tar_bytes)
        .map_err(|_| BAD)?;
    if tar_bytes.len() > MAX_TAR
        || decoder.into_inner().position() != bytes.len() as u64
        || tar_bytes.len() % 512 != 0
        || !tar_bytes.ends_with(&[0; 1024])
    {
        return Err(BAD.into());
    }
    let mut archive = tar::Archive::new(Cursor::new(&tar_bytes));
    let mut paths = HashSet::new();
    let mut names = HashSet::new();
    let mut skills = Vec::new();
    let mut root: Option<String> = None;
    let mut metadata = false;
    for entry in archive.entries().map_err(|_| BAD)? {
        let mut entry = entry.map_err(|_| BAD)?;
        let kind = entry.header().entry_type();
        let path = String::from_utf8(entry.path_bytes().into_owned()).map_err(|_| BAD)?;
        if kind.is_dir() && matches!(path.as_str(), "./" | ".") {
            continue;
        }
        let path = path
            .strip_prefix("./")
            .unwrap_or(&path)
            .trim_end_matches('/');
        let parts = path.split('/').collect::<Vec<_>>();
        if paths.len() >= 2048
            || path.len() > 1024
            || path.contains(['\\', ':'])
            || path.chars().any(char::is_control)
            || parts
                .iter()
                .any(|s| s.is_empty() || *s == ".." || *s == ".")
            || !paths.insert(path.to_lowercase())
        {
            return Err("拒绝路径异常或重复的技能包。".into());
        }
        if kind.is_dir() {
            continue;
        }
        if !kind.is_file() {
            return Err("拒绝链接或特殊文件。".into());
        }
        let prefix = match parts.as_slice() {
            ["plugin.json"] | ["skills", _, "SKILL.md"] => "",
            [prefix, "plugin.json"] | [prefix, "skills", _, "SKILL.md"] => *prefix,
            _ => continue,
        };
        if root.get_or_insert_with(|| prefix.to_string()) != prefix {
            return Err(BAD.into());
        }
        if path.ends_with("plugin.json") {
            if entry.size() > 512 * 1024 || metadata {
                return Err(BAD.into());
            }
            let meta = serde_json::from_reader::<_, serde_json::Value>(entry).map_err(|_| BAD)?;
            if !meta.is_object() {
                return Err(BAD.into());
            }
            metadata = true;
            continue;
        }
        if entry.size() > MAX_MD as u64 || skills.len() >= 100 {
            return Err("技能包过大，超过 100 条或单份超过 128 KiB。".into());
        }
        let mut md = Vec::new();
        entry.read_to_end(&mut md).map_err(|_| BAD)?;
        let skill = parse(plugin, parts[parts.len() - 2], &md)?;
        if !names.insert(skill.name.to_lowercase()) {
            return Err("同一技能包存在重名技能，未更新。".into());
        }
        skills.push(skill);
    }
    if !metadata || skills.is_empty() {
        return Err(BAD.into());
    }
    Ok(skills)
}
