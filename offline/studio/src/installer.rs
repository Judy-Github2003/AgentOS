use chrono::Utc;
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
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
    root_approval: Option<RootApproval>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RootApproval {
    proof: String,
    default_uid: u32,
    actor: &'static str,
}

type ApprovalMac = Hmac<Sha256>;

fn encode_signature(bytes: &[u8]) -> String {
    bytes.iter().map(|value| format!("{value:02x}")).collect()
}

fn decode_signature(value: &str) -> Option<Vec<u8>> {
    if !valid_sha256(value) {
        return None;
    }
    (0..value.len())
        .step_by(2)
        .map(|offset| u8::from_str_radix(&value[offset..offset + 2], 16).ok())
        .collect()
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
    proof_key: OnceLock<Result<[u8; 32], String>>,
}

impl Manager {
    fn approval_mac(&self, id: &str, plan: &linux::Plan) -> Result<ApprovalMac, String> {
        let key = self
            .proof_key
            .get_or_init(|| {
                let mut key = [0; 32];
                getrandom::fill(&mut key).map_err(|error| error.to_string())?;
                Ok(key)
            })
            .as_ref()
            .map_err(Clone::clone)?;
        let mut mac = ApprovalMac::new_from_slice(key).map_err(|_| "安装授权密钥无效。")?;
        mac.update(&plan.approval_payload(id)?);
        Ok(mac)
    }

