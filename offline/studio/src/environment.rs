//! Read-only environment inventory. Only the selected caller action can wake a stopped guest.

#[path = "diagnostics.rs"]
pub(crate) mod diagnostics;
#[path = "tool_center.rs"]
pub(crate) mod tool_center;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fs::File,
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpStream},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{OnceLock, mpsc},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const HIDDEN: u32 = 0x08000000;
const MALL_DISTRO: &str = "AgentOS-Mall-Lab";
const MALL_RELIABILITY_DISTRO: &str = "AgentOS-Mall-Reliability-024";
const MALL_HARDENING_DISTRO: &str = "AgentOS-Mall-Hardening-025";
const OUTPUT_CAP: usize = 64 * 1024;
const CATALOG: &str = include_str!("../environment/catalog.json");
const HOST_PROBE: &str = include_str!("../environment/host-probe.ps1");
const HOST_FEATURES: &str = include_str!("../environment/host-features.ps1");
const PROBE_VERSION: &str = "agentos-environment-2.1.0";
const RUNTIME_LOCK: &str = include_str!("../../../pilot/browser/versions.json");
const GUEST_PROBE: &str = include_str!("../environment/guest-probe.sh");
const PROFILES: [(&str, &str, &str); 7] = [
    (
        "core-runtime",
        "Core Runtime",
        "运行本机 AgentOS 服务与 MCP。",
    ),
    (
        "browser-automation",
        "业务与浏览器自动化",
        "使用 AgentOS Browser Pack 操作业务网页。",
    ),
    (
        "build-development",
        "构建与开发",
        "编译 Studio、运行时和业务适配器。",
    ),
    (
        "discovery",
        "Discovery 诊断",
        "检查可选研究工具、内核接口与当前会话权限。",
    ),
    (
        "vm-provider",
        "虚拟机平台",
        "区分 Windows 虚拟化功能与已安装的 VMware、VirtualBox 和 Hyper-V。",
    ),
    (
        "linux-desktop",
        "Linux 桌面",
        "检查 Linux 会话、无障碍接口与桌面依赖。",
    ),
    (
        "mall-lab",
        "Mall 实验室",
        "构建 Mall 后端和 H5，在独立容器环境复验业务。",
    ),
];

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Status {
    Ready,
    Missing,
    VersionMismatch,
    Incompatible,
    PermissionRequired,
    RestartRequired,
    ManualAction,
    Optional,
    Experimental,
    NotApplicable,
    NotChecked,
    SkippedByProfile,
    ProbeUnavailable,
    CheckFailed,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Item {
    id: String,
    name: String,
    category: String,
    profiles: Vec<String>,
    required_by: Vec<String>,
    scopes: Vec<String>,
    publisher: String,
    official_source: String,
    license: String,
    version_policy: Option<VersionPolicy>,
    risk: String,
    install_action: String,
    requires_admin: bool,
    requires_restart: bool,
    #[serde(default)]
    dependencies: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VersionPolicy {
    kind: String,
    value: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    required_ids: Vec<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Distro {
    name: String,
    version: u8,
    state: &'static str,
    state_at_scan: &'static str,
    selected: bool,
    probe_status: Status,
    managed: bool,
    runtime_managed: bool,
    inspected: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    details: Option<BTreeMap<String, String>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Check {
    component_id: String,
    name: String,
    scope: String,
    detected_version: Option<String>,
    required_version: Option<String>,
    status: Status,
    reason: String,
    capability_evidence: Option<String>,
    official_source: String,
    publisher: String,
    license: String,
    install_action: &'static str,
    post_check: String,
    risk: String,
    installable: bool,
    requires_admin: bool,
    requires_restart: bool,
    profiles: Vec<String>,
    required_by: Vec<String>,
    category: String,
    probe_version: &'static str,
    last_checked_at: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    schema_version: &'static str,
    probe_version: &'static str,
    host: Value,
    captured_at: String,
    profiles: Vec<Profile>,
    selected_profiles: Vec<String>,
    selected_distros: Vec<String>,
    checked_component_ids: Vec<String>,
    skipped_component_ids: Vec<String>,
    probe_errors: BTreeMap<String, String>,
    checks: Vec<Check>,
    distros: Vec<Distro>,
    notes: Vec<String>,
}

struct Observation {
    status: Status,
    data: String,
    reason: String,
}

impl Observation {
    fn ready(data: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            status: Status::Ready,
            data: data.into(),
            reason: reason.into(),
        }
    }

    fn problem(status: Status, reason: impl Into<String>) -> Self {
        Self {
            status,
            data: String::new(),
            reason: reason.into(),
        }
    }
}

type Observations = BTreeMap<String, Observation>;

struct Output {
    success: bool,
    text: String,
    error: String,
    code: Option<i32>,
}

fn decode(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xff, 0xfe])
        || bytes.iter().take(40).filter(|&&byte| byte == 0).count() > 5
    {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        String::from_utf16_lossy(&units)
            .trim_start_matches('\u{feff}')
            .to_owned()
    } else {
        String::from_utf8_lossy(bytes)
            .trim_start_matches('\u{feff}')
            .to_owned()
    }
}

fn drain(mut reader: impl Read + Send + 'static) -> mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut saved = Vec::new();
        let mut buffer = [0; 4096];
        while let Ok(count) = reader.read(&mut buffer) {
            if count == 0 {
                break;
            }
            let keep = count.min(OUTPUT_CAP.saturating_sub(saved.len()));
            saved.extend_from_slice(&buffer[..keep]);
        }
        let _ = tx.send(saved);
    });
    rx
}

fn bounded(
    mut command: Command,
    input: Option<Vec<u8>>,
    deadline: Duration,
) -> Result<Output, String> {
    command
        .creation_flags(HIDDEN)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    let stdout = drain(child.stdout.take().ok_or("诊断输出管道不可用")?);
    let stderr = drain(child.stderr.take().ok_or("诊断错误管道不可用")?);
    if let Some(input) = input {
        let mut writer = child.stdin.take().ok_or("诊断输入管道不可用")?;
        thread::spawn(move || {
            let _ = writer.write_all(&input);
        });
    }
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < deadline => thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("检测已超时".into());
            }
            Err(error) => {
                let _ = child.kill();
                return Err(error.to_string());
            }
        }
    };
    let output = stdout
        .recv_timeout(Duration::from_millis(200))
        .unwrap_or_default();
    let error = stderr
        .recv_timeout(Duration::from_millis(200))
        .unwrap_or_default();
    let result = if output.is_empty() { &error } else { &output };
    Ok(Output {
        success: status.success(),
        text: decode(result).trim().to_owned(),
        error: decode(&error).trim().to_owned(),
        code: status.code(),
    })
}

fn powershell() -> Command {
    let mut cmd = Command::new(system32().join("WindowsPowerShell/v1.0/powershell.exe"));
    cmd.args(["-NoLogo", "-NoProfile", "-NonInteractive"]);
    cmd
}

fn system32() -> PathBuf {
    PathBuf::from(env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()))
        .join("System32")
}

fn first_line(text: &str) -> String {
    text.lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(350)
        .collect()
}

fn host_fields(script: &str, seconds: u64) -> Result<serde_json::Map<String, Value>, String> {
    let mut cmd = powershell();
    cmd.args(["-Command", script]);
    let out = bounded(cmd, None, Duration::from_secs(seconds))?;
    if !out.success || out.text.is_empty() {
        return Err("未返回诊断结果".into());
    }
    serde_json::from_str(&out.text).map_err(|error| format!("诊断结果无法解析：{error}"))
}

