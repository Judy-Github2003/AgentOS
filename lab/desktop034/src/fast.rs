//! Single-window actions for the desktop agent. No injected keys, pointer or pixel reads.
use super::{Link, R};
use serde_json::{json, Value};
use std::{
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::HWND as Handle,
    System::{Com::*, Variant::VARIANT},
    UI::Accessibility::*,
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        GetWindowTextLengthW, GetWindowTextW, IsZoomed, ShowWindowAsync, SW_MAXIMIZE, SW_RESTORE,
    },
};

fn receipt(action: &str, result: &str, dispatched: bool) -> Value {
    let unknown = result == "UNKNOWN";
    json!({
        "action": action,
        "method": if action == "tab" {"uia_tab"} else {"win32_window"},
        "result": result,
        "status": if unknown {"UNKNOWN"} else {"verified"},
        "reason": if unknown {"unconfirmed"} else {""},
        "dispatched": dispatched,
        "businessVerified": false,
    })
}

pub(super) fn perform(link: &Link, args: &Value) -> R<Value> {
    if !link.write {
        return Err("read_only".into());
    }
    if !link.live() {
        return Err("session_changed".into());
    }
    match args["action"].as_str() {
        Some("tab") => {
            let title = args["title"]
                .as_str()
                .map(str::trim)
                .ok_or("invalid_title")?;
            if title.is_empty()
                || title.chars().count() > 4096
                || title.chars().any(char::is_control)
            {
                return Err("invalid_title".into());
            }
            unsafe {
                CoInitializeEx(None, COINIT_MULTITHREADED)
                    .ok()
                    .map_err(|_| "uia_init")?;
                // Keep the COM references on this thread and release before uninitializing.
                let result = switch_tab(link, title);
                CoUninitialize();
                result
            }
        }
        Some(action @ ("maximize" | "restore")) if args.get("title").is_none() => {
            resize(link, action)
        }
        _ => Err("invalid_action".into()),
    }
}

fn resize(link: &Link, action: &str) -> R<Value> {
    let hwnd = link.target.hwnd as HWND;
    let maximize = action == "maximize";
    let matches = || unsafe { (IsZoomed(hwnd) != 0) == maximize };
    if matches() {
        return if link.live() {
            Ok(receipt(action, "unchanged", false))
        } else {
            Err("window_changed".into())
        };
    }
    if !link.live() {
        return Err("session_changed".into());
    }
    let accepted =
        unsafe { ShowWindowAsync(hwnd, if maximize { SW_MAXIMIZE } else { SW_RESTORE }) };
    if accepted == 0 {
        return Err("window_dispatch_failed".into());
    }
    let until = Instant::now() + Duration::from_millis(850);
    while link.live() {
        if matches() && link.live() {
            return Ok(receipt(
                action,
                if maximize { "maximized" } else { "restored" },
                true,
            ));
        }
        if Instant::now() >= until {
            break;
        }
        thread::sleep(Duration::from_millis(4));
    }
    Ok(receipt(action, "UNKNOWN", true))
}

// Inactive Chrome tabs append a changing memory-usage field to their accessible name.
// Only strip that particular field, only for Chrome, and still require exactly one hit.
pub(super) fn tab_label(name: &str) -> &str {
    let actual = name.trim();
    for tag in [" - 内存用量 - ", " - Memory usage - "] {
        let Some((prefix, suffix)) = actual.rsplit_once(tag) else {
            continue;
        };
        let Some((amount, unit)) = suffix.split_once(' ') else {
            continue;
        };
        if !prefix.trim().is_empty()
            && matches!(unit, "B" | "KB" | "MB" | "GB" | "TB")
            && amount.starts_with(|c: char| c.is_ascii_digit())
            && amount.ends_with(|c: char| c.is_ascii_digit())
            && amount
                .bytes()
                .all(|b| b.is_ascii_digit() || b == b',' || b == b'.')
        {
            return prefix.trim_end();
        }
    }
    actual
}
fn name_matches(name: &str, requested: &str, chrome: bool) -> bool {
    if chrome {
        tab_label(name) == tab_label(requested)
    } else {
        name.trim() == requested
    }
}

fn switch_verb(s: &str) -> bool {
    s.trim() == "切换" || s.trim().eq_ignore_ascii_case("switch")
}

fn unique<T>(items: impl Iterator<Item = R<(T, String)>>, title: &str, chrome: bool) -> R<T> {
    let mut hit = None;
    for item in items {
        let (element, name) = item?;
        if name_matches(&name, title, chrome) {
            if hit.is_some() {
                return Err("ambiguous".into());
            }
            hit = Some(element);
        }
    }
    hit.ok_or_else(|| "not_found".into())
}

fn caption(hwnd: HWND) -> R<Vec<u16>> {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if !(1..=32768).contains(&len) {
            return Err("window_changed".into());
        }
        let mut buf = vec![0u16; len as usize + 2];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), len + 2);
        if n <= 0 || n > len {
            return Err("window_changed".into());
        }
        buf.truncate(n as usize);
        Ok(buf)
    }
}

