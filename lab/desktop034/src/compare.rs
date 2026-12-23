//! Compare one already-selected window with the pinned Windows release.
//! 1.4.1 lacks a read-only MCP server. Only its fixed snapshot subcommand is used.
use super::native::Target;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::os::windows::{fs::OpenOptionsExt, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const PIN: &str = "48a53a92809ea506985ae67d3961327474670964899307e0657ca65ae811192c";
const FAILED: &str = "sidecar_failed";
const HASH: &str = "sidecar_hash";
const OUTPUT_LIMIT: u64 = 8 * 1024 * 1024;

pub(super) fn compare(t: &Target) -> Result<Value, String> {
    t.check()?;
    let own = std::env::current_exe().map_err(|_| FAILED)?;
    let dir = own.parent().ok_or(FAILED)?.join("desktop");
    let exe = dir.join("agent-desktop.exe");
    // Keep the file open without write/delete sharing through process creation.
    let _pin = verify(&exe)?;
    let tmp = Scratch::create()?;
    let result = snapshot(t, &exe, &tmp.0);
    tmp.clear()?;
    t.check()?;
    result
}

fn verify(path: &Path) -> Result<File, &'static str> {
    let missing = "sidecar_missing";
    for part in [path.parent().ok_or(FAILED)?, path] {
        let info = fs::symlink_metadata(part).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                missing
            } else {
                FAILED
            }
        })?;
        use std::os::windows::fs::MetadataExt;
        if info.file_attributes() & 0x400 != 0 {
            return Err(HASH);
        } // reparse point
    }
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(path)
        .map_err(|_| FAILED)?;
    let meta = file.metadata().map_err(|_| FAILED)?;
    if !meta.is_file() || meta.len() != 4_483_584 {
        return Err(HASH);
    }
    let mut hash = Sha256::new();
    let mut buf = [0; 16384];
    loop {
        let n = file.read(&mut buf).map_err(|_| FAILED)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    let actual: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if actual != PIN {
        return Err(HASH);
    }
    Ok(file)
}

// Even read-only snapshots write an on-disk refmap containing field values.
// Create a fresh non-shared namespace, never clean any existing state directory.
struct Scratch(PathBuf);
impl Scratch {
    fn create() -> Result<Self, &'static str> {
        let root = std::env::temp_dir();
        if !root.is_absolute() {
            return Err(FAILED);
        }
        let mut nonce = [0u8; 16];
        getrandom::fill(&mut nonce).map_err(|_| FAILED)?;
        let id = u128::from_le_bytes(nonce);
        let path = root.join(format!("aos-compare-{id:032x}"));
        fs::create_dir(&path).map_err(|_| FAILED)?;
        Ok(Self(path))
    }
    fn clear(mut self) -> Result<(), &'static str> {
        for _ in 0..4 {
            if fs::remove_dir_all(&self.0).is_ok() {
                self.0.clear();
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(35));
        }
        Err(FAILED)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

fn snapshot(t: &Target, exe: &Path, dir: &Path) -> Result<Value, String> {
    let window = format!("w-{}", t.hwnd);
    let mut command = Command::new(exe);
    command
        .current_dir(dir)
        .env_clear()
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for name in ["SystemRoot", "WINDIR", "SystemDrive"] {
        if let Some(v) = std::env::var_os(name) {
            command.env(name, v);
        }
    }
    for name in [
        "HOME",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "TEMP",
        "TMP",
    ] {
        command.env(name, dir);
    }
    command
        .env("AGENT_DESKTOP_HOME", dir.join("state"))
        .arg("snapshot")
        .arg(format!("--app={}", t.app))
        .arg(format!("--window-id={window}"))
        .args(["--timeout-ms", "3000", "-i"]);
    t.check()?;
    let mut child = command.spawn().map_err(|_| FAILED)?;
    let start = Instant::now();
    let deadline = Duration::from_secs(6);
    let result = (|| {
        let output = child.stdout.take().ok_or(FAILED)?;
        // Drain while waiting. A large tree must not stall a full stdout pipe.
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        std::thread::Builder::new()
            .spawn(move || {
                let mut bytes = Vec::new();
                if output
                    .take(OUTPUT_LIMIT + 1)
                    .read_to_end(&mut bytes)
                    .is_ok()
                    && bytes.len() as u64 <= OUTPUT_LIMIT
                {
                    let _ = tx.send(bytes);
                }
            })
            .map_err(|_| FAILED)?;
        loop {
            if let Some(status) = child.try_wait().map_err(|_| FAILED)? {
                if !status.success() {
                    return Err(FAILED);
                }
                break;
            }
            if start.elapsed() >= deadline {
                return Err(FAILED);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let bytes = rx
            .recv_timeout(deadline.saturating_sub(start.elapsed()))
            .map_err(|_| FAILED)?;
        summarize(&bytes, &t.app, &window)
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result.map_err(String::from)
}

fn summarize(bytes: &[u8], app: &str, window: &str) -> Result<Value, &'static str> {
    let v: Value = serde_json::from_slice(bytes).map_err(|_| FAILED)?;
    let d = &v["data"];
    if v["ok"] != true
        || v["command"] != "snapshot"
        || d["window"]["id"] != window
        || !d["app"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(app))
    {
        return Err(FAILED);
    }
    let complete = d["complete"].as_bool().ok_or(FAILED)?;
    let count = d["ref_count"].as_u64().ok_or(FAILED)?;
    let mut roles = BTreeMap::<&str, u64>::new();
    let mut stack = vec![&d["tree"]];
    while let Some(node) = stack.pop() {
        if !node.is_object() {
            return Err(FAILED);
        }
        if node["ref_id"].is_string() {
            let role = node["role"]
                .as_str()
                .filter(|r| {
                    matches!(
                        *r,
                        "button"
                            | "checkbox"
                            | "combobox"
                            | "group"
                            | "link"
                            | "list"
                            | "listitem"
                            | "menu"
                            | "menuitem"
                            | "radio"
                            | "radiobutton"
                            | "slider"
                            | "switch"
                            | "tab"
                            | "tabitem"
                            | "textfield"
                            | "treeitem"
                            | "window"
                    )
                })
                .unwrap_or("other");
            *roles.entry(role).or_default() += 1;
        }
        if let Some(children) = node.get("children") {
            stack.extend(children.as_array().ok_or(FAILED)?);
        }
    }
    if roles.values().sum::<u64>() != count {
        return Err(FAILED);
    }
    Ok(json!({"version":"1.4.1","complete":complete,"controls":count,"roles":roles}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_app_content_or_unknown_roles_escape() {
        let raw=br#"{"command":"snapshot","ok":true,"data":{"app":"Demo.exe","window":{"id":"w-7","title":"private"},"ref_count":2,"complete":false,"tree":{"children":[{"name":"private","role":"button","ref_id":"one"},{"role":"private","ref_id":"two","value":"private"}]}}}"#;
        assert_eq!(
            summarize(raw, "demo.exe", "w-7").unwrap(),
            json!({"version":"1.4.1","complete":false,"controls":2,"roles":{"button":1,"other":1}})
        );
        assert!(summarize(raw, "other.exe", "w-7").is_err());
        assert!(summarize(raw, "Demo.exe", "w-8").is_err());
        assert!(summarize(&raw[..48], "Demo.exe", "w-7").is_err());
    }
}