fn host_probe() -> Result<Value, String> {
    let (base, features) = thread::scope(|scope| {
        let hardware = scope.spawn(|| host_fields(HOST_FEATURES, 20));
        let base = host_fields(HOST_PROBE, 20);
        let hardware = hardware
            .join()
            .unwrap_or_else(|_| Err("系统功能检查异常退出".into()));
        (base, hardware)
    });
    let mut fields = serde_json::Map::new();
    let mut issues = Vec::new();
    for (name, result) in [("Windows 宿主", base), ("Windows 可选功能与固件", features)] {
        match result {
            Ok(data) => fields.extend(data),
            Err(error) => issues.push(format!("{name}检查：{error}")),
        }
    }
    if fields.is_empty() {
        return Err(issues.join("。"));
    }
    if !issues.is_empty() {
        fields.insert("probeIssues".into(), serde_json::json!(issues));
    }
    Ok(Value::Object(fields))
}

fn wsl_call(args: &[&str]) -> Result<Output, String> {
    let mut cmd = Command::new(system32().join("wsl.exe"));
    cmd.args(args);
    bounded(cmd, None, Duration::from_secs(8))
}

fn parse_distros(list: &str, running: &BTreeSet<String>) -> Vec<Distro> {
    let mut distros = Vec::new();
    for line in list.lines() {
        let row = line.trim().trim_start_matches('*').trim();
        let Some((name_and_state, version)) = row.rsplit_once(char::is_whitespace) else {
            continue;
        };
        let Ok(version @ (1 | 2)) = version.parse::<u8>() else {
            continue;
        };
        // Identify state by the separate --running output. The localized table is only
        // used to recover names and WSL versions, preserving internal spaces in names.
        let Some((name, _state)) = name_and_state.trim_end().rsplit_once(char::is_whitespace)
        else {
            continue;
        };
        let name = name.trim_end().to_owned();
        if name.is_empty() {
            continue;
        }
        let state = if running.contains(&name) {
            "running"
        } else {
            "stopped"
        };
        distros.push(Distro {
            managed: managed_name(&name),
            runtime_managed: false,
            name,
            version,
            state,
            state_at_scan: state,
            selected: false,
            probe_status: Status::NotChecked,
            inspected: false,
            details: None,
        });
    }
    distros
}

fn managed_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("AgentOS-Debian") || name.eq_ignore_ascii_case("AgentOS-Debian-Pilot")
}

fn engine_distro(name: &str) -> bool {
    name.eq_ignore_ascii_case("docker-desktop") || name.eq_ignore_ascii_case("docker-desktop-data")
}

fn inventory() -> (Vec<Distro>, Observation, bool) {
    let list = match wsl_call(&["--list", "--verbose"]) {
        Ok(out) if out.success => out.text,
        Ok(out) => {
            return (
                Vec::new(),
                Observation::problem(
                    Status::ManualAction,
                    format!("WSL 返回：{}", first_line(&out.text)),
                ),
                false,
            );
        }
        Err(error) => {
            return (
                Vec::new(),
                Observation::problem(Status::CheckFailed, error),
                false,
            );
        }
    };
    let running_out = wsl_call(&["--list", "--running", "--quiet"]);
    let observed = running_out.as_ref().is_ok_and(|out| out.success);
    let names = running_out
        .ok()
        .filter(|out| out.success)
        .map(|out| out.text)
        .unwrap_or_default();
    let running = names
        .lines()
        .map(str::trim)
        .filter(|row| !row.is_empty())
        .map(str::to_owned)
        .collect();
    let distros = parse_distros(&list, &running);
    let wsl = if distros.iter().any(|d| d.version == 2) {
        let detected = wsl_call(&["--version"])
            .ok()
            .filter(|out| out.success)
            .map(|out| first_line(&out.text))
            .filter(|line| !line.is_empty())
            .unwrap_or_else(|| "WSL 2".into());
        Observation::ready(detected, "已枚举到至少一个 WSL 2 发行版")
    } else if distros.is_empty() {
        Observation::problem(Status::ManualAction, "WSL 可运行，当前未发现注册的发行版")
    } else {
        Observation::problem(Status::Incompatible, "只发现 WSL 1 发行版")
    };
    (distros, wsl, observed)
}

fn runtime_pin(id: &str) -> Option<&'static str> {
    static LOCK: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    LOCK.get_or_init(|| serde_json::from_str(RUNTIME_LOCK).unwrap_or_default())
        .get(id)
        .map(String::as_str)
}

struct GuestFailure {
    status: Status,
    reason: String,
}

impl GuestFailure {
    fn failed(reason: impl Into<String>) -> Self {
        Self {
            status: Status::CheckFailed,
            reason: reason.into(),
        }
    }
}

fn inspect_guest(name: &str, mode: &str) -> Result<Observations, GuestFailure> {
    let mut cmd = Command::new(system32().join("wsl.exe"));
    let preset = match name {
        MALL_DISTRO => "mall",
        MALL_RELIABILITY_DISTRO => "mall-reliability",
        MALL_HARDENING_DISTRO => "mall-hardening",
        _ => "general",
    };
    // WSL transports the script as data. Read and verify the full stream before
    // probing so a discovered tool cannot consume the rest of the script on stdin.
    const LOADER: &str = r#"export LC_ALL=C; probe=$(/bin/cat) || exit 65
test "${#probe}" -eq "$1" || { printf '%s\n' 'incomplete embedded guest probe' >&2; exit 65; }
shift
exec /bin/sh -c "$probe" agentos-probe "$@" < /dev/null"#;
    let source = GUEST_PROBE
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n");
    let source = source.trim_end_matches('\n').as_bytes().to_vec();
    let length = source.len().to_string();
    cmd.env("WSL_UTF8", "1").args([
        "--distribution",
        name,
        "--exec",
        "/bin/sh",
        "-c",
        LOADER,
        "agentos-probe-loader",
        &length,
        preset,
        mode,
        runtime_pin("browser-node")
            .ok_or_else(|| GuestFailure::failed("Browser Pack Node 锁定版本缺失"))?,
    ]);
    let output =
        bounded(cmd, Some(source), Duration::from_secs(70)).map_err(GuestFailure::failed)?;
    if !output.success {
        let detail = output
            .error
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .map(first_line)
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| first_line(&output.text));
        let unavailable = detail.contains("WSL_E_")
            || detail.contains("execvpe(/bin/sh)")
            || detail.contains("unsupported distribution");
        return Err(GuestFailure {
            status: if unavailable {
                Status::ProbeUnavailable
            } else {
                Status::CheckFailed
            },
            reason: format!("访客检测未完成，退出码 {:?}。{detail}", output.code),
        });
    }
    let mut items = Observations::new();
    for line in output.text.lines() {
        let values: Vec<_> = line.splitn(3, '\t').collect();
        if let [id, status, data] = values.as_slice() {
            let status: Status = serde_json::from_value(Value::String((*status).into()))
                .map_err(|error| GuestFailure::failed(format!("访客检测状态无法识别：{error}")))?;
            let obs = if status == Status::Ready {
                Observation::ready(*data, "当前访客实测")
            } else {
                Observation::problem(status, *data)
            };
            items.insert((*id).into(), obs);
        }
    }
    if !items.contains_key("wsl-distro") {
        return Err(GuestFailure::failed("访客未返回有效的环境清单"));
    }
    Ok(items)
}

fn path_executable(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|path| {
            path.is_file()
                && !path.ancestors().any(|dir| {
                    dir.file_name()
                        .is_some_and(|part| part.eq_ignore_ascii_case("WindowsApps"))
                })
        })
}

fn studio_build() -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("LOCALAPPDATA")?).join("AgentOS-Studio-Build"))
}

