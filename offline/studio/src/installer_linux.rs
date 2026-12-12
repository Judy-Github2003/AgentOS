use super::{
    InstallItem, InstallReceipt, Unavailable,
    process::{CommandLog, execute, system_tool},
    timestamp,
};
use std::{
    collections::{BTreeSet, HashSet},
    process::Command,
    time::Duration,
};

const DEBIAN_REPO: &str = "https://deb.debian.org/debian/";
const FEDORA_REPO: &str = "https://docs.fedoraproject.org/en-US/quick-docs/dnf/";
const ROOT_RUNNER: &[u8] = include_bytes!("../environment/guest-package-authorized.sh");
const MAX_PREVIEW: Duration = Duration::from_secs(105);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Family {
    Debian,
    Fedora,
}

impl Family {
    fn id(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "debian" => Some(Self::Debian),
            "fedora" => Some(Self::Fedora),
            _ => None,
        }
    }
    fn method(self) -> &'static str {
        match self {
            Self::Debian => "apt",
            Self::Fedora => "dnf",
        }
    }
    fn source(self) -> &'static str {
        match self {
            Self::Debian => DEBIAN_REPO,
            Self::Fedora => FEDORA_REPO,
        }
    }
    fn binary(self) -> &'static str {
        match self {
            Self::Debian => "/usr/bin/apt-get",
            Self::Fedora => "/usr/bin/dnf",
        }
    }
}

#[derive(Clone, Copy)]
struct Component {
    name: &'static str,
    package: &'static str,
    license: &'static str,
    check: &'static [&'static str],
}

fn linux_component(family: Family, id: &str) -> Option<Component> {
    let debian = family == Family::Debian;
    let (name, package, license, check): (_, _, _, &[&str]) = match id {
        "rust" => (
            "Rust 编译器",
            "rustc",
            "MIT OR Apache-2.0",
            &["/usr/bin/rustc", "--version"],
        ),
        "cargo" => (
            "Cargo",
            "cargo",
            "MIT OR Apache-2.0",
            &["/usr/bin/cargo", "--version"],
        ),
        "cc" => (
            "C/C++ 编译器",
            if debian { "build-essential" } else { "gcc-c++" },
            "GPL-3.0-or-later WITH GCC-exception-3.1",
            &["/usr/bin/c++", "--version"],
        ),
        "clang" => (
            "Clang",
            "clang",
            "Apache-2.0 WITH LLVM-exception",
            &["/usr/bin/clang", "--version"],
        ),
        "llvm" => (
            "LLVM",
            "llvm",
            "Apache-2.0 WITH LLVM-exception",
            &["/usr/bin/llvm-config", "--version"],
        ),
        "cmake" => (
            "CMake",
            "cmake",
            "BSD-3-Clause",
            &["/usr/bin/cmake", "--version"],
        ),
        "pkg-config" => (
            "pkgconf",
            if debian {
                "pkgconf"
            } else {
                "pkgconf-pkg-config"
            },
            "ISC",
            &["/usr/bin/pkg-config", "--version"],
        ),
        "python" => (
            "Python",
            "python3",
            "Python-2.0",
            &["/usr/bin/python3", "--version"],
        ),
        "node" => ("Node.js", "nodejs", "MIT", &["/usr/bin/node", "--version"]),
        "npm" => (
            "npm",
            if debian { "npm" } else { "nodejs-npm" },
            "Artistic-2.0",
            &["/usr/bin/npm", "--version"],
        ),
        "java" => (
            "OpenJDK 17",
            if debian {
                "openjdk-17-jdk"
            } else {
                "java-17-openjdk-devel"
            },
            "GPL-2.0-only WITH Classpath-exception-2.0",
            &["/usr/bin/javac", "-version"],
        ),
        "maven" => (
            "Apache Maven",
            "maven",
            "Apache-2.0",
            &["/usr/bin/mvn", "-B", "--version"],
        ),
        "git" => ("Git", "git", "GPL-2.0-only", &["/usr/bin/git", "--version"]),
        "bpftool" => (
            "bpftool",
            "bpftool",
            "GPL-2.0-only OR BSD-2-Clause",
            &["/usr/sbin/bpftool", "version"],
        ),
        "bpftrace" => (
            "bpftrace",
            "bpftrace",
            "Apache-2.0",
            &["/usr/bin/bpftrace", "--version"],
        ),
        "libbpf" => (
            "libbpf 开发库",
            if debian { "libbpf-dev" } else { "libbpf-devel" },
            "LGPL-2.1-only OR BSD-2-Clause",
            &["/usr/bin/pkg-config", "--modversion", "libbpf"],
        ),
        "readelf" => (
            "readelf",
            "binutils",
            "GPL-3.0-or-later",
            &["/usr/bin/readelf", "--version"],
        ),
        "objdump" => (
            "objdump",
            "binutils",
            "GPL-3.0-or-later",
            &["/usr/bin/objdump", "--version"],
        ),
        "gdb" => (
            "GNU GDB",
            "gdb",
            "GPL-3.0-or-later",
            &["/usr/bin/gdb", "--version"],
        ),
        "strace" => (
            "strace",
            "strace",
            "LGPL-2.1-or-later",
            &["/usr/bin/strace", "--version"],
        ),
        "chinese-font" => (
            "Noto CJK 字体",
            if debian {
                "fonts-noto-cjk"
            } else {
                "google-noto-sans-cjk-sc-fonts"
            },
            "OFL-1.1",
            &[],
        ),
        "at-spi" => ("AT-SPI", "at-spi2-core", "LGPL-2.1-or-later", &[]),
        "pipewire" => (
            "PipeWire",
            "pipewire",
            "MIT",
            &["/usr/bin/pipewire", "--version"],
        ),
        "libei" => (
            "libei",
            if debian { "libei-dev" } else { "libei-devel" },
            "MIT",
            &["/usr/bin/pkg-config", "--modversion", "libei-1.0"],
        ),
        _ => return None,
    };
    Some(Component {
        name,
        package,
        license,
        check,
    })
}

