//! Reproduce the bundled synthetic Gitea lab in a fresh, private working tree.
//! Only the fixed, packaged workflow receives local execution rights. The
//! OpenAPI importer and its MCP cannot choose the code or the target server.
use crate::{
    local_exec::{nonce, run, storage},
    release_bundle::{Manifest, hash, plain},
};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
};

const NODE: &str = r"C:\Program Files\nodejs\node.exe";
const GIT_DIR: &str = r"C:\Program Files\Git\cmd";
const GITEA_SHA: &str = "d9ed1fc48ec33a8cb97d7fed3882b4e159efc3fcae3a77d0d240e250d5bf6e21";
const URL: &str = "https://dl.gitea.com/gitea/1.27.3/gitea-1.27.3-windows-4.0-amd64.exe";
const PREFIX: &str = "labs/trial/";
const WRITE_ERROR: &str = "无法创建隔离实验文件，请检查本地空间和目录写入权限。";
const BUNDLE_ERROR: &str = "Gitea 实验文件不完整或校验失败，请重新解压完整安装包。";
const GITEA_ERROR: &str = "Gitea 1.27.3 文件校验失败，请检查本地工具缓存。";
const VERIFY_ERROR: &str = "本次实验记录或 SQLite 复核未通过，结果仍未知，未自动重试。";
const REQUIRED: &[&str] = &[
    "bin/agentos-discover.exe",
    "bin/agentos-action-mcp.exe",
    "src/discovery.rs",
    "src/discover.rs",
    "src/gateway.rs",
    "run.mjs",
    "instance.mjs",
    "verify.mjs",
    "pairs.mjs",
    "audit.mjs",
    "challenge.mjs",
];

fn create_dir(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|_| WRITE_ERROR)?;
    plain(path).map_err(|_| WRITE_ERROR.to_string())
}

fn copy_trial(root: &Path, work: &Path) -> Result<(), String> {
    let manifest = Manifest::load(root)?;
    if REQUIRED
        .iter()
        .any(|rel| !manifest.0.contains_key(&format!("{PREFIX}{rel}")))
    {
        return Err(BUNDLE_ERROR.into());
    }
    for name in manifest.0.keys().filter(|p| p.starts_with(PREFIX)) {
        let rel = &name[PREFIX.len()..];
        // Never carry over evidence, an app.ini, or a server from an earlier trial.
        if !REQUIRED.contains(&rel) && !matches!(rel, "repeat.ps1" | "audit.test.mjs") {
            return Err(BUNDLE_ERROR.into());
        }
        manifest.verify_file(root, name)?;
        let dest = work.join(rel);
        create_dir(dest.parent().ok_or(WRITE_ERROR)?)?;
        fs::copy(root.join(name), &dest).map_err(|_| WRITE_ERROR)?;
        if hash(&dest)? != manifest.0[name] {
            return Err(BUNDLE_ERROR.into());
        }
    }
    Ok(())
}

fn system_dir() -> Result<PathBuf, String> {
    env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("System32"))
        .ok_or_else(|| "无法定位 Windows 系统目录。".into())
}

fn verify_gitea(path: &Path) -> Result<(), String> {
    plain(path).map_err(|_| GITEA_ERROR)?;
    if !path.is_file() || hash(path).map_err(|_| GITEA_ERROR)? != GITEA_SHA {
        return Err(GITEA_ERROR.into());
    }
    Ok(())
}

