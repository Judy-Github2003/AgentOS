//! Inspect the verified Microsoft PAD console. The optional navigation only opens
//! Settings. No preference writes, typed input, screenshots, raw labels or flow values.
use serde_json::{json, Value};
use std::{ffi::c_void, thread, time::Duration};
use windows::{
    core::{Result, BOOL},
    Win32::{
        Foundation::{HWND, LPARAM},
        System::Com::*,
        UI::{
            Accessibility::*,
            WindowsAndMessaging::{
                EnumThreadWindows, GetAncestor, GetWindowThreadProcessId, IsIconic,
                IsWindowVisible, GA_ROOT, GA_ROOTOWNER,
            },
        },
    },
};

const MAX_NODES: i32 = 4096;
const RETRY_MS: &[u64] = &[80, 160, 320, 500];

#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
    fn GetApplicationUserModelId(h: *mut c_void, n: *mut u32, out: *mut u16) -> i32;
    fn CloseHandle(h: *mut c_void) -> i32;
}
pub(crate) unsafe fn is_pad(hwnd: HWND, pid: u32) -> bool {
    let mut owner = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut owner));
    if pid == 0
        || owner != pid
        || !IsWindowVisible(hwnd).as_bool()
        || GetAncestor(hwnd, GA_ROOT) != hwnd
    {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Topic {
    Mcp,
    Integration,
    Hint,
}
impl Topic {
    fn label(self) -> &'static str {
        match self {
            Self::Mcp => "MCP",
            Self::Integration => "Agent integration",
            Self::Hint => "Related",
        }
    }
}

fn topic(label: &str) -> Option<Topic> {
    if label.is_empty() || label.chars().count() > 130 || label.contains('@') {
        return None;
    }
    let label = label.to_ascii_lowercase();
    if label
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| word == "mcp")
        || label.contains("model context protocol")
        || label.contains("模型上下文协议")
    {
        Some(Topic::Mcp)
    } else if (label.contains("agent") && label.contains("integrat"))
        || (label.contains("集成") && (label.contains("代理") || label.contains("智能体")))
    {
        Some(Topic::Integration)
    } else if ["agent", "copilot", "代理", "智能体", "集成"]
        .iter()
        .any(|s| label.contains(s))
    {
        Some(Topic::Hint)
    } else {
        None
    }
}

