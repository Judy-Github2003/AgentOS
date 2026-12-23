//! Fixed, self-authored little-endian counter exercise. No process, file or script arguments.
use super::{
    Check, RESEARCH, RUN_LOCK, VERSION, bounded, latest_path, powershell, read_bytes, save_json,
    system32, timestamp, wsl_call,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

const VALUES: [u32; 4] = [42, 37, 51, 29];
const EXPECTED: [usize; 4] = [8, 3, 1, 1];
const IDS: [&str; 3] = ["cheat-engine", "ce-community", "cescan"];
type Frames = [[u32; 64]; 4];

fn sample() -> Frames {
    // The later rounds contain new matches which must not re-enter the candidate set.
    std::array::from_fn(|round| {
        std::array::from_fn(|slot| {
            let rank = (slot * 13) % 64;
            if rank < [8, 3, 1, 1][round] || (round * 8..round * 8 + 4).contains(&rank) {
                VALUES[round]
            } else {
                (1000 + round * 64 + slot) as u32
            }
        })
    })
}

fn exercise(frames: &Frames) -> Result<[usize; 4], String> {
    let mut candidates: Vec<_> = (0..64).collect();
    let counts = std::array::from_fn(|round| {
        candidates.retain(|&slot| frames[round][slot] == VALUES[round]);
        candidates.len()
    });
    if counts != EXPECTED || candidates != [0] {
        return Err("练习结果和预留的第四轮校验不符。".into());
    }
    Ok(counts)
}

fn artifacts(counts: &[usize; 4]) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<CheatTable CheatEngineTableVersion=\"45\">\n  <CheatEntries>\n",
    );
    for (round, frame) in sample().iter().enumerate() {
        let n = round + 1;
        let data = frame.iter().flat_map(|v| v.to_le_bytes()).collect();
        files.push((format!("{n:02}.bin"), data));
        let value = VALUES[round];
        let count = counts[round];
        xml.push_str(&format!("    <CheatEntry><ID>{n}</ID><Description>\"AgentOS round {n} | value {value} | candidates {count}\"</Description><GroupHeader>1</GroupHeader></CheatEntry>\n"));
    }
    xml.push_str("  </CheatEntries>\n  <UserdefinedSymbols/>\n</CheatTable>\n");
    files.push(("AgentOS.CT".to_owned(), xml.into_bytes()));
    files
}

fn write_sample(dir: &Path, counts: &[usize; 4]) -> Result<(), String> {
    fs::create_dir(dir).map_err(|e| e.to_string())?;
    for (name, data) in artifacts(counts) {
        let mut f = fs::File::create_new(dir.join(name)).map_err(|e| e.to_string())?;
        f.write_all(&data)
            .and_then(|_| f.sync_all())
            .map_err(|e| e.to_string())?;
    }
    verify_sample(dir, counts)
}

