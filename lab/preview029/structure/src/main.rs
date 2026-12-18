//! Checks desktop accessibility structure only. No labels, values, text, keystrokes, images or process memory.
use serde_json::{json, Value};
use std::{collections::BTreeMap, env};
use windows::{
    core::{Interface, Result},
    Win32::{
        Foundation::HWND,
        System::Com::*,
        UI::{
            Accessibility::*,
            WindowsAndMessaging::{
                GetWindowThreadProcessId, IsIconic, IsWindowVisible, OBJID_CLIENT,
            },
        },
    },
};
fn kind(id: i32) -> &'static str {
    match id {
        50000 => "Button",
        50002 => "CheckBox",
        50004 => "Edit",
        50007 => "ListItem",
        50008 => "List",
        50020 => "Text",
        50023 => "Tree",
        50024 => "TreeItem",
        50028 => "DataGrid",
        50029 => "DataItem",
        50030 => "Document",
        50032 => "Window",
        50033 => "Pane",
        50025 => "Custom",
        50026 => "Group",
        _ => "Other",
    }
}
fn scope(m: &BTreeMap<&str, usize>) -> &'static str {
    if m.is_empty() {
        "empty"
    } else if m.keys().all(|x| matches!(*x, "Pane" | "Window")) {
        "containers_only"
    } else {
        "additional_controls_not_verified_as_messages"
    }
}
unsafe fn msaa(h: HWND) -> Value {
    let mut ptr = std::ptr::null_mut();
    match AccessibleObjectFromWindow(h, OBJID_CLIENT.0 as u32, &IAccessible::IID, &mut ptr) {
        Ok(()) if !ptr.is_null() => {
            let obj = IAccessible::from_raw(ptr);
            match obj.accChildCount() {
                Ok(n) => json!({"childCount":n}),
                Err(_) => json!({"status":"count_unavailable"}),
            }
        }
        _ => json!({"status":"object_unavailable"}),
    }
}
unsafe fn inspect(h: HWND, pid: u32) -> Result<Value> {
    let api: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
    let root = api.ElementFromHandle(h)?;
    let raw = api.RawViewCondition()?;
    let mut views = json!({});
    let mut panes = vec![];
    for (name, cond) in [
        ("raw", raw.clone()),
        ("control", api.ControlViewCondition()?),
        ("content", api.ContentViewCondition()?),
    ] {
        let req = api.CreateCacheRequest()?;
        req.SetTreeFilter(&raw)?;
        req.SetTreeScope(TreeScope_Element)?;
        req.SetAutomationElementMode(AutomationElementMode_None)?;
        for p in [
            UIA_ControlTypePropertyId,
            UIA_NativeWindowHandlePropertyId,
            UIA_ProcessIdPropertyId,
            UIA_IsOffscreenPropertyId,
        ] {
            req.AddProperty(p)?;
        }
        let nodes = root.FindAllBuildCache(TreeScope_Descendants, &cond, &req)?;
        let n = nodes.Length()?;
        let mut count = BTreeMap::new();
        let mut skipped = 0;
        let mut visible = 0;
        for idx in 0..n.min(4096) {
            let e = nodes.GetElement(idx)?;
            if e.CachedProcessId()? as u32 != pid {
                skipped += 1;
                continue;
            }
            let k = kind(e.CachedControlType()?.0);
            *count.entry(k).or_insert(0usize) += 1;
            if e.CachedIsOffscreen().is_ok_and(|x| !x.as_bool()) {
                visible += 1;
            }
            if name == "raw" && k == "Pane" && panes.len() < 6 {
                if let Ok(ph) = e.CachedNativeWindowHandle() {
                    if !ph.0.is_null() && ph != h && !panes.contains(&ph) {
                        panes.push(ph);
                    }
                }
            }
        }
        views[name] = json!({"descendants":n,"sampled":n.min(4096),"otherProcessSkipped":skipped,"onScreen":visible,"counts":count,"screening":scope(&count)});
    }
    let mut details = vec![];
    for pane in panes {
        if owner(pane) == pid {
            let children = api
                .ElementFromHandle(pane)
                .and_then(|el| el.FindAll(TreeScope_Descendants, &raw))
                .and_then(|x| x.Length())
                .ok();
            details.push(json!({"uiaDescendants":children,"msaaClient":msaa(pane)}));
        }
    }
    Ok(
        json!({"uia":views,"msaaRoot":msaa(h),"nativePaneCrosscheck":details,"minimized":IsIconic(h).as_bool(),"windowVisible":IsWindowVisible(h).as_bool(),"messageRead":"not_attempted","fieldsRequested":["ControlType","NativeWindowHandle","ProcessId","IsOffscreen","MSAA child count"]}),
    )
}
unsafe fn owner(h: HWND) -> u32 {
    let mut id = 0;
    GetWindowThreadProcessId(h, Some(&mut id));
    id
}

