use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    env, fs,
    io::{self, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const CREATE_NO_WINDOW: u32 = 0x08000000;
const PLAN_AGE: Duration = Duration::from_secs(15 * 60);
const MAX_PLANS: usize = 12;
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Package {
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
}

fn catalog() -> Result<Vec<Package>, String> {
    let packages: Vec<Package> =
        serde_json::from_str(include_str!("../environment/installers.json")).map_err(message)?;
    let mut ids = HashSet::new();
    for package in &packages {
        if !matches!(package.component_id.as_str(), "java" | "maven" | "node")
            || !ids.insert(package.component_id.as_str())
            || package.architecture != "x86_64"
            || !package.source.starts_with("https://")
            || !package.checksum_source.starts_with("https://")
            || package.sha256.len() != 64
            || !package.sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
            || !package
                .version
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b".-+".contains(&byte))
            || package.version.is_empty()
            || package.estimated_bytes == 0
        {
            return Err("组件安装目录格式无效".into());
        }
    }
    if packages.iter().any(|package| {
        package
            .dependencies
            .iter()
            .any(|id| !ids.contains(id.as_str()))
    }) {
        return Err("组件安装目录包含未知依赖".into());
    }
    Ok(packages)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallItem {
    #[serde(flatten)]
    package: PackageView,
    scope: &'static str,
    requires_admin: bool,
    requires_restart: bool,
    rollback: &'static str,
    risk: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PackageView {
    component_id: String,
    name: String,
    version: String,
    publisher: String,
    source: String,
    checksum_source: String,
    sha256: String,
    license: String,
    estimated_bytes: u64,
    post_check: String,
    dependencies: Vec<String>,
}

impl From<&Package> for InstallItem {
    fn from(package: &Package) -> Self {
        Self {
            package: PackageView {
                component_id: package.component_id.clone(),
                name: package.name.clone(),
                version: package.version.clone(),
                publisher: package.publisher.clone(),
                source: package.source.clone(),
                checksum_source: package.checksum_source.clone(),
                sha256: package.sha256.clone(),
                license: package.license.clone(),
                estimated_bytes: package.estimated_bytes,
                post_check: package.post_check.clone(),
                dependencies: package.dependencies.clone(),
            },
            scope: "Windows · AgentOS 用户目录",
            requires_admin: false,
            requires_restart: false,
            rollback: "安装前复验暂存版本。失败时清理暂存目录，已有版本继续可用。",
            risk: "写入当前用户的 AgentOS 专用工具目录。",
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Unavailable {
    component_id: String,
    reason: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallPlan {
    id: String,
    items: Vec<InstallItem>,
    unavailable: Vec<Unavailable>,
}

struct Plan {
    created_at: Instant,
    packages: Vec<Package>,
}

#[derive(Default)]
pub struct Manager {
    plans: Mutex<HashMap<String, Plan>>,
    active: Mutex<()>,
}

impl Manager {
    pub fn plan(&self, requested: Vec<String>) -> Result<InstallPlan, String> {
        if requested.len() > 24 || requested.iter().any(|id| id.len() > 80) {
            return Err("所选组件超出范围".into());
        }
        let packages = catalog()?;
        let mut entries = Vec::new();
        let mut unavailable = Vec::new();
        let mut selected = HashSet::new();
        for id in requested {
            if !selected.insert(id.clone()) {
                continue;
            }
            if let Some(package) = packages.iter().find(|entry| entry.component_id == id)
                && env::consts::ARCH == package.architecture
            {
                for dependency in &package.dependencies {
                    if !entries
                        .iter()
                        .any(|entry: &Package| &entry.component_id == dependency)
                        && let Some(dependency) = packages
                            .iter()
                            .find(|entry| &entry.component_id == dependency)
                    {
                        let available = managed_probe(&dependency.component_id)
                            .is_some_and(|result| result.is_ok());
                        if !available {
                            entries.push(dependency.clone());
                        }
                    }
                }
                if !entries
                    .iter()
                    .any(|entry| entry.component_id == package.component_id)
                {
                    entries.push(package.clone());
                }
            } else {
                unavailable.push(Unavailable {
                    component_id: id,
                    reason: "此架构或组件未开放自动安装，请按诊断页的官方来源处理。".into(),
                });
            }
        }
        let id = unique_id();
        let items = entries.iter().map(InstallItem::from).collect();
        if !entries.is_empty() {
            let mut plans = self.plans.lock().map_err(|_| "安装管理器暂不可用")?;
            plans.retain(|_, plan| plan.created_at.elapsed() < PLAN_AGE);
            if plans.len() >= MAX_PLANS {
                return Err("待确认计划过多，请等待旧计划过期后重试".into());
            }
            plans.insert(
                id.clone(),
                Plan {
                    created_at: Instant::now(),
                    packages: entries,
                },
            );
        }
        Ok(InstallPlan {
            id,
            items,
            unavailable,
        })
    }

    pub fn install(&self, id: &str, approved: bool) -> Result<Vec<InstallReceipt>, String> {
        if !approved {
            return Err("请先确认安装计划".into());
        }
        let _active = self.active.try_lock().map_err(|_| "已有安装任务进行中")?;
        let plan = self
            .plans
            .lock()
            .map_err(|_| "安装管理器暂不可用")?
            .remove(id)
            .filter(|plan| plan.created_at.elapsed() < PLAN_AGE)
            .ok_or("计划已执行或过期，请重新生成")?;
        let root = managed_root()?;
        fs::create_dir_all(root.join("history")).map_err(message)?;
        let mut receipts = Vec::new();
        for package in plan.packages {
            let started_at = timestamp();
            let result = install_one(&root, &package);
            let (status, detail, install_path) = match result {
                Ok((true, detail, path)) => ("ALREADY_READY", detail, Some(path)),
                Ok((false, detail, path)) => ("READY", detail, Some(path)),
                Err(detail) => ("CHECK_FAILED", detail, None),
            };
            let receipt = InstallReceipt {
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
                install_path: install_path.map(|path| path.display().to_string()),
            };
            write_json(&root.join("history"), "install", &receipt)?;
            receipts.push(receipt);
        }
        Ok(receipts)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallReceipt {
    component_id: String,
    name: String,
    version: String,
    status: String,
    started_at: String,
    finished_at: String,
    source: String,
    sha256: String,
    license: String,
    message: String,
    install_path: Option<String>,
}

pub fn history() -> Result<Vec<InstallReceipt>, String> {
    let dir = managed_root()?.join("history");
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(message(error)),
    };
    let mut paths = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect::<Vec<_>>();
    paths.sort_unstable_by(|a, b| b.cmp(a));
    paths
        .into_iter()
        .take(100)
        .map(|path| serde_json::from_slice(&fs::read(path).map_err(message)?).map_err(message))
        .collect()
}

pub fn export(snapshot: serde_json::Value) -> Result<String, String> {
    let data = serde_json::to_vec_pretty(&snapshot).map_err(message)?;
    if data.len() > 4 * 1024 * 1024 || !snapshot.is_object() {
        return Err("诊断报告格式无效或超出大小限制".into());
    }
    let dir = managed_root()?.join("diagnostics");
    fs::create_dir_all(&dir).map_err(message)?;
    let file = dir.join(format!("environment-{}.json", unique_id()));
    create_new(&file, &data)?;
    Ok(file.display().to_string())
}

fn write_json(dir: &Path, prefix: &str, value: &impl Serialize) -> Result<(), String> {
    let key = unique_id();
    let staged = dir.join(format!("{prefix}-{key}.pending"));
    create_new(&staged, &serde_json::to_vec_pretty(value).map_err(message)?)?;
    fs::rename(staged, dir.join(format!("{prefix}-{key}.json"))).map_err(message)
}

fn create_new(file: &Path, data: &[u8]) -> Result<(), String> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(file)
        .and_then(|mut file| file.write_all(data).and_then(|()| file.sync_all()))
        .map_err(message)
}

pub fn managed_root() -> Result<PathBuf, String> {
    let root = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or("缺少当前用户的本地应用数据目录")?;
    Ok(root.join("AgentOS-Discovery-Lab").join("environment-0.2.3"))
}

fn tool_dir(root: &Path, package: &Package) -> PathBuf {
    root.join("tools")
        .join(format!("{}-{}", package.component_id, package.version))
}

pub fn managed_probe(id: &str) -> Option<Result<String, String>> {
    let package = catalog()
        .ok()?
        .into_iter()
        .find(|package| package.component_id == id)?;
    let root = managed_root().ok()?;
    let target = tool_dir(&root, &package);
    target.is_dir().then(|| probe(&root, &package, &target))
}

struct Staging(PathBuf);
impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn install_one(root: &Path, package: &Package) -> Result<(bool, String, PathBuf), String> {
    let target = tool_dir(root, package);
    if target.exists() {
        let detail = probe(root, package, &target)
            .map_err(|error| format!("已有目录未通过复验，请检查 {target:?}。{error}"))?;
        return Ok((true, detail, target));
    }
    for dependency in &package.dependencies {
        if !managed_probe(dependency).is_some_and(|result| result.is_ok()) {
            return Err(format!("依赖 {dependency} 尚未通过复验，请先处理该组件"));
        }
    }
    let staging_root = root.join("staging");
    fs::create_dir_all(&staging_root).map_err(message)?;
    let stage = Staging(staging_root.join(unique_id()));
    fs::create_dir(&stage.0).map_err(message)?;
    let archive = stage.0.join("vendor.zip");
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
            "480",
            "--max-filesize",
        ])
        .arg(package.estimated_bytes.to_string())
        .arg("--output")
        .arg(&archive)
        .arg(&package.source);
    run(command, Duration::from_secs(490)).map_err(|error| format!("下载失败。{error}"))?;
    if fs::metadata(&archive).map_err(message)?.len() != package.estimated_bytes
        || sha256(&archive)? != package.sha256
    {
        return Err("下载大小或 SHA-256 与固定供应商制品不符".into());
    }
    let unpacked = stage.0.join("unpacked");
    fs::create_dir(&unpacked).map_err(message)?;
    let mut unpack = Command::new(system_tool("tar.exe")?);
    unpack.arg("-xf").arg(&archive).arg("-C").arg(&unpacked);
    run(unpack, Duration::from_secs(120)).map_err(|error| format!("解包失败。{error}"))?;
    let directories = fs::read_dir(&unpacked)
        .map_err(message)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(message)?;
    let [directory] = directories.as_slice() else {
        return Err("安装包的目录结构不符".into());
    };
    if !directory.file_type().map_err(message)?.is_dir() {
        return Err("安装包的顶层目录无效".into());
    }
    let detail = probe(root, package, &directory.path())
        .map_err(|error| format!("安装后版本复验失败。{error}"))?;
    fs::create_dir_all(root.join("tools")).map_err(message)?;
    fs::rename(directory.path(), &target).map_err(message)?;
    Ok((false, format!("SHA-256 已核验。{detail}"), target))
}

fn probe(root: &Path, package: &Package, dir: &Path) -> Result<String, String> {
    let mut command = match package.component_id.as_str() {
        "java" => {
            if !dir.join("bin/javac.exe").is_file() {
                return Err("安装包缺少 Java 编译器".into());
            }
            let mut command = Command::new(dir.join("bin/java.exe"));
            command
                .arg("-version")
                .env_remove("JAVA_TOOL_OPTIONS")
                .env_remove("_JAVA_OPTIONS")
                .env_remove("JDK_JAVA_OPTIONS");
            command
        }
        "node" => {
            if !dir.join("node_modules/npm/bin/npm-cli.js").is_file() {
                return Err("安装包缺少 npm".into());
            }
            let mut command = Command::new(dir.join("node.exe"));
            command.arg("--version").env_remove("NODE_OPTIONS");
            command
        }
        "maven" => {
            let java = catalog()?
                .into_iter()
                .find(|entry| entry.component_id == "java")
                .ok_or("安装目录缺少 Java")?;
            let java = tool_dir(root, &java).join("bin/java.exe");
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
                .ok_or("安装包缺少 Maven 启动库")?;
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
            command
        }
        _ => return Err("未知组件".into()),
    };
    command.current_dir(dir);
    let version = run(command, Duration::from_secs(20))?;
    let expected = package
        .version
        .split('+')
        .next()
        .unwrap_or(&package.version);
    if !version.lines().any(|line| line.contains(expected)) {
        return Err("版本输出与安装计划不符".into());
    }
    Ok(version.lines().take(5).collect::<Vec<_>>().join("\n"))
}

fn property(key: &str, value: &Path) -> std::ffi::OsString {
    let mut argument = std::ffi::OsString::from(key);
    argument.push(value);
    argument
}

fn system_tool(name: &str) -> Result<PathBuf, String> {
    env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|path| path.join("System32").join(name))
        .ok_or("缺少 Windows 系统目录".into())
}

fn sha256(path: &Path) -> Result<String, String> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut file = fs::File::open(path).map_err(message)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let size = file.read(&mut buffer).map_err(message)?;
        if size == 0 {
            break;
        }
        hasher.update(&buffer[..size]);
    }
    let mut result = String::with_capacity(64);
    for byte in hasher.finalize() {
        result.push(char::from(HEX[usize::from(byte >> 4)]));
        result.push(char::from(HEX[usize::from(byte & 15)]));
    }
    Ok(result)
}

fn run(mut command: Command, timeout: Duration) -> Result<String, String> {
    let mut child = command
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(message)?;
    let out = child
        .stdout
        .take()
        .map(|stream| thread::spawn(move || read_output(stream)));
    let err = child
        .stderr
        .take()
        .map(|stream| thread::spawn(move || read_output(stream)));
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(message)? {
            break status;
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("进程超过 {} 秒。", timeout.as_secs()));
        }
        thread::sleep(Duration::from_millis(40));
    };
    let mut combined = Vec::new();
    for reader in [out, err].into_iter().flatten() {
        if let Ok(bytes) = reader.join() {
            combined.extend(bytes);
        }
    }
    let output = String::from_utf8_lossy(&combined).trim().to_string();
    if status.success() {
        Ok(output)
    } else {
        Err(format!("{status} {output}"))
    }
}

fn read_output(mut stream: impl Read) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut buffer = [0; 1024];
    while let Ok(size) = stream.read(&mut buffer) {
        if size == 0 {
            break;
        }
        let room = 4096usize.saturating_sub(kept.len());
        kept.extend_from_slice(&buffer[..size.min(room)]);
    }
    kept
}

fn unique_id() -> String {
    format!(
        "{}-{}-{}",
        Utc::now().format("%Y%m%d-%H%M%S-%9f"),
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    )
}

fn timestamp() -> String {
    Utc::now().to_rfc3339()
}

fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}
