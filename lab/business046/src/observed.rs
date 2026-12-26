//! Only the installed, checksum-verified observer can receive these arguments.
use super::{R, bytes, contract};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const OBSERVED: &str = "labs/observed/";
const SCRIPT: &str = "labs/observed/observed.cjs";
const PLAYWRIGHT: &str = "labs/observed/node_modules/playwright-core/package.json";

fn validate(args: &[String]) -> R<()> {
    let (cmd, tail) = args.split_first().ok_or("missing command")?;
    let tail = if cmd == "explore" && tail.last().is_some_and(|v| v == "--allow-create") {
        &tail[..tail.len() - 1]
    } else {
        tail
    };
    let required: &[&str] = match cmd.as_str() {
        "explore" => &["--url", "--kind", "--name", "--out"],
        "observe" => &["--url", "--out"],
        "compile" => &["--trace", "--recipe", "--out"],
        "discover" => &["--trace", "--out"],
        "serve" => &["--pack", "--digest"],
        _ => return Err("unsupported observed command".into()),
    };
    let mut seen = BTreeSet::new();
    let mut options = tail.chunks_exact(2);
    for pair in &mut options {
        let (key, value) = (pair[0].as_str(), pair[1].as_str());
        let optional = (cmd == "serve" && key == "--journal")
            || (cmd == "discover" && matches!(key, "--views" | "--recipe"));
        if !(optional || required.contains(&key))
            || !seen.insert(key)
            || value.trim().is_empty()
            || value.starts_with('-')
        {
            return Err("invalid observed argument".into());
        }
        if key == "--url" {
            contract::origin(value.strip_suffix('/').unwrap_or(value))?;
        }
        if (key == "--out" || (cmd == "discover" && key == "--recipe"))
            && fs::symlink_metadata(value).is_ok()
        {
            return Err("output exists, use a new file".into());
        }
    }
    if !options.remainder().is_empty() || required.iter().any(|k| !seen.contains(k)) {
        return Err("missing observed argument".into());
    }
    Ok(())
}

// Ask the OS for %ProgramFiles% so changing PATH or the process environment
// cannot redirect the interpreter to an executable supplied by the caller.
#[cfg(windows)]
fn node() -> R<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHGetFolderPathW(
            hwnd: usize,
            folder: i32,
            token: usize,
            flags: u32,
            path: *mut u16,
        ) -> i32;
    }
    const CSIDL_PROGRAM_FILES: i32 = 0x26;
    let mut buf = [0u16; 260];
    // SAFETY: the shell writes up to MAX_PATH UTF-16 units into this buffer.
    if unsafe { SHGetFolderPathW(0, CSIDL_PROGRAM_FILES, 0, 0, buf.as_mut_ptr()) } != 0 {
        return Err("cannot locate Program Files".into());
    }
    let len = buf
        .iter()
        .position(|&u| u == 0)
        .ok_or("invalid Program Files")?;
    Ok(PathBuf::from(OsString::from_wide(&buf[..len])).join("nodejs/node.exe"))
}

#[cfg(not(windows))]
fn node() -> R<PathBuf> {
    Ok(PathBuf::from("/usr/bin/node"))
}

fn plain(path: &Path) -> R<fs::Metadata> {
    let meta = fs::symlink_metadata(path).map_err(|_| "installation component unavailable")?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err("installation reparse point refused".into());
        }
    }
    if !meta.is_dir() && !meta.is_file() {
        return Err("installation link or special file refused".into());
    }
    Ok(meta)
}

fn check_parents(path: &Path) -> R<()> {
    if !path.is_absolute() {
        return Err("absolute installation path required".into());
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        {
            return Err("local installation required".into());
        }
    }
    let parents: Vec<_> = path.ancestors().skip(1).collect();
    for dir in parents.into_iter().rev() {
        if !plain(dir)?.is_dir() {
            return Err("invalid installation directory".into());
        }
    }
    Ok(())
}

fn file_hash(path: &Path) -> R<String> {
    let mut file = fs::File::open(path).map_err(|_| "cannot open installed file")?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        let n = file
            .read(&mut buffer)
            .map_err(|_| "cannot read installed file")?;
        if n == 0 {
            return Ok(super::hex(&hash.finalize()));
        }
        hash.update(&buffer[..n]);
    }
}