fn server(cache: &Path, work: &Path) -> Result<PathBuf, String> {
    create_dir(cache)?;
    let saved = cache.join("gitea.exe");
    match fs::symlink_metadata(&saved) {
        Ok(_) => verify_gitea(&saved)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let temp = cache.join(format!("gitea-{}.part", nonce()?));
            let mut curl = Command::new(system_dir()?.join("curl.exe"));
            curl.current_dir(work)
                .args([
                    "-q",
                    "--fail",
                    "--silent",
                    "--location",
                    "--max-redirs",
                    "4",
                    "--proto",
                    "=https",
                    "--proto-redir",
                    "=https",
                    "--no-ssl-auto-client-cert",
                    "--connect-timeout",
                    "15",
                    "--max-time",
                    "300",
                    "--max-filesize",
                    "314572800",
                    "--output",
                ])
                .arg(&temp)
                .args(["--url", URL]);
            // Publish a verified file atomically without replacing an existing cache.
            let result = (|| -> Result<(), String> {
                run(
                    &mut curl,
                    vec![],
                    315,
                    "无法下载 Gitea 1.27.3，请检查网络和证书。",
                )?;
                verify_gitea(&temp)?;
                fs::hard_link(&temp, &saved).map_err(|_| WRITE_ERROR)?;
                Ok(())
            })();
            let _ = fs::remove_file(&temp);
            result?;
        }
        Err(_) => return Err(GITEA_ERROR.into()),
    }
    let exe = work.join("runtime/gitea.exe");
    fs::copy(&saved, &exe).map_err(|_| WRITE_ERROR)?;
    verify_gitea(&exe)?;
    Ok(exe)
}

