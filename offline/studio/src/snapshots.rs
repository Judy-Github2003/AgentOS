use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static NEXT_ID: AtomicU64 = AtomicU64::new(0);
const LIMIT: u64 = 4 * 1024 * 1024;

fn root() -> Result<PathBuf, String> {
    env::var_os("LOCALAPPDATA")
        .map(|path| PathBuf::from(path).join("AgentOS-Discovery-Lab/environment-0.2.5/snapshots"))
        .ok_or_else(|| "未找到当前用户的应用数据目录。".into())
}

pub(crate) fn valid_id(id: &str) -> bool {
    id.len() <= 70
        && id.starts_with("env-")
        && id.len() > 4
        && id[4..]
            .split('-')
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

fn load(dir: &Path, id: &str) -> Result<Value, String> {
    if !valid_id(id) {
        return Err("无效的快照编号。".into());
    }
    let file = dir.join(format!("{id}.json"));
    let metadata = fs::symlink_metadata(&file).map_err(|error| error.to_string())?;
    if !metadata.file_type().is_file() || metadata.len() > LIMIT {
        return Err("快照无效或超出大小限制。".into());
    }
    let raw = fs::read(&file).map_err(|error| error.to_string())?;
    serde_json::from_slice(&raw).map_err(|error| error.to_string())
}

pub fn new_scan_id() -> Result<String, String> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "env-{}-{:09}-{}-{}",
        ts.as_secs(),
        ts.subsec_nanos(),
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    ))
}

pub fn store(id: &str, snapshot: &impl Serialize, history: &impl Serialize) -> Result<(), String> {
    if !valid_id(id) {
        return Err("无效的快照编号。".into());
    }
    let dir = root()?;
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let value = json!({"id": id, "snapshot": snapshot, "installHistory": history});
    let raw = serde_json::to_vec_pretty(&value).map_err(|error| error.to_string())?;
    if raw.len() as u64 > LIMIT {
        return Err("快照超出大小限制。".into());
    }
    let staging = dir.join(format!("{id}.part"));
    let result = (|| {
        let mut handle = fs::File::create_new(&staging)?;
        handle.write_all(&raw)?;
        handle.sync_all()?;
        drop(handle);
        fs::rename(&staging, dir.join(format!("{id}.json")))
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(staging);
        return Err(error.to_string());
    }
    Ok(())
}

pub fn list() -> Result<Vec<Value>, String> {
    let dir = root()?;
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut files: Vec<_> = fs::read_dir(&dir)
        .map_err(|error| error.to_string())?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let id = path.file_stem()?.to_str()?.to_owned();
            (path.extension()?.to_str()? == "json" && valid_id(&id)).then_some(id)
        })
        .collect();
    files.sort_unstable_by(|a, b| b.cmp(a));
    Ok(files
        .into_iter()
        .take(100)
        .filter_map(|id| {
            let value = load(&dir, &id).ok()?;
            Some(
                json!({"id":id, "capturedAt":value["snapshot"]["capturedAt"],
            "componentCount":value["snapshot"]["checks"].as_array().map(Vec::len),
            "distroCount":value["snapshot"]["distros"].as_array().map(Vec::len), "selectedProfiles":value["snapshot"]["selectedProfiles"], "selectedDistros":value["snapshot"]["selectedDistros"]}),
            )
        })
        .collect())
}

fn index(value: &Value) -> BTreeMap<String, Value> {
    let mut rows = BTreeMap::new();
    for row in value["checks"].as_array().into_iter().flatten() {
        if let (Some(id), Some(scope)) = (row["componentId"].as_str(), row["scope"].as_str()) {
            rows.insert(
                format!("{scope}/{id}"),
                json!({
                    "status":row["status"],"detectedVersion":row["detectedVersion"],
                    "requiredVersion":row["requiredVersion"],"reason":row["reason"],"capabilityEvidence":row["capabilityEvidence"]
                }),
            );
        }
    }
    for row in value["distros"].as_array().into_iter().flatten() {
        if let Some(name) = row["name"].as_str() {
            rows.insert(format!("发行版/{name}"), row.clone());
        }
    }
    rows
}

fn changes(before: &Value, after: &Value) -> Vec<Value> {
    let before = index(before);
    let after = index(after);
    before
        .keys()
        .chain(after.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|key| {
            let from = before.get(key);
            let to = after.get(key);
            let kind = match (from, to) {
                (None, _) => "added",
                (_, None) => "removed",
                (_, Some(after)) => match after["status"].as_str() {
                    Some("not_checked") => "not_checked",
                    Some("probe_unavailable") => "probe_unavailable",
                    Some("skipped_by_profile") => "skipped_by_profile",
                    _ => "changed",
                },
            };
            (from != to).then(|| json!({"key":key,"kind":kind,"before":from,"after":to}))
        })
        .collect()
}

pub fn diff(before: &str, after: &str) -> Result<Value, String> {
    let dir = root()?;
    let first = load(&dir, before)?;
    let second = load(&dir, after)?;
    Ok(
        json!({"before":before,"after":after,"sourceSnapshotId":before,
            "profilesBefore":first["snapshot"]["selectedProfiles"],"profilesAfter":second["snapshot"]["selectedProfiles"],
            "distrosBefore":first["snapshot"]["selectedDistros"],"distrosAfter":second["snapshot"]["selectedDistros"],
            "changes":changes(&first["snapshot"], &second["snapshot"]),
            "installHistoryBefore":first["installHistory"].as_array().map(Vec::len),
            "installHistoryAfter":second["installHistory"].as_array().map(Vec::len)
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_keeps_absence_and_probe_status_distinct() {
        let before = json!({"checks":[
            {"componentId":"curl","scope":"wsl:test","status":"ready"},
            {"componentId":"git","scope":"wsl:test","status":"ready"},
            {"componentId":"rust","scope":"wsl:test","status":"ready"},
            {"componentId":"bpf","scope":"wsl:test","status":"ready"},
        ]});
        let after = json!({"checks":[
            {"componentId":"curl","scope":"wsl:test","status":"not_checked"},
            {"componentId":"git","scope":"wsl:test","status":"skipped_by_profile"},
            {"componentId":"rust","scope":"wsl:test","status":"probe_unavailable"},
            {"componentId":"python","scope":"wsl:test","status":"ready"},
        ]});
        let kinds: BTreeSet<_> = changes(&before, &after)
            .into_iter()
            .map(|row| row["kind"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(
            kinds,
            [
                "added",
                "removed",
                "not_checked",
                "skipped_by_profile",
                "probe_unavailable"
            ]
            .into_iter()
            .map(str::to_owned)
            .collect()
        );
    }

    #[test]
    fn snapshot_comparison_uses_scope_and_ignores_check_time() {
        let input = json!({"checks":[{"componentId":"git","scope":"windows","status":"missing","lastCheckedAt":"old"}]});
        let next = json!({"checks":[{"componentId":"git","scope":"windows","status":"missing","lastCheckedAt":"new"},
                                    {"componentId":"git","scope":"wsl:Debian","status":"ready"}]});
        assert_eq!(changes(&input, &next).len(), 1);
        assert_eq!(changes(&input, &next)[0]["key"], "wsl:Debian/git");
        assert!(!valid_id("env-../secrets"));
    }
}