pub(super) fn installable(id: &str, family: &str) -> bool {
    Family::id(family).is_some_and(|family| id == "rustup" || linux_component(family, id).is_some())
}

struct Target {
    name: String,
    family: Family,
    fingerprint: String,
    default_uid: u32,
}

fn wsl() -> Result<Command, String> {
    Ok(Command::new(system_tool("wsl.exe")?))
}

fn target_command(distro: &str, argv: &[&str]) -> Result<Command, String> {
    let mut command = wsl()?;
    command
        .args(["--distribution", distro, "--exec"])
        .args(argv);
    Ok(command)
}

fn registration_identity(distro: &str) -> Result<String, String> {
    let mut command = Command::new(system_tool("reg.exe")?);
    command.args([
        "query",
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss",
        "/s",
        "/v",
        "DistributionName",
    ]);
    let listing = execute(
        command,
        "WSL registration identity",
        Duration::from_secs(10),
        None,
    )?
    .checked_output()?;
    let mut key = None;
    let mut result = None;
    for row in listing.lines().map(str::trim) {
        if row.starts_with("HKEY_CURRENT_USER\\") {
            key = row.rsplit('\\').next().filter(|value| {
                value.starts_with('{') && value.ends_with('}') && value.len() == 38
            });
        } else if let Some((_, value)) = row.split_once("REG_SZ") {
            if row.starts_with("DistributionName") && value.trim() == distro {
                if result.is_some() {
                    return Err("发行版注册信息重复，无法安全确认安装范围。".into());
                }
                result = key.map(str::to_owned);
            }
        }
    }
    result.ok_or_else(|| "无法核对选中发行版的 WSL 注册记录。".into())
}