fn version_command(name: &str) -> Option<Command> {
    if let Some(path) = path_executable(name) {
        return Some(Command::new(path));
    }
    let build = studio_build()?;
    match name {
        "rustc.exe" | "cargo.exe" | "rustup.exe" => {
            let path = build.join("cargo/bin").join(name);
            if !path.is_file() {
                return None;
            }
            let mut cmd = Command::new(path);
            cmd.env("CARGO_HOME", build.join("cargo"))
                .env("RUSTUP_HOME", build.join("rustup"))
                .env("RUSTUP_TOOLCHAIN", "stable-x86_64-pc-windows-gnullvm");
            Some(cmd)
        }
        "clang.exe" | "clang++.exe" | "llvm-objdump.exe" => {
            let path = build.join("llvm-mingw-20261202-ucrt-x86_64/bin").join(name);
            path.is_file().then(|| Command::new(path))
        }
        _ => None,
    }
}

struct VersionProbe {
    id: &'static str,
    commands: &'static [&'static str],
    args: &'static [&'static str],
}

const WINDOWS_TOOLS: &[VersionProbe] = &[
    VersionProbe {
        id: "rust",
        commands: &["rustc.exe"],
        args: &["--version"],
    },
    VersionProbe {
        id: "cargo",
        commands: &["cargo.exe"],
        args: &["--version"],
    },
    VersionProbe {
        id: "rustup",
        commands: &["rustup.exe"],
        args: &["--version"],
    },
    VersionProbe {
        id: "rust-targets",
        commands: &["rustup.exe"],
        args: &["target", "list", "--installed"],
    },
    VersionProbe {
        id: "cc",
        commands: &["gcc.exe", "clang++.exe"],
        args: &["--version"],
    },
    VersionProbe {
        id: "clang",
        commands: &["clang.exe"],
        args: &["--version"],
    },
    VersionProbe {
        id: "llvm",
        commands: &["llvm-config.exe", "llvm-objdump.exe"],
        args: &["--version"],
    },
    VersionProbe {
        id: "cmake",
        commands: &["cmake.exe"],
        args: &["--version"],
    },
    VersionProbe {
        id: "pkg-config",
        commands: &["pkg-config.exe", "pkgconf.exe"],
        args: &["--version"],
    },
    VersionProbe {
        id: "python",
        commands: &["python.exe", "python3.exe"],
        args: &["--version"],
    },
    VersionProbe {
        id: "node",
        commands: &["node.exe"],
        args: &["--version"],
    },
    VersionProbe {
        id: "npm",
        commands: &["npm.cmd"],
        args: &["--version"],
    },
    VersionProbe {
        id: "pnpm",
        commands: &["pnpm.exe", "pnpm.cmd"],
        args: &["--version"],
    },
    VersionProbe {
        id: "java",
        commands: &["javac.exe"],
        args: &["-version"],
    },
    VersionProbe {
        id: "maven",
        commands: &["mvn.cmd"],
        args: &["-B", "-version"],
    },
    VersionProbe {
        id: "git",
        commands: &["git.exe"],
        args: &["--version"],
    },
    VersionProbe {
        id: "docker",
        commands: &["docker.exe"],
        args: &["version", "--format", "{{.Server.Version}}"],
    },
    VersionProbe {
        id: "compose",
        commands: &["docker.exe"],
        args: &["compose", "version", "--short"],
    },
    VersionProbe {
        id: "frida",
        commands: &["frida.exe"],
        args: &["--version"],
    },
];

fn windows_rust_smoke() -> Observation {
    let command = crate::installer::managed_executable("rust")
        .map(Command::new)
        .or_else(|| version_command("rustc.exe"));
    let Some(mut compiler) = command else {
        return Observation::problem(Status::Missing, "未找到可执行的 rustc。");
    };
    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let root = env::temp_dir().join(format!("agentos-rust-smoke-{}-{id}", std::process::id()));
    if let Err(error) = std::fs::create_dir(&root) {
        return Observation::problem(Status::CheckFailed, error.to_string());
    }
    let source = root.join("main.rs");
    let program = root.join("fixture.exe");
    let result = (|| -> Result<String, String> {
        std::fs::write(&source, "fn main() { println!(\"agentos-rust-link-ok\"); }")
            .map_err(|error| error.to_string())?;
        compiler.arg(&source).arg("-o").arg(&program);
        if let Some(linker) = crate::installer::managed_executable("cc")
            .or_else(|| {
                studio_build().map(|root| {
                    root.join("llvm-mingw-20261202-ucrt-x86_64/bin/x86_64-w64-mingw32-clang.exe")
                })
            })
            .filter(|path| path.is_file())
        {
            // Only a GNU LLVM compiler needs this specific linker. MSVC uses its own toolchain.
            let compiler_info = version_command("rustc.exe").and_then(|mut cmd| {
                cmd.arg("-vV");
                bounded(cmd, None, Duration::from_secs(5)).ok()
            });
            if compiler_info.is_some_and(|info| info.text.contains("windows-gnullvm")) {
                compiler
                    .arg("-C")
                    .arg(format!("linker={}", linker.display()));
            }
        }
        let output = bounded(compiler, None, Duration::from_secs(15))?;
        if !output.success {
            return Err(first_line(&output.text));
        }
        let run = bounded(Command::new(&program), None, Duration::from_secs(5))?;
        if run.success && run.text == "agentos-rust-link-ok" {
            Ok(run.text)
        } else {
            Err("样例程序没有返回预期标记。".into())
        }
    })();
    let _ = std::fs::remove_file(source);
    let _ = std::fs::remove_file(program);
    let _ = std::fs::remove_dir(root);
    match result {
        Ok(value) => Observation::ready(value, "已在临时目录实际编译、链接并运行。"),
        Err(error) => Observation::problem(Status::CheckFailed, error),
    }
}

fn version_probe(probe: &VersionProbe) -> Observation {
    let managed = crate::installer::managed_probe(probe.id);
    if let Some(Ok(ref version)) = managed {
        return Observation::ready(first_line(version), "AgentOS 私有工具目录中已复验");
    }
    let Some(mut command) = probe.commands.iter().find_map(|exe| version_command(exe)) else {
        if let Some(Err(error)) = managed {
            return Observation::problem(Status::CheckFailed, error);
        }
        return Observation::problem(Status::Missing, "当前工具目录和 PATH 未检测到");
    };
    command.args(probe.args);
    match bounded(command, None, Duration::from_secs(6)) {
        Ok(output) if output.success && !output.text.is_empty() => {
            let data = if probe.id == "rust-targets" {
                output
                    .text
                    .lines()
                    .map(str::trim)
                    .collect::<Vec<_>>()
                    .join(", ")
            } else {
                first_line(&output.text)
            };
            Observation::ready(data, "工具已启动并通过版本查询")
        }
        Ok(_) if probe.id == "docker" => Observation::problem(
            Status::ManualAction,
            "Docker CLI 已安装，当前无法连接 Docker Engine。请检查 Docker Desktop 或所选 context。",
        ),
        Ok(output) => Observation::problem(
            Status::CheckFailed,
            format!("工具已安装，版本查询未成功。{}", first_line(&output.text)),
        ),
        Err(error) => Observation::problem(Status::CheckFailed, error),
    }
}

fn w_value(host: &Value, key: &str, optional: bool) -> Observation {
    match host[key].as_str().filter(|value| !value.trim().is_empty()) {
        Some(value) => Observation::ready(value, "Windows 当前报告"),
        None if optional => Observation::problem(Status::Optional, "未检测到，可按需要准备。"),
        None => Observation::problem(Status::CheckFailed, "Windows 未返回该信息。"),
    }
}

fn w_bool(host: &Value, key: &str, reason: &str) -> Observation {
    match host[key].as_bool() {
        Some(true) => Observation::ready("已启用", "Windows 当前报告"),
        Some(false) => Observation::problem(Status::ManualAction, reason),
        None => Observation::problem(Status::CheckFailed, "Windows 未返回该状态。"),
    }
}