fn control_kind(id: UIA_CONTROLTYPE_ID) -> Option<&'static str> {
    if id == UIA_CheckBoxControlTypeId {
        Some("checkbox")
    } else if id == UIA_ButtonControlTypeId {
        Some("button")
    } else if id == UIA_CustomControlTypeId {
        Some("custom")
    } else if id == UIA_TabItemControlTypeId {
        Some("tab")
    } else if id == UIA_ListItemControlTypeId {
        Some("listItem")
    } else if id == UIA_RadioButtonControlTypeId {
        Some("radio")
    } else if id == UIA_TextControlTypeId {
        Some("text")
    } else if id == UIA_HyperlinkControlTypeId {
        Some("link")
    } else if id == UIA_TreeItemControlTypeId {
        Some("treeItem")
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Candidate {
    topic: Topic,
    kind: &'static str,
    enabled: bool,
    toggle: bool,
    scoped: bool,
}

// No names or arbitrary automation IDs survive a scan.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
struct Scan {
    popup_count: usize,
    unowned_count: usize,
    settings_id_count: usize,
    settings_containers: std::collections::BTreeMap<&'static str, i32>,
    visible_kinds: std::collections::BTreeMap<&'static str, usize>,
    hidden_kinds: std::collections::BTreeMap<&'static str, usize>,
    total: i32,
    visited: i32,
    foreign: i32,
    offscreen: i32,
    excluded: i32,
    unreadable: i32,
    settings_buttons: i32,
    panel: Option<bool>,
    general: bool,
    collection: bool,
    candidates: Vec<Candidate>,
}
impl Scan {
    fn complete(&self) -> bool {
        self.visited == self.total
            && self.unreadable == 0
            && self.foreign == 0
            && self.popup_count == 0
            && self.unowned_count == 0
    }
    fn record_settings(&mut self, panel: Option<bool>) {
        self.settings_buttons += 1;
        self.panel = if self.settings_buttons == 1 {
            panel
        } else {
            None
        };
    }
    fn see_label(&mut self, label: &str) {
        self.general |= matches!(label, "常规" | "通用") || label.eq_ignore_ascii_case("General");
        self.collection |= matches!(label, "数据收集" | "收集数据")
            || label.eq_ignore_ascii_case("Data collection");
    }
    fn can_open(&self) -> bool {
        self.complete()
            && self.settings_buttons == 1
            && self.panel == Some(false)
            && !self.general
            && !self.collection
            && self.candidates.is_empty()
    }
    fn status(&self) -> &'static str {
        if self.settings_buttons > 1 {
            return "ambiguous_settings";
        }
        if !self.complete() {
            return "partial_scan";
        }
        if self.panel != Some(true) {
            return if self.panel == Some(false) {
                "panel_closed"
            } else {
                "panel_unconfirmed"
            };
        }
        let mut targets = self
            .candidates
            .iter()
            .filter(|c| c.toggle && c.topic != Topic::Hint);
        let Some(first) = targets.next() else {
            return if self.candidates.is_empty() {
                "unconfirmed"
            } else {
                "hints_only"
            };
        };
        if targets.next().is_some() || self.candidates.len() > 16 {
            return "ambiguous_candidates";
        }
        if !first.scoped {
            return "scope_unconfirmed";
        }
        if !first.enabled {
            return "disabled";
        }
        "unique_toggle"
    }

    /// Do not return a positive match until observed twice. Never dispatch while waiting.
    fn finished(&self, attempt: usize, stable: bool, sent: bool) -> bool {
        attempt == RETRY_MS.len()
            || matches!(self.status(), "ambiguous_settings" | "ambiguous_candidates")
            || stable
                && (self.status() == "unique_toggle"
                    || (!sent && self.can_open())
                    || (attempt >= 2 && (!sent || self.panel == Some(true))))
    }
    fn report(&self, attempts: usize, stable: bool, sent: bool) -> Value {
        let status = if !stable && self.status() == "unique_toggle" {
            "unstable"
        } else {
            self.status()
        };
        let candidates = self
            .candidates
            .iter()
            .take(16)
            .map(|c| {
                json!({
                    "category": c.topic.label(), "kind": c.kind, "enabled": c.enabled,
                    "toggleSupported": c.toggle, "settingsScopeConfirmed": c.scoped
                })
            })
            .collect::<Vec<_>>();
        let labels = [Topic::Mcp, Topic::Integration, Topic::Hint]
            .into_iter()
            .filter(|t| self.candidates.iter().any(|c| c.topic == *t))
            .map(Topic::label)
            .collect::<Vec<_>>();
        json!({
            "status": status, "attempts": attempts, "stable":stable,
            "settingsPanelOpen":self.panel,
            "settingsTabsReadable":self.panel==Some(true) && self.general && self.collection,
            "tabs":{"general":self.general, "dataCollection":self.collection},
            "integrationLabels":labels, "candidates": candidates,
            "candidateCount":self.candidates.len(), "candidateListTruncated": self.candidates.len()>16,
            "candidateActionable": status=="unique_toggle",
            "scan":{"complete":self.complete(), "descendants":self.total, "sampled":self.visited,
                "truncated":self.visited<self.total, "otherProcessSkipped":self.foreign,
                "offscreenSkipped":self.offscreen, "excluded":self.excluded, "unreadable":self.unreadable,
                "settingsButtons":self.settings_buttons,"ownedPopups":self.popup_count,
                "unownedSurfaces":self.unowned_count,"visibleSettingsIds":self.settings_id_count,
                "settingsContainerDescendants":self.settings_containers,
                "visibleKinds":self.visible_kinds,"offscreenKinds":self.hidden_kinds},
            "inputEvents":u8::from(sent),"changedPreferences":false,
            "navigation":if sent {if self.panel==Some(true) {"opened_settings"} else {"navigation_unknown"}} else {"none"}
        })
    }
}

unsafe fn settings_scope(
    api: &IUIAutomation,
    element: &IUIAutomationElement,
    root: &IUIAutomationElement,
    pid: u32,
) -> bool {
    let Ok(walker) = api.RawViewWalker() else {
        return false;
    };
    let mut current = element.clone();
    let mut scoped = false;
    for _ in 0..24 {
        let Ok(parent) = walker.GetParentElement(&current) else {
            return false;
        };
        if parent.CurrentProcessId().ok() != Some(pid as i32) {
            return false;
        }
        if api
            .CompareElements(&parent, root)
            .is_ok_and(|same| same.as_bool())
        {
            return scoped;
        }
        if let Ok(id) = parent.CurrentAutomationId() {
            scoped |= matches!(
                id.to_string().to_ascii_lowercase().as_str(),
                "settingspanel"
                    | "settingspane"
                    | "settingspage"
                    | "settingsview"
                    | "settingsdialog"
                    | "settingsflyout"
            );
        }
        current = parent;
    }
    false
}