fn identify(distro: &str) -> Result<Target, String> {
    if distro.is_empty()
        || distro.len() > 120
        || distro.starts_with('-')
        || distro.chars().any(char::is_control)
        || distro.eq_ignore_ascii_case("docker-desktop")
        || distro.eq_ignore_ascii_case("docker-desktop-data")
    {
        return Err("TARGET_DISTRO_NOT_FOUND · 请选择已注册的普通 WSL 发行版。".into());
    }
    let mut listing = wsl()?;
    listing.args(["--list", "--running", "--quiet"]);
    let list = execute(
        listing,
        "WSL registered distributions",
        Duration::from_secs(15),
        None,
    )?
    .checked_output()?;
    if !list.lines().any(|line| line.trim() == distro) {
        return Err("TARGET_DISTRO_NOT_RUNNING · 请先明确启动并检查该发行版。".into());
    }
    let identity = execute(
        target_command(distro, &["/bin/cat", "/etc/os-release"])?,
        "distribution identity",
        Duration::from_secs(35),
        None,
    )?
    .checked_output()?;
    let field = |key: &str| {
        identity
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once('=')?;
                (name == key).then(|| value.trim_matches('"'))
            })
            .unwrap_or("")
    };
    let family = Family::id(field("ID"))
        .ok_or("DISTRO_UNSUPPORTED · 联网包适配器目前适用于 Debian 与 Fedora。")?;
    let uid_log = execute(
        target_command(distro, &["/usr/bin/id", "-u"])?,
        "distribution default uid",
        Duration::from_secs(15),
        None,
    )?;
    uid_log.checked_output()?;
    let uid = uid_log
        .stdout
        .trim()
        .parse::<u32>()
        .map_err(|_| "无法确认发行版默认 UID。")?;
    let machine_log = execute(
        target_command(distro, &["/bin/cat", "/etc/machine-id"])?,
        "WSL guest machine identity",
        Duration::from_secs(15),
        None,
    )?;
    let machine = machine_log.stdout.trim();
    // Imported images may have an empty machine ID until their first systemd boot.
    if machine_log.exit_code == Some(0) && !machine.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("发行版 machine-id 无法验证。".into());
    }
    let fallback = if machine.is_empty() {
        "<unset>"
    } else {
        machine
    };
    let registered = registration_identity(distro)?;
    let fingerprint = format!(
        "{registered}\n{}\n{}\n{}\n{fallback}",
        field("ID"),
        field("VERSION_ID"),
        uid
    );
    Ok(Target {
        name: distro.into(),
        family,
        fingerprint,
        default_uid: uid,
    })
}

pub(super) struct Plan {
    target: Target,
    entries: Vec<(String, Component)>,
    packages: Vec<String>,
    reviewed: Preview,
    rustup: Option<super::windows::LinuxRustup>,
}

impl Plan {
    pub(super) fn requires_root(&self) -> bool {
        !self.reviewed.pins.is_empty()
    }

    pub(super) fn approval_payload(&self, plan_id: &str) -> Result<Vec<u8>, String> {
        // Include the exact target, caller-allowed catalog IDs and resolved packages.
        let catalog_ids: Vec<_> = self
            .entries
            .iter()
            .map(|(id, _)| id.as_str())
            .chain(self.rustup.iter().map(|_| "rustup"))
            .collect();
        serde_json::to_vec(&(
            "agentos-wsl-install-2.1",
            plan_id,
            &self.target.name,
            &self.target.fingerprint,
            self.target.family.method(),
            catalog_ids,
            &self.packages,
            &self.reviewed.pins,
        ))
        .map_err(|error| error.to_string())
    }

    pub(super) fn scope(&self) -> String {
        format!("wsl:{}", self.target.name)
    }
    pub(super) fn default_uid(&self) -> u32 {
        self.target.default_uid
    }
}

pub(super) struct Prepared {
    pub items: Vec<InstallItem>,
    pub unavailable: Vec<Unavailable>,
    pub method: String,
    pub preview: Option<String>,
    pub plan: Option<Plan>,
}

