//! Microsoft PAD settings only. May open the pane. No typed input,
//! editable values, arbitrary process selection, screenshots or flow content.
use serde_json::json;
use std::ffi::c_void;
use windows::{
    core::Result,
    Win32::{
        Foundation::HWND,
        System::Com::*,
        UI::{
            Accessibility::*,
            WindowsAndMessaging::{GetWindowThreadProcessId, IsWindowVisible},
        },
    },
};
#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
    fn GetApplicationUserModelId(h: *mut c_void, n: *mut u32, out: *mut u16) -> i32;
    fn CloseHandle(h: *mut c_void) -> i32;
}
unsafe fn is_pad(hwnd: HWND, pid: u32) -> bool {
    let mut owner = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut owner));
    if owner != pid || !IsWindowVisible(hwnd).as_bool() {
        return false;
    }
    let h = OpenProcess(0x1000, 0, pid);
    if h.is_null() {
        return false;
    }
    let mut buf = [0u16; 256];
    let mut n = buf.len() as u32;
    let rc = GetApplicationUserModelId(h, &mut n, buf.as_mut_ptr());
    CloseHandle(h);
    rc == 0
        && String::from_utf16_lossy(&buf[..buf.iter().position(|i| *i == 0).unwrap_or(0)])
            == "Microsoft.PowerAutomateDesktop_8wekyb3d8bbwe!PAD.Console"
}
unsafe fn inspect(hwnd: HWND, pid: u32) -> Result<()> {
    let api: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
    let root = api.ElementFromHandle(hwnd)?;
    if root.CurrentProcessId()? as u32 != pid {
        return Ok(());
    }
    let cond = api.RawViewCondition()?;

    let nodes = root.FindAll(TreeScope_Descendants, &cond)?;
    let mut panel = None;
    let mut general = false;
    let mut collection = false;
    let mut found = Vec::new();
    for n in 0..nodes.Length()?.min(2048) {
        let element = nodes.GetElement(n)?;
        if element.CurrentProcessId()? as u32 != pid || element.CurrentIsOffscreen()?.as_bool() {
            continue;
        }
        let kind = element.CurrentControlType()?.0;
        if kind == 50000
            && element.CurrentAutomationId()?.to_string() == "SettingsToggleButton"
            && matches!(
                element.CurrentName()?.to_string().as_str(),
                "设置" | "Settings"
            )
        {
            if let Ok(toggle) =
                element.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
            {
                panel = match toggle.CurrentToggleState()?.0 {
                    1 => Some(true),
                    0 => Some(false),
                    _ => None,
                };
                if panel == Some(false)
                    && std::env::args().nth(3).as_deref() == Some("--show-settings")
                    && is_pad(hwnd, pid)
                {
                    toggle.Toggle()?;
                    println!(
                        "{}",
                        json!({"navigation":"requested_settings","inputEvents":1,"changedPreferences":false})
                    );
                    return Ok(());
                }
            }
        }
        if !matches!(kind, 50019 | 50002 | 50020) {
            continue;
        }
        let label = element.CurrentName().unwrap_or_default().to_string();
        general |= matches!(label.as_str(), "常规" | "General");
        collection |= matches!(label.as_str(), "数据收集" | "Data collection");
        if kind == 50002
            && label.chars().count() <= 130
            && !label.contains('@')
            && ["agent", "mcp", "copilot", "代理", "智能体", "集成"]
                .iter()
                .any(|t| label.to_lowercase().contains(t))
        {
            found.push(label)
        }
    }
    if !is_pad(hwnd, pid) {
        return Ok(());
    }
    let visible = panel == Some(true) && general && collection;
    if !visible {
        found.clear()
    }
    println!(
        "{}",
        json!({"settingsPanelOpen":panel,"settingsTabsReadable":visible,"integrationLabels":found,"inputEvents":0})
    );
    Ok(())
}
fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if !(args.len() == 2 || (args.len() == 3 && args[2] == "--show-settings")) {
        std::process::exit(2)
    }
    let (Ok(p), Ok(raw)) = (args[0].parse::<u32>(), args[1].parse::<usize>()) else {
        std::process::exit(2)
    };
    let h = HWND(raw as *mut c_void);
    // SAFETY: verify HWND, owner PID and MSIX app ID. No access to other applications.
    unsafe {
        if !is_pad(h, p) {
            println!("{}", json!({"error":"not_verified_pad_console"}));
            std::process::exit(2)
        }
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            std::process::exit(1)
        }
        let result = inspect(h, p);
        CoUninitialize();
        if result.is_err() {
            println!("{}", json!({"error":"settings_unavailable"}));
            std::process::exit(1)
        }
    }
}