unsafe fn is_settings_button(e: &IUIAutomationElement) -> Result<bool> {
    Ok(e.CurrentControlType()? == UIA_ButtonControlTypeId
        && e.CurrentAutomationId()? == "SettingsToggleButton"
        && matches!(e.CurrentName()?.to_string().as_str(), "设置" | "Settings"))
}
unsafe fn observe(
    api: &IUIAutomation,
    root: &IUIAutomationElement,
    pid: u32,
    element: &IUIAutomationElement,
    scan: &mut Scan,
    settings: &mut Option<IUIAutomationElement>,
) -> Result<()> {
    if element.CachedProcessId()? as u32 != pid {
        scan.foreign += 1;
        return Ok(());
    }
    let kind = control_kind(element.CachedControlType()?);
    if element.CachedIsOffscreen()?.as_bool() {
        *scan
            .hidden_kinds
            .entry(kind.unwrap_or("other"))
            .or_default() += 1;
        scan.offscreen += 1;
        return Ok(());
    }
    *scan
        .visible_kinds
        .entry(kind.unwrap_or("other"))
        .or_default() += 1;
    let id = element.CachedAutomationId()?.to_string();
    if id.to_ascii_lowercase().contains("setting") {
        scan.settings_id_count += 1;
        if id != "SettingsToggleButton" {
            let raw = api.RawViewCondition()?;
            let n = element.FindAll(TreeScope_Descendants, &raw)?.Length()?;
            *scan
                .settings_containers
                .entry(kind.unwrap_or("other"))
                .or_default() += n;
        }
    }
    let Some(kind) = kind else {
        scan.excluded += 1;
        return Ok(());
    };
    if element.CachedIsPassword()?.as_bool() {
        scan.unreadable += 1;
        return Ok(());
    }
    if kind == "button" && id == "SettingsToggleButton" && is_settings_button(element)? {
        let toggle =
            element.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)?;
        let state = toggle.CurrentToggleState()?;
        scan.record_settings(if state == ToggleState_On {
            Some(true)
        } else if state == ToggleState_Off {
            Some(false)
        } else {
            None
        });
        *settings = Some(element.clone());
        return Ok(());
    }
    let name = element.CurrentName()?.to_string();
    let name = name.trim();
    scan.see_label(name);
    // An unlabeled button can still have a meaningful accessibility ID.
    let lower = id.to_ascii_lowercase();
    let category = if lower.contains("agentintegration") {
        Some(Topic::Integration)
    } else if lower.contains("mcpintegration") {
        Some(Topic::Mcp)
    } else {
        topic(name)
    };
    if let Some(topic) = category {
        let toggle = element
            .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
            .is_ok();
        scan.candidates.push(Candidate {
            topic,
            kind,
            enabled: element.CurrentIsEnabled()?.as_bool(),
            toggle,
            scoped: settings_scope(api, element, root, pid),
        });
    }
    Ok(())
}

unsafe fn collect(
    api: &IUIAutomation,
    root: &IUIAutomationElement,
    pid: u32,
) -> Result<(Scan, Option<IUIAutomationElement>)> {
    let raw = api.RawViewCondition()?;
    let request = api.CreateCacheRequest()?;
    request.SetTreeFilter(&raw)?;
    request.SetTreeScope(TreeScope_Element)?;
    for prop in [
        UIA_ProcessIdPropertyId,
        UIA_ControlTypePropertyId,
        UIA_IsOffscreenPropertyId,
        UIA_IsPasswordPropertyId,
        UIA_AutomationIdPropertyId,
    ] {
        request.AddProperty(prop)?;
    }
    let nodes = root.FindAllBuildCache(TreeScope_Descendants, &raw, &request)?;
    let mut scan = Scan {
        total: nodes.Length()?,
        ..Scan::default()
    };
    let mut settings = None;
    for idx in 0..scan.total.min(MAX_NODES) {
        scan.visited += 1;
        if nodes
            .GetElement(idx)
            .and_then(|e| observe(api, root, pid, &e, &mut scan, &mut settings))
            .is_err()
        {
            scan.unreadable += 1;
        }
    }
    Ok((scan, settings))
}