struct Preview {
    logs: Vec<CommandLog>,
    pins: BTreeSet<String>,
    display: String,
}

pub(super) fn plan(distro: &str, requested: Vec<String>) -> Result<Prepared, String> {
    let target = identify(distro)?;
    let method = target.family.method().to_owned();
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    let mut packages = Vec::new();
    let mut unavailable = Vec::new();
    let mut rustup = None;
    for id in requested {
        if !seen.insert(id.clone()) {
            continue;
        }
        if id == "rustup" {
            rustup = Some(super::windows::linux_rustup_metadata()?);
            for package in ["curl", "ca-certificates"] {
                if !packages.iter().any(|name| name == package) {
                    packages.push(package.into());
                }
            }
        } else if let Some(component) = linux_component(target.family, &id) {
            if !packages.iter().any(|package| package == component.package) {
                packages.push(component.package.to_owned());
            }
            entries.push((id, component));
        } else {
            unavailable.push(Unavailable {
                component_id: id,
                reason: "此发行版的组件尚未开放自动安装。".into(),
            });
        }
    }
    if packages.is_empty() {
        return Ok(Prepared {
            items: Vec::new(),
            unavailable,
            method,
            preview: None,
            plan: None,
        });
    }
    let reviewed = preview(&target, &packages)?;
    let mut items: Vec<_> = entries
        .iter()
        .map(|(id, component)| InstallItem {
            component_id: id.clone(),
            name: component.name.into(),
            version: planned_version(target.family, &reviewed.pins, component.package)
                .unwrap_or_else(|| "已安装，执行前复验".into()),
            publisher: if target.family == Family::Debian {
                "Debian".into()
            } else {
                "Fedora Project".into()
            },
            source: target.family.source().into(),
            checksum_source: "目标发行版签名软件仓库".into(),
            sha256: String::new(),
            license: component.license.into(),
            estimated_bytes: None,
            post_check: "核对包管理器记录，运行组件本地版本命令并记录输出。".into(),
            dependencies: Vec::new(),
            scope: format!("wsl:{distro}"),
            method: method.clone(),
            actions: vec![format!(
                "{} install {}",
                target.family.method(),
                component.package
            )],
            requires_admin: !reviewed.pins.is_empty(),
            requires_restart: false,
            rollback: "系统包事务不提供自动回滚。".into(),
            risk: "仅在选定发行版执行已预览的签名软件包事务。".into(),
        })
        .collect();
    if let Some(metadata) = &rustup {
        items.push(InstallItem {
            component_id: "rustup".into(),
            name: "Rustup 与固定 Rust 工具链".into(),
            version: metadata.version.clone(),
            publisher: "Rust Project".into(),
            source: metadata.source.clone(),
            checksum_source: format!("{}.sha256", metadata.source),
            sha256: metadata.sha256.clone(),
            license: "MIT OR Apache-2.0".into(),
            estimated_bytes: Some(metadata.bytes),
            post_check: "验证 rustup、rustc、cargo 与目标三元组。".into(),
            dependencies: vec!["curl".into(), "ca-certificates".into()],
            scope: format!("wsl:{distro}"),
            method: "rustup".into(),
            actions: vec!["在 Linux 用户专属目录安装 Rustup，不改 shell 配置。".into()],
            requires_admin: !reviewed.pins.is_empty(),
            requires_restart: false,
            rollback: "暂存失败自动清理，已安装的其他工具链继续可用。".into(),
            risk: "版本化用户目录；依赖安装走已预览的发行版签名仓库。".into(),
        });
    }
    Ok(Prepared {
        items,
        unavailable,
        method,
        preview: Some(reviewed.display.clone()),
        plan: Some(Plan {
            target,
            entries,
            packages,
            reviewed,
            rustup,
        }),
    })
}

