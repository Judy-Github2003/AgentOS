//! Fixed local diagnostics. No command line, PID, guest name or file is supplied by the UI.
use super::{bounded, powershell, system32, wsl_call};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
    time::{Duration, Instant},
};

#[path = "../environment/research-self-test.rs"]
mod research_self_test;

#[path = "ce_lab.rs"]
pub(crate) mod ce_lab;

const RESEARCH: &str = "AgentOS-Research-025";
const WINDOWS: &[&str] = &[
    "windows-uia",
    "frida",
    "cheat-engine",
    "ce-community",
    "cescan",
];
const LINUX: &[&str] = &["ebpf", "uprobe", "ld-preload", "frida-gum"];
const LICENSE_ONLY: &[&str] = &["cheat-engine", "ce-community", "cescan"];
const VERSION: &str = env!("CARGO_PKG_VERSION");
static RUN_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Target {
    Windows,
    Research,
    All,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Check {
    id: String,
    status: String,
    summary: String,
    details: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Report {
    schema_version: u8,
    run_id: String,
    captured_at: String,
    studio_version: String,
    target: Target,
    duration_ms: u64,
    results: Vec<Check>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Receipt {
    report: Report,
    path: Option<PathBuf>,
    save_error: Option<String>,
}

fn validate(rows: &[Check], expected: &[&str]) -> Result<(), String> {
    if rows.len() != expected.len()
        || !expected
            .iter()
            .all(|id| rows.iter().any(|row| row.id == *id))
    {
        return Err("自检结果缺项、重复或包含未知组件。".into());
    }
    for row in rows {
        let valid = if LICENSE_ONLY.contains(&row.id.as_str()) {
            row.status == "license_review_required"
        } else {
            matches!(
                row.status.as_str(),
                "ready"
                    | "detected"
                    | "missing"
                    | "check_failed"
                    | "probe_unavailable"
                    | "permission_required"
            )
        };
        if !valid
            || row.summary.trim().is_empty()
            || row.summary.len() > 512
            || row.details.len() > 2048
            || row
                .summary
                .chars()
                .chain(row.details.chars())
                .any(char::is_control)
        {
            return Err("组件回执格式无效，请重新自检。".into());
        }
    }
    Ok(())
}

fn windows() -> Result<Vec<Check>, String> {
    #[derive(Deserialize)]
    struct WindowsOutput {
        results: Vec<Check>,
    }
    let mut cmd = powershell();
    cmd.env_remove("AGENTOS_CE_MODE");
    cmd.env("AGENTOS_STUDIO_PID", std::process::id().to_string());
    // Read the complete UTF-8 script before starting a child process on Windows PowerShell 5.
    cmd.args(["-Command", "[Console]::InputEncoding=[Text.UTF8Encoding]::new($false); & ([scriptblock]::Create([Console]::In.ReadToEnd()))"]);
    let script = include_bytes!("../environment/windows-self-test.ps1");
    let result = bounded(cmd, Some(script.to_vec()), Duration::from_secs(24))?;
    if !result.success {
        return Err("Windows 自检未完成，请检查本机 PowerShell 和管理服务。".into());
    }
    let response: WindowsOutput =
        serde_json::from_str(&result.text).map_err(|_| "Windows 返回的自检记录无法解析。")?;
    validate(&response.results, WINDOWS)?;
    Ok(response.results)
}

fn parse_research(text: &str) -> Result<Vec<Check>, String> {
    let mut rows = Vec::new();
    for line in text.lines() {
        let mut parts = line.split('\t');
        let (Some(id), Some(status), Some(summary), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err("研究环境返回了格式异常的自检记录。".into());
        };
        rows.push(Check {
            id: id.into(),
            status: status.into(),
            summary: summary.into(),
            details: format!("在 {RESEARCH} 中运行固定的 AgentOS 测试样例。"),
        });
    }
    validate(&rows, LINUX)?;
    Ok(rows)
}

fn research() -> Result<Vec<Check>, String> {
    let inventory = wsl_call(&["--list", "--quiet"])?;
    if !inventory.success || !inventory.text.lines().any(|s| s.trim() == RESEARCH) {
        return Err(format!("找不到 {RESEARCH}，请先检查 WSL 研究环境。"));
    }
    let mut cmd = Command::new(system32().join("wsl.exe"));
    cmd.args([
        "--distribution",
        RESEARCH,
        "--exec",
        "/bin/bash",
        "--noprofile",
        "--norc",
        "-s",
    ]);
    let response = bounded(
        cmd,
        Some(research_self_test::script().into_bytes()),
        Duration::from_secs(100),
    )?;
    if !response.success {
        return Err("WSL 自检未完成，请检查专用发行版及临时目录。".into());
    }
    parse_research(&response.text)
}

fn collect(expected: &[&str], outcome: Result<Vec<Check>, String>) -> Vec<Check> {
    match outcome {
        Ok(checks) => checks,
        Err(reason) => expected
            .iter()
            .map(|id| {
                let review = LICENSE_ONLY.contains(id);
                Check {
                    id: (*id).into(),
                    status: if review {
                        "license_review_required"
                    } else {
                        "probe_unavailable"
                    }
                    .into(),
                    summary: if review {
                        "许可待审核，本次清单读取失败"
                    } else {
                        "自检未完成"
                    }
                    .into(),
                    details: reason
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(250)
                        .collect(),
                }
            })
            .collect(),
    }
}

fn save(report: &Report) -> Result<PathBuf, String> {
    let dir = crate::installer::diagnostics_dir()?;
    save_json(&dir, &report.run_id, report)
}

fn save_json(dir: &Path, id: &str, report: &impl Serialize) -> Result<PathBuf, String> {
    let path = dir.join(format!("{id}.json"));
    let temp = path.with_extension("part");
    let bytes = serde_json::to_vec_pretty(report).map_err(|e| e.to_string())?;
    let mut file = fs::File::create_new(&temp).map_err(|e| e.to_string())?;
    let written = file.write_all(&bytes).and_then(|_| file.sync_all());
    drop(file);
    if let Err(error) = written.and_then(|_| fs::rename(&temp, &path)) {
        let _ = fs::remove_file(temp);
        return Err(error.to_string());
    }
    Ok(path)
}

fn read_bytes(path: &Path) -> Result<Vec<u8>, String> {
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    let handle = fs::OpenOptions::new()
        .read(true)
        .custom_flags(OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|e| e.to_string())?;
    let meta = handle.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.file_attributes() & 0x400 != 0 || meta.len() > 64 * 1024 {
        return Err("最近的自检文件异常，请重新自检。".into());
    }
    let mut data = Vec::new();
    handle
        .take(64 * 1024 + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() > 64 * 1024 {
        return Err("最近的自检文件超出大小限制。".into());
    }
    Ok(data)
}

fn read_report(path: &Path) -> Result<Report, String> {
    let report: Report = serde_json::from_slice(&read_bytes(path)?)
        .map_err(|_| "最近的自检记录无法解析，请重新自检。")?;
    let captured = chrono::DateTime::parse_from_rfc3339(&report.captured_at)
        .map_err(|_| "自检时间格式无效。")?;
    if report.schema_version != 1
        || report.studio_version != VERSION
        || path.file_stem().and_then(|s| s.to_str()) != Some(&report.run_id)
        || captured.offset().local_minus_utc() != 0
        || captured.timestamp_nanos_opt() != timestamp(path)
    {
        return Err("最近的自检版本或编号不匹配，请重新自检。".into());
    }
    match report.target {
        Target::Windows => validate(&report.results, WINDOWS)?,
        Target::Research => validate(&report.results, LINUX)?,
        Target::All => validate(&report.results, &[WINDOWS, LINUX].concat())?,
    }
    Ok(report)
}

fn timestamp(path: &Path) -> Option<i64> {
    let name = path.file_name()?.to_str()?;
    let (time, pid) = name
        .strip_prefix("diag-")?
        .strip_suffix(".json")?
        .split_once('-')?;
    if time.len() != 19
        || time.starts_with('0')
        || pid.starts_with('0')
        || !time.bytes().chain(pid.bytes()).all(|c| c.is_ascii_digit())
        || pid.parse::<u32>().ok()? == 0
    {
        return None;
    }
    time.parse().ok()
}

fn latest_path(dir: PathBuf) -> Result<Option<PathBuf>, String> {
    Ok(fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .filter_map(|file| Some((timestamp(&file.path())?, file.path())))
        .max_by_key(|(time, path)| (*time, path.clone()))
        .map(|(_, path)| path))
}

#[tauri::command]
pub(crate) fn diagnostics_latest() -> Result<Option<Receipt>, String> {
    let Some(path) = latest_path(crate::installer::diagnostics_dir()?)? else {
        return Ok(None);
    };
    Ok(Some(Receipt {
        report: read_report(&path)?,
        path: Some(path),
        save_error: None,
    }))
}

#[tauri::command]
pub(crate) async fn diagnostics_run(target: Target) -> Result<Receipt, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = RUN_LOCK
            .try_lock()
            .map_err(|_| "自检正在运行，请稍后再试。")?;
        let start = Instant::now();
        let mut results = Vec::new();
        if target != Target::Research {
            results.extend(collect(WINDOWS, windows()));
        }
        if target != Target::Windows {
            results.extend(collect(LINUX, research()));
        }
        let now = Utc::now();
        let stamp = now.timestamp_nanos_opt().ok_or("系统时钟异常。")?;
        let report = Report {
            schema_version: 1,
            run_id: format!("diag-{stamp}-{}", std::process::id()),
            captured_at: now.to_rfc3339_opts(chrono::SecondsFormat::Nanos, true),
            studio_version: VERSION.into(),
            target,
            results,
            duration_ms: start.elapsed().as_millis() as u64,
        };
        let (path, save_error) = match save(&report) {
            Ok(path) => (Some(path), None),
            Err(reason) => (
                None,
                Some(format!(
                    "本次结果尚未写入磁盘，MCP 仍显示上次保存的记录。{reason}"
                )),
            ),
        };
        Ok(Receipt {
            report,
            path,
            save_error,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_missing_repeated_and_malformed_results() {
        let rows = "ebpf\tready\tmap\nuprobe\tready\tcalls\nld-preload\tready\tloader\nfrida-gum\tready\tgum";
        assert!(parse_research(rows).is_ok());
        assert!(parse_research(&rows.replace("ebpf", "uprobe")).is_err());
        assert!(parse_research(&rows.replace("ready", "unknown")).is_err());
        assert!(parse_research(&rows.replace("map", "")).is_err());
        assert!(parse_research(&rows.replace("loader", "bad\tinput")).is_err());
        assert!(parse_research("ebpf\tready\tonly one").is_err());
    }

    #[test]
    fn failed_runner_preserves_license_gates() {
        let mut rows = collect(WINDOWS, Err("timeout".into()));
        validate(&rows, WINDOWS).unwrap();
        assert_eq!(rows[0].status, "probe_unavailable");
        rows[2].status = "ready".into();
        assert!(validate(&rows, WINDOWS).is_err());
    }
}
