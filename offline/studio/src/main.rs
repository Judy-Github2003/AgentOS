#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use std::{os::windows::process::CommandExt, process::Command};
#[tauri::command]
async fn control(action: String, bundle: Option<String>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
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
fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![control])
        .run(tauri::generate_context!())
        .expect("Studio launch");
}