fn planned_version(family: Family, pins: &BTreeSet<String>, package: &str) -> Option<String> {
    match family {
        Family::Debian => pins.iter().find_map(|value| {
            let (name, version) = value.split_once('=')?;
            (name.split(':').next() == Some(package)).then(|| version.to_owned())
        }),
        Family::Fedora => pins.iter().find_map(|value| {
            value
                .strip_prefix(&format!("{package}-"))
                .map(str::to_owned)
        }),
    }
}

fn preview_command(target: &Target, packages: &[String]) -> Result<Command, String> {
    let mut args = vec![
        "/usr/bin/env",
        "-i",
        "PATH=/usr/bin:/bin",
        "LC_ALL=C",
        "LANG=C",
        "DEBIAN_FRONTEND=noninteractive",
        "/usr/bin/timeout",
        "--kill-after=15s",
        "85s",
        target.family.binary(),
    ];
    match target.family {
        Family::Debian => args.extend([
            "-o",
            "APT::Get::AllowUnauthenticated=false",
            "-o",
            "Acquire::AllowInsecureRepositories=false",
            "--no-remove",
            "--no-upgrade",
            "--no-install-recommends",
            "--simulate",
        ]),
        Family::Fedora => args.extend([
            "--disablerepo=*",
            "--enablerepo=fedora",
            "--enablerepo=updates",
            "--setopt=gpgcheck=1",
            "--setopt=install_weak_deps=False",
            "--color=never",
            "--assumeno",
        ]),
    }
    args.extend(["install", "--"]);
    args.extend(packages.iter().map(String::as_str));
    target_command(&target.name, &args)
}

fn authorized_command(
    target: &Target,
    plan_id: &str,
    pins: &BTreeSet<String>,
) -> Result<Command, String> {
    if plan_id.is_empty()
        || !plan_id
            .bytes()
            .all(|part| part.is_ascii_digit() || part == b'-')
        || pins.is_empty()
        || pins.len() > 128
    {
        return Err("PERMISSION_DENIED · 待执行包事务与授权格式不匹配。".into());
    }
    let mut command = wsl()?;
    command.args([
        "--distribution",
        &target.name,
        "--user",
        "root",
        "--exec",
        "/usr/bin/env",
        "-i",
        "PATH=/usr/bin:/bin",
        "LC_ALL=C",
        "LANG=C",
        "DEBIAN_FRONTEND=noninteractive",
        "/bin/sh",
        "-s",
        "--",
        plan_id,
        target.family.method(),
    ]);
    command.args(pins);
    Ok(command)
}

fn preview(target: &Target, packages: &[String]) -> Result<Preview, String> {
    let log = execute(
        preview_command(target, packages)?,
        "package manager preview",
        MAX_PREVIEW,
        None,
    )?;
    if log.timed_out || log.output_truncated {
        return Err("计划预览超时或输出超限，请缩小安装范围。".into());
    }
    let output = format!("{}\n{}", log.stdout, log.stderr);
    let pins = match target.family {
        Family::Debian => {
            log.checked_output()?;
            parse_apt(&output)?
        }
        Family::Fedora => parse_dnf(&output, log.exit_code)?,
    };
    let display = if output.trim().is_empty() {
        "包管理器未返回变更。".into()
    } else {
        output.trim().chars().take(12_000).collect()
    };
    Ok(Preview {
        logs: vec![log],
        pins,
        display,
    })
}

fn token(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('-')
        && value.len() <= 192
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".~:+_-".contains(&c))
}

fn parse_apt(output: &str) -> Result<BTreeSet<String>, String> {
    let mut result = BTreeSet::new();
    for line in output.lines().map(str::trim) {
        if line.starts_with("Remv ") || line.starts_with("Purg ") {
            return Err("VERSION_CONFLICT · 计划要求移除已有包。".into());
        }
        let Some(line) = line.strip_prefix("Inst ") else {
            continue;
        };
        let (package, metadata) = line.split_once(' ').ok_or("无法读取 APT 事务。")?;
        let metadata = metadata
            .strip_prefix('(')
            .ok_or("VERSION_CONFLICT · 计划要求升级已有包。")?;
        let version = metadata
            .split_whitespace()
            .next()
            .ok_or("APT 事务未标明版本。")?;
        if !token(package)
            || !token(version)
            || !metadata
                .split_whitespace()
                .skip(1)
                .any(|word| word.starts_with("Debian:") || word.starts_with("Debian-Security:"))
        {
            return Err("SOURCE_UNTRUSTED · APT 事务未返回 Debian 签名仓库的可识别版本。".into());
        }
        result.insert(format!("{package}={version}"));
    }
    Ok(result)
}

