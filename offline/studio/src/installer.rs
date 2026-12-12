use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

#[path = "installer_linux.rs"]
mod linux;
#[path = "installer_process.rs"]
mod process;
#[path = "installer_windows.rs"]
mod windows;

use process::CommandLog;

const PLAN_AGE: Duration = Duration::from_secs(15 * 60);
const MAX_PLANS: usize = 12;
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallItem {
    component_id: String,
    name: String,
    version: String,
    publisher: String,
    source: String,
    checksum_source: String,
    sha256: String,
    license: String,
    estimated_bytes: Option<u64>,
    post_check: String,
    dependencies: Vec<String>,
    scope: String,
    method: String,
    actions: Vec<String>,
    requires_admin: bool,
    requires_restart: bool,
    rollback: String,
    risk: String,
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
    scope: String,
    method: String,
    transaction_preview: Option<String>,
}

enum PlanItems {
    Windows(Vec<windows::Package>),
    Guest(linux::Plan),
}

struct Plan {
    created_at: Instant,
    items: PlanItems,
}

#[derive(Default)]
pub struct Manager {
    plans: Mutex<HashMap<String, Plan>>,
    active: Mutex<()>,
}

impl Manager {
    pub fn plan_for(
        &self,
        requested: Vec<String>,
        distro: Option<String>,
    ) -> Result<InstallPlan, String> {
        if requested.len() > 48 || requested.iter().any(|id| id.len() > 80) {
            return Err("所选组件超出范围".into());
        }
        let id = unique_id();
        let (items, unavailable, scope, method, transaction_preview, stored) = match distro {
            Some(distro) => {
                let guest = linux::plan(&distro, requested)?;
                (
                    guest.items,
                    guest.unavailable,
                    format!("wsl:{distro}"),
                    guest.method,
                    guest.preview,
                    guest.plan.map(PlanItems::Guest),
                )
            }
            None => {
                let (entries, unavailable) = windows::plan(requested)?;
                let items = entries.iter().map(InstallItem::from).collect();
                let stored = (!entries.is_empty()).then_some(PlanItems::Windows(entries));
                (
                    items,
                    unavailable,
                    "windows".into(),
                    "managed".into(),
                    None,
                    stored,
                )
            }
        };
        if let Some(items) = stored {
            let mut plans = self.plans.lock().map_err(|_| "安装管理器暂不可用")?;
            plans.retain(|_, plan| plan.created_at.elapsed() < PLAN_AGE);
            if plans.len() >= MAX_PLANS {
                return Err("待确认计划过多，请等待旧计划过期后重试。".into());
            }
            plans.insert(
                id.clone(),
                Plan {
                    created_at: Instant::now(),
                    items,
                },
            );
        }
        Ok(InstallPlan {
            id,
            items,
            unavailable,
            scope,
            method,
            transaction_preview,
        })
    }

    pub fn cancel(&self, id: &str) -> Result<bool, String> {
        Ok(self
            .plans
            .lock()
            .map_err(|_| "安装管理器暂不可用")?
            .remove(id)
            .is_some())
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
            .ok_or("计划已执行或过期，请重新生成。")?;
        let root = managed_root()?;
        let history = windows::managed_subdir(&root, "history")?;
        let receipts = match plan.items {
            PlanItems::Guest(plan) => linux::install(plan),
            PlanItems::Windows(packages) => {
                let mut receipts = Vec::new();
                for package in packages {
                    let receipt = windows::install(&root, package);
                    write_json(&history, "install", &receipt)?;
                    receipts.push(receipt);
                }
                return Ok(receipts);
            }
        };
        for receipt in &receipts {
            write_json(&history, "install", receipt)?;
        }
        Ok(receipts)
    }
}

#[derive(Clone, Deserialize, Serialize)]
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
    #[serde(default)]
    scope: String,
    #[serde(default)]
    method: String,
    #[serde(default)]
    logs: Vec<CommandLog>,
}

pub fn history() -> Result<Vec<InstallReceipt>, String> {
    let dir = managed_root()?.join("history");
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(message(error)),
    };
    if !windows::trusted_directory(&dir) {
        return Err("安装历史目录已重定向。".into());
    }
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
        .take(50)
        .map(|path| serde_json::from_slice(&fs::read(path).map_err(message)?).map_err(message))
        .collect()
}

pub fn export(snapshot: serde_json::Value) -> Result<String, String> {
    let data = serde_json::to_vec_pretty(&snapshot).map_err(message)?;
    if data.len() > 4 * 1024 * 1024 || !snapshot.is_object() {
        return Err("诊断报告格式无效或超出大小限制".into());
    }
    let dir = windows::managed_subdir(&managed_root()?, "diagnostics")?;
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
    Ok(root.join("AgentOS-Discovery-Lab").join("environment-0.2.4"))
}

pub fn linux_installable(id: &str, family: &str) -> bool {
    linux::installable(id, family)
}

pub use windows::{managed_executable, managed_probe, managed_version};

fn valid_version(version: &str) -> bool {
    !version.is_empty()
        && version.len() < 90
        && version
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-+_".contains(&byte))
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_plan_is_deduplicated_and_topologically_ordered() {
        let m = Manager::default();
        let p = m
            .plan_for(
                vec![
                    "rust".into(),
                    "cargo".into(),
                    "cc".into(),
                    "invalid.exe".into(),
                ],
                None,
            )
            .unwrap();
        let ids: Vec<_> = p
            .items
            .iter()
            .map(|item| item.component_id.as_str())
            .collect();
        assert_eq!(ids, ["clang", "rust"]);
        assert_eq!(p.unavailable[0].component_id, "invalid.exe");
        assert!(m.install(&p.id, false).is_err());
        assert!(m.cancel(&p.id).unwrap());
        assert!(m.install(&p.id, true).is_err());
    }
}

#[cfg(test)]
mod live_acceptance {
    use super::*;

    // Deliberately ignored during ordinary tests; explicit operator invocation performs installs.
    #[test]
    #[ignore = "performs approved installation in the release's managed directories or a named disposable WSL test distro"]
    fn toolchain_install_live() {
        let mode = env::var("AGENTOS_024_INSTALL_SMOKE").expect("select a dedicated test scope");
        let (components, distro) = match mode.as_str() {
            "windows" => (vec!["clang", "rust", "git", "python", "pnpm", "node"], None),
            "windows-extra" => (vec!["cmake", "frida", "java", "maven"], None),
            "debian-build" => (vec!["cc"], Some("AgentOS-Toolchain-Debian024".into())),
            "debian" => (vec!["strace"], Some("AgentOS-Toolchain-Debian024".into())),
            "fedora" => (vec!["strace"], Some("AgentOS-Toolchain-Fedora024".into())),
            "linux-rustup" => (vec!["rustup"], Some("AgentOS-Toolchain-Debian024".into())),
            _ => panic!("unexpected installation smoke scope"),
        };
        let manager = Manager::default();
        let plan = manager
            .plan_for(components.into_iter().map(str::to_owned).collect(), distro)
            .expect("provisioning plan");
        assert!(plan.unavailable.is_empty());
        println!("{}", serde_json::to_string(&plan).unwrap());
        assert!(manager.install(&plan.id, false).is_err());
        let receipts = manager
            .install(&plan.id, true)
            .expect("installation receipts");
        println!("{}", serde_json::to_string(&receipts).unwrap());
        assert!(!receipts.is_empty());
        for receipt in &receipts {
            assert!(
                matches!(receipt.status.as_str(), "READY" | "ALREADY_READY"),
                "{}: {} ({})",
                receipt.component_id,
                receipt.status,
                receipt.message
            );
        }
    }
}