fn capacity(value: &Value, minimum_gib: u64, name: &str) -> Observation {
    match value.as_u64() {
        Some(bytes) if bytes >= (minimum_gib << 30) => Observation::ready(
            format!("{:.1} GiB", bytes as f64 / (1_u64 << 30) as f64),
            format!("{name}满足本机 Mall Lab 检查阈值"),
        ),
        Some(bytes) => Observation {
            status: Status::Incompatible,
            data: format!("{:.1} GiB", bytes as f64 / (1_u64 << 30) as f64),
            reason: format!("{name}少于 Mall Lab 检查阈值 {minimum_gib} GiB"),
        },
        None => Observation::problem(Status::CheckFailed, "Windows 未返回容量。"),
    }
}

// The gateway's loopback route replies with an authentication challenge without
// requiring the scan to read private credentials or write an audit event.
fn gateway(port: u16) -> Observation {
    let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
    let deadline = Duration::from_millis(600);
    let Ok(mut socket) = TcpStream::connect_timeout(&address.into(), deadline) else {
        return Observation::problem(
            Status::ManualAction,
            format!("127.0.0.1:{port} 上的 Gateway 未响应。"),
        );
    };
    let _ = socket.set_read_timeout(Some(deadline));
    let _ = socket.set_write_timeout(Some(deadline));
    let request = format!("GET /mcp HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n");
    let mut buffer = [0_u8; 1024];
    let response = socket
        .write_all(request.as_bytes())
        .and_then(|()| socket.read(&mut buffer));
    match response {
        Ok(len) if buffer[..len].starts_with(b"HTTP/1.1 401 ") => Observation::ready(
            format!("{address}/mcp"),
            "本机路由返回预期的 HTTP 401 认证质询。工具调用由对应客户端验证。",
        ),
        Ok(_) => Observation::problem(
            Status::CheckFailed,
            "端口可连，但响应不是预期的 Gateway 认证状态。",
        ),
        Err(_) => {
            Observation::problem(Status::CheckFailed, "端口可连，但 Gateway 未在时限内响应。")
        }
    }
}

fn authenticated_pilot_health() -> Result<(Observation, Observation), String> {
    let sibling = env::current_exe()
        .map_err(|error| error.to_string())?
        .with_file_name("agentos-pilotd.exe");
    if !sibling.is_file() {
        return Err("当前启动目录缺少 AgentOS Gateway 诊断程序。".into());
    }
    let mut command = Command::new(sibling);
    command.args(["profile-test", "codex"]);
    let reply = bounded(command, None, Duration::from_secs(10))?;
    if !reply.success {
        return Err("MCP 身份或运行时健康请求未通过。".into());
    }
    let parsed: Value =
        serde_json::from_str(&reply.text).map_err(|_| "MCP Runtime 健康响应不是有效结构。")?;
    let response = &parsed["structuredContent"];
    let core = &response["result"];
    let uid = core["uid"]
        .as_u64()
        .filter(|uid| *uid > 0)
        .ok_or("MCP 健康响应未确认非特权 UID。")?;
    if parsed["isError"] == true
        || response["ok"] != true
        || core["journal"] != "ok"
        || core["product"] != "AgentOS Core"
    {
        return Err("MCP Runtime 或 SQLite 健康检查未通过。".into());
    }
    let version = core["version"]
        .as_str()
        .ok_or("MCP 健康响应缺少 Core 版本。")?;
    let sqlite = core["sqlite"]
        .as_str()
        .ok_or("MCP 健康响应缺少 SQLite 版本。")?;
    Ok((
        Observation::ready(
            version,
            format!("经本机 Gateway 调用只读 runtime.health 成功，UID {uid}。"),
        ),
        Observation::ready(sqlite, "Runtime 已确认 SQLite 快速完整性检查通过。"),
    ))
}

fn mall_distro(distros: &[Distro]) -> Observation {
    match distros.iter().find(|entry| entry.name == MALL_DISTRO) {
        Some(entry) if entry.version != 2 => Observation::problem(
            Status::Incompatible,
            format!("{MALL_DISTRO} 必须使用 WSL 2。"),
        ),
        Some(_) => Observation::problem(
            Status::ManualAction,
            format!("{MALL_DISTRO} 已注册，请运行专用环境检查并确认标记。"),
        ),
        None => Observation::problem(Status::Missing, "未检测到注册的 Mall 专用 WSL 2 发行版。"),
    }
}

fn dedicated_scope(area: &str, entry: &Distro) -> bool {
    area == "managed-wsl" || (area == "mall-wsl" && entry.name == MALL_DISTRO)
}

fn small_json(path: &Path) -> Result<Value, String> {
    let file = File::open(path).map_err(|error| error.to_string())?;
    const LIMIT: u64 = 64 * 1024;
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_file() || metadata.len() > LIMIT {
        return Err("诊断清单不是受支持的小型文件。".into());
    }
    serde_json::from_reader(file.take(LIMIT)).map_err(|error| error.to_string())
}

fn mall_playwright(root: &Path) -> Observation {
    let installed = root.join("node_modules");
    let package = small_json(&installed.join("playwright/package.json"));
    let core = small_json(&installed.join("playwright-core/package.json"));
    let lock = small_json(&root.join("package-lock.json"));
    let (Ok(package), Ok(core), Ok(lock)) = (package, core, lock) else {
        return Observation::problem(
            Status::Missing,
            "需要 Mall 私有目录中的 Playwright、Core 与 npm 锁文件。",
        );
    };
    let Some(version) = package["version"].as_str() else {
        return Observation::problem(Status::CheckFailed, "已安装的 Playwright 清单缺少版本。");
    };
    if core["version"] != version
        || lock["packages"]["node_modules/playwright"]["version"] != version
        || lock["packages"]["node_modules/playwright-core"]["version"] != version
    {
        return Observation {
            status: Status::VersionMismatch,
            data: version.into(),
            reason: "已安装的 Playwright、Core 与本机 npm 锁文件版本不一致。".into(),
        };
    }
    Observation::ready(version, "Mall 私有目录中的两个 npm 包与锁文件版本一致。")
}

fn mall_chromium(root: &Path) -> Observation {
    let receipt = small_json(&root.join("browser-provenance.json"));
    let browsers = small_json(&root.join("node_modules/playwright-core/browsers.json"));
    let (Ok(receipt), Ok(browsers)) = (receipt, browsers) else {
        return Observation::problem(
            Status::Missing,
            "需要商城 Browser Pack 的 Chromium 回执和 Playwright 浏览器清单。",
        );
    };
    let pinned = browsers["browsers"].as_array().and_then(|list| {
        list.iter()
            .find(|browser| browser["name"] == "chromium-headless-shell")
    });
    let Some((version, pinned)) = receipt["version"].as_str().zip(pinned) else {
        return Observation::problem(Status::CheckFailed, "Chromium 回执或浏览器清单缺少版本。");
    };
    const REVISION: &str = "1200";
    const ARCHIVE_SHA256: &str = "3b08b20d099466704d036d27d0d86507fa5a9a616ecafbc704632f5bb3898379";
    if receipt["revision"] != 1200
        || pinned["revision"] != REVISION
        || pinned["browserVersion"] != version
        || receipt["sha256"] != ARCHIVE_SHA256
    {
        return Observation {
            status: Status::VersionMismatch,
            data: version.into(),
            reason: "Chromium 回执中的版本、修订号或源包哈希与 Mall Browser Pack 的锁定值不符。"
                .into(),
        };
    }
    let exe = root
        .join("chromium-headless-shell-1200/chrome-headless-shell-win64/chrome-headless-shell.exe");
    let receipt_exe = receipt["executable"].as_str().map(PathBuf::from);
    // Path comparison tolerates case and separator differences on Windows.
    if !receipt_exe.is_some_and(|path| {
        path.to_string_lossy()
            .replace('/', "\\")
            .eq_ignore_ascii_case(&exe.to_string_lossy().replace('/', "\\"))
    }) {
        return Observation::problem(
            Status::CheckFailed,
            "Chromium 回执未指向预期的私有安装位置。",
        );
    }
    let is_exe = File::open(exe).is_ok_and(|mut file| {
        let mut header = [0; 2];
        file.metadata()
            .is_ok_and(|data| data.is_file() && data.len() > 1024 * 1024)
            && file.read_exact(&mut header).is_ok()
            && header == *b"MZ"
    });
    if !is_exe {
        return Observation::problem(
            Status::Missing,
            "私有目录中的 Chromium Headless Shell 程序不可用。",
        );
    }
    Observation::ready(
        version,
        "已核对安装回执、锁定修订号及程序文件，浏览器启动另行验证。",
    )
}