fn parse_dnf(output: &str, code: Option<i32>) -> Result<BTreeSet<String>, String> {
    if code != Some(0)
        && !(code == Some(1)
            && (output.contains("Operation aborted") || output.contains("Is this ok"))
            && output.contains("Transaction Summary"))
    {
        return Err(format!(
            "DNF 预览失败，退出码 {code:?}。{}",
            output.trim().chars().take(1600).collect::<String>()
        ));
    }
    let mut result = BTreeSet::new();
    let mut installing = false;
    for line in output.lines().map(str::trim) {
        if [
            "Upgrading",
            "Downgrading",
            "Removing",
            "Replacing",
            "Reinstalling",
            "Obsoleting",
        ]
        .iter()
        .any(|operation| line.starts_with(operation))
        {
            return Err("VERSION_CONFLICT · DNF 计划要求改变已有包。".into());
        }
        if line == "Transaction Summary:" {
            installing = false;
        }
        if line.starts_with("Installing") && line.ends_with(':') {
            installing = true;
            continue;
        }
        if installing {
            let row: Vec<_> = line.split_whitespace().collect();
            if row.is_empty() {
                continue;
            }
            if row.len() < 5
                || !["fedora", "updates"].contains(&row[3])
                || row[..3].iter().any(|token_value| !token(token_value))
            {
                return Err("SOURCE_UNTRUSTED · DNF 事务的包行或签名仓库无法验证。".into());
            }
            let package = row[0];
            let arch = row[1];
            let version = row[2];
            result.insert(format!("{package}-{version}.{arch}"));
        }
    }
    if output.contains("Transaction Summary") && result.is_empty() {
        return Err("DNF 事务预览有摘要，但没有可复验的软件包。".into());
    }
    Ok(result)
}

fn installed_version(
    target: &Target,
    package: &str,
    logs: &mut Vec<CommandLog>,
) -> Result<String, String> {
    let argv = match target.family {
        Family::Debian => vec![
            "/usr/bin/dpkg-query",
            "-W",
            "-f",
            "\u{24}{db:Status-Abbrev}\t\u{24}{Version}\n",
            "--",
            package,
        ],
        Family::Fedora => vec![
            "/usr/bin/rpm",
            "-q",
            "--qf",
            "%{VERSION}-%{RELEASE}.%{ARCH}\n",
            "--",
            package,
        ],
    };
    let log = execute(
        target_command(&target.name, &argv)?,
        "installed package version",
        Duration::from_secs(20),
        None,
    )?;
    let status = log.checked_output();
    let output = log.stdout.clone();
    logs.push(log);
    status?;
    match target.family {
        Family::Debian => output
            .strip_prefix("ii ")
            .and_then(|rest| rest.split_once('\t'))
            .map(|(_, version)| version.trim().to_owned())
            .ok_or_else(|| "dpkg 未确认该包处于完整安装状态。".into()),
        Family::Fedora => Ok(output.trim().to_owned()),
    }
}

fn result_status(message: &str) -> &'static str {
    if message.starts_with("VERSION_CONFLICT") {
        "VERSION_CONFLICT"
    } else if message.starts_with("POSTCHECK_FAILED") {
        "POSTCHECK_FAILED"
    } else if message.starts_with("PERMISSION_DENIED") {
        "PERMISSION_DENIED"
    } else {
        "INSTALL_FAILED"
    }
}