fn verified_script(root: &Path) -> R<PathBuf> {
    let script = root.join(SCRIPT);
    check_parents(&script)?;
    let sums = root.join("SHA256SUMS.txt");
    if !plain(&sums).is_ok_and(|info| info.is_file()) {
        return Err("missing or unsafe SHA256SUMS.txt".into());
    }
    let data = bytes(&sums)?;
    let manifest = std::str::from_utf8(&data).map_err(|_| "invalid installation manifest")?;
    let mut expected = BTreeMap::new();
    for line in manifest.trim_start_matches('\u{feff}').lines() {
        let Some((sha, path)) = line.split_once("  ") else {
            continue;
        };
        if path.starts_with(OBSERVED) && expected.insert(path, sha).is_some() {
            return Err("duplicate observation component".into());
        }
    }
    if !expected.contains_key(SCRIPT) || !expected.contains_key(PLAYWRIGHT) {
        return Err("incomplete observation manifest".into());
    }
    // Enumerate the real tree, never open a path taken from a manifest line.
    // Unexpected files can shadow a dependency during CommonJS resolution.
    let mut dirs = vec![root.join(OBSERVED)];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir).map_err(|_| "cannot list observation components")? {
            let path = entry
                .map_err(|_| "cannot read observation component")?
                .path();
            if plain(&path)?.is_dir() {
                dirs.push(path);
                continue;
            }
            let name = path
                .strip_prefix(root)
                .ok()
                .and_then(Path::to_str)
                .ok_or("invalid observation file name")?;
            #[cfg(windows)]
            let name = name.replace('\\', "/");
            let sha = expected
                .remove(&name[..])
                .ok_or("unlisted observation file")?;
            if !sha.eq_ignore_ascii_case(&file_hash(&path)?) {
                return Err("observation component digest mismatch".into());
            }
        }
    }
    if !expected.is_empty() {
        return Err("missing observation component".into());
    }
    Ok(script)
}

pub(super) fn run(args: &[String]) -> R<()> {
    validate(args)?;
    let exe = env::current_exe().map_err(|_| "cannot locate installation")?;
    let parent = exe.parent().ok_or("missing installation directory")?;
    let script = verified_script(parent)?;
    let script = if args[0] == "explore" {
        let explore = parent.join("labs/observed/explore.mjs");
        if !plain(&explore)?.is_file() {
            return Err("explorer unavailable".into());
        }
        explore
    } else if args[0] == "discover" {
        let graph = parent.join("labs/observed/graph.cjs");
        if !plain(&graph)?.is_file() {
            return Err("graph unavailable".into());
        }
        graph
    } else {
        script
    };
    let node = node()?;
    if check_parents(&node).is_err() || !plain(&node).is_ok_and(|info| info.is_file()) {
        return Err("system Node.js missing or unsafe".into());
    }
    let mut command = Command::new(node);
    // Inherit login variables without copying their values into argv or logs.
    // Remove Node loader, debugger and preload settings, including mixed case.
    for (key, _) in env::vars_os() {
        if key
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("NODE_")
        {
            command.env_remove(key);
        }
    }
    command.arg(script);
    if args[0] == "explore" {
        command.arg("--exe").arg(&exe).args(&args[1..]);
    } else {
        command.args(args);
    }
    let status = command
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .map_err(|_| "cannot start system Node.js")?;
    if !status.success() {
        return Err("observed command failed".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid(line: &str) -> bool {
        validate(
            &line
                .split_whitespace()
                .map(String::from)
                .collect::<Vec<_>>(),
        )
        .is_ok()
    }

    #[test]
    fn allowlisted_options_only() {
        assert!(valid(
            "explore --url http://127.0.0.1:8054/ --kind folder --name HH --out new-test --allow-create"
        ));
        assert!(!valid(
            "explore --url http://127.0.0.1:8054/ --kind folder --name HH --out new-test --exe other"
        ));
        assert!(valid("serve --pack pack --digest hash"));
        assert!(valid("serve --digest hash --journal ledger --pack pack"));
        assert!(valid(
            "compile --recipe fields --trace trace --out new-pack.json"
        ));
        for bad in [
            "serve --pack pack --digest hash --script other",
            "serve --digest hash --pack pack --pack second",
            "serve --pack pack --digest hash --journal",
            "compile --recipe fields --trace trace --out --require",
            "compile --recipe fields --out next",
            "compile --recipe fields --trace trace --out Cargo.toml",
            "compile --recipe fields --trace trace --out next --journal dir",
            "observe --url http://127.0.0.1:3000/ --out next --eval code",
            "eval --script other",
        ] {
            assert!(!valid(bad), "{bad}");
        }
    }

    #[test]
    fn observation_requires_a_canonical_loopback_root() {
        for url in ["http://127.0.0.1:1024/", "http://127.0.0.1:65535"] {
            assert!(valid(&format!("observe --url {url} --out next")));
        }
        for url in [
            "http://localhost:3000/",
            "http://127.0.0.1:1023/",
            "http://127.0.0.1:65536/",
            "http://127.0.0.1:03000/",
            "https://127.0.0.1:3000/",
            "http://127.0.0.1:3000//",
            "http://127.0.0.1:3000/extra",
            "http://127.0.0.1:3000/?x",
            "http://127.0.0.1:3000@other/",
        ] {
            assert!(!valid(&format!("observe --url {url} --out next")), "{url}");
        }
    }
}
