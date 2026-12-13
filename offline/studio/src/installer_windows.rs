use super::{
    InstallItem, InstallReceipt, Unavailable, create_new, managed_root, message,
    process::{CommandLog, execute, logged, system_tool},
    timestamp, unique_id, valid_sha256, valid_version,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    env, fs,
    io::{self, Read},
    os::windows::fs::MetadataExt,
    path::{Component, Path, PathBuf},
    process::Command,
    time::Duration,
};

const MAX_PACKAGE: u64 = 1024 * 1024 * 1024;

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
enum Method {
    ArchiveDirectory,
    ArchiveFlat,
    Rustup,
    Python,
    Binary,
    PythonWheel,
}

impl Method {
    fn label(self) -> &'static str {
        match self {
            Self::ArchiveDirectory | Self::ArchiveFlat | Self::Python => "managed-archive",
            Self::Rustup => "rustup",
            Self::Binary => "managed-binary",
            Self::PythonWheel => "isolated-python-wheel",
        }
    }

    fn action(self) -> &'static str {
        match self {
            Self::ArchiveDirectory | Self::ArchiveFlat | Self::Python => {
                "核验固定大小和 SHA-256，限制解包路径和大小，复验后发布版本目录。"
            }
            Self::Rustup => {
                "校验 rustup-init，使用专用 CARGO_HOME/RUSTUP_HOME 下载固定 Rust 工具链，无须修改全局 PATH。"
            }
            Self::Binary => "校验固定可执行文件 SHA-256，执行版本复验后发布版本目录。",
            Self::PythonWheel => "校验 Python wheel，在 AgentOS 专用 venv 验证导入与版本。",
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Package {
    component_id: String,
    name: String,
    version: String,
    publisher: String,
    source: String,
    checksum_source: String,
    sha256: String,
    license: String,
    estimated_bytes: u64,
    architecture: String,
    dependencies: Vec<String>,
    post_check: String,
    kind: Method,
    probe_version: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct VersionLock {
    schema_version: String,
    platform: String,
    rustup_version: String,
    rust_toolchain: String,
    rust_manifest_sha256: String,
    rust_manifest_bytes: u64,
    linux_rustup_source: String,
    linux_rustup_sha256: String,
    linux_rustup_bytes: u64,
    components: Vec<Package>,
}

fn catalog() -> Result<VersionLock, String> {
    let lock: VersionLock =
        serde_json::from_str(include_str!("../environment/installers.json")).map_err(message)?;
    let mut ids = HashSet::new();
    if lock.schema_version != "agentos.components.lock.v1"
        || lock.platform != "windows-x64"
        || !valid_version(&lock.rust_toolchain)
        || !valid_version(&lock.rustup_version)
        || !valid_sha256(&lock.rust_manifest_sha256)
        || !(1..MAX_PACKAGE).contains(&lock.rust_manifest_bytes)
        || !(1..MAX_PACKAGE).contains(&lock.linux_rustup_bytes)
        || !valid_sha256(&lock.linux_rustup_sha256)
        || !lock
            .linux_rustup_source
            .starts_with("https://static.rust-lang.org/rustup/archive/")
        || !lock
            .linux_rustup_source
            .contains(&format!("/{}/", lock.rustup_version))
    {
        return Err("SOURCE_UNTRUSTED · Windows 组件版本锁无效。".into());
    }
    for package in &lock.components {
        if canonical_id(&package.component_id) != Some(package.component_id.as_str())
            || !ids.insert(package.component_id.as_str())
            || package.architecture != "x86_64"
            || !package.source.starts_with("https://")
            || !package.checksum_source.starts_with("https://")
            || !valid_sha256(&package.sha256)
            || !valid_version(&package.version)
            || !valid_version(&package.probe_version)
            || package.estimated_bytes == 0
            || package.estimated_bytes > MAX_PACKAGE
            || package.license.is_empty()
        {
            return Err(format!(
                "SOURCE_UNTRUSTED · 组件锁无效：{}",
                package.component_id
            ));
        }
        if package.kind == Method::Rustup
            && (!lock
                .rust_toolchain
                .starts_with(&format!("{}-", package.version))
                || !package
                    .source
                    .contains(&format!("/{}/", lock.rustup_version)))
        {
            return Err("VERSION_CONFLICT · Rustup 和 Rust 版本锁不一致。".into());
        }
    }
    if lock
        .components
        .iter()
        .flat_map(|p| &p.dependencies)
        .any(|id| !ids.contains(id.as_str()))
    {
        return Err("COMPONENT_NOT_FOUND · 组件目录包含未知依赖。".into());
    }
    Ok(lock)
}

fn canonical_id(id: &str) -> Option<&str> {
    match id {
        "rust" | "cargo" | "rustup" | "rust-targets" => Some("rust"),
        "cc" | "clang" | "llvm" => Some("clang"),
        "node" | "npm" => Some("node"),
        "cmake" | "git" | "python" | "pnpm" | "java" | "maven" | "frida" => Some(id),
        _ => None,
    }
}

impl From<&Package> for InstallItem {
    fn from(package: &Package) -> Self {
        Self {
            component_id: package.component_id.clone(),
            name: package.name.clone(),
            version: package.version.clone(),
            publisher: package.publisher.clone(),
            source: package.source.clone(),
            checksum_source: package.checksum_source.clone(),
            sha256: package.sha256.clone(),
            license: package.license.clone(),
            estimated_bytes: Some(package.estimated_bytes),
            post_check: package.post_check.clone(),
            dependencies: package.dependencies.clone(),
            scope: "Windows · AgentOS 用户目录".into(),
            method: package.kind.label().into(),
            actions: vec![package.kind.action().into()],
            requires_admin: false,
            requires_restart: false,
            rollback: "复验失败时撤回本次新目录，继续保留已有版本。".into(),
            risk: "写入当前用户的 AgentOS 专用工具目录。".into(),
        }
    }
}

pub(super) fn plan(requested: Vec<String>) -> Result<(Vec<Package>, Vec<Unavailable>), String> {
    let lock = catalog()?;
    let mut entries = Vec::new();
    let mut unavailable = Vec::new();
    let mut visited = HashSet::new();
    let mut visiting = HashSet::new();
    let eligible: HashSet<&str> = requested
        .iter()
        .filter_map(|id| canonical_id(id))
        .filter(|id| {
            lock.components
                .iter()
                .any(|entry| entry.component_id == *id && entry.architecture == env::consts::ARCH)
        })
        .collect();
    for requested_id in &requested {
        if let Some(canonical) = canonical_id(requested_id).filter(|id| eligible.contains(id)) {
            add_dependencies(
                canonical,
                &eligible,
                &lock.components,
                &mut visited,
                &mut visiting,
                &mut entries,
            )?;
        } else if !unavailable
            .iter()
            .any(|entry: &Unavailable| entry.component_id == *requested_id)
        {
            unavailable.push(Unavailable {
                component_id: requested_id.clone(),
                reason: "此架构或组件未开放自动安装，请查看诊断页的来源与操作说明。".into(),
            });
        }
    }
    Ok((entries, unavailable))
}

fn add_dependencies(
    id: &str,
    requested: &HashSet<&str>,
    catalog: &[Package],
    visited: &mut HashSet<String>,
    visiting: &mut HashSet<String>,
    entries: &mut Vec<Package>,
) -> Result<(), String> {
    if visited.contains(id) {
        return Ok(());
    }
    if !visiting.insert(id.into()) {
        return Err(format!("DEPENDENCY_CYCLE · {id}"));
    }
    let package = catalog
        .iter()
        .find(|entry| entry.component_id == id)
        .ok_or_else(|| format!("COMPONENT_NOT_FOUND · {id}"))?;
    for dependency in &package.dependencies {
        add_dependencies(dependency, requested, catalog, visited, visiting, entries)?;
    }
    visiting.remove(id);
    visited.insert(id.into());
    if requested.contains(id) || !managed_probe(id).is_some_and(|value| value.is_ok()) {
        entries.push(package.clone());
    }
    Ok(())
}

pub fn managed_version(id: &str) -> Option<String> {
    let lock = catalog().ok()?;
    let package = locked_package(&lock, id)?;
    Some(if id == "rustup" {
        lock.rustup_version
    } else {
        package.probe_version.clone()
    })
}

pub fn managed_executable(id: &str) -> Option<PathBuf> {
    let lock = catalog().ok()?;
    let package = locked_package(&lock, id)?;
    let root = managed_root().ok()?;
    let dir = existing_tool(&root, package)?;
    let path = executable(&lock, &dir, id)?;
    path.is_file().then_some(path)
}

pub fn managed_probe(id: &str) -> Option<Result<String, String>> {
    let lock = catalog().ok()?;
    let package = locked_package(&lock, id)?;
    let root = managed_root().ok()?;
    let target = existing_tool(&root, package)?;
    Some(probe(&root, &lock, package, &target, id))
}

fn locked_package<'a>(lock: &'a VersionLock, id: &str) -> Option<&'a Package> {
    let canonical = canonical_id(id)?;
    lock.components
        .iter()
        .find(|package| package.component_id == canonical)
}