    fn root_approval(&self, id: &str, plan: &linux::Plan) -> Result<RootApproval, String> {
        Ok(RootApproval {
            proof: encode_signature(&self.approval_mac(id, plan)?.finalize().into_bytes()),
            default_uid: plan.default_uid(),
            actor: "wsl-root",
        })
    }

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
        let root_approval = match &stored {
            Some(PlanItems::Guest(guest)) if guest.requires_root() => {
                Some(self.root_approval(&id, guest)?)
            }
            _ => None,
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
            root_approval,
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

    pub fn install(
        &self,
        id: &str,
        approved: bool,
        root_proof: Option<&str>,
    ) -> Result<Vec<InstallReceipt>, String> {
        if !approved {
            self.cancel(id)?;
            return Err("安装计划已取消。".into());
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
        let mut authorization_audit = None;
        if let PlanItems::Guest(guest) = &plan.items {
            if guest.requires_root() {
                let proof = root_proof
                    .and_then(decode_signature)
                    .ok_or("PERMISSION_DENIED · 系统包必须明确确认受控管理员授权。")?;
                self.approval_mac(id, guest)?
                    .verify_slice(&proof)
                    .map_err(|_| "PERMISSION_DENIED · 管理员授权与本次计划不匹配。")?;
                let audit = windows::managed_subdir(&root, "approval-audit")?;
                write_json(
                    &audit,
                    "approved",
                    &serde_json::json!({
                        "planId": id, "defaultUid": guest.default_uid(), "at": timestamp(),
                        "scope": guest.scope(), "actor": "wsl-root",
                        "reviewedTransactionSha256": encode_signature(&Sha256::digest(guest.approval_payload(id)?)),
                        "phase": "approved",
                    }),
                )?;
                authorization_audit = Some(audit);
            }
        }
        let history = windows::managed_subdir(&root, "history")?;
        let receipts = match plan.items {
            PlanItems::Guest(plan) => linux::install(plan, id),
            PlanItems::Windows(packages) => {
                let mut receipts = Vec::new();
                for package in packages {
                    let mut receipt = windows::install(&root, package);
                    receipt.plan_id = Some(id.to_owned());
                    write_json(&history, "install", &receipt)?;
                    receipts.push(receipt);
                }
                return Ok(receipts);
            }
        };
        for receipt in &receipts {
            write_json(&history, "install", receipt)?;
        }
        if let Some(dir) = authorization_audit {
            let results: Vec<_> = receipts
                .iter()
                .map(|receipt| (&receipt.component_id, &receipt.status))
                .collect();
            write_json(
                &dir,
                "finished",
                &serde_json::json!({
                    "planId":id,"at":timestamp(),"phase":"finished","results":results
                }),
            )?;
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
    plan_id: Option<String>,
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
    Ok(root
        .join("AgentOS-Discovery-Lab")
        .join(concat!("environment-", env!("CARGO_PKG_VERSION"))))
}

pub(crate) fn diagnostics_dir() -> Result<PathBuf, String> {
    report_dir("reports")
}

pub(crate) fn ce_dir() -> Result<PathBuf, String> {
    report_dir("ce-reports")
}

fn report_dir(name: &str) -> Result<PathBuf, String> {
    let lab = managed_root()?.parent().ok_or("找不到诊断目录")?.to_owned();
    let root = windows::managed_subdir(&lab, "diagnostics-027")?;
    windows::managed_subdir(&root, name)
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
        assert!(m.install(&p.id, false, None).is_err());
        assert!(!m.cancel(&p.id).unwrap());
        assert!(m.install(&p.id, true, None).is_err());
    }
}

#[cfg(test)]
mod live_acceptance {
    use super::*;

    const DEBIAN: &str = "AgentOS-Env-Debian025";

    fn package_present() -> bool {
        let mut command = std::process::Command::new(process::system_tool("wsl.exe").unwrap());
        command.args([
            "--distribution",
            DEBIAN,
            "--exec",
            "/usr/bin/dpkg-query",
            "-W",
            "--",
            "binutils",
        ]);
        process::execute(
            command,
            "normal-user package presence",
            Duration::from_secs(15),
            None,
        )
        .unwrap()
        .exit_code
            == Some(0)
    }

    #[test]
    #[ignore = "installs binutils only in the independent AgentOS-Env-Debian025 UID1000 fixture"]
    fn nonroot_approved_transaction() {
        assert_eq!(env::var("AGENTOS_025_INSTALL_SMOKE").as_deref(), Ok(DEBIAN));
        let manager = Manager::default();
        let create = || {
            manager
                .plan_for(vec!["readelf".into()], Some(DEBIAN.into()))
                .expect("provisioning plan")
        };
        let prior = package_present();
        assert!(
            !prior,
            "the installation fixture must begin without binutils"
        );
        let first = create();
        let other = create();
        assert_eq!(first.root_approval.as_ref().unwrap().default_uid, 1000);
        assert_ne!(
            first.root_approval.as_ref().unwrap().proof,
            other.root_approval.as_ref().unwrap().proof
        );
        let bad = manager.install(
            &first.id,
            true,
            Some(&other.root_approval.as_ref().unwrap().proof),
        );
        assert!(matches!(bad,Err(ref error) if error.contains("PERMISSION_DENIED")));
        assert!(!package_present());
        assert!(manager.install(&other.id, false, None).is_err());
        assert!(
            manager
                .install(
                    &other.id,
                    true,
                    Some(&other.root_approval.as_ref().unwrap().proof)
                )
                .is_err()
        );
        assert!(!package_present());
        println!(
            "{}",
            serde_json::json!({
                "defaultUid":1000, "wrongPlanProof":"DENIED", "deniedPlanReplay":"REJECTED",
                "packageInstalledAfterDenials":false, "deniedPlanIds":[first.id,other.id]
            })
        );
        let approved = create();
        let mut shown = serde_json::to_value(&approved).unwrap();
        shown["rootApproval"]["proof"] = "<redacted>".into();
        println!("{shown}");
        let proof = &approved.root_approval.as_ref().unwrap().proof;
        let receipts = manager
            .install(&approved.id, true, Some(proof))
            .expect("installation receipts");
        println!("{}", serde_json::to_string(&receipts).unwrap());
        assert_eq!(receipts.len(), 1);
        assert_eq!(receipts[0].status, "READY", "{}", receipts[0].message);
        assert_eq!(receipts[0].plan_id.as_deref(), Some(approved.id.as_str()));
        assert!(
            receipts[0]
                .logs
                .iter()
                .any(|log| log.stdout.contains("executor_uid=0"))
        );
        assert!(
            receipts[0]
                .logs
                .iter()
                .any(|log| log.stdout.trim() == "1000")
        );
        assert!(package_present());
        assert!(manager.install(&approved.id, true, Some(proof)).is_err());
    }
}
