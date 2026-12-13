//! Expose only a small, read-only projection of Studio's last completed check.
use crate::Result;
use rmcp::{
    ErrorData,
    model::{CallToolRequestParams, CallToolResult, Tool, ToolAnnotations},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs::{self, OpenOptions},
    io::{self, Read},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};

pub(super) const NAME: &str = "diagnostics.latest";
const MAX_BYTES: u64 = 64 * 1024;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const WINDOWS_IDS: &[&str] = &[
    "windows-uia",
    "frida",
    "cheat-engine",
    "ce-community",
    "cescan",
];
const RESEARCH_IDS: &[&str] = &["ebpf", "uprobe", "ld-preload", "frida-gum"];
const CE_IDS: &[&str] = &["cheat-engine", "ce-community", "cescan"];
const CE_COUNTS: [u8; 4] = [8, 3, 1, 1];

#[derive(Clone, Copy, PartialEq)]
enum ReportKind {
    Standard,
    CeLab,
}

impl ReportKind {
    fn directory(self) -> &'static str {
        match self {
            Self::Standard => "reports",
            Self::CeLab => "ce-reports",
        }
    }

    fn expected_count(self, target: &str, counts: Option<[u8; 4]>) -> Result<usize> {
        match (self, target, counts) {
            (Self::Standard, "windows", None) => Ok(WINDOWS_IDS.len()),
            (Self::Standard, "research", None) => Ok(RESEARCH_IDS.len()),
            (Self::Standard, "all", None) => Ok(WINDOWS_IDS.len() + RESEARCH_IDS.len()),
            (Self::CeLab, "ce", Some(CE_COUNTS)) => Ok(CE_IDS.len()),
            _ => Err("Unexpected diagnostics target or counts".into()),
        }
    }

    fn accepts(self, target: &str, id: &str, status: &str) -> bool {
        if self == Self::CeLab {
            return match id {
                "cheat-engine" => matches!(
                    status,
                    "detected" | "missing" | "probe_unavailable" | "check_failed"
                ),
                "ce-community" | "cescan" => matches!(
                    status,
                    "ready" | "check_failed" | "probe_unavailable" | "permission_required"
                ),
                _ => false,
            };
        }
        if CE_IDS.contains(&id) {
            return target != "research" && status == "license_review_required";
        }
        let expected = (target != "research" && WINDOWS_IDS.contains(&id))
            || (target != "windows" && RESEARCH_IDS.contains(&id));
        expected
            && matches!(
                status,
                "ready"
                    | "detected"
                    | "missing"
                    | "probe_unavailable"
                    | "check_failed"
                    | "permission_required"
            )
    }
}