fn mall_browser_checks() -> Observations {
    let absent = || {
        Observation::problem(
            Status::Missing,
            "未定位到用户的 Mall Browser Pack 安装目录。",
        )
    };
    let root = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|path| path.join("AgentOS-Discovery-Lab/mall-browser-023"));
    let (playwright, chromium) = match root {
        Some(root) => (mall_playwright(&root), mall_chromium(&root)),
        None => (absent(), absent()),
    };
    let pack = if playwright.status == Status::Ready
        && chromium.status == Status::Ready
        && Some(playwright.data.as_str()) == runtime_pin("playwright")
        && Some(chromium.data.as_str()) == runtime_pin("chromium")
    {
        Observation::ready(
            format!(
                "Playwright {} / Chromium {}",
                playwright.data, chromium.data
            ),
            "已核对 Windows 私有安装，浏览器启动及业务操作另行验证。",
        )
    } else {
        Observation::problem(
            Status::ManualAction,
            "请核对 Playwright 和 Chromium 两项的安装状态。",
        )
    };
    [
        ("mall-browser-pack".into(), pack),
        ("mall-playwright".into(), playwright),
        ("mall-chromium".into(), chromium),
    ]
    .into()
}

fn provider_inventory(host: &Value, field: &str, args: &[&str]) -> Observation {
    let Some(path) = host[field]
        .as_str()
        .map(Path::new)
        .filter(|path| path.is_absolute() && path.is_file())
    else {
        return Observation::problem(Status::Optional, "未检测到平台命令。");
    };
    let mut command = Command::new(path);
    command.args(args);
    match bounded(command, None, Duration::from_secs(8)) {
        Ok(result) if result.success => {
            Observation::ready("清单查询通过", "平台响应了只读虚拟机清单查询。")
        }
        Ok(_) => Observation::problem(
            Status::PermissionRequired,
            "平台已安装，当前账户的清单查询未成功。",
        ),
        Err(error) => Observation::problem(Status::CheckFailed, error),
    }
}

fn windows_checks(host: &Value, wsl: Observation, distros: &[Distro]) -> Observations {
    let mut data = Observations::new();
    let running_wsl2 = distros
        .iter()
        .any(|distro| distro.version == 2 && distro.state == "running");
    let active_hypervisor = host["hypervisor"].as_bool() == Some(true)
        || (host["hypervisor"].is_null() && running_wsl2);
    let values = [
        ("windows-version", w_value(host, "windows", false)),
        ("cpu", w_value(host, "cpu", false)),
        ("powershell", w_value(host, "powershell", false)),
        ("ram", capacity(&host["ram"], 12, "物理内存")),
        ("free-disk", capacity(&host["disk"], 20, "系统盘可用空间")),
        (
            "hypervisor",
            if host["hypervisor"].is_null() && running_wsl2 {
                Observation::ready("WSL 2 正在运行", "已观察到正在运行的 WSL 2 虚拟机。")
            } else {
                w_bool(host, "hypervisor", "Windows 未报告 Hypervisor 运行。")
            },
        ),
        ("webview2", w_value(host, "webview2", false)),
        ("vmware", w_value(host, "vmware", true)),
        ("virtualbox", w_value(host, "virtualbox", true)),
        (
            "credential-manager",
            match host["credentials"].as_str() {
                Some("Disabled") => {
                    Observation::problem(Status::ManualAction, "Windows 凭据管理器服务被禁用。")
                }
                Some(mode) => Observation::ready(mode, "已检查服务和命令可用性，未读取凭据。"),
                None => Observation::problem(Status::CheckFailed, "无法确认系统凭据管理器可用性。"),
            },
        ),
        (
            "cheat-engine",
            match host["cheatEngine"].as_str() {
                Some(version) => Observation {
                    status: Status::ManualAction,
                    data: version.into(),
                    reason: "检测到软件文件。请先核对发行来源、版本和商业许可条款。".into(),
                },
                None => Observation::problem(
                    Status::Optional,
                    "路径和常见安装位置未检测到，仅研发可选。",
                ),
            },
        ),
        (
            "firmware-virtualization",
            if active_hypervisor {
                Observation::ready(
                    "Hypervisor 正在运行",
                    "运行状态表明虚拟化已可用。CIM 固件标志可能受 Hypervisor 影响。",
                )
            } else {
                w_bool(host, "firmware", "如需虚拟化，在固件和企业策略中手动检查。")
            },
        ),
        (
            "admin",
            match host["admin"].as_bool() {
                Some(true) => Observation::ready("管理员", "当前进程报告管理员权限。"),
                Some(false) => {
                    Observation::problem(Status::Optional, "当前为普通用户。便携工具不要求管理员。")
                }
                None => Observation::problem(Status::CheckFailed, "无法读取当前进程权限。"),
            },
        ),
        (
            "vmp",
            match host["vmp"].as_u64() {
                Some(1) => Observation::ready("已启用", "已查询 Windows 可选功能状态。"),
                Some(2 | 3) if host["vmpPending"] == true => Observation::problem(
                    Status::RestartRequired,
                    "Windows 报告功能未启用且存在挂起的系统维护。请确认并手动完成维护。",
                ),
                Some(2 | 3) => Observation::problem(
                    Status::ManualAction,
                    "Windows 虚拟机平台未启用。请先确认权限和企业策略。",
                ),
                _ if running_wsl2 => Observation::ready(
                    "WSL 2 正在运行",
                    "已观察到正在运行的 WSL 2 虚拟机。Windows 可选功能接口未返回明确记录。",
                ),
                _ => Observation::problem(Status::CheckFailed, "CIM 未返回明确的虚拟机平台状态。"),
            },
        ),
        (
            "hyper-v",
            match (host["hyperV"].as_u64(), host["hyperVCmdlets"].as_bool()) {
                (Some(1), Some(true)) => Observation::ready(
                    "已启用",
                    "Windows 功能和 Hyper-V PowerShell 模块可用。虚拟机清单权限单独记录。",
                ),
                (Some(1), _) => Observation::problem(
                    Status::ManualAction,
                    "Windows 功能已启用，Hyper-V PowerShell 模块未确认。",
                ),
                (None, Some(true)) | (Some(4), Some(true)) => Observation::problem(
                    Status::ManualAction,
                    "已检测到 Hyper-V PowerShell 模块，Windows 功能状态待确认。",
                ),
                _ => Observation::problem(Status::Optional, "Hyper-V 未检测到或未启用。"),
            },
        ),
        (
            "agentos-distro",
            if distros.iter().any(|d| d.runtime_managed && d.version == 2) {
                let names = distros
                    .iter()
                    .filter(|d| d.runtime_managed && d.version == 2)
                    .map(|d| d.name.as_str())
                    .collect::<Vec<_>>()
                    .join("、");
                Observation::ready(names, "已确认 WSL 发行版中的 AgentOS Runtime 安装标记。")
            } else if distros
                .iter()
                .any(|d| managed_name(&d.name) && !d.inspected)
            {
                Observation::problem(
                    Status::NotChecked,
                    "已登记 AgentOS Runtime 发行版；本次尚未核对安装标记。",
                )
            } else {
                Observation::problem(Status::Missing, "未检测到可确认的 AgentOS Runtime 安装。")
            },
        ),
        (
            "erp-connectivity",
            Observation::problem(
                Status::ManualAction,
                "在部署完成或配置业务地址后，使用对应业务连接进行核验。自动扫描不会探测 LAN。",
            ),
        ),
        ("wsl2", wsl),
        ("mall-distro", mall_distro(distros)),
    ];
    data.extend(values.into_iter().map(|(id, value)| (id.into(), value)));
    data
}

