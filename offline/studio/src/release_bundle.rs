//! Portable distribution. The authenticated GitHub digest pins the zip before extraction.
//! The per-file manifest is an integrity check, not a publisher signature.
use crate::local_exec::Result;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::{Read, Write},
    os::windows::fs::MetadataExt,
    path::Path,
};

const MAX_BYTES: u64 = 512 * 1024 * 1024;
const MANIFEST: &str = "SHA256SUMS.txt";
const BAD: &str = "版本包内容或校验清单不完整，请重新解压完整的官方安装包";
pub const EXE: &str = "AgentOS-Studio.exe";
pub fn hash(path: &Path) -> Result<String> {
    let mut file = File::open(path).map_err(|_| BAD)?;
    let mut digest = Sha256::new();
    let mut buf = [0; 65536];
    loop {
        let n = file.read(&mut buf).map_err(|_| BAD)?;
        if n == 0 {
            break;
        }
        digest.update(&buf[..n]);
    }
    Ok(hex(&digest.finalize()))
}
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn is_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|x| x.is_ascii_digit() || (b'a'..=b'f').contains(&x))
}
pub(crate) fn valid_path(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 512
        && !name
            .chars()
            .any(|x| x.is_control() || r#"\:<>*?"|"#.contains(x))
        && name.split('/').all(|part| {
            let base = part
                .split('.')
                .next()
                .unwrap_or("")
                .trim_end()
                .to_ascii_uppercase();
            !part.is_empty()
                && !part.ends_with(['.', ' '])
                && !part.starts_with(' ')
                && !matches!(
                    base.as_str(),
                    "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
                )
                && !((base.starts_with("COM") || base.starts_with("LPT"))
                    && base.chars().count() == 4
                    && base.ends_with([
                        '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', '¹', '²', '³',
                    ]))
        })
}
pub fn plain(path: &Path) -> Result<()> {
    let m = fs::symlink_metadata(path).map_err(|_| BAD)?;
    if m.file_attributes() & 0x400 != 0 {
        return Err(BAD.into());
    }
    Ok(())
}
fn check_path(root: &Path, name: &str) -> Result<()> {
    let mut path = root.to_path_buf();
    for component in name.split('/') {
        path.push(component);
        plain(&path)?;
    }
    if !path.is_file() {
        return Err(BAD.into());
    }
    Ok(())
}
pub struct Manifest(pub BTreeMap<String, String>);
impl Manifest {
    pub fn load(root: &Path) -> Result<Self> {
        plain(root)?;
        let f = root.join(MANIFEST);
        plain(&f)?;
        if fs::metadata(&f).map_err(|_| BAD)?.len() > 1_048_576 {
            return Err(BAD.into());
        }
        let content = fs::read_to_string(&f).map_err(|_| BAD)?;
        let mut map = BTreeMap::new();
        let mut seen = HashSet::new();
        for line in content.lines() {
            let (sha, name) = line.split_once("  ").ok_or(BAD)?;
            if !is_digest(sha)
                || !valid_path(name)
                || name.eq_ignore_ascii_case(MANIFEST)
                || !seen.insert(name.to_lowercase())
                || map.len() >= 4096
            {
                return Err(BAD.into());
            }
            map.insert(name.to_owned(), sha.to_owned());
        }
        if map.is_empty() {
            return Err(BAD.into());
        }
        Ok(Self(map))
    }
    pub fn verify_file(&self, root: &Path, name: &str) -> Result<()> {
        let expected = self.0.get(name).ok_or(BAD)?;
        check_path(root, name)?;
        if &hash(&root.join(name))? != expected {
            return Err(format!("文件校验未通过，请重新解压。受影响的文件为 {name}"));
        }
        Ok(())
    }
    pub fn verify(&self, root: &Path, version: &str) -> Result<()> {
        let parsed = crate::studio_update::version(version)?;
        if (parsed >= [0, 3, 0] && !self.0.contains_key("labs/notion/agentos-notion-mcp.exe"))
            || (parsed >= [0, 4, 6] && !self.0.contains_key(crate::business_pack::EXE))
            || (parsed >= [0, 5, 4]
                && (!self.0.contains_key("labs/observed/graph.cjs")
                    || !self.0.contains_key("labs/observed/explore.mjs")))
            || (parsed >= [0, 5, 0]
                && (!self.0.contains_key("labs/observed/observed.cjs")
                    || !self
                        .0
                        .contains_key("labs/observed/node_modules/playwright-core/package.json")))
        {
            return Err(BAD.into());
        }
        for name in [
            EXE,
            "VERSION",
            "WebView2Loader.dll",
            "agentos-pilotd.exe",
            "agentos.exe",
            "agentosd.exe",
            "labs/openapi/agentos-openapi-mcp.exe",
        ] {
            if !self.0.contains_key(name) {
                return Err(BAD.into());
            }
        }
        for name in self.0.keys() {
            self.verify_file(root, name)?;
        }
        if fs::read_to_string(root.join("VERSION"))
            .map_err(|_| BAD)?
            .trim()
            != version
        {
            return Err("安装包版本与发布版本不一致".into());
        }
        Ok(())
    }
}
pub fn verify(root: &Path, version: &str) -> Result<String> {
    Manifest::load(root)?.verify(root, version)?;
    hash(&root.join(MANIFEST))
}
pub fn extract(archive: &Path, root: &Path, version: &str) -> Result<String> {
    let mut zip = zip::ZipArchive::new(File::open(archive).map_err(|_| BAD)?).map_err(|_| BAD)?;
    if zip.len() > 4097 || zip.is_empty() {
        return Err(BAD.into());
    }
    fs::create_dir(root).map_err(|_| "解压目录必须是新目录")?;
    let mut remaining = MAX_BYTES;
    let mut seen = HashSet::new();
    let mut paths = HashSet::new();
    for idx in 0..zip.len() {
        let mut entry = zip.by_index(idx).map_err(|_| BAD)?;
        let name = entry.name().to_string();
        let kind = entry.unix_mode().unwrap_or(0) & 0o170000;
        if !entry.is_file()
            || !matches!(kind, 0 | 0o100000)
            || entry.enclosed_name().is_none()
            || !valid_path(&name)
            || !seen.insert(name.to_lowercase())
            || entry.size() > remaining
        {
            return Err(BAD.into());
        }
        let path = root.join(&name);
        fs::create_dir_all(path.parent().ok_or(BAD)?).map_err(|_| BAD)?;
        let mut target = File::create_new(path).map_err(|_| BAD)?;
        let size = entry.size();
        let n = std::io::copy(&mut entry.by_ref().take(size + 1), &mut target).map_err(|_| BAD)?;
        if n != size {
            return Err(BAD.into());
        }
        target.flush().map_err(|_| BAD)?;
        remaining -= n;
        paths.insert(name);
    }
    let manifest = Manifest::load(root)?;
    if paths.len() != manifest.0.len() + 1
        || !paths.contains(MANIFEST)
        || !manifest.0.keys().all(|path| paths.contains(path))
    {
        return Err(BAD.into());
    }
    manifest.verify(root, version)?;
    hash(&root.join(MANIFEST))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archive_paths() {
        for name in [
            "../x",
            "dir/..",
            "x:ads",
            "a/b.",
            "\\share",
            "C:\\x",
            "A//b",
            "Lpt1.txt",
            "com³.txt",
            "nUL",
            "/abs",
            "x|y",
            "a/ /b",
        ] {
            assert!(!valid_path(name), "{name}")
        }
        assert!(valid_path("labs/测试 1/start.cmd"));
    }
    #[test]
    fn edited_tool_is_rejected() {
        let root = std::env::temp_dir().join(crate::local_exec::nonce().unwrap());
        fs::create_dir(&root).unwrap();
        let path = root.join("a.exe");
        fs::write(&path, b"ok").unwrap();
        let sha = hash(&path).unwrap();
        fs::write(root.join(MANIFEST), format!("{sha}  a.exe\n")).unwrap();
        let m = Manifest::load(&root).unwrap();
        m.verify_file(&root, "a.exe").unwrap();
        fs::write(&path, b"no").unwrap();
        assert!(m.verify_file(&root, "a.exe").is_err());
        fs::write(root.join(MANIFEST), format!("{sha}  a.exe\n{sha}  A.EXE\n")).unwrap();
        assert!(Manifest::load(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