// Standard reports omit counts. An explicit null is not a valid counter array.
fn parse_counts<'de, D: serde::Deserializer<'de>>(
    value: D,
) -> std::result::Result<Option<[u8; 4]>, D::Error> {
    <[u8; 4]>::deserialize(value).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Report {
    schema_version: u32,
    run_id: String,
    captured_at: String,
    studio_version: String,
    target: String,
    results: Vec<Check>,
    #[serde(default, deserialize_with = "parse_counts")]
    counts: Option<[u8; 4]>,
    #[serde(rename = "durationMs")]
    _duration_ms: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Check {
    id: String,
    status: String,
    summary: String,
    details: String,
}

pub(super) fn allowed(actor: &str) -> bool {
    matches!(actor, "studio" | "codex" | "deepseek")
}

pub(super) fn tool() -> Tool {
    let schema = json!({"type":"object","properties":{},"additionalProperties":false});
    Tool::new(
        NAME,
        "Read saved Studio diagnostics. Optional ceLab contains separate local lab statuses and counters, independent of license review. Read-only.",
        schema.as_object().expect("fixed object schema").clone(),
    )
    .with_annotations(
        ToolAnnotations::new()
            .read_only(true)
            .destructive(false)
            .open_world(false),
    )
}

fn run_key(name: &str) -> Option<(u64, u32)> {
    let id = name.strip_prefix("diag-")?.strip_suffix(".json")?;
    let (stamp, pid) = id.split_once('-')?;
    if stamp.len() != 19
        || stamp.starts_with('0')
        || pid.starts_with('0')
        || !stamp.bytes().chain(pid.bytes()).all(|c| c.is_ascii_digit())
    {
        return None;
    }
    Some((stamp.parse().ok()?, pid.parse().ok()?))
}

fn project(bytes: &[u8], name: &str, kind: ReportKind) -> Result<Value> {
    let report: Report = serde_json::from_slice(bytes)?;
    if report.schema_version != 1
        || report.studio_version != env!("CARGO_PKG_VERSION")
        || name.strip_suffix(".json") != Some(report.run_id.as_str())
        || !(report.captured_at.ends_with('Z') || report.captured_at.ends_with("+00:00"))
    {
        return Err("Invalid diagnostics header".into());
    }
    let captured: jiff::Timestamp = report.captured_at.parse()?;
    if !run_key(name).is_some_and(|(stamp, _)| i128::from(stamp) == captured.as_nanosecond()) {
        return Err("Unexpected diagnostics timestamp".into());
    }
    let expected_count = kind.expected_count(&report.target, report.counts)?;
    if report.results.len() != expected_count {
        return Err("Incomplete diagnostics report".into());
    }
    let mut ids = HashSet::new();
    let mut results = Vec::new();
    for check in &report.results {
        let id = check.id.as_str();
        if !kind.accepts(&report.target, id, &check.status)
            || !ids.insert(id)
            || check.summary.trim().is_empty()
            || check.summary.len() > 512
            || check.details.len() > 2048
            || check
                .summary
                .chars()
                .chain(check.details.chars())
                .any(char::is_control)
        {
            return Err("Invalid diagnostics check".into());
        }
        results.push(json!({"id":id,"status":check.status}));
    }
    if kind == ReportKind::CeLab {
        return Ok(
            json!({"capturedAt":captured.to_string(),"results":results,"counts":report.counts}),
        );
    }
    Ok(json!({
        "capturedAt": captured.to_string(),
        "studioVersion":report.studio_version,
        "target":report.target,
        "results":results
    }))
}

fn latest_for(pilot_dir: &Path, kind: ReportKind) -> Result<Option<Value>> {
    let mut dir = pilot_dir
        .parent()
        .ok_or("Missing local app data")?
        .to_path_buf();
    for component in ["AgentOS-Discovery-Lab", "diagnostics-027", kind.directory()] {
        dir.push(component);
        match fs::symlink_metadata(&dir) {
            Ok(meta)
                if meta.is_dir() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
            _ => return Err("Invalid reports directory".into()),
        }
    }
    let mut newest = None;
    for entry in fs::read_dir(&dir)? {
        let Ok(name) = entry?.file_name().into_string() else {
            continue;
        };
        if let Some(key) = run_key(&name)
            && newest.as_ref().is_none_or(|(best, _)| key > *best)
        {
            newest = Some((key, name));
        }
    }
    let Some((_, name)) = newest else {
        return Ok(None);
    };
    // Never follow a final-component link, even if the file was swapped after enumeration.
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir.join(&name))?;
    let meta = file.metadata()?;
    if !meta.is_file()
        || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || meta.len() > MAX_BYTES
    {
        return Err("Invalid diagnostics file".into());
    }
    let mut data = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MAX_BYTES {
        return Err("Oversized diagnostics file".into());
    }
    project(&data, &name, kind).map(Some)
}

fn latest(pilot_dir: &Path) -> Result<Option<Value>> {
    let ordinary = latest_for(pilot_dir, ReportKind::Standard)?;
    let lab = latest_for(pilot_dir, ReportKind::CeLab);
    // A user can visit the lab first. Never imply an ordinary self-test ran.
    let Some(mut summary) = ordinary else {
        return Ok(lab?.map(|lab| {
            json!({
                "target":"ce", "results":[], "studioVersion":env!("CARGO_PKG_VERSION"),
                "capturedAt":lab["capturedAt"], "ceLab":lab
            })
        }));
    };
    // The optional lab result has its own provenance and cannot alter the license rows.
    if let Ok(Some(lab)) = lab {
        summary["ceLab"] = lab;
    }
    Ok(Some(summary))
}

pub(super) fn call(
    pilot_dir: &Path,
    actor: &str,
    req: CallToolRequestParams,
) -> std::result::Result<CallToolResult, ErrorData> {
    if !allowed(actor) {
        return Err(ErrorData::invalid_request(
            "Diagnostics access denied",
            None,
        ));
    }
    if req.arguments.is_some_and(|args| !args.is_empty())
        || req.input_responses.is_some()
        || req.request_state.is_some()
    {
        return Err(ErrorData::invalid_params(
            "Diagnostics takes no arguments",
            None,
        ));
    }
    Ok(match latest(pilot_dir) {
        Ok(Some(summary)) => CallToolResult::structured(json!({"ok":true,"result":summary})),
        Ok(None) => {
            CallToolResult::structured_error(json!({"ok":false,"code":"NO_DIAGNOSTICS_REPORT"}))
        }
        Err(_) => CallToolResult::structured_error(
            json!({"ok":false,"code":"DIAGNOSTICS_REPORT_UNAVAILABLE"}),
        ),
    })
}

#[cfg(test)]
mod tests;