fn tool_dir(root: &Path, package: &Package) -> PathBuf {
    root.join("tools")
        .join(format!("{}-{}", package.component_id, package.version))
}

fn existing_tool(root: &Path, package: &Package) -> Option<PathBuf> {
    let path = tool_dir(root, package);
    if trusted_directory(&path) {
        return Some(path);
    }
    for folder in ["environment-0.2.6", "environment-0.2.5", "environment-0.2.4"] {
        let prior = tool_dir(&root.with_file_name(folder), package);
        if trusted_directory(&prior) {
            return Some(prior);
        }
    }
    if !matches!(package.component_id.as_str(), "java" | "maven" | "node") {
        return None;
    }
    let legacy = tool_dir(&root.with_file_name("environment-0.2.3"), package);
    trusted_directory(&legacy).then_some(legacy)
}

pub(super) fn trusted_directory(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|metadata| metadata.is_dir() && metadata.file_attributes() & 0x0400 == 0)
}

pub(super) fn managed_subdir(root: &Path, name: &str) -> Result<PathBuf, String> {
    fs::create_dir_all(root).map_err(message)?;
    if !trusted_directory(root) {
        return Err("AgentOS 组件目录不是普通目录。".into());
    }
    let dir = root.join(name);
    fs::create_dir_all(&dir).map_err(message)?;
    if !trusted_directory(&dir) {
        return Err("AgentOS 组件子目录不是普通目录。".into());
    }
    Ok(dir)
}