fn verify_sample(dir: &Path, counts: &[usize; 4]) -> Result<(), String> {
    use std::os::windows::fs::MetadataExt;
    let meta = fs::symlink_metadata(dir).map_err(|_| "练习目录缺失，请重新运行。")?;
    if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
        return Err("练习目录异常，请重新运行。".into());
    }
    for (name, data) in artifacts(counts) {
        if read_bytes(&dir.join(name))? != data {
            return Err("练习文件已变动，请重新运行。".into());
        }
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct LabReport {
    schema_version: u8,
    run_id: String,
    captured_at: String,
    studio_version: String,
    target: String,
    duration_ms: u64,
    results: Vec<Check>,
    counts: [usize; 4],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LabReceipt {
    report: LabReport,
    path: PathBuf,
    folder: PathBuf,
    values: [u32; 4],
    candidates: [Vec<usize>; 4],
}

fn receipt(report: LabReport, path: PathBuf) -> Result<LabReceipt, String> {
    let captured = chrono::DateTime::parse_from_rfc3339(&report.captured_at)
        .map_err(|_| "CE 报告时间无效。")?;
    if report.schema_version != 1
        || report.studio_version != VERSION
        || report.target != "ce"
        || path.file_stem().and_then(|v| v.to_str()) != Some(&report.run_id)
        || captured.offset().local_minus_utc() != 0
        || captured.timestamp_nanos_opt() != timestamp(&path)
        || report.counts != exercise(&sample())?
        || report.results.len() != 3
        || !IDS
            .iter()
            .zip(&report.results)
            .all(|(id, row)| valid(row, id))
    {
        return Err("CE 报告有缺项或内容异常，请重新验证。".into());
    }
    let folder = path.with_extension("");
    verify_sample(&folder, &report.counts)?;
    let frames = sample();
    let candidates = std::array::from_fn(|round| {
        (0..64)
            .filter(|&slot| (0..=round).all(|r| frames[r][slot] == VALUES[r]))
            .collect()
    });
    Ok(LabReceipt {
        report,
        path,
        folder,
        values: VALUES,
        candidates,
    })
}

fn valid(row: &Check, id: &str) -> bool {
    row.id == id
        && !row.summary.trim().is_empty()
        && row.summary.len() <= 512
        && row.details.len() <= 2048
        && !row
            .summary
            .chars()
            .chain(row.details.chars())
            .any(char::is_control)
        && match id {
            "cheat-engine" => matches!(
                row.status.as_str(),
                "detected" | "missing" | "probe_unavailable" | "check_failed"
            ),
            "ce-community" | "cescan" => matches!(
                row.status.as_str(),
                "ready" | "probe_unavailable" | "check_failed" | "permission_required"
            ),
            _ => false,
        }
}

fn unavailable(id: &str, reason: &str) -> Check {
    Check {
        id: id.into(),
        status: "probe_unavailable".into(),
        summary: "未完成检查".into(),
        details: reason
            .chars()
            .filter(|c| !c.is_control())
            .take(200)
            .collect(),
    }
}

fn windows_inventory() -> Result<Check, String> {
    let mut cmd = powershell();
    cmd.env("AGENTOS_CE_MODE", "inventory");
    cmd.args(["-Command","[Console]::InputEncoding=[Text.UTF8Encoding]::new($false); & ([scriptblock]::Create([Console]::In.ReadToEnd()))"]);
    let output = bounded(
        cmd,
        Some(include_bytes!("../environment/windows-self-test.ps1").to_vec()),
        Duration::from_secs(16),
    )?;
    if output.success
        && let Ok(row) = serde_json::from_str::<Check>(&output.text)
        && valid(&row, IDS[0])
    {
        return Ok(row);
    }
    Err("无法核对 Windows 版的文件信息。".into())
}

fn parse_linux(text: &str) -> Result<Vec<Check>, String> {
    let invalid = "Linux 版返回的自检数据异常。";
    let mut rows = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        let mut p = line.split('\t');
        let (Some(id), Some(status), Some(summary), None) =
            (p.next(), p.next(), p.next(), p.next())
        else {
            return Err(invalid.into());
        };
        let row = Check {
            id: id.into(),
            status: status.into(),
            summary: summary.into(),
            details: if status != "ready" {
                "请检查专用 WSL、固定版本发行包和私有依赖。不会自动安装到系统。"
            } else if id == "ce-community" {
                "在隔离环境绘制图形界面。这里只验证启动和渲染，不连接其他进程。"
            } else {
                "在 cescan 内运行固定运算，核对四轮结果。仅处理合成数据。"
            }
            .into(),
        };
        if idx >= 2 || !valid(&row, IDS[idx + 1]) {
            return Err(invalid.into());
        }
        rows.push(row)
    }
    if rows.len() != 2 {
        return Err(invalid.into());
    }
    Ok(rows)
}

fn guest(script: &str, entry: &str, limit: u64) -> Result<String, String> {
    let inventory = wsl_call(&["--list", "--quiet"])?;
    if !inventory.success || !inventory.text.lines().any(|s| s.trim() == RESEARCH) {
        return Err(format!("未找到专用发行版 {RESEARCH}。"));
    }
    let root = crate::installer::managed_root()?;
    let lab = root
        .parent()
        .and_then(Path::to_str)
        .filter(|s| !s.chars().any(char::is_control))
        .ok_or("本机实验目录无效。")?;
    let input = format!(
        "{}\nlab_windows='{}'\n{entry}\n",
        script.replace("\r\n", "\n"),
        lab.replace('\'', "'\\''")
    );
    let mut cmd = Command::new(system32().join("wsl.exe"));
    cmd.args([
        "--distribution",
        RESEARCH,
        "--user",
        "nobody",
        "--cd",
        "/tmp",
        "--exec",
        "/bin/bash",
        "--noprofile",
        "--norc",
        "-s",
    ]);
    let output = bounded(cmd, Some(input.into_bytes()), Duration::from_secs(limit))?;
    if !output.success {
        return Err("专用 WSL 未完成验证，请检查临时目录和依赖。".into());
    }
    Ok(output.text)
}

fn run() -> Result<LabReceipt, String> {
    let _guard = RUN_LOCK.try_lock().map_err(|_| "已有诊断正在进行。")?;
    let started = Instant::now();
    let dir = crate::installer::ce_dir()?;
    let counts = exercise(&sample())?;
    let mut results = vec![windows_inventory().unwrap_or_else(|why| unavailable(IDS[0], &why))];
    let linux = guest(include_str!("../environment/ce-lab.sh"), "run_ce_lab", 35)
        .and_then(|s| parse_linux(&s));
    results.extend(
        linux.unwrap_or_else(|why| vec![unavailable(IDS[1], &why), unavailable(IDS[2], &why)]),
    );
    let now = Utc::now();
    let stamp = now.timestamp_nanos_opt().ok_or("无法获取实验时刻。")?;
    let report = LabReport {
        schema_version: 1,
        run_id: format!("diag-{stamp}-{}", std::process::id()),
        captured_at: now.to_rfc3339_opts(chrono::SecondsFormat::Nanos, true),
        studio_version: VERSION.into(),
        target: "ce".into(),
        duration_ms: started.elapsed().as_millis() as u64,
        results,
        counts,
    };
    write_sample(&dir.join(&report.run_id), &counts)?;
    let path = save_json(&dir, &report.run_id, &report)?;
    receipt(report, path)
}

#[tauri::command]
pub(crate) async fn ce_lab_prepare() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let _guard = RUN_LOCK.try_lock().map_err(|_| "已有诊断正在进行。")?;
        crate::installer::ce_dir()?;
        let text = guest(
            include_str!("../environment/ce-lab-prepare.sh"),
            "prepare_ce_lab",
            180,
        )?;
        let fields: Vec<_> = text.split('\t').collect();
        if fields.len() != 3
            || fields[0] != "ce-deps"
            || fields[2].is_empty()
            || fields[2].len() > 512
            || fields[2].chars().any(char::is_control)
        {
            return Err("依赖校验未返回预期结果。".to_owned());
        }
        if fields[1] != "ready" {
            return Err(fields[2].to_owned());
        }
        Ok(fields[2].to_owned())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) async fn ce_lab_run() -> Result<LabReceipt, String> {
    tauri::async_runtime::spawn_blocking(run)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) fn ce_lab_latest() -> Result<Option<LabReceipt>, String> {
    let Some(path) = latest_path(crate::installer::ce_dir()?)? else {
        return Ok(None);
    };
    let report = serde_json::from_slice(&read_bytes(&path)?)
        .map_err(|_| "无法读取 CE 报告，请重新验证。")?;
    receipt(report, path).map(Some)
}

