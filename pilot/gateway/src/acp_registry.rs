use crate::{Result, atomic};
use agentos_acp_generator::{bundle, production, review};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    path::{Path, PathBuf},
};

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Registry {
    active: Option<String>,
    previous: Option<String>,
}

fn base(root: &Path) -> PathBuf {
    root.join("qualified-acp")
}

fn trusted(base: &Path) -> PathBuf {
    base.join("out-of-band-public.hex")
}

fn pointer(base: &Path) -> PathBuf {
    base.join("registry.json")
}

fn read_state(base: &Path) -> Result<Registry> {
    let data = match fs::read(pointer(base)) {
        Ok(data) => data,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Registry::default());
        }
        Err(error) => return Err(error.into()),
    };
    if data.len() > 2048 {
        return Err("ACP registry state is oversized".into());
    }
    Ok(serde_json::from_slice(&data)?)
}

fn package_path(base: &Path, digest: &str) -> Result<PathBuf> {
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("ACP registry contains an invalid package digest".into());
    }
    Ok(base.join("packages").join(digest))
}

fn verify(base: &Path, path: &Path) -> Result<(bundle::Files, production::Qualified)> {
    let package = bundle::read_tree(path)?;
    let key = review::load_verifying_key(&trusted(base))?;
    let qualified = production::verify(&package, &key)?;
    Ok((package, qualified))
}

fn lock(base: &Path) -> Result<fs::File> {
    fs::create_dir_all(base)?;
    let guard = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(base.join("registry.lock"))?;
    guard
        .try_lock()
        .map_err(|_| "An ACP activation change is already in progress")?;
    Ok(guard)
}

pub(super) fn trust(root: &Path, key: &Path) -> Result<Value> {
    let base = base(root);
    let _guard = lock(&base)?;
    let key = review::load_verifying_key(key)?;
    let encoded = hex::encode(key.as_bytes());
    bundle::write_new(&trusted(&base), encoded.as_bytes())?;
    Ok(json!({"scope":"ISOLATED_LAB","trustedKeySha256":bundle::hash(key.as_bytes())}))
}

pub(super) fn activate(root: &Path, package: &Path) -> Result<Value> {
    let base = base(root);
    let _guard = lock(&base)?;
    let (files, qualified) = verify(&base, package)?;
    crate::mall::adapter_path(&qualified.adapter_sha256)?;
    let package_hash = bundle::hash(&files["PACKAGE-SHA256SUMS"]);
    let destination = package_path(&base, &package_hash)?;
    fs::create_dir_all(base.join("packages"))?;
    if destination.exists() {
        let (stored, _) = verify(&base, &destination)?;
        if stored != files {
            return Err("Existing ACP package bytes conflict with its digest".into());
        }
    } else {
        let sequence = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let staging =
            destination.with_extension(format!("stage-{}-{sequence}", std::process::id()));
        bundle::write_tree(&staging, &files)?;
        fs::rename(staging, &destination)?;
    }
    let mut state = read_state(&base)?;
    if state.active.as_deref() != Some(package_hash.as_str()) {
        state.previous = state.active.take().or(state.previous);
        state.active = Some(package_hash);
        atomic(&pointer(&base), &bundle::json(&state)?)?;
    }
    Ok(json!({"state":"ACTIVE","qualified":qualified,"registry":state}))
}

pub(super) fn disable(root: &Path) -> Result<Value> {
    let base = base(root);
    let _guard = lock(&base)?;
    let mut state = read_state(&base)?;
    if let Some(active) = state.active.take() {
        state.previous = Some(active);
    }
    atomic(&pointer(&base), &bundle::json(&state)?)?;
    Ok(json!({"state":"DISABLED","registry":state}))
}

pub(super) fn rollback(root: &Path) -> Result<Value> {
    let base = base(root);
    let _guard = lock(&base)?;
    let mut state = read_state(&base)?;
    let prior = state
        .previous
        .as_ref()
        .ok_or("No previously approved ACP is available")?;
    let (files, qualified) = verify(&base, &package_path(&base, prior)?)?;
    crate::mall::adapter_path(&qualified.adapter_sha256)?;
    if bundle::hash(&files["PACKAGE-SHA256SUMS"]) != *prior {
        return Err("Stored ACP was replaced".into());
    }
    std::mem::swap(&mut state.active, &mut state.previous);
    atomic(&pointer(&base), &bundle::json(&state)?)?;
    Ok(json!({"state":"ACTIVE","qualified":qualified,"registry":state}))
}

pub(super) fn verified_runtime(root: &Path) -> Result<Option<(Vec<u8>, Value)>> {
    let base = base(root);
    let Some(active) = read_state(&base)?.active else {
        return Ok(None);
    };
    let (files, _) = verify(&base, &package_path(&base, &active)?)?;
    if bundle::hash(&files["PACKAGE-SHA256SUMS"]) != active {
        return Err("Installed ACP package fingerprint changed".into());
    }
    Ok(Some((
        files["runtime/manifest.json"].clone(),
        serde_json::from_slice(&files["runtime/tools.json"])?,
    )))
}
