#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod automation;
mod business_pack;
mod remote;

#[tauri::command]
async fn remote_control(request: serde_json::Value) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || remote::request(request))
        .await
        .map_err(|_| "远程服务已中断，请核实设备状态。".to_owned())?
}
mod live;
mod discovery_center;
mod environment;
mod gitea_trial;
mod installer;
mod lab_center;
mod local_exec;
mod pad;
mod pad_mcp;

#[tauri::command]
async fn desktop_center(action: String, args: serde_json::Value) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || agentos_desktop::request(&action, args, false))
        .await
        .map_err(|_| "desktop_unavailable".to_string())?
}
mod release_bundle;
mod snapshots;
mod studio_update;

#[tauri::command]
async fn pad_center(action: String, input: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || pad::request(&action, &input))
        .await
        .map_err(|_| "Windows 自动化检查已中断。".to_string())?
}

#[tauri::command]
async fn notion_center(action: String, input: serde_json::Value) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || notion030::studio(&action, input))
        .await
        .map_err(|_| "Notion 技能操作未完成".to_owned())?
}

#[tauri::command]
async fn discover_api(input: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || discovery_center::import(input))
        .await
        .map_err(|_| "接口分析已中断".to_owned())?
}

#[tauri::command]
async fn lab_center(action: String, id: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || lab_center::request(&action, &id))
        .await
        .map_err(|_| "工具检查已中断".to_owned())?
}

#[tauri::command]
async fn studio_update(action: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || studio_update::request(&action))
        .await
        .map_err(|_| "更新操作已中断".to_owned())?
}