#[tauri::command]
pub(crate) fn ce_lab_open_folder(run_id: String) -> Result<(), String> {
    let latest = ce_lab_latest()?
        .filter(|r| r.report.run_id == run_id)
        .ok_or("实验结果已更新，请重新打开。")?;
    let system = system32();
    let exe = system
        .parent()
        .ok_or("系统目录无效。")?
        .join("explorer.exe");
    Command::new(exe)
        .arg(latest.folder)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holdout_must_match_the_same_slot() {
        let mut data = sample();
        assert_eq!(exercise(&data).unwrap(), [8, 3, 1, 1]);
        assert!(data[3].iter().filter(|&&v| v == VALUES[3]).count() > 1);
        data[3][0] += 1;
        assert!(exercise(&data).is_err());
        for row in &mut data {
            row.swap(0, 1)
        }
        data[3][1] = VALUES[3];
        assert!(exercise(&data).is_err());
    }

    #[test]
    fn rejects_extra_duplicate_or_unexpected_receipts() {
        let ok = "ce-community\tready\tUI\ncescan\tready\tOK";
        assert!(parse_linux(ok).is_ok());
        for bad in [
            ok.replace("cescan", "ce-community"),
            ok.replace("OK", ""),
            ok.replace("ready", "detected"),
            format!("{ok}\ncescan\tready\tOK"),
        ] {
            assert!(parse_linux(&bad).is_err());
        }
        let mut row = unavailable(IDS[0], "test");
        row.status = "ready".into();
        assert!(!valid(&row, IDS[0]));
    }

    #[test]
    fn exercise_files_are_verified_before_reuse() {
        let dir =
            std::env::temp_dir().join(format!("agentos-ce-{:016x}", getrandom::u64().unwrap()));
        write_sample(&dir, &EXPECTED).unwrap();
        assert!(write_sample(&dir, &EXPECTED).is_err());
        fs::write(dir.join("AgentOS.CT"), "changed").unwrap();
        assert!(verify_sample(&dir, &EXPECTED).is_err());
        for (name, _) in artifacts(&EXPECTED) {
            fs::remove_file(dir.join(name)).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
}