fn executable(lock: &VersionLock, dir: &Path, id: &str) -> Option<PathBuf> {
    let relative = match id {
        "java" => "bin/javac.exe",
        "maven" => "bin/mvn.cmd",
        "node" => "node.exe",
        "npm" => "npm.cmd",
        "pnpm" => "pnpm.exe",
        "cc" | "clang" => "bin/clang.exe",
        "llvm" => "bin/llvm-ar.exe",
        "cmake" => "bin/cmake.exe",
        "git" => "cmd/git.exe",
        "python" => "python.exe",
        "frida" => "Scripts/python.exe",
        "rustup" => "cargo/bin/rustup.exe",
        "rust" | "rust-targets" | "cargo" => {
            let filename = if id == "cargo" {
                "cargo.exe"
            } else {
                "rustc.exe"
            };
            return Some(
                dir.join("rustup/toolchains")
                    .join(&lock.rust_toolchain)
                    .join("bin")
                    .join(filename),
            );
        }
        _ => return None,
    };
    Some(dir.join(relative))
}

struct Staging(PathBuf);

impl Drop for Staging {
    fn drop(&mut self) {
        if trusted_directory(&self.0) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

pub(super) fn install(root: &Path, package: Package) -> InstallReceipt {
    let started_at = timestamp();
    let mut logs = Vec::new();
    let result = install_one(root, &package, &mut logs);
    let (status, detail, path) = match result {
        Ok((true, detail, path)) => ("ALREADY_READY", detail, Some(path)),
        Ok((false, detail, path)) => ("READY", detail, Some(path)),
        Err(detail) if detail.starts_with("POSTCHECK_FAILED") => ("POSTCHECK_FAILED", detail, None),
        Err(detail) if detail.starts_with("HASH_MISMATCH") => ("HASH_MISMATCH", detail, None),
        Err(detail) => ("INSTALL_FAILED", detail, None),
    };
    InstallReceipt {
        component_id: package.component_id,
        name: package.name,
        version: package.version,
        status: status.into(),
        started_at,
        finished_at: timestamp(),
        source: package.source,
        sha256: package.sha256,
        license: package.license,
        message: detail,
        install_path: path.map(|path| path.display().to_string()),
        plan_id: None,
        scope: "windows".into(),
        method: package.kind.label().into(),
        logs,
    }
}

fn install_one(
    root: &Path,
    package: &Package,
    logs: &mut Vec<CommandLog>,
) -> Result<(bool, String, PathBuf), String> {
    let lock = catalog()?;
    if let Some(existing) = existing_tool(root, package) {
        let detail = verify_tools(root, &lock, package, &existing, logs)
            .map_err(|error| format!("POSTCHECK_FAILED · 已有版本目录 {existing:?}。{error}"))?;
        return Ok((true, detail, existing));
    }
    let target = tool_dir(root, package);
    if fs::symlink_metadata(&target).is_ok() {
        return Err("目标位置已占用，须先检查该目录。".into());
    }
    for dependency in &package.dependencies {
        if !managed_probe(dependency).is_some_and(|result| result.is_ok()) {
            return Err(format!("依赖 {dependency} 尚未通过复验，请先处理该组件。"));
        }
    }
    let stage = Staging(managed_subdir(root, "staging")?.join(unique_id()));
    fs::create_dir(&stage.0).map_err(message)?;
    let download = stage.0.join("upstream.bin");
    download_verified(
        &package.source,
        &package.sha256,
        package.estimated_bytes,
        &download,
        logs,
    )?;
    let unpacked = stage.0.join("unpacked");
    fs::create_dir(&unpacked).map_err(message)?;
    let prepared = match package.kind {
        Method::ArchiveDirectory | Method::ArchiveFlat | Method::Python => {
            unpack_verified_zip(&download, &unpacked)?;
            match package.kind {
                Method::ArchiveDirectory => only_child_directory(&unpacked)?,
                Method::Python => unpacked.join("tools"),
                _ => unpacked,
            }
        }
        Method::Binary => {
            fs::rename(&download, unpacked.join("pnpm.exe")).map_err(message)?;
            unpacked
        }
        Method::Rustup => {
            install_rustup(root, &lock, &stage.0, &download, &unpacked, logs)?;
            unpacked
        }
        Method::PythonWheel => {
            install_wheel(root, &lock, &download, &unpacked, logs)?;
            unpacked
        }
    };
    let detail = verify_tools(root, &lock, package, &prepared, logs)
        .map_err(|error| format!("POSTCHECK_FAILED · {error}"))?;
    if matches!(package.kind, Method::Rustup) || package.component_id == "clang" {
        toolchain_smoke(root, &lock, package, &prepared, &stage.0, logs)
            .map_err(|error| format!("POSTCHECK_FAILED · {error}"))?;
    }
    managed_subdir(root, "tools")?;
    fs::rename(&prepared, &target).map_err(message)?;
    if let Err(error) = verify_tools(root, &lock, package, &target, logs) {
        let recovery = fs::rename(&target, &prepared)
            .map(|()| "已撤回新版本。".into())
            .unwrap_or_else(|error| format!("新版本目录撤回失败：{error}"));
        return Err(format!(
            "POSTCHECK_FAILED · 发布路径复验失败。{recovery}{error}"
        ));
    }
    Ok((false, format!("SHA-256 已核验。{detail}"), target))
}

fn only_child_directory(parent: &Path) -> Result<PathBuf, String> {
    let directories = fs::read_dir(parent)
        .map_err(message)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(message)?;
    let [directory] = directories.as_slice() else {
        return Err("安装包的顶层目录数量不符。".into());
    };
    let path = directory.path();
    if !trusted_directory(&path) {
        return Err("安装包的顶层目录无效。".into());
    }
    Ok(path)
}

fn download_verified(
    source: &str,
    expected_hash: &str,
    expected_bytes: u64,
    output: &Path,
    logs: &mut Vec<CommandLog>,
) -> Result<(), String> {
    let mut command = Command::new(system_tool("curl.exe")?);
    command
        .args([
            "--disable",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--max-redirs",
            "6",
            "--connect-timeout",
            "15",
            "--max-time",
            "600",
            "--max-filesize",
        ])
        .arg(expected_bytes.to_string())
        .arg("--output")
        .arg(output)
        .arg(source);
    logged(command, "verified download", Duration::from_secs(610), logs)
        .map_err(|error| format!("下载失败。{error}"))?;
    if fs::metadata(output).map_err(message)?.len() != expected_bytes
        || sha256(output)? != expected_hash
    {
        return Err("HASH_MISMATCH · 下载大小或 SHA-256 与固定供应商制品不符。".into());
    }
    Ok(())
}

fn windows_safe_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path.components().all(|component| {
            let Component::Normal(name) = component else {
                return false;
            };
            let Some(name) = name.to_str() else {
                return false;
            };
            if name.ends_with([' ', '.']) || name.contains([':', '\\', '/', '\0']) {
                return false;
            }
            let head = name
                .split('.')
                .next()
                .unwrap_or("")
                .trim_end()
                .to_ascii_uppercase();
            !matches!(
                head.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            ) && !head
                .strip_prefix("COM")
                .or_else(|| head.strip_prefix("LPT"))
                .is_some_and(|number| {
                    matches!(
                        number,
                        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                })
        })
}

fn unpack_verified_zip(zip_path: &Path, destination: &Path) -> Result<(), String> {
    const MAX_EXPANDED: u64 = 3 * 1024 * 1024 * 1024;
    const MAX_FILES: usize = 65_536;
    let mut archive =
        zip::ZipArchive::new(fs::File::open(zip_path).map_err(message)?).map_err(message)?;
    if archive.is_empty() || archive.len() > MAX_FILES {
        return Err("安装包文件数无效。".into());
    }
    let mut total = 0u64;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(message)?;
        let path = entry
            .enclosed_name()
            .filter(|path| windows_safe_path(path))
            .ok_or("安装包包含无效路径。")?;
        if entry
            .unix_mode()
            .is_some_and(|mode| !matches!(mode & 0o170000, 0 | 0o100000 | 0o040000))
        {
            return Err("安装包包含链接或特殊文件。".into());
        }
        total = total
            .checked_add(entry.size())
            .filter(|size| *size <= MAX_EXPANDED)
            .ok_or("安装包解压大小超出限制。")?;
        let file = destination.join(path);
        if entry.is_dir() {
            fs::create_dir_all(&file).map_err(message)?;
        } else {
            fs::create_dir_all(file.parent().ok_or("安装包路径缺少父目录。")?).map_err(message)?;
            let mut out = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(file)
                .map_err(message)?;
            let size = entry.size();
            if io::copy(&mut entry.by_ref().take(size + 1), &mut out).map_err(message)? != size {
                return Err("安装包实际解压大小与目录不符。".into());
            }
        }
    }
    Ok(())
}

fn sha256(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(message)?;
    let mut hasher = Sha256::new();
    let mut block = [0; 64 * 1024];
    loop {
        let byte_count = file.read(&mut block).map_err(message)?;
        if byte_count == 0 {
            break;
        }
        hasher.update(&block[..byte_count]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn python_path(root: &Path, lock: &VersionLock) -> Result<PathBuf, String> {
    let python = locked_package(lock, "python").ok_or("组件版本锁缺少 Python。")?;
    existing_tool(root, python)
        .map(|home| home.join("python.exe"))
        .ok_or("未找到专用 Python。".into())
}

fn install_wheel(
    root: &Path,
    lock: &VersionLock,
    wheel: &Path,
    destination: &Path,
    logs: &mut Vec<CommandLog>,
) -> Result<(), String> {
    let mut command = Command::new(python_path(root, lock)?);
    command
        .args(["-I", "-m", "venv", "--without-pip"])
        .arg(destination);
    logged(
        command,
        "isolated Python venv",
        Duration::from_secs(60),
        logs,
    )?;
    let site = destination.join("Lib/site-packages");
    if !trusted_directory(&site) {
        return Err("Python venv 的 site-packages 不可用。".into());
    }
    unpack_verified_zip(wheel, &site)
}

fn set_rustup_env(command: &mut Command, cargo: &Path, rustup: &Path) {
    command
        .env("CARGO_HOME", cargo)
        .env("RUSTUP_HOME", rustup)
        .env("RUSTUP_DIST_SERVER", "https://static.rust-lang.org")
        .env("RUSTUP_UPDATE_ROOT", "https://static.rust-lang.org/rustup")
        .env_remove("RUSTUP_TOOLCHAIN");
}

fn install_rustup(
    root: &Path,
    lock: &VersionLock,
    stage: &Path,
    download: &Path,
    destination: &Path,
    logs: &mut Vec<CommandLog>,
) -> Result<(), String> {
    let version = lock
        .rust_toolchain
        .split_once('-')
        .ok_or("Rust 版本锁无效。")?
        .0;
    download_verified(
        &format!("https://static.rust-lang.org/dist/channel-rust-{version}.toml"),
        &lock.rust_manifest_sha256,
        lock.rust_manifest_bytes,
        &stage.join("channel-manifest.toml"),
        logs,
    )?;
    let launcher = stage.join("rustup-init.exe");
    fs::rename(download, &launcher).map_err(message)?;
    let cargo = destination.join("cargo");
    let rustup = destination.join("rustup");
    let clang = locked_package(lock, "clang")
        .and_then(|p| existing_tool(root, p))
        .ok_or("LLVM-MinGW 尚未就绪。")?;
    let mut command = Command::new(&launcher);
    command
        .args([
            "-y",
            "--profile",
            "minimal",
            "--no-modify-path",
            "--default-host",
            "x86_64-pc-windows-gnullvm",
            "--default-toolchain",
            &lock.rust_toolchain,
        ])
        .env("RUSTUP_INIT_SKIP_PATH_CHECK", "yes")
        .env(
            "PATH",
            env::join_paths([clang.join("bin"), system_tool("")?]).map_err(message)?,
        );
    set_rustup_env(&mut command, &cargo, &rustup);
    command.current_dir(stage);
    logged(
        command,
        "isolated pinned Rustup toolchain",
        Duration::from_secs(1200),
        logs,
    )?;
    let toolchain = rustup.join("toolchains").join(&lock.rust_toolchain);

    if !toolchain.join("bin/rustc.exe").is_file() || !toolchain.join("bin/cargo.exe").is_file() {
        return Err(format!("Rustup 未写入固定工具链 {}。", lock.rust_toolchain));
    }
    Ok(())
}

fn toolchain_smoke(
    root: &Path,
    lock: &VersionLock,
    package: &Package,
    dir: &Path,
    stage: &Path,
    logs: &mut Vec<CommandLog>,
) -> Result<(), String> {
    let clang = locked_package(lock, "clang").ok_or("缺少 Clang 版本锁。")?;
    let clang_home = if package.component_id == "clang" {
        dir.to_owned()
    } else {
        existing_tool(root, clang).ok_or("未找到 Clang 链接器。")?
    };
    let linker = clang_home.join("bin/x86_64-w64-mingw32-clang.exe");
    let binary = stage.join("smoke.exe");
    let path = env::join_paths([clang_home.join("bin"), system_tool("")?]).map_err(message)?;
    if package.component_id == "rust" {
        let source = stage.join("smoke.rs");
        create_new(&source, b"fn main(){println!(\"agentos-compile-ok\");}\n")?;
        let mut command = Command::new(executable(lock, dir, "rust").ok_or("未找到 rustc。")?);
        let mut arg = std::ffi::OsString::from("linker=");
        arg.push(&linker);
        command
            .arg(&source)
            .args(["--crate-name", "agentos_smoke", "-C"])
            .arg(arg)
            .arg("-o")
            .arg(&binary)
            .env("PATH", &path);
        logged(
            command,
            "Rust native link smoke",
            Duration::from_secs(75),
            logs,
        )?;
        check_smoke(&binary, &path, logs)?;
    } else {
        for (file, compiler, source) in [
            (
                "smoke.c",
                "clang.exe",
                "#include <stdio.h>\nint main(void){puts(\"agentos-compile-ok\");return 0;}\n",
            ),
            (
                "smoke.cpp",
                "clang++.exe",
                "#include <vector>\n#include <cstdio>\nint main(){std::vector<int> v{1};std::puts(\"agentos-compile-ok\");return v[0]-1;}\n",
            ),
        ] {
            let input = stage.join(file);
            create_new(&input, source.as_bytes())?;
            let mut command = Command::new(clang_home.join("bin").join(compiler));
            command.arg(input).arg("-o").arg(&binary).env("PATH", &path);
            logged(
                command,
                "C/C++ native link smoke",
                Duration::from_secs(60),
                logs,
            )?;
            check_smoke(&binary, &path, logs)?;
            fs::remove_file(&binary).map_err(message)?;
        }
    }
    Ok(())
}

fn check_smoke(
    binary: &Path,
    path: &std::ffi::OsStr,
    logs: &mut Vec<CommandLog>,
) -> Result<(), String> {
    let mut command = Command::new(binary);
    command.env("PATH", path);
    let output = logged(
        command,
        "self-owned compiler fixture",
        Duration::from_secs(15),
        logs,
    )?;
    if output.trim() != "agentos-compile-ok" {
        return Err("编译后产物输出与期望不符。".into());
    }
    Ok(())
}

fn verify_tools(
    root: &Path,
    lock: &VersionLock,
    package: &Package,
    dir: &Path,
    logs: &mut Vec<CommandLog>,
) -> Result<String, String> {
    let single = [package.component_id.as_str()];
    let ids: &[&str] = match package.component_id.as_str() {
        "rust" => &["rust", "cargo", "rustup", "rust-targets"],
        "clang" => &["clang", "llvm"],
        "node" => &["node", "npm"],
        _ => &single,
    };
    let mut details = Vec::with_capacity(ids.len());
    for id in ids {
        details.push(probe_with_log(root, lock, package, dir, id, Some(logs))?);
    }
    Ok(details.join("\n"))
}

fn probe(
    root: &Path,
    lock: &VersionLock,
    package: &Package,
    dir: &Path,
    id: &str,
) -> Result<String, String> {
    probe_with_log(root, lock, package, dir, id, None)
}

fn probe_with_log(
    root: &Path,
    lock: &VersionLock,
    package: &Package,
    dir: &Path,
    id: &str,
    logs: Option<&mut Vec<CommandLog>>,
) -> Result<String, String> {
    let exe = executable(lock, dir, id).ok_or("未知组件。")?;
    let mut command = match id {
        "maven" => maven_command(root, lock, dir)?,
        "npm" => {
            let mut command = Command::new(dir.join("node.exe"));
            command
                .arg(dir.join("node_modules/npm/bin/npm-cli.js"))
                .arg("--version")
                .env_remove("NODE_OPTIONS");
            command
        }
        _ => Command::new(exe),
    };
    match id {
        "java" => {
            command
                .arg("-version")
                .env_remove("JAVA_TOOL_OPTIONS")
                .env_remove("_JAVA_OPTIONS")
                .env_remove("JDK_JAVA_OPTIONS");
        }
        "node" => {
            if !dir.join("node_modules/npm/bin/npm-cli.js").is_file() {
                return Err("Node 安装包缺少 npm。".into());
            }
            command.arg("--version").env_remove("NODE_OPTIONS");
        }
        "python" => {
            if !dir.join("Lib/venv/__init__.py").is_file()
                || !dir.join("Lib/ensurepip/__init__.py").is_file()
            {
                return Err("Python 安装包缺少 venv/ensurepip。".into());
            }
            command.args(["-I", "--version"]);
        }
        "frida" => {
            command.args(["-I", "-c", "import frida; print(frida.__version__)"]);
        }
        "rustup" => {
            set_rustup_env(&mut command, &dir.join("cargo"), &dir.join("rustup"));
            command.arg("--version");
        }
        "rust-targets" => {
            command.args(["--version", "--verbose"]);
        }
        "npm" | "maven" => {}
        _ => {
            command.arg("--version");
        }
    }
    command.current_dir(dir);
    let action = format!("version check {id}");
    let log = execute(command, &action, Duration::from_secs(25), None)?;
    let result = log.checked_output();
    if let Some(logs) = logs {
        logs.push(log);
    }
    let output = result?;
    let expected = match id {
        "rustup" => &lock.rustup_version,
        "rust-targets" => lock
            .rust_toolchain
            .split_once('-')
            .map(|(_, target)| target)
            .ok_or("Rust 目标锁无效。")?,
        _ => &package.probe_version,
    };
    if id != "npm" && !output.lines().any(|line| line.contains(expected)) {
        return Err(format!("版本输出与安装计划不符，期望 {expected}。"));
    }
    if id == "npm" && !valid_version(output.trim()) {
        return Err("npm 版本输出无效。".into());
    }
    Ok(output.lines().take(5).collect::<Vec<_>>().join("\n"))
}

fn maven_command(root: &Path, lock: &VersionLock, dir: &Path) -> Result<Command, String> {
    let java = locked_package(lock, "java").ok_or("版本锁缺少 Java。")?;
    let java = existing_tool(root, java)
        .ok_or("专用 JDK 不可用。")?
        .join("bin/java.exe");
    let boot = fs::read_dir(dir.join("boot"))
        .map_err(message)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.starts_with("plexus-classworlds-") && name.ends_with(".jar")
                })
        })
        .ok_or("安装包缺少 Maven 启动库。")?;
    let mut command = Command::new(java);
    command
        .arg("-classpath")
        .arg(boot)
        .arg(property("-Dclassworlds.conf=", &dir.join("bin/m2.conf")))
        .arg(property("-Dmaven.home=", dir))
        .arg(property("-Dmaven.multiModuleProjectDirectory=", dir))
        .args([
            "org.codehaus.plexus.classworlds.launcher.Launcher",
            "--version",
        ])
        .env_remove("JAVA_TOOL_OPTIONS")
        .env_remove("_JAVA_OPTIONS")
        .env_remove("JDK_JAVA_OPTIONS");
    Ok(command)
}