fn numeric_version(value: &str) -> Option<(u32, u32, u32)> {
    value.split_whitespace().find_map(|token| {
        let version = token
            .trim_start_matches(['v', '"', '(', '['])
            .split(|ch: char| !ch.is_ascii_digit() && ch != '.')
            .next()?;
        let mut pieces = version.split('.');
        let major = pieces.next()?.parse().ok()?;
        let minor = pieces.next()?.parse().ok()?;
        let patch = pieces
            .next()
            .and_then(|part| part.parse().ok())
            .unwrap_or(0);
        Some((major, minor, patch))
    })
}

fn matches_policy(version: &str, policy: &VersionPolicy) -> bool {
    let Some((major, minor, patch)) = numeric_version(version) else {
        return false;
    };
    match policy.kind.as_str() {
        "major" => policy.value.parse().is_ok_and(|value: u32| major == value),
        "exact" => numeric_version(&policy.value) == Some((major, minor, patch)),
        "locked" => {
            runtime_pin(&policy.value).and_then(numeric_version) == Some((major, minor, patch))
        }
        "mall-node" => ((major, minor) >= (20, 19) && major == 20) || (major, minor) >= (22, 12),
        "compose-cli" => matches!(major, 2 | 5),
        _ => false,
    }
}

fn check(
    item: &Item,
    scope: &str,
    family: Option<&str>,
    observed_at: &str,
    observation: &Observation,
) -> Check {
    let detected_version = (!observation.data.is_empty()).then(|| observation.data.clone());
    let required_version = item.version_policy.as_ref().map(|policy| {
        runtime_pin(&policy.value)
            .unwrap_or(&policy.value)
            .to_owned()
    });
    let (status, reason) = match &item.version_policy {
        Some(policy)
            if observation.status == Status::Ready
                && !matches_policy(&observation.data, policy) =>
        {
            (
                Status::VersionMismatch,
                format!(
                    "当前版本不满足 {}。",
                    required_version.as_deref().unwrap_or(&policy.value)
                ),
            )
        }
        _ => (observation.status, observation.reason.clone()),
    };
    let portable = scope == "windows"
        && env::consts::ARCH == "x86_64"
        && item.install_action == "managed-portable"
        && crate::installer::managed_version(&item.id).is_some();
    let linux = family.is_some_and(|family| crate::installer::linux_installable(&item.id, family));
    let installable = (portable || linux)
        && !matches!(
            status,
            Status::NotChecked
                | Status::SkippedByProfile
                | Status::ProbeUnavailable
                | Status::NotApplicable
        );
    Check {
        component_id: item.id.clone(),
        name: item.name.clone(),
        scope: scope.into(),
        detected_version,
        required_version,
        status,
        capability_evidence: (!observation.data.is_empty()).then(|| observation.data.clone()),
        reason,
        official_source: item.official_source.clone(),
        publisher: item.publisher.clone(),
        license: item.license.clone(),
        install_action: if linux {
            "distribution-packages"
        } else if portable {
            "managed-portable"
        } else {
            "manual"
        },
        post_check: format!("重新运行 {} 检测，记录当前版本和状态。", item.name),
        risk: item.risk.clone(),
        installable,
        requires_admin: linux || item.requires_admin,
        requires_restart: item.requires_restart,
        profiles: item.profiles.clone(),
        required_by: item.required_by.clone(),
        category: item.category.clone(),
        probe_version: PROBE_VERSION,
        last_checked_at: observed_at.into(),
    }
}

fn read_catalog() -> Result<Vec<Item>, String> {
    let items: Vec<Item> = serde_json::from_str(CATALOG.trim_start_matches('\u{feff}'))
        .map_err(|error| format!("环境组件目录格式无效：{error}"))?;
    let mut ids = BTreeSet::new();
    for item in &items {
        if !ids.insert(item.id.as_str())
            || item.id.is_empty()
            || item.name.is_empty()
            || !item
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            || !item.official_source.starts_with("https://")
            || item.license.is_empty()
            || item.publisher.is_empty()
            || item.scopes.is_empty()
            || item.scopes.iter().any(|scope| {
                !matches!(
                    scope.as_str(),
                    "windows" | "wsl" | "managed-wsl" | "mall-wsl"
                )
            })
            || item
                .profiles
                .iter()
                .any(|profile| !PROFILES.iter().any(|(id, _, _)| *id == profile))
            || item
                .required_by
                .iter()
                .any(|profile| !item.profiles.contains(profile))
            || item.version_policy.as_ref().is_some_and(|policy| {
                policy.value.is_empty()
                    || (policy.kind == "locked" && runtime_pin(&policy.value).is_none())
                    || !matches!(
                        policy.kind.as_str(),
                        "exact" | "major" | "mall-node" | "compose-cli" | "locked"
                    )
            })
        {
            return Err(format!("环境组件目录规则无效：{}", item.id));
        }
    }
    if items.is_empty() {
        return Err("环境组件目录为空".into());
    }
    Ok(items)
}

fn include(item: &Item, profile: Option<&str>) -> bool {
    profile.is_none_or(|profile| {
        item.profiles.is_empty() || item.profiles.iter().any(|id| id == profile)
    })
}

