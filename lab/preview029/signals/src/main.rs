mod events;
mod mcp;
mod notify;
use serde_json::{json, Value};
use windows::{
    Win32::{
        Storage::Packaging::Appx::GetCurrentPackageFullName,
        System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_SINGLETHREADED},
    },
    UI::Notifications::Management::UserNotificationListener,
};
fn access() -> Value {
    let mut len = 0;
    let identity = unsafe { GetCurrentPackageFullName(&mut len, None) }.0;
    let mut out = json!({"packageCheck":identity,"hasIdentity":len>0,"notificationContentsRead":false,"requestedConsent":false});
    let l = match UserNotificationListener::Current() {
        Ok(l) => l,
        Err(e) => {
            out["currentHresult"] = json!(format!("0x{:08X}", e.code().0));
            return out;
        }
    };
    out["created"] = json!(true);
    match l.GetAccessStatus() {
        Ok(access) => {
            out["permission"] = json!(match access.0 {
                0 => "unspecified",
                1 => "allowed",
                2 => "denied",
                _ => "unknown",
            })
        }
        Err(e) => out["accessCheckHresult"] = json!(format!("0x{:08X}", e.code().0)),
    }
    out
}
fn main() {
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED).unwrap();
    }
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        mcp::serve();
        unsafe { RoUninitialize() }
        return;
    }
    let out = match std::env::args().nth(1).as_deref() {
        Some("events") => {
            let args: Vec<_> = std::env::args().collect();
            events::watch(
                args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0),
                args.get(3).and_then(|s| s.parse().ok()).unwrap_or(0),
                args.get(4).and_then(|s| s.parse().ok()).unwrap_or(0),
            )
        }
        Some("toast-test") => notify::own_test(),
        _ => access(),
    };
    println!("{out}");
    unsafe { RoUninitialize() }
}
