//! Keep the local mirror and connection credential private to the current Windows user.
//! A single atomic replacement commits a new connection or a complete sync.
use crate::{Result, State};
use std::{
    fs::{self, File},
    io::{Read, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};

const FILE: &str = "library.dpapi";
const MAX: u64 = 24 * 1024 * 1024;
const IO: &str = "无法访问本机技能缓存，请检查目录权限及磁盘空间。";
const BAD: &str = "本机技能库无法解密或已损坏，请断开后重新连接。";
pub fn directory() -> Result<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or(IO)?;
    Ok(local.join("AgentOS-Studio").join("notion-v1"))
}
fn plain(p: &Path) -> Result<bool> {
    match fs::symlink_metadata(p) {
        Ok(meta) if meta.file_attributes() & 0x400 == 0 => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        _ => Err(IO.into()),
    }
}
pub fn lock(root: &Path) -> Result<File> {
    plain(root)?;
    fs::create_dir_all(root).map_err(|_| IO)?;
    let path = root.join("writer.lock");
    plain(&path)?;
    let f = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|_| IO)?;
    f.try_lock()
        .map_err(|_| "已有一个窗口正在更新技能库，稍后再试。")?;
    Ok(f)
}
fn protect(src: &[u8], seal: bool) -> Result<Vec<u8>> {
    if src.is_empty() || src.len() as u64 > MAX {
        return Err(BAD.into());
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: src.len() as u32,
        pbData: src.as_ptr().cast_mut(),
    };
    let mut blob = CRYPT_INTEGER_BLOB::default();
    // SAFETY: both input and output are valid for this synchronous DPAPI call.
    // The returned memory belongs to DPAPI and must be released by LocalFree.
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut blob,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut blob,
            )
        };
        if ok == 0 || blob.pbData.is_null() {
            return Err(BAD.into());
        }
        let buf = std::slice::from_raw_parts_mut(blob.pbData, blob.cbData as usize);
        let bytes = buf.to_vec();
        if !seal {
            buf.fill(0)
        }
        LocalFree(blob.pbData.cast());
        Ok(bytes)
    }
}
pub fn credential(s: &str) -> Result<Vec<u8>> {
    protect(s.as_bytes(), true)
}
pub fn token(state: &State) -> Result<String> {
    if state.key.is_empty() {
        return Err("请先连接 Notion。".into());
    }
    String::from_utf8(protect(&state.key, false)?).map_err(|_| BAD.into())
}
pub fn load(root: &Path) -> Result<State> {
    let path = root.join(FILE);
    if !plain(root)? || !plain(&path)? {
        return Ok(State::default());
    }
    let mut buf = Vec::new();
    File::open(path)
        .map_err(|_| IO)?
        .take(MAX + 1)
        .read_to_end(&mut buf)
        .map_err(|_| IO)?;
    let plaintext = protect(&buf, false)?;
    let state: State = serde_json::from_slice(&plaintext).map_err(|_| BAD)?;
    if state.schema != 1 || state.key.is_empty() {
        return Err(BAD.into());
    }
    Ok(state)
}
pub fn save(root: &Path, state: &State) -> Result<()> {
    let bytes = serde_json::to_vec(state).map_err(|_| BAD)?;
    if bytes.len() as u64 > MAX - 65536 {
        return Err("技能库超过本地容量，请缩小 Notion 授权范围。".into());
    }
    let sealed = protect(&bytes, true)?;
    let target = root.join(FILE);
    plain(&target)?;
    let mut nonce = [0u8; 16];
    getrandom::fill(&mut nonce).map_err(|_| IO)?;
    let tmp = root.join(format!("{:032x}.tmp", u128::from_le_bytes(nonce)));
    let mut f = File::create_new(&tmp).map_err(|_| IO)?;
    let write = f.write_all(&sealed).and_then(|_| f.sync_all());
    drop(f);
    if write.and_then(|_| fs::rename(&tmp, target)).is_err() {
        let _ = fs::remove_file(tmp);
        return Err(IO.into());
    }
    Ok(())
}
pub fn clear(root: &Path) -> Result<()> {
    let file = root.join(FILE);
    if plain(&file)? {
        fs::remove_file(file).map_err(|_| IO)?
    }
    Ok(())
}