fn execute_transaction(
    plan: &Plan,
    plan_id: &str,
    logs: &mut Vec<CommandLog>,
) -> Result<bool, String> {
    let fresh = identify(&plan.target.name)?;
    if fresh.fingerprint != plan.target.fingerprint {
        return Err("VERSION_CONFLICT · 发行版版本或默认 UID 已变化，请重新生成计划。".into());
    }
    let reviewed = preview(&fresh, &plan.packages)?;
    logs.extend(reviewed.logs);
    if reviewed.pins != plan.reviewed.pins {
        return Err("VERSION_CONFLICT · 软件包事务已变化，请重新预览审批。".into());
    }
    if reviewed.pins.is_empty() {
        return Ok(true);
    }
    let log = execute(
        authorized_command(&fresh, plan_id, &reviewed.pins)?,
        &format!("approved package transaction ({plan_id})"),
        Duration::from_secs(630),
        Some(ROOT_RUNNER),
    )?;
    let marker = format!("AGENTOS_APPROVED_PLAN={plan_id} executor_uid=0");
    if !log.stdout.lines().any(|line| line == marker) {
        logs.push(log);
        return Err("PERMISSION_DENIED · 受控 WSL 安装器未能启动或验证授权边界。".into());
    }
    let outcome = log.checked_output();
    logs.push(log);
    outcome.map(|_| false)
}

pub(super) fn install(plan: Plan, plan_id: &str) -> Vec<InstallReceipt> {
    let started_at = timestamp();
    let mut logs = plan.reviewed.logs.clone();
    let operation = execute_transaction(&plan, plan_id, &mut logs).and_then(|already_present| {
        let check = execute(
            target_command(&plan.target.name, &["/usr/bin/id", "-u"])?,
            "post-check default guest UID",
            Duration::from_secs(15),
            None,
        )?;
        let expected = plan.target.default_uid.to_string();
        let success = check.exit_code == Some(0) && check.stdout.trim() == expected;
        logs.push(check);
        if !success {
            return Err("POSTCHECK_FAILED · 默认访客用户身份已变更。".into());
        }
        Ok(already_present)
    });
    let mut receipts = Vec::new();
    for (index, (id, component)) in plan.entries.iter().enumerate() {
        let mut checks = Vec::new();
        let (status, version, message) = match &operation {
            Err(error) => (result_status(error), String::new(), error.clone()),
            Ok(already_present) => {
                match installed_version(&plan.target, component.package, &mut checks) {
                    Err(error) => ("POSTCHECK_FAILED", String::new(), error),
                    Ok(version) => {
                        let result = if component.check.is_empty() {
                            Ok(format!("包管理器确认安装 {version}。"))
                        } else {
                            target_command(&plan.target.name, component.check)
                                .and_then(|command| {
                                    execute(
                                        command,
                                        "installed component post-check",
                                        Duration::from_secs(22),
                                        None,
                                    )
                                })
                                .and_then(|check| {
                                    let result = check.checked_output();
                                    checks.push(check);
                                    result
                                })
                        };
                        let result = result.and_then(|mut detail| {
                            if id == "readelf" {
                                let sample = execute(
                                    target_command(
                                        &plan.target.name,
                                        &["/usr/bin/readelf", "--file-header", "/bin/true"],
                                    )?,
                                    "read-only ELF header fixture",
                                    Duration::from_secs(15),
                                    None,
                                )?;
                                let header = sample.stdout.contains("ELF Header:");
                                let output = sample.checked_output();
                                checks.push(sample);
                                output?;
                                if !header {
                                    return Err("ELF 样例输出缺少有效文件头。".into());
                                }
                                detail.push_str("\nELF header verified on /bin/true.");
                            }
                            Ok(detail)
                        });
                        match result {
                            Ok(detail) => (
                                if *already_present {
                                    "ALREADY_READY"
                                } else {
                                    "READY"
                                },
                                version,
                                detail,
                            ),
                            Err(error) => ("POSTCHECK_FAILED", version, error),
                        }
                    }
                }
            }
        };
        if index == 0 {
            logs.append(&mut checks);
            checks = std::mem::take(&mut logs);
        }
        receipts.push(InstallReceipt {
            component_id: id.clone(),
            name: component.name.into(),
            version,
            status: status.into(),
            started_at: started_at.clone(),
            finished_at: timestamp(),
            source: plan.target.family.source().into(),
            sha256: String::new(),
            license: component.license.into(),
            message,
            install_path: component.check.first().map(|path| (*path).to_owned()),
            plan_id: Some(plan_id.to_owned()),
            scope: format!("wsl:{}", plan.target.name),
            method: plan.target.family.method().into(),
            logs: checks,
        });
    }
    if let Some(metadata) = &plan.rustup {
        let mut rust_logs = if plan.entries.is_empty() {
            logs
        } else {
            Vec::new()
        };
        let result = operation
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|_| install_rustup(&plan.target, metadata, &mut rust_logs));
        let (status, detail) = match result {
            Ok(output) => (
                if output
                    .lines()
                    .any(|line| line == "AGENTOS_RUSTUP_ALREADY_READY")
                {
                    "ALREADY_READY"
                } else {
                    "READY"
                },
                output,
            ),
            Err(error) => (result_status(&error), error),
        };
        receipts.push(InstallReceipt {
            component_id: "rustup".into(),
            name: "Rustup 与固定 Rust 工具链".into(),
            version: metadata.version.clone(),
            status: status.into(),
            started_at,
            finished_at: timestamp(),
            source: metadata.source.clone(),
            sha256: metadata.sha256.clone(),
            license: "MIT OR Apache-2.0".into(),
            message: detail,
            install_path: None,
            plan_id: Some(plan_id.to_owned()),
            scope: format!("wsl:{}", plan.target.name),
            method: "rustup".into(),
            logs: rust_logs,
        });
    }
    receipts
}