unsafe fn switch_tab(link: &Link, title: &str) -> R<Value> {
    let hwnd = link.target.hwnd as HWND;
    let initial = caption(hwnd)?;
    let chrome = link.target.app.eq_ignore_ascii_case("chrome.exe");
    let uia: IUIAutomation =
        CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map_err(|_| "uia_init")?;
    let root = uia
        .ElementFromHandle(Handle(hwnd))
        .map_err(|_| "window_changed")?;
    let query = uia
        .CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_TabItemControlTypeId.0),
        )
        .map_err(|_| "uia_read")?;
    let cache = uia.CreateCacheRequest().map_err(|_| "uia_read")?;
    cache
        .AddProperty(UIA_NamePropertyId)
        .map_err(|_| "uia_read")?;
    let tabs = root
        .FindAllBuildCache(TreeScope_Descendants, &query, &cache)
        .map_err(|_| "uia_read")?;
    let total = tabs.Length().map_err(|_| "uia_read")?;
    if !(0..=512).contains(&total) {
        return Err("truncated".into());
    }
    let tab = unique(
        (0..total).map(|i| {
            let item = tabs.GetElement(i).map_err(|_| "uia_read")?;
            let name = item.CachedName().map_err(|_| "uia_read")?.to_string();
            Ok((item, name))
        }),
        title,
        chrome,
    )?;
    let current = || {
        tab.CurrentProcessId()
            .is_ok_and(|id| id as u32 == link.target.pid)
            && tab
                .CurrentName()
                .is_ok_and(|s| name_matches(&s.to_string(), title, chrome))
            && link.live()
    };
    if !current() {
        return Err("window_changed".into());
    }
    if !tab.CurrentIsEnabled().map_err(|_| "uia_read")?.as_bool() {
        return Err("disabled".into());
    }
    let selection = tab
        .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
        .map_err(|_| "unsupported")?;
    if selection
        .CurrentIsSelected()
        .map_err(|_| "uia_read")?
        .as_bool()
    {
        return if current() {
            Ok(receipt("tab", "unchanged", false))
        } else {
            Err("window_changed".into())
        };
    }
    let legacy = if chrome {
        tab.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
            UIA_LegacyIAccessiblePatternId,
        )
        .ok()
        .filter(|p| {
            p.CurrentDefaultAction()
                .is_ok_and(|s| switch_verb(&s.to_string()))
        })
    } else {
        None
    };
    if caption(hwnd)? != initial || !current() {
        return Err("window_changed".into());
    }
    // Once dispatched, a failed COM call can still have changed the selected tab.
    // Never retry it via another pattern. All subsequent failures are UNKNOWN.
    let (outcome, sent) = match legacy {
        Some(p) => ("switched", p.DoDefaultAction()),
        None => ("selected", selection.Select()),
    };
    if sent.is_ok() {
        let until = Instant::now() + Duration::from_millis(650);
        loop {
            match selection.CurrentIsSelected() {
                Ok(v) if v.as_bool() && current() => return Ok(receipt("tab", outcome, true)),
                Ok(v) if !v.as_bool() && Instant::now() < until && link.live() => {
                    thread::sleep(Duration::from_millis(6))
                }
                _ => break,
            }
        }
    }
    Ok(receipt("tab", "UNKNOWN", true))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn volatile_metadata_does_not_choose_between_duplicate_tabs() {
        assert_eq!(tab_label("A - 内存用量 - 15.8 MB"), "A");
        assert_eq!(
            tab_label("A - 内存用量 - 12.2 MB 的文件"),
            "A - 内存用量 - 12.2 MB 的文件"
        );
        assert!(name_matches(
            "标题 - Memory usage - 9 MB",
            "标题 - Memory usage - 8 MB",
            true
        ));
    }
    #[test]
    fn chrome_inactive_names_keep_their_full_title() {
        let title = "账单".repeat(150) + "源";
        let other = "账单".repeat(150) + "副本";
        for tail in [" - 内存用量 - 19.5 MB", " - Memory usage - 1,024 KB"] {
            let name = title.clone() + tail;
            assert!(name_matches(&name, &title, true));
            assert!(!name_matches(&name, &other, true));
            assert!(!name_matches(&name, &title, false));
            assert!(name_matches(&name, &name, false));
        }
        for tail in [
            " - other",
            " - 内存用量 - 1 MB copy",
            " - Memory usage - 0x FF",
            " - 内存用量 - . MB",
        ] {
            assert!(!name_matches(&(title.clone() + tail), &title, true));
        }
    }

    #[test]
    fn no_substring_and_no_preference_between_decorated_duplicates() {
        let candidates = || {
            ["报价单", "报价单 - 内存用量 - 23 MB", "新报价单"]
                .into_iter()
                .enumerate()
                .map(|(i, s)| Ok((i, s.to_string())))
        };
        assert_eq!(
            unique(candidates(), "报价单", true).unwrap_err(),
            "ambiguous"
        );
        assert_eq!(unique(candidates(), "报价单", false).unwrap(), 0);
        assert_eq!(unique(candidates(), "报价", true).unwrap_err(), "not_found");
        assert_eq!(unique(candidates(), "新报价单", true).unwrap(), 2);
        assert!(unique(
            [Ok((0, "订单".into())), Err("uia_read".into())].into_iter(),
            "订单",
            true
        )
        .is_err());
    }

    #[test]
    fn legacy_verb_is_explicit_and_controls_never_claim_business_success() {
        assert!(switch_verb(" SWITCH "));
        assert!(switch_verb("切换"));
        assert!(!switch_verb("切换并关闭"));
        assert!(!switch_verb("open"));
        let v = receipt("tab", "UNKNOWN", true);
        assert_eq!(v["status"], "UNKNOWN");
        assert_eq!(v["businessVerified"], false);
        assert_eq!(v["dispatched"], true);
        assert_eq!(receipt("restore", "unchanged", false)["dispatched"], false);
    }
}