use std::{os::windows::process::CommandExt, process::Command, sync::Arc};
#[tauri::command]
async fn control(action: String, bundle: Option<String>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let gateway = match action.as_str() {
            "gateway-start" | "providers" | "policy" | "audit" | "connections" => {
                Some(vec![action.clone()])
            }
            "client-http" | "client-stdio" | "client-external" => Some(vec![
                "client".into(),
                bundle.clone().ok_or("请求为空")?,
                action.trim_start_matches("client-").into(),
            ]),
            "connection-save" | "connection-remove" => Some(vec![
                "connection".into(),
                action.trim_start_matches("connection-").into(),
                bundle.clone().ok_or("连接参数为空")?,
            ]),
            "profile-test" => {
                let host = bundle
                    .as_deref()
                    .filter(|s| matches!(*s, "codex" | "deepseek" | "claude"))
                    .ok_or("未知 AI 客户端")?;
                Some(vec![action.clone(), host.into()])
            }
            "profile" | "profile-user" | "permission" => {
                let value: serde_json::Value =
                    serde_json::from_str(&bundle.clone().ok_or("参数为空")?)
                        .map_err(|e| e.to_string())?;
                let host = value["host"]
                    .as_str()
                    .filter(|s| matches!(*s, "codex" | "deepseek" | "claude" | "studio"))
                    .ok_or("未知 Host")?;
                let mode = value["mode"]
                    .as_str()
                    .filter(|s| {
                        matches!(*s, "enable" | "disable" | "preview" | "apply" | "rollback")
                    })
                    .ok_or("未知操作")?;
                Some(vec![action.clone(), host.into(), mode.into()])
            }
            _ => None,
        };
        if let Some(args) = gateway {
            let path = std::env::current_exe()
                .map_err(|e| e.to_string())?
                .with_file_name("agentos-pilotd.exe");
            let output = Command::new(path)
                .args(args)
                .creation_flags(0x08000000)
                .output()
                .map_err(|e| e.to_string())?;
            return if output.status.success() {
                Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
            } else {
                Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
            };
        }
        if action.starts_with("acp-") {
            let exe = std::env::current_exe()
                .map_err(|e| e.to_string())?
                .with_file_name("agentosd.exe");
            let mut cmd = Command::new(exe);
            cmd.arg(&action).creation_flags(0x08000000);
            match action.as_str() {
                "acp-install" => {
                    cmd.arg(bundle.ok_or("请输入 ACP 目录")?);
                }
                "acp-toggle" => {
                    let d: serde_json::Value =
                        serde_json::from_str(&bundle.ok_or("请输入 ACP 参数")?)
                            .map_err(|e| e.to_string())?;
                    cmd.arg(d["id"].as_str().ok_or("缺少 ACP ID")?)
                        .arg(d["mode"].as_str().ok_or("缺少启用状态")?);
                }
                "acp-rollback" => (),
                _ => return Err("未知 ACP 操作".into()),
            }
            let out = cmd.output().map_err(|e| e.to_string())?;
            return if out.status.success() {
                Ok(String::from_utf8_lossy(&out.stdout).trim().into())
            } else {
                Err(String::from_utf8_lossy(&out.stderr).trim().into())
            };
        }
        if ![
            "preflight",
            "status",
            "health",
            "install",
            "start",
            "stop",
            "backup",
            "update",
            "rollback",
            "verify",
            "host-config",
            "tools",
            "tool-health",
        ]
        .contains(&action.as_str())
        {
            return Err("未知操作".into());
        }
        let exe = std::env::current_exe()
            .map_err(|e| e.to_string())?
            .with_file_name("agentosd.exe");
        let mut command = Command::new(exe);
        command.creation_flags(0x08000000).arg(&action);
        if ["install", "update", "verify"].contains(&action.as_str()) {
            command.arg(
                bundle
                    .filter(|p| !p.trim().is_empty())
                    .ok_or("请输入离线包目录")?,
            );
        }
        let output = command.output().map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn environment_scan(
    profile: Option<String>,
    distro: Option<String>,
    distro_names: Option<Vec<String>>,
    include_stopped: Option<bool>,
    validate_owned: Option<bool>,
    source_snapshot_id: Option<String>,
) -> Result<serde_json::Value, String> {
    if include_stopped == Some(true) {
        return Err("请明确选择要启动并检查的 WSL 发行版。".into());
    }
    if distro.is_some() && distro_names.is_some() {
        return Err("请使用一个发行版选择参数。".into());
    }
    if source_snapshot_id
        .as_deref()
        .is_some_and(|id| !snapshots::valid_id(id))
    {
        return Err("快照来源编号无效。".into());
    }
    let selected = distro_names.unwrap_or_else(|| distro.into_iter().collect());
    tauri::async_runtime::spawn_blocking(move || {
        let snapshot = environment::scan(
            profile.as_deref(),
            &selected,
            validate_owned.unwrap_or(false),
        )?;
        let mut value = serde_json::to_value(&snapshot).map_err(|error| error.to_string())?;
        let id = snapshots::new_scan_id()?;
        value["scanId"] = id.clone().into();
        value["sourceSnapshotId"] = source_snapshot_id.into();
        match snapshots::store(&id, &value, &installer::history().unwrap_or_default()) {
            Ok(()) => value["snapshotId"] = id.into(),
            Err(error) => value["snapshotWarning"] = error.into(),
        }
        Ok(value)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
fn environment_catalog(component_id: Option<String>) -> Result<serde_json::Value, String> {
    environment::catalog(component_id.as_deref())
}

#[tauri::command]
fn environment_dependencies(component_ids: Vec<String>) -> Result<Vec<String>, String> {
    environment::dependency_order(&component_ids)
}

#[tauri::command]
fn environment_snapshot_list() -> Result<Vec<serde_json::Value>, String> {
    snapshots::list()
}

#[tauri::command]
fn environment_snapshot_diff(before: String, after: String) -> Result<serde_json::Value, String> {
    snapshots::diff(&before, &after)
}

#[tauri::command]
async fn environment_plan(
    state: tauri::State<'_, Arc<installer::Manager>>,
    component_ids: Vec<String>,
    distro: Option<String>,
) -> Result<installer::InstallPlan, String> {
    let manager = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let ordered = environment::dependency_order(&component_ids)?;
        manager.plan_for(ordered, distro)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
fn environment_cancel(
    state: tauri::State<'_, Arc<installer::Manager>>,
    plan_id: String,
) -> Result<bool, String> {
    state.cancel(&plan_id)
}

#[tauri::command]
async fn environment_install(
    state: tauri::State<'_, Arc<installer::Manager>>,
    plan_id: String,
    approved: bool,
    root_proof: Option<String>,
) -> Result<Vec<installer::InstallReceipt>, String> {
    let manager = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        manager.install(&plan_id, approved, root_proof.as_deref())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
fn environment_history() -> Result<Vec<installer::InstallReceipt>, String> {
    installer::history()
}

#[tauri::command]
fn environment_export(snapshot: serde_json::Value) -> Result<String, String> {
    installer::export(snapshot)
}

fn command_line() -> Option<i32> {
    if let Some(status) = remote::askpass() { return Some(status); }
    let flag = std::env::args_os().nth(1)?;
    let result: Result<serde_json::Value, String> = match flag.to_str()? {
        "--desktop-agent-mcp" if std::env::args_os().len() == 2 => return Some(agentos_desktop::mcp::serve_agent()),
        "--desktop-mcp" if std::env::args_os().len() == 2 => return Some(agentos_desktop::mcp::serve()),
        "--desktop-window-worker" if std::env::args_os().len() == 2 => return Some(agentos_desktop::window_worker()),
        "--desktop-worker" if std::env::args_os().len() == 2 => return Some(agentos_desktop::worker()),
        "--live-check" if std::env::args_os().len() == 2 => live::request("check"),
        "--remote-mcp" => return Some(remote::serve()),
        "--api" => return Some(automation::command_line()),
        "--pad-mcp" => return Some(if std::env::args_os().len()==2 {pad_mcp::serve()} else {2}),
        "--verify-bundle" => (|| {
            let root = local_exec::root()?;
            let sha = release_bundle::verify(&root, env!("CARGO_PKG_VERSION"))?;
            lab_center::verify(&root)?;
            let skills = notion030::verify_library()?;
            Ok(serde_json::json!({"verified":true,"manifest":sha,"mcpServers":lab_center::count(),"builtinSkills":skills}))
        })(),
        "--verify-trial" => lab_center::request("trial", ""),
        "--check-updates" => studio_update::request("check"),
        _ => return None,
    };
    Some(match result {
        Ok(v) => {
            println!("{v}");
            0
        }
        Err(msg) => {
            eprintln!("{msg}");
            1
        }
    })
}

fn main() {
    if let Some(code) = command_line() {
        std::process::exit(code);
    }
    tauri::Builder::default()
        .manage(Arc::new(installer::Manager::default()))
        .manage(environment::tool_center::Center::default())
        .invoke_handler(tauri::generate_handler![
            control,
            pad_center,
            desktop_center,
            remote_control,
            business_pack::choose_business_pack,
            business_pack::preview_business_pack,
            business_pack::review_business_evidence,
            business_pack::generate_business_pack,
            live::live_center,
            discover_api,
            notion_center,
            lab_center,
            studio_update,
            environment::tool_center::tool_center,
            environment::diagnostics::diagnostics_run,
            environment::diagnostics::diagnostics_latest,
            environment::diagnostics::ce_lab::ce_lab_run,
            environment::diagnostics::ce_lab::ce_lab_prepare,
            environment::diagnostics::ce_lab::ce_lab_latest,
            environment::diagnostics::ce_lab::ce_lab_open_folder,
            environment_scan,
            environment_plan,
            environment_install,
            environment_history,
            environment_export,
            environment_snapshot_list,
            environment_snapshot_diff,
            environment_cancel,
            environment_catalog,
            environment_dependencies
        ])
        .run(tauri::generate_context!())
        .expect("Studio launch");
}
