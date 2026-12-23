use rusqlite::{Connection, OpenFlags, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    error::Error,
    fs::{self, File, OpenOptions, Permissions},
    io::{self, Read, Write},
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const ROOT: &str = "/opt/agentos";
const LIMIT: u64 = 32 * 1024 * 1024;

fn nonce() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

fn persist(path: &Path, data: &[u8], mode: u32) -> Result<()> {
    let parent = path.parent().ok_or("missing directory")?;
    let tmp = parent.join(format!(".stage-{}-{}", std::process::id(), nonce()));
    let mut file = OpenOptions::new().create_new(true).write(true).open(&tmp)?;
    let result = (|| -> Result<()> {
        file.write_all(data)?;
        file.set_permissions(Permissions::from_mode(mode))?;
        file.sync_all()?;
        fs::rename(&tmp, path)?;
        File::open(parent)?.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

fn switch(root: &Path, version: &str) -> Result<()> {
    let link = root.join(format!(".current-{}-{}", std::process::id(), nonce()));
    symlink(Path::new("releases").join(version), &link)?;
    fs::rename(link, root.join("current"))?;
    File::open(root)?.sync_all()?;
    Ok(())
}

fn health(bin: &Path, version: &str) -> Result<()> {
    // runuser sets the target user's group list; timeout bounds a broken candidate.
    let out = Command::new("/usr/bin/timeout")
        .args(["15", "/usr/sbin/runuser", "-u", "agentos", "--"])
        .arg(bin)
        .arg("--health")
        .current_dir("/")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .output()?;
    let msg: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let h = &msg["result"];
    if !out.status.success()
        || msg["ok"] != true
        || h["product"] != "AgentOS Core"
        || h["version"] != version
        || h["schema_version"] != 1
        || h["journal"] != "ok"
        || h["uid"].as_u64().unwrap_or_default() == 0
    {
        return Err("incompatible release or unhealthy journal".into());
    }
    Ok(())
}

fn snapshot() -> Result<()> {
    let path = format!("/var/backups/agentos/journal-{}.sqlite3", nonce());
    let db = Connection::open_with_flags(
        "/var/lib/agentos/journal.sqlite3",
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    db.execute("VACUUM INTO ?1", params![path])?;
    File::open(&path)?.sync_all()?;
    File::open("/var/backups/agentos")?.sync_all()?;
    Ok(())
}

fn valid_version(s: &str) -> bool {
    let parts: Vec<_> = s.split('.').collect();
    s.len() < 48
        && parts.len() == 3
        && parts
            .iter()
            .all(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
}

fn digest_sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn stage(root: &Path, target: &str, digest: &str) -> Result<()> {
    if !valid_version(target)
        || digest.len() != 64
        || !digest.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("invalid release identifier".into());
    }
    let mut bytes = Vec::new();
    io::stdin().take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() as u64 > LIMIT || digest_sha256(&bytes) != digest {
        return Err("staged payload digest mismatch".into());
    }
    let dest = root.join("releases").join(target);
    fs::create_dir_all(&dest)?;
    fs::set_permissions(&dest, Permissions::from_mode(0o755))?;
    let binary = dest.join("agentos-core");
    if binary.exists() {
        if digest_sha256(&fs::read(&binary)?) != digest {
            return Err("release version already has different contents".into());
        }
    } else {
        let candidate = dest.join(format!(".candidate-{}", nonce()));
        persist(&candidate, &bytes, 0o755)?;
        if let Err(e) = health(&candidate, target) {
            fs::remove_file(candidate)?;
            return Err(e);
        }
        fs::rename(candidate, binary)?;
        File::open(&dest)?.sync_all()?;
        File::open(dest.parent().unwrap())?.sync_all()?;
    }
    Ok(())
}

fn main() -> Result<()> {
    if unsafe { libc::geteuid() } != 0 {
        return Err("managed release requires root".into());
    }
    unsafe {
        libc::umask(0o077);
    }
    let root = Path::new(ROOT);
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("release.lock"))?;
    lock.lock()?;
    let statefile = root.join("transaction.json");
    let current = || -> Result<String> {
        Ok(root
            .join("current")
            .canonicalize()?
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("invalid release path")?
            .to_owned())
    };
    let mut state: Value = if statefile.exists() {
        serde_json::from_slice(&fs::read(&statefile)?)?
    } else {
        json!({"active":current()?,"previous":null})
    };
    let active = state["active"]
        .as_str()
        .filter(|v| valid_version(v))
        .ok_or("invalid active release")?
        .to_string();
    if state.get("pending").is_some() {
        switch(root, &active)?;
        state
            .as_object_mut()
            .ok_or("invalid state")?
            .remove("pending");
        persist(&statefile, &serde_json::to_vec(&state)?, 0o600)?;
    }
    if current()? != active {
        return Err("release pointer disagrees with state".into());
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let target = match args.as_slice() {
        [cmd] if cmd == "rollback" => state["previous"]
            .as_str()
            .filter(|s| valid_version(s))
            .ok_or("no previous release")?
            .to_string(),
        [cmd, v, digest] if cmd == "update" => {
            stage(root, v, digest)?;
            v.clone()
        }
        _ => return Err("unsupported release operation".into()),
    };
    let binary = |v: &str| -> PathBuf { root.join("releases").join(v).join("agentos-core") };
    health(&binary(&target), &target)?;
    if active == target {
        return Ok(());
    }
    snapshot()?;
    let mut pending = state.clone();
    pending["pending"] = json!(target);
    persist(&statefile, &serde_json::to_vec(&pending)?, 0o600)?;
    switch(root, &target)?;
    if let Err(e) = health(&root.join("current/agentos-core"), &target) {
        switch(root, &active)?;
        persist(&statefile, &serde_json::to_vec(&state)?, 0o600)?;
        return Err(e);
    }
    persist(
        &statefile,
        &serde_json::to_vec(&json!({"active":target,"previous":active}))?,
        0o600,
    )
}