fn install_rustup(
    target: &Target,
    lock: &super::windows::LinuxRustup,
    logs: &mut Vec<CommandLog>,
) -> Result<String, String> {
    let bytes = lock.bytes.to_string();
    let args = [
        "/usr/bin/timeout",
        "--kill-after=15s",
        "1100s",
        "/bin/sh",
        "-s",
        "--",
        &lock.source,
        &lock.sha256,
        &bytes,
        &lock.version,
        &lock.bootstrap_version,
        &lock.manifest_sha256,
    ];
    let script = include_str!("../environment/guest-rustup-install.sh");
    let outcome = execute(
        target_command(&target.name, &args)?,
        "isolated verified Linux rustup",
        Duration::from_secs(1130),
        Some(script.as_bytes()),
    )?;
    let output = outcome.checked_output();
    logs.push(outcome);
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn apt_pins_new_signed_packages_and_rejects_upgrade_or_untrusted_origin() {
        let safe = "Inst git (1:2.47.3-0+deb13u1 Debian:13.1/stable-security [amd64])";
        assert!(parse_apt(safe).unwrap().contains("git=1:2.47.3-0+deb13u1"));
        assert!(parse_apt("Inst git [2.42] (2.43 Debian:13/stable [amd64])").is_err());
        assert!(parse_apt("Inst git (2.43 ThirdParty:unstable [amd64])").is_err());
        assert!(parse_apt("Remv git").is_err());
    }
    #[test]
    fn dnf_pins_new_packages_and_refuses_forbidden_transactions() {
        let safe = "Installing:\n clang x86_64 22.1.0-1.fc45 fedora 20 M\nTransaction Summary:\nOperation aborted by the user.";
        assert!(
            parse_dnf(safe, Some(1))
                .unwrap()
                .contains("clang-22.1.0-1.fc45.x86_64")
        );
        assert!(parse_dnf(&safe.replace("Installing:", "Upgrading:"), Some(1)).is_err());
        assert!(parse_dnf(&safe.replace(" fedora ", " custom "), Some(1)).is_err());
    }
}