pub fn scan(
    profile: Option<&str>,
    selected_distros: &[String],
    validate_owned: bool,
) -> Result<Snapshot, String> {
    let items = read_catalog()?;
    let profile = profile.map(|id| {
        if id == "virtualization" {
            "vm-provider"
        } else {
            id
        }
    });
    let requested: BTreeSet<_> = selected_distros.iter().map(String::as_str).collect();
    if requested.len() > 24 {
        return Err("单次最多选择 24 个发行版。".into());
    }
    if validate_owned
        && (requested.len() != 1
            || !requested
                .iter()
                .any(|name| matches!(*name, MALL_HARDENING_DISTRO | "AgentOS-Env-Debian025")))
    {
        return Err("能力实测需要选定本轮独立测试发行版。".into());
    }
    if profile.is_some_and(|profile| !PROFILES.iter().any(|(id, _, _)| *id == profile)) {
        return Err("未知环境配置档案".into());
    }
    let (host_result, (mut distros, wsl, observed_running)) = thread::scope(|scope| {
        let host = scope.spawn(host_probe);
        let guest = inventory();
        (
            host.join()
                .unwrap_or_else(|_| Err("Windows 检测异常退出".into())),
            guest,
        )
    });
    for name in &requested {
        if engine_distro(name) || !distros.iter().any(|entry| &entry.name == *name) {
            return Err(
                "请选择已注册的用户 WSL 发行版。Docker Desktop 内部发行版仅做清单登记。".into(),
            );
        }
    }
    for entry in &mut distros {
        if !observed_running {
            entry.state = "unknown";
            entry.state_at_scan = "unknown";
        }
        entry.selected = !engine_distro(&entry.name)
            && if requested.is_empty() {
                observed_running && entry.state_at_scan == "running"
            } else {
                requested.contains(entry.name.as_str())
            };
    }
    let mode = if validate_owned {
        "owned-validation"
    } else if profile == Some("build-development") {
        "build"
    } else if profile == Some("mall-lab") {
        "mall-profile"
    } else {
        "inventory"
    };
    let selected: Vec<_> = items.iter().filter(|item| include(item, profile)).collect();
    let (guest_runs, tool_runs) = thread::scope(|scope| {
        let guests: Vec<_> = distros
            .iter()
            .filter(|entry| entry.selected)
            .map(|entry| {
                (
                    &entry.name,
                    scope.spawn(|| inspect_guest(&entry.name, mode)),
                )
            })
            .collect();
        let tools: Vec<_> = WINDOWS_TOOLS
            .iter()
            .filter(|probe| selected.iter().any(|item| item.id == probe.id))
            .map(|probe| (probe.id, scope.spawn(|| version_probe(probe))))
            .collect();
        let guests: BTreeMap<_, _> = guests
            .into_iter()
            .map(|(name, run)| {
                (
                    name.clone(),
                    run.join()
                        .unwrap_or_else(|_| Err(GuestFailure::failed("发行版检测异常退出"))),
                )
            })
            .collect();
        let tools: Observations = tools
            .into_iter()
            .map(|(id, run)| {
                (
                    id.into(),
                    run.join().unwrap_or_else(|_| {
                        Observation::problem(Status::CheckFailed, "宿主版本检测异常退出")
                    }),
                )
            })
            .collect();
        (guests, tools)
    });
    for entry in &mut distros {
        if let Some(Ok(result)) = guest_runs.get(&entry.name) {
            entry.state = "running";
            entry.inspected = true;
            entry.probe_status = Status::Ready;
            entry.details = Some(
                [
                    "wsl-distro",
                    "os-id",
                    "os-version",
                    "architecture",
                    "package-manager",
                    "kernel",
                    "uid",
                    "guest-disk",
                    "systemd",
                    "dbus",
                ]
                .into_iter()
                .filter_map(|key| {
                    result.get(key).map(|row| {
                        (
                            key.into(),
                            if row.data.is_empty() {
                                row.reason.clone()
                            } else {
                                row.data.clone()
                            },
                        )
                    })
                })
                .collect(),
            );
            entry.runtime_managed = result
                .get("__managed")
                .is_some_and(|value| value.status == Status::Ready);
            entry.managed = entry.runtime_managed
                || result
                    .get("mall-identity")
                    .is_some_and(|value| value.status == Status::Ready);
        } else if let Some(Err(error)) = guest_runs.get(&entry.name) {
            entry.probe_status = error.status;
        } else if engine_distro(&entry.name) {
            entry.probe_status = Status::NotApplicable;
        }
    }
    let mut notes = vec![
        "只有明确选择的已停止 WSL 发行版会启动。未选择的发行版保持仅登记。Docker Desktop 内部发行版仅登记。".into(),
        "工具未安装、服务未运行、内核接口与当前权限分别标记。常规扫描只读。能力验证限于独立试验发行版与其创建的样例进程。".into(),
        "同名工具可能分布于不同宿主与发行版。部署前请在实际执行环境核对对应项目。".into(),
    ];
    if let Err(error) = &host_result {
        notes.push(error.clone());
    }
    if !observed_running {
        notes.push("无法确认 WSL 当前运行状态。为保护环境，常规扫描未启动任何访客。".into());
    }
    let host = host_result.unwrap_or(Value::Null);
    if let Some(issues) = host["probeIssues"].as_array() {
        notes.extend(issues.iter().filter_map(Value::as_str).map(str::to_owned));
    }
    let captured_at = host["capturedAt"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
                .to_string()
        });
    let mut win = windows_checks(&host, wsl, &distros);
    win.extend(tool_runs);
    if profile == Some("vm-provider") {
        win.insert(
            "vmware".into(),
            provider_inventory(&host, "vmwarePath", &["-T", "ws", "list"]),
        );
        win.insert(
            "virtualbox".into(),
            provider_inventory(&host, "virtualboxPath", &["list", "vms"]),
        );
        if let Some(count) = host["hyperVInventory"].as_u64() {
            win.insert(
                "hyper-v".into(),
                Observation::ready(format!("{count} 台虚拟机"), "Get-VM 清单查询通过。"),
            );
        }
    }
    if selected.iter().any(|item| item.id == "rust-compile") {
        win.insert(
            "rust-compile".into(),
            if mode == "build" {
                windows_rust_smoke()
            } else {
                Observation::problem(
                    Status::SkippedByProfile,
                    "选择「开发与构建」进行本机编译和链接测试。",
                )
            },
        );
    }
    for (id, port) in [
        ("gateway", 8765),
        ("mall-gateway", 18765),
        ("mall-reliability-gateway", 18766),
        ("mall-hardening-gateway", 18767),
    ] {
        if selected.iter().any(|item| item.id == id) {
            win.insert(id.into(), gateway(port));
        }
    }
    if selected.iter().any(|item| item.id == "mall-browser-pack") {
        win.extend(mall_browser_checks());
    }
    if let Some(Ok(guest)) = guest_runs.get(MALL_DISTRO).filter(|_| {
        distros
            .iter()
            .any(|entry| entry.name == MALL_DISTRO && entry.version == 2)
    }) {
        let state = guest
            .get("mall-identity")
            .map(|_| Observation::ready(MALL_DISTRO, "已核对专用发行版标记。"))
            .unwrap_or_else(|| {
                Observation::problem(Status::Incompatible, "专用发行版标记未通过核对。")
            });
        win.insert("mall-distro".into(), state);
    }
    if selected
        .iter()
        .any(|item| item.id == "mall-reliability-distro")
    {
        let observation = match guest_runs.get(MALL_RELIABILITY_DISTRO) {
            Some(Ok(guest))
                if guest
                    .get("mall-identity")
                    .is_some_and(|row| row.data == MALL_RELIABILITY_DISTRO) =>
            {
                match guest.get("mall-docker") {
                    Some(row) if row.status == Status::Ready => Observation::ready(
                        format!("{} · Docker {}", MALL_RELIABILITY_DISTRO, row.data),
                        "独立 0.2.4 发行版、专用套接字和数据目录均已核对。",
                    ),
                    Some(row) => Observation::problem(row.status, row.reason.clone()),
                    None => Observation::problem(Status::CheckFailed, "未取得专用 Docker 的读回。"),
                }
            }
            _ => Observation::problem(Status::Optional, "未确认 0.2.4 可靠性运行环境。"),
        };
        win.insert("mall-reliability-distro".into(), observation);
    }
    if selected
        .iter()
        .any(|item| item.id == "mall-hardening-distro")
    {
        let observation = match guest_runs.get(MALL_HARDENING_DISTRO) {
            Some(Ok(guest))
                if guest
                    .get("mall-identity")
                    .is_some_and(|row| row.data == MALL_HARDENING_DISTRO) =>
            {
                match guest.get("mall-docker") {
                    Some(row) if row.status == Status::Ready => Observation::ready(
                        format!("{} · Docker {}", MALL_HARDENING_DISTRO, row.data),
                        "已确认本轮独立 WSL 发行版和专用 Docker。",
                    ),
                    Some(row) => Observation::problem(row.status, &row.reason),
                    None => {
                        Observation::problem(Status::ProbeUnavailable, "未取得专用 Docker 读回。")
                    }
                }
            }
            Some(Ok(_)) => Observation::problem(Status::Incompatible, "专用标记不匹配。"),
            Some(Err(error)) => Observation::problem(error.status, &error.reason),
            None => Observation::problem(Status::NotChecked, "本次未检查 0.2.5 独立环境。"),
        };
        win.insert("mall-hardening-distro".into(), observation);
    }
    let pilot_health = if selected.iter().any(|item| item.id == "runtime-health")
        && win
            .get("gateway")
            .is_some_and(|gateway| gateway.status == Status::Ready)
        && distros.iter().any(|entry| {
            entry.name == "AgentOS-Debian-Pilot" && entry.inspected && entry.runtime_managed
        }) {
        Some(authenticated_pilot_health())
    } else {
        None
    };
    let authenticated_failed = pilot_health
        .as_ref()
        .and_then(|result| result.as_ref().err())
        .map(|error| Observation::problem(Status::ManualAction, error));
    let deliberately_skipped =
        Observation::problem(Status::SkippedByProfile, "此检查不属于所选配置。");
    let unavailable =
        Observation::problem(Status::ProbeUnavailable, "当前配置或会话没有可运行的探针。");
    let no_runtime = Observation::problem(
        Status::NotApplicable,
        "该发行版未报告 AgentOS Runtime 安装标记。",
    );
    let omitted_mall = Observation::problem(
        Status::SkippedByProfile,
        "Mall 专用探针只报告当前配置需要的产品组件。",
    );
    let mut probe_errors = BTreeMap::new();
    if let Some(issues) = host["probeIssues"].as_array() {
        for (index, issue) in issues.iter().filter_map(Value::as_str).enumerate() {
            probe_errors.insert(format!("windows:{index}"), issue.to_owned());
        }
    }
    if host.is_null() {
        probe_errors.insert("windows".into(), notes.last().cloned().unwrap_or_default());
    }
    let mut checks: Vec<_> = items
        .iter()
        .filter(|item| item.scopes.iter().any(|scope| scope == "windows"))
        .map(|item| {
            let observation = if include(item, profile) {
                win.get(&item.id).unwrap_or(&unavailable)
            } else {
                &deliberately_skipped
            };
            check(item, "windows", None, &captured_at, observation)
        })
        .collect();
    for entry in &distros {
        let scope = format!("wsl:{}", entry.name);
        let result = guest_runs.get(&entry.name);
        if let Some(Err(error)) = result {
            probe_errors.insert(scope.clone(), error.reason.clone());
        }
        let idle = match result {
            Some(Err(error)) => Observation::problem(error.status, &error.reason),
            _ if engine_distro(&entry.name) => {
                Observation::problem(Status::NotApplicable, "Docker Desktop 内部发行版仅登记。")
            }
            _ => Observation::problem(
                Status::NotChecked,
                "本次未选择此发行版。选择后可明确启动并检查。",
            ),
        };
        let guest = result.and_then(|probe| probe.as_ref().ok());
        let family = guest
            .and_then(|rows| rows.get("os-id"))
            .map(|row| row.data.as_str());
        let empty_observation = if guest.is_some_and(|rows| rows.contains_key("__coverage")) {
            &omitted_mall
        } else {
            &unavailable
        };
        for item in &items {
            if engine_distro(&entry.name) && item.id != "wsl-distro" {
                continue;
            }
            if !item
                .scopes
                .iter()
                .any(|area| area == "wsl" || dedicated_scope(area, entry))
            {
                continue;
            }
            let observation = if let Some(guest) = guest {
                if !include(item, profile) {
                    &deliberately_skipped
                } else if item.scopes.iter().all(|scope| scope == "managed-wsl")
                    && !entry.runtime_managed
                {
                    &no_runtime
                } else {
                    let previous = guest.get(&item.id).unwrap_or(empty_observation);
                    if entry.name == "AgentOS-Debian-Pilot" {
                        match (item.id.as_str(), &pilot_health) {
                            ("runtime-health", Some(Ok((runtime, _)))) => runtime,
                            ("sqlite", Some(Ok((_, sqlite)))) => sqlite,
                            ("runtime-health", Some(Err(_)))
                                if previous.status != Status::Ready =>
                            {
                                authenticated_failed.as_ref().unwrap_or(previous)
                            }
                            _ => previous,
                        }
                    } else {
                        previous
                    }
                }
            } else {
                &idle
            };
            checks.push(check(item, &scope, family, &captured_at, observation));
        }
    }
    let mut checked_component_ids = Vec::new();
    let mut skipped_component_ids = Vec::new();
    for check in &checks {
        let id = format!("{}/{}", check.scope, check.component_id);
        if matches!(
            check.status,
            Status::NotChecked
                | Status::SkippedByProfile
                | Status::ProbeUnavailable
                | Status::NotApplicable
        ) {
            skipped_component_ids.push(id);
        } else {
            checked_component_ids.push(id);
        }
    }
    for check in checks
        .iter()
        .filter(|row| row.status == Status::CheckFailed)
    {
        probe_errors.insert(
            format!("{}/{}", check.scope, check.component_id),
            check.reason.clone(),
        );
    }

    let selected_profiles = PROFILES
        .iter()
        .map(|(id, _, _)| *id)
        .filter(|id| profile.is_none_or(|profile| profile == *id))
        .map(str::to_owned)
        .collect();
    let selected_distros = distros
        .iter()
        .filter(|entry| entry.selected)
        .map(|entry| entry.name.clone())
        .collect();
    let profiles = PROFILES
        .into_iter()
        .map(|(id, name, description)| Profile {
            id,
            name,
            description,
            required_ids: items
                .iter()
                .filter(|item| item.required_by.iter().any(|profile| profile == id))
                .map(|item| item.id.clone())
                .collect(),
        })
        .collect();
    Ok(Snapshot {
        schema_version: "agentos.environment.snapshot.v2.1",
        probe_version: PROBE_VERSION,
        host,
        captured_at,
        profiles,
        selected_profiles,
        selected_distros,
        checked_component_ids,
        skipped_component_ids,
        probe_errors,
        checks,
        distros,
        notes,
    })
}