unsafe fn other_windows(hwnd: HWND, pid: u32) -> Vec<HWND> {
    unsafe extern "system" fn check(w: HWND, param: LPARAM) -> BOOL {
        // EnumThreadWindows invokes this callback synchronously with our local vector.
        let (parent, windows) = &mut *(param.0 as *mut (HWND, Vec<HWND>));
        if w != *parent && IsWindowVisible(w).as_bool() {
            windows.push(w);
        }
        BOOL(1)
    }
    let mut state = (hwnd, Vec::<HWND>::new());
    let tid = GetWindowThreadProcessId(hwnd, None);
    if tid != 0 {
        let _ = EnumThreadWindows(tid, Some(check), LPARAM((&mut state as *mut _) as isize));
    }
    state.1.retain(|w| is_pad(*w, pid));
    state.1
}

pub(crate) unsafe fn inspect(hwnd: HWND, pid: u32, show: bool, sent: &mut bool) -> Result<Value> {
    let api: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
    api.SetConnectionTimeout(1200)?;
    api.SetTransactionTimeout(1200)?;
    let root = api.ElementFromHandle(hwnd)?;
    let mut previous = None;
    for (attempt, delay) in std::iter::once(0)
        .chain(RETRY_MS.iter().copied())
        .enumerate()
    {
        thread::sleep(Duration::from_millis(delay));
        if !is_pad(hwnd, pid)
            || root.CurrentProcessId()? as u32 != pid
            || !api
                .CompareElements(&root, &api.ElementFromHandle(hwnd)?)?
                .as_bool()
        {
            return Ok(
                json!({"error":"pad_identity_changed","inputEvents":u8::from(*sent), "candidateActionable":false}),
            );
        }
        if IsIconic(hwnd).as_bool() {
            return Ok(
                json!({"status":"minimized","inputEvents":u8::from(*sent),"candidateActionable":false}),
            );
        }
        let (mut scan, settings) = collect(&api, &root, pid)?;
        let others = other_windows(hwnd, pid);
        scan.popup_count = others
            .iter()
            .filter(|w| GetAncestor(**w, GA_ROOTOWNER) == hwnd)
            .count();
        scan.unowned_count = others.len() - scan.popup_count;
        if !is_pad(hwnd, pid) || root.CurrentProcessId()? as u32 != pid {
            return Ok(
                json!({"error":"pad_identity_changed","inputEvents":u8::from(*sent), "candidateActionable":false}),
            );
        }
        let stable = previous.as_ref() == Some(&scan);
        if stable && show && !*sent && scan.can_open() && attempt < RETRY_MS.len() {
            if let Some(element) = settings {
                let toggle = element
                    .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)?;
                if element.CurrentProcessId()? as u32 == pid
                    && element.CurrentIsEnabled()?.as_bool()
                    && !element.CurrentIsOffscreen()?.as_bool()
                    && is_settings_button(&element)?
                    && toggle.CurrentToggleState()? == ToggleState_Off
                    && is_pad(hwnd, pid)
                    && !IsIconic(hwnd).as_bool()
                {
                    // The user explicitly requested navigation. Never replay a dispatched toggle.
                    *sent = true;
                    toggle.Toggle()?;
                    previous = None;
                    continue;
                }
            }
        }
        if scan.finished(attempt, stable, *sent) {
            return Ok(scan.report(attempt + 1, stable, *sent));
        }
        previous = Some(scan);
    }
    unreachable!()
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
        let mut sent = false;
        let result = inspect(h, p, args.len() == 3, &mut sent);
        CoUninitialize();
        match result {
            Ok(mut report) => {
                if sent && report.get("navigation").is_none() {
                    report["navigation"] = json!("navigation_unknown");
                }
                println!("{report}");
            }
            Err(_) if sent => println!(
                "{}",
                json!({"status":"navigation_unknown","navigation":"navigation_unknown","inputEvents":1,"changedPreferences":false,"candidateActionable":false})
            ),
            Err(_) => {
                println!("{}", json!({"error":"settings_unavailable"}));
                std::process::exit(1)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate() -> Candidate {
        Candidate {
            topic: Topic::Integration,
            kind: "checkbox",
            enabled: true,
            toggle: true,
            scoped: true,
        }
    }
    fn panel() -> Scan {
        let mut scan = Scan::default();
        scan.record_settings(Some(true));
        scan
    }

    #[test]
    fn renamed_tab_does_not_erase_candidate() {
        let mut s = panel();
        s.see_label("常规");
        s.see_label("隐私设置");
        s.candidates.push(candidate());
        let r = s.report(2, true, false);
        assert_eq!(r["settingsTabsReadable"], false);
        assert_eq!(r["tabs"]["general"], true);
        assert_eq!(r["candidateCount"], 1);
        assert_eq!(r["integrationLabels"], json!(["Agent integration"]));
        assert_eq!(r["candidateActionable"], true);
        assert_eq!(r["inputEvents"], 0);
    }
    #[test]
    fn alternate_roles_are_discoverable_but_edits_are_excluded() {
        assert_eq!(control_kind(UIA_CustomControlTypeId), Some("custom"));
        assert_eq!(control_kind(UIA_ButtonControlTypeId), Some("button"));
        assert_eq!(control_kind(UIA_EditControlTypeId), None);
        assert_eq!(control_kind(UIA_DocumentControlTypeId), None);
    }
    #[test]
    fn mixed_languages_and_private_names() {
        assert_eq!(topic("与智能体集成"), Some(Topic::Integration));
        assert_eq!(topic("Integrate with agents"), Some(Topic::Integration));
        assert_eq!(topic("开启MCP（预览）"), Some(Topic::Mcp));
        assert_eq!(topic("代理服务器"), Some(Topic::Hint));
        assert_eq!(topic("mcp@example.invalid"), None);
        assert_eq!(topic("MCPSomething"), None);
        let text = "MCP private untrusted name";
        let mut s = panel();
        s.candidates.push(Candidate {
            topic: topic(text).unwrap(),
            ..candidate()
        });
        let output = s.report(2, true, false).to_string();
        assert!(!output.contains("private"));
    }
    #[test]
    fn hints_are_never_targets() {
        let mut s = panel();
        s.candidates.push(Candidate {
            topic: Topic::Hint,
            ..candidate()
        });
        s.candidates.push(Candidate {
            toggle: false,
            kind: "text",
            ..candidate()
        });
        assert_eq!(s.status(), "hints_only");
        assert_eq!(s.report(2, true, false)["candidateActionable"], false);
    }
    #[test]
    fn scope_and_enabled_state_must_be_confirmed() {
        let mut s = panel();
        s.candidates.push(Candidate {
            scoped: false,
            ..candidate()
        });
        assert_eq!(s.status(), "scope_unconfirmed");
        s.candidates[0] = Candidate {
            enabled: false,
            ..candidate()
        };
        assert_eq!(s.status(), "disabled");
    }
    #[test]
    fn two_targets_or_two_panels_stop_immediately() {
        let mut s = panel();
        s.candidates.extend([candidate(), candidate()]);
        assert_eq!(s.status(), "ambiguous_candidates");
        assert!(s.finished(0, false, false));
        s.record_settings(Some(true));
        assert_eq!(s.status(), "ambiguous_settings");
        assert_eq!(s.panel, None);
        assert!(!s.can_open());
    }
    #[test]
    fn delayed_target_requires_another_read() {
        let mut s = panel();
        assert!(!s.finished(0, false, false));
        assert!(!s.finished(1, true, false));
        s.candidates.push(candidate());
        assert!(!s.finished(2, false, false));
        assert_eq!(s.report(3, false, false)["status"], "unstable");
        assert!(s.finished(3, true, false));
        assert_eq!(s.report(4, true, false)["status"], "unique_toggle");
    }
    #[test]
    fn truncated_scan_keeps_receipt_without_claiming_unique_match() {
        let mut s = panel();
        s.visited = MAX_NODES;
        s.total = MAX_NODES + 1;
        s.candidates.push(candidate());
        let r = s.report(3, true, false);
        assert_eq!(r["status"], "partial_scan");
        assert_eq!(r["candidateCount"], 1);
        assert_eq!(r["scan"]["truncated"], true);
        assert_eq!(r["candidateActionable"], false);
    }
    #[test]
    fn blocked_panel_cannot_request_navigation() {
        let mut s = Scan::default();
        s.record_settings(Some(false));
        assert!(s.can_open());
        assert!(s.finished(1, true, false));
        assert!(!s.finished(1, true, true));
        assert_eq!(s.report(5, true, true)["navigation"], "navigation_unknown");
        s.popup_count = 1;
        assert!(!s.can_open());
        s.popup_count = 0;
        s.foreign = 1;
        assert!(!s.can_open());
        s.foreign = 0;
        s.unreadable = 1;
        assert!(!s.can_open());
        s.unreadable = 0;
        s.record_settings(Some(false));
        assert!(!s.can_open());
    }
    #[test]
    fn unloaded_panel_never_claims_missing_feature() {
        let s = panel();
        let r = s.report(5, true, false);
        assert_eq!(r["status"], "unconfirmed");
        assert_eq!(r["candidateActionable"], false);
        assert_eq!(r["settingsPanelOpen"], true);
        assert!(s.finished(RETRY_MS.len(), false, false));
    }
}
