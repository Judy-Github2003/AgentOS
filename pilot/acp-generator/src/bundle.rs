use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fs::{self, Metadata, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;
pub type Files = BTreeMap<String, Vec<u8>>;

pub const MANIFEST: &str = "SHA256SUMS";
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_TREE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_FILES: usize = 8_192;

pub fn error(message: impl Into<String>) -> Box<dyn Error> {
    io::Error::new(io::ErrorKind::InvalidData, message.into()).into()
}

pub fn hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn valid_component(component: &str) -> bool {
    let first = component
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    !component.is_empty()
        && component != "."
        && component != ".."
        && !component.starts_with(char::is_whitespace)
        && !component.ends_with(['.', ' '])
        && !component
            .chars()
            .any(|c| c.is_control() || "\\:*?\"<>|".contains(c))
        && !matches!(
            first.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !["COM", "LPT"].iter().any(|prefix| {
            first.strip_prefix(prefix).is_some_and(|suffix| {
                suffix.chars().count() == 1 && "0123456789¹²³".contains(suffix)
            })
        })
}

fn valid_path(name: &str) -> bool {
    name.len() <= 220 && name.split('/').all(valid_component)
}

#[cfg(windows)]
fn is_link(metadata: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_link(metadata: &Metadata) -> bool {
    metadata.file_type().is_symlink()
}

pub fn read_file(path: &Path, max: u64) -> Result<Vec<u8>> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || is_link(&metadata) || metadata.len() > max {
        return Err(error(format!(
            "Invalid file or file limit exceeded: {}",
            path.display()
        )));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(max + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(error(format!("File limit exceeded: {}", path.display())));
    }
    Ok(bytes)
}

pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    Ok(serde_json::from_slice(&read_file(path, 2 * 1024 * 1024)?)?)
}

fn scan(
    root: &Path,
    relative: &str,
    total: &mut u64,
    names: &mut BTreeSet<String>,
    files: &mut Files,
) -> Result<()> {
    for entry in fs::read_dir(root.join(relative))? {
        let entry = entry?;
        let leaf = entry
            .file_name()
            .into_string()
            .map_err(|_| error("All evidence paths must be UTF-8"))?;
        let name = if relative.is_empty() {
            leaf
        } else {
            format!("{relative}/{leaf}")
        };
        if !valid_path(&name) || !names.insert(name.to_lowercase()) {
            return Err(error(format!("Unsafe or case-equivalent path: {name}")));
        }
        let metadata = fs::symlink_metadata(entry.path())?;
        if is_link(&metadata) {
            return Err(error(format!(
                "Links and reparse points are not bundle entries: {name}"
            )));
        }
        if metadata.is_dir() {
            scan(root, &name, total, names, files)?;
        } else {
            let remaining = MAX_TREE_BYTES.saturating_sub(*total);
            let bytes = read_file(&entry.path(), MAX_FILE_BYTES.min(remaining))?;
            *total += bytes.len() as u64;
            files.insert(name, bytes);
        }
        if names.len() > MAX_FILES {
            return Err(error("Bundle entry limit exceeded"));
        }
    }
    Ok(())
}

pub fn read_tree(root: &Path) -> Result<Files> {
    let metadata = fs::symlink_metadata(root)?;
    if is_link(&metadata) || !metadata.is_dir() {
        return Err(error("Bundle input must be a physical directory"));
    }
    let mut files = Files::new();
    scan(root, "", &mut 0, &mut BTreeSet::new(), &mut files)?;
    Ok(files)
}

pub fn sums(files: &Files) -> Vec<u8> {
    files
        .iter()
        .map(|(name, bytes)| format!("{}  {name}\n", hash(bytes)))
        .collect::<String>()
        .into_bytes()
}

pub fn check_sums(files: &Files, manifest: &str) -> Result<()> {
    let bytes = files
        .get(manifest)
        .ok_or_else(|| error(format!("Missing {manifest}")))?;
    let listed = std::str::from_utf8(bytes)?;
    let mut names = BTreeSet::new();
    for line in listed.lines() {
        let (digest, name) = line
            .split_once("  ")
            .ok_or_else(|| error("A checksum line must be '<sha256>  <relative path>'"))?;
        if name == manifest || !valid_path(name) || !names.insert(name) {
            return Err(error(format!("Invalid or duplicate checksum path: {name}")));
        }
        let data = files
            .get(name)
            .ok_or_else(|| error(format!("Missing listed file: {name}")))?;
        if digest.len() != 64 || !hash(data).eq_ignore_ascii_case(digest) {
            return Err(error(format!("SHA-256 mismatch: {name}")));
        }
    }
    if names.is_empty() || names.len() + 1 != files.len() {
        return Err(error("The bundle contains unlisted files or no evidence"));
    }
    Ok(())
}

pub fn json<T: serde::Serialize + ?Sized>(value: &T) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    Ok(bytes)
}

pub fn write_new(path: &Path, data: &[u8]) -> Result<()> {
    let mut file = OpenOptions::new().create_new(true).write(true).open(path)?;
    file.write_all(data)?;
    file.sync_all()?;
    Ok(())
}

pub fn write_tree(root: &Path, files: &Files) -> Result<()> {
    // Creating a previously absent directory reserves the output name. A marker makes
    // interrupted writes detectable by read_tree/check_sums; neither can certify a partial output.
    fs::create_dir(root)?;
    let marker = root.join("INCOMPLETE");
    write_new(&marker, b"Bundle write in progress\n")?;
    for (relative, data) in files {
        let path = root.join(relative.split('/').collect::<PathBuf>());
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        write_new(&path, data)?;
    }
    fs::remove_file(marker)?;
    Ok(())
}

pub fn reject_nested_output(source: &Path, target: &Path) -> Result<()> {
    let parent = target
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if fs::canonicalize(parent)?.starts_with(fs::canonicalize(source)?) {
        return Err(error("Write outputs outside read-only bundle inputs"));
    }
    Ok(())
}