use windows::{
    core::BOOL,
    Win32::{
        Foundation::{LPARAM, RECT},
        UI::WindowsAndMessaging::{EnumWindows, GetForegroundWindow, GetWindowRect},
    },
};
struct Candidates {
    pid: u32,
    windows: Vec<HWND>,
}
unsafe extern "system" fn top_window(w: HWND, lp: LPARAM) -> BOOL {
    let own = &mut *(lp.0 as *mut Candidates);
    if owner(w) == own.pid && IsWindowVisible(w).as_bool() {
        let mut r = RECT::default();
        if GetWindowRect(w, &mut r).is_ok() && r.right - r.left >= 180 && r.bottom - r.top >= 120 {
            own.windows.push(w)
        }
    }
    BOOL(1)
}
fn all_visible(pid: u32) {
    let mut candidates = Candidates {
        pid,
        windows: vec![],
    };
    unsafe {
        EnumWindows(
            Some(top_window),
            LPARAM(&mut candidates as *mut Candidates as isize),
        )
        .expect("window enumeration failed");
        if candidates.windows.is_empty() {
            println!("[]");
            return;
        }
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .expect("COM initialization failed");
        let mut results = vec![];
        for w in candidates.windows {
            if owner(w) != pid {
                continue;
            }
            results.push(match inspect(w, pid) {
                Ok(r) => json!({"foreground":GetForegroundWindow()==w,"evidence":r}),
                Err(_) => json!({"status":"unavailable"}),
            });
        }
        CoUninitialize();
        println!("{}", json!(results));
    }
}
fn main() {
    if env::args().nth(1).as_deref() == Some("--visible") {
        let pid = env::args()
            .nth(2)
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|p| *p > 0)
            .expect("PID required");
        return all_visible(pid);
    }

    let mut args = env::args().skip(1);
    let hwnd = HWND(
        args.next()
            .and_then(|s| s.parse::<usize>().ok())
            .expect("window handle required") as *mut _,
    );
    let pid = args
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .expect("PID required");
    unsafe {
        if hwnd.0.is_null() || pid == 0 || owner(hwnd) != pid {
            eprintln!("Target mismatch");
            std::process::exit(2)
        }
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .expect("COM initialization failed");
        let result = inspect(hwnd, pid);
        CoUninitialize();
        match result {
            Ok(r) => println!("{}", r),
            Err(e) => {
                eprintln!("Structure check unavailable ({:?})", e.code());
                std::process::exit(3)
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_is_not_a_pass() {
        assert_eq!(scope(&BTreeMap::new()), "empty");
    }
    #[test]
    fn pane_only_is_not_data() {
        assert_eq!(scope(&BTreeMap::from([("Pane", 2)])), "containers_only");
    }
    #[test]
    fn list_is_not_message_proof() {
        assert_eq!(
            scope(&BTreeMap::from([("ListItem", 12)])),
            "additional_controls_not_verified_as_messages"
        );
    }
    #[test]
    fn supported_roles() {
        assert_eq!(kind(UIA_ListItemControlTypeId.0), "ListItem");
        assert_eq!(kind(UIA_TextControlTypeId.0), "Text");
        assert_eq!(kind(UIA_PaneControlTypeId.0), "Pane");
        assert_eq!(kind(UIA_CustomControlTypeId.0), "Custom");
    }
}