// Start Node with an allowlist. In particular, don't inherit NODE_OPTIONS,
// NODE_PATH, Git config, API credentials, or proxy variables from the desktop.
fn node(work: &Path) -> Result<Command, String> {
    let mut command = Command::new(NODE);
    command.env_clear().current_dir(work);
    for key in [
        "SystemRoot",
        "WINDIR",
        "SystemDrive",
        "ComSpec",
        "PATHEXT",
        "ProgramFiles",
        "ProgramW6432",
        "NUMBER_OF_PROCESSORS",
    ] {
        if let Some(value) = env::var_os(key) {
            command.env(key, value);
        }
    }
    let search = env::join_paths([
        PathBuf::from(GIT_DIR),
        PathBuf::from(r"C:\Program Files\nodejs"),
        system_dir()?,
    ])
    .map_err(|_| "无法设置隔离实验的程序目录。")?;
    command
        .env("PATH", search)
        .env("TEMP", work.join("tmp"))
        .env("TMP", work.join("tmp"))
        .env("HOME", work.join("home"))
        .env("USERPROFILE", work.join("home"))
        .env("APPDATA", work.join("home"))
        .env("LOCALAPPDATA", work.join("home"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .arg("--no-warnings");
    Ok(command)
}

fn run_id(summary: &Value) -> Result<&str, String> {
    let id = summary["run"]
        .as_str()
        .filter(|s| {
            s.len() == 32
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
        .ok_or(VERIFY_ERROR)?;
    if summary["passed"] != true
        || summary["mandatoryPreview"] != true
        || summary["autoWriteRetries"] != 0
        || summary["baselineRows"] != 1
        || summary["mcpRows"] != 2
        || summary["finalRows"] != 3
        || summary["unresolved"] != 1
        || summary["unknownFaults"] != 2
        || summary["mcpCalls"] != 22
    {
        return Err(VERIFY_ERROR.into());
    }
    Ok(id)
}

fn report(id: &str, verified: &Value) -> Result<String, String> {
    let proof = &verified["run"];
    if verified["ok"] != true
        || verified["mode"] != "local-trial-replay"
        || proof["id"] != id
        || proof["dbRechecked"] != true
        || proof["strict"] != true
        || proof["calls"] != 22
        || proof["blindChecks"] != 7
        || proof["controls"] != 20
        || proof["unknownRetained"] != 1
        || proof["upstream"]
            != json!({"ok":true,"count":4,"created":3,"forbidden":1,"undelivered":1})
    {
        return Err(VERIFY_ERROR.into());
    }
    Ok(format!(
        "Gitea 1.27.3 隔离实验通过。运行 ID {id}。已完成 7 项发现检查和 22 次 MCP 调用。服务已停止，SQLite 只读复查确认 3 条合成工单，其中 API 基线 1 条、MCP 新建 2 条。预检拒绝和服务端 403 拒绝均符合预期，20 个反例均被识别。回执丢失后核实 1 条，另 1 条未查到记录，仍为 UNKNOWN。重复提交已拦截，未自动重试写入。"
    ))
}

fn execute(work: &Path) -> Result<String, String> {
    let stamp = work.join("evidence/freeze.json");
    let frozen = json!({"utc":chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true),
        "source":hash(&work.join("src/discovery.rs"))?,"wrapper":hash(&work.join("src/discover.rs"))?,
        "discover":hash(&work.join("bin/agentos-discover.exe"))?,"gitea":GITEA_SHA,"intent":"create issue"});
    {
        let mut file = fs::File::create_new(&stamp).map_err(|_| WRITE_ERROR)?;
        file.write_all(frozen.to_string().as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|_| WRITE_ERROR)?;
    }
    let data = run(
        node(work)?.arg("run.mjs"),
        vec![],
        600,
        "隔离实验未完成，请检查 Node.js 24、Git、回环连接及本地空间。未自动重试写入。",
    )?;
    let last = data
        .split(|b| *b == b'\n')
        .rev()
        .find(|s| !s.trim_ascii().is_empty())
        .ok_or(VERIFY_ERROR)?;
    let summary: Value = serde_json::from_slice(last).map_err(|_| VERIFY_ERROR)?;
    let id = run_id(&summary)?;
    let evidence = work.join("evidence").join(id);
    plain(&evidence).map_err(|_| VERIFY_ERROR)?;
    fs::rename(stamp, evidence.join("freeze.json")).map_err(|_| WRITE_ERROR)?;
    let check = run(
        node(work)?.args(["verify.mjs", id, "--local-db"]),
        vec![],
        150,
        VERIFY_ERROR,
    )?;
    let verified: Value = serde_json::from_slice(&check).map_err(|_| VERIFY_ERROR)?;
    report(id, &verified)
}

pub fn trial(root: &Path) -> Result<String, String> {
    static BUSY: Mutex<()> = Mutex::new(());
    let _guard = BUSY
        .try_lock()
        .map_err(|_| "已有 Gitea 隔离实验正在运行。")?;
    if !Path::new(GIT_DIR).join("git.exe").is_file() {
        return Err("请先在 C:\\Program Files\\Git 安装 Windows 版 Git。".into());
    }
    let store = storage()?;
    let trials = store.join("trials");
    create_dir(&trials)?;
    let work = trials.join(nonce()?);
    fs::create_dir(&work).map_err(|_| WRITE_ERROR)?;
    copy_trial(root, &work)?;
    for dir in ["home", "tmp", "runtime", "evidence"] {
        create_dir(&work.join(dir))?;
    }
    let version = run(
        node(&work)?.arg("--version"),
        vec![],
        10,
        "需要标准安装目录中的 Node.js 24。",
    )?;
    if !version.starts_with(b"v24.") {
        return Err("请使用标准安装目录中的 Node.js 24。".into());
    }
    let exe = server(&store.join("tools"), &work)?;
    let result = execute(&work);
    // Keep the ledger, database, and frozen trial. The large executable can be
    // restored from the digest-checked cache, so avoid accumulating extra copies.
    let _ = fs::remove_file(exe);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_unverified_or_mismatched_runs() {
        let id = "ca09a7e36a714a61b701bd37286088cd";
        let mut summary = json!({"passed":true,"run":id,"mandatoryPreview":true,"autoWriteRetries":0,
            "mcpCalls":22,"baselineRows":1,"mcpRows":2,"finalRows":3,"unresolved":1,"unknownFaults":2});
        assert_eq!(run_id(&summary).unwrap(), id);
        summary["run"] = "../escape".into();
        assert!(run_id(&summary).is_err());
        let mut proof = json!({"ok":true,"mode":"local-trial-replay","run":{"id":id,"strict":true,
            "dbRechecked":true,"calls":22,"blindChecks":7,"controls":20,"unknownRetained":1,
            "upstream":{"ok":true,"count":4,"created":3,"forbidden":1,"undelivered":1}}});
        assert!(report(id, &proof).unwrap().contains("UNKNOWN"));
        assert!(report("other", &proof).is_err());
        proof["run"]["dbRechecked"] = false.into();
        assert!(report(id, &proof).is_err());
    }
}