/// Dependencies are fixed by the bundled catalog. Unknown selections are retained
/// for the installer to explain rather than being interpreted as package names.
pub fn dependency_order(requested: &[String]) -> Result<Vec<String>, String> {
    fn visit<'a>(
        id: &'a str,
        graph: &BTreeMap<&'a str, &'a [String]>,
        path: &mut BTreeSet<&'a str>,
        done: &mut BTreeSet<&'a str>,
        output: &mut Vec<String>,
    ) -> Result<(), String> {
        if done.contains(id) {
            return Ok(());
        }
        if !path.insert(id) {
            return Err(format!("DEPENDENCY_CYCLE: {id}"));
        }
        if let Some(dependencies) = graph.get(id) {
            for dependency in *dependencies {
                visit(dependency, graph, path, done, output)?;
            }
        }
        path.remove(id);
        done.insert(id);
        output.push(id.to_owned());
        Ok(())
    }
    let items = read_catalog()?;
    let graph: BTreeMap<_, _> = items
        .iter()
        .map(|item| (item.id.as_str(), item.dependencies.as_slice()))
        .collect();
    for list in graph.values() {
        if let Some(id) = list.iter().find(|id| !graph.contains_key(id.as_str())) {
            return Err(format!("COMPONENT_NOT_FOUND: {id}"));
        }
    }
    let mut result = Vec::new();
    let mut path = BTreeSet::new();
    let mut done = BTreeSet::new();
    for id in requested {
        visit(id, &graph, &mut path, &mut done, &mut result)?;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maven_resolves_java_once_before_itself() {
        let result = dependency_order(&["maven".into(), "java".into()]).unwrap();
        assert_eq!(result, ["java", "maven"]);
    }

    #[test]
    fn browser_catalog_and_package_lock_agree() {
        let pack: Value =
            serde_json::from_str(include_str!("../../../pilot/browser/package-lock.json")).unwrap();
        let plan = read_catalog().unwrap();
        for id in ["playwright", "mall-playwright"] {
            let policy = plan
                .iter()
                .find(|item| item.id == id)
                .unwrap()
                .version_policy
                .as_ref()
                .unwrap();
            let expected = pack["packages"]["node_modules/playwright"]["version"]
                .as_str()
                .unwrap();
            assert!(matches_policy(expected, policy));
        }
    }
}

pub fn catalog(component_id: Option<&str>) -> Result<Value, String> {
    read_catalog()?;
    let raw: Value = serde_json::from_str(CATALOG).map_err(|error| error.to_string())?;
    match component_id {
        None => Ok(raw),
        Some(id) => raw
            .as_array()
            .into_iter()
            .flatten()
            .find(|item| item["id"].as_str() == Some(id))
            .cloned()
            .ok_or_else(|| format!("COMPONENT_NOT_FOUND: {id}")),
    }
}