fn property(key: &str, value: &Path) -> std::ffi::OsString {
    let mut argument = std::ffi::OsString::from(key);
    argument.push(value);
    argument
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_device_paths_and_alternate_streams_are_invalid() {
        assert!(windows_safe_path(Path::new("tools/bin/gcc.exe")));
        for unsafe_name in [
            "../escape",
            "/rooted",
            "C:\\root",
            "tree/NUL.txt",
            "tree/file:stream",
            "tree/COM¹",
            "tree/dir. ",
        ] {
            assert!(!windows_safe_path(Path::new(unsafe_name)), "{unsafe_name}");
        }
    }
}

#[derive(Clone)]
pub(super) struct LinuxRustup {
    pub version: String,
    pub bootstrap_version: String,
    pub source: String,
    pub sha256: String,
    pub bytes: u64,
    pub manifest_sha256: String,
}

pub(super) fn linux_rustup_metadata() -> Result<LinuxRustup, String> {
    let lock = catalog()?;
    let version = locked_package(&lock, "rust")
        .ok_or("Rust 未锁定。")?
        .version
        .clone();
    Ok(LinuxRustup {
        version,
        bootstrap_version: lock.rustup_version,
        source: lock.linux_rustup_source,
        sha256: lock.linux_rustup_sha256,
        bytes: lock.linux_rustup_bytes,
        manifest_sha256: lock.rust_manifest_sha256,
    })
}
