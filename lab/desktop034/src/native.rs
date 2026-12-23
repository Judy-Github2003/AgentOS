//! Per-window Windows UI Automation. No input injection, clipboard or screen capture.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows::{
    core::Result as ComResult,
    Win32::{
        Foundation::HWND as Handle,
        System::{Com::*, Ole::*},
        UI::Accessibility::*,
    },
};
use windows_sys::Win32::{
    Foundation::*,
    System::Threading::*,
    UI::{
        Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK},
        Input::KeyboardAndMouse::{GetAsyncKeyState, IsWindowEnabled},
        WindowsAndMessaging::*,
    },
};
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Target {
    pub hwnd: isize,
    pub pid: u32,
    pub started: u64,
    pub app: String,
    pub identity: String,
}
pub fn identify(id: isize) -> Option<Target> {
    unsafe {
        let w = id as HWND;
        if w.is_null()
            || IsWindowVisible(w) == 0
            || GetAncestor(w, GA_ROOT) != w
            || IsIconic(w) != 0
        {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(w, &mut pid);
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() {
            return None;
        }
        let mut created: FILETIME = std::mem::zeroed();
        let mut rest: [FILETIME; 3] = std::mem::zeroed();
        let mut buf = [0u16; 2048];
        let mut n = buf.len() as u32;
        let success = GetProcessTimes(p, &mut created, &mut rest[0], &mut rest[1], &mut rest[2])
            != 0
            && QueryFullProcessImageNameW(p, 0, buf.as_mut_ptr(), &mut n) != 0;
        CloseHandle(p);
        if !success {
            return None;
        }
        let app = String::from_utf16_lossy(&buf[..n as usize])
            .rsplit('\\')
            .next()?
            .to_owned();
        if app.eq_ignore_ascii_case("AgentOS-Studio.exe")
            || app.eq_ignore_ascii_case("CredentialUIBroker.exe")
        {
            return None;
        }
        // Binding recipes to the executable path + class is stronger than using the caption.
        // Windows Forms appends process-specific suffixes to its class names.
        let mut cls = [0u16; 256];
        let size = GetClassNameW(w, cls.as_mut_ptr(), cls.len() as i32);
        if size <= 0 {
            return None;
        }
        let class = String::from_utf16_lossy(&cls[..size as usize]);
        let class = class.split(".app.").next()?;
        let identity = hash(
            &json!([
                String::from_utf16_lossy(&buf[..n as usize]).to_lowercase(),
                class
            ])
            .to_string(),
        );
        Some(Target {
            identity,
            hwnd: id,
            pid,
            started: ((created.dwHighDateTime as u64) << 32) | created.dwLowDateTime as u64,
            app,
        })
    }
}
unsafe extern "system" fn collect(w: HWND, items: LPARAM) -> i32 {
    let out = &mut *(items as *mut Vec<Value>);
    let tool = GetWindowLongPtrW(w, GWL_EXSTYLE) & WS_EX_TOOLWINDOW as isize != 0;
    let mut cls = [0u16; 24];
    let dialog = tool
        && GetClassNameW(w, cls.as_mut_ptr(), 24) == 6
        && String::from_utf16_lossy(&cls[..6]) == "#32770";
    if GetWindowTextLengthW(w) > 0 && (!tool || dialog) {
        if let Some(t) = identify(w as isize) {
            let mut title = vec![0u16; if agent::active() { 32768 } else { 128 }];
            let n = GetWindowTextW(w, title.as_mut_ptr(), title.len() as i32);
            out.push(json!({"id":w as isize,"key":hash(&json!(t).to_string()),"app":t.app,"title":String::from_utf16_lossy(&title[..n.max(0) as usize])}));
        }
    }
    (out.len() < 160) as i32
}
pub fn list() -> Value {
    let mut v: Vec<Value> = vec![];
    unsafe {
        EnumWindows(Some(collect), &mut v as *mut _ as isize);
    }
    json!({"windows":v})
}
pub fn pad_report() -> R<Value> {
    let mut found = Vec::new();
    for w in list()["windows"].as_array().ok_or("uia_read")? {
        if !w["app"]
            .as_str()
            .is_some_and(|s| s.to_ascii_lowercase().starts_with("pad.console"))
        {
            continue;
        }
        let Some(t) = w["id"].as_i64().and_then(|h| identify(h as isize)) else {
            continue;
        };
        let hwnd = Handle(t.hwnd as _);
        if unsafe { pad_settings::is_pad(hwnd, t.pid) } {
            found.push((hwnd, t.pid));
        }
    }
    let &[(hwnd, pid)] = found.as_slice() else {
        return Err("pad_window_unavailable".into());
    };
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .map_err(|_| "uia_init")?;
        let result = pad_settings::inspect(hwnd, pid, false, &mut false);
        CoUninitialize();
        result.map_err(|_| "uia_read".into())
    }
}
impl Target {
    pub fn check(&self) -> R<()> {
        if identify(self.hwnd).as_ref() != Some(self) {
            return Err("window_changed".into());
        }
        if unsafe { IsWindowEnabled(self.hwnd as HWND) } == 0 {
            return Err("window_blocked".into());
        }
        Ok(())
    }
}
unsafe fn our_studio(hwnd: HWND) -> bool {
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if p.is_null() {
        return false;
    }
    let mut buf = [0u16; 2048];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(p, 0, buf.as_mut_ptr(), &mut len) != 0;
    CloseHandle(p);
    ok && std::env::current_exe().is_ok_and(|me| {
        me.to_string_lossy()
            .eq_ignore_ascii_case(&String::from_utf16_lossy(&buf[..len as usize]))
    })
}
static EVENTS: AtomicUsize = AtomicUsize::new(0);
unsafe extern "system" fn event(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    EVENTS.fetch_add(1, Ordering::Relaxed);
}
pub struct Watch {
    hook: HWINEVENTHOOK,
    esc: overlay::EscapeStop,
    fg: isize,
    initial: usize,
    pub interrupted: bool,
}
impl Watch {
    pub fn new(t: &Target) -> Self {
        unsafe {
            Self {
                hook: SetWinEventHook(
                    EVENT_OBJECT_CREATE,
                    EVENT_OBJECT_VALUECHANGE,
                    std::ptr::null_mut(),
                    Some(event),
                    t.pid,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                ),
                esc: overlay::EscapeStop::new(),
                fg: GetForegroundWindow() as isize,
                initial: EVENTS.load(Ordering::Relaxed),
                interrupted: false,
            }
        }
    }
    pub fn events(&self) -> usize {
        EVENTS.load(Ordering::Relaxed) - self.initial
    }
    pub fn active(&self) -> bool {
        !self.hook.is_null()
    }
    pub fn poll(&mut self, t: &Target, panel: &hud::Hud) -> bool {
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            for _ in 0..128 {
                if PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) == 0 {
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let fg = GetForegroundWindow() as isize;
            let pressed = GetAsyncKeyState(1) < 0 || GetAsyncKeyState(2) < 0;
            let mut pt = POINT::default();
            let over_panel = pressed && GetCursorPos(&mut pt) != 0 && {
                let over = GetAncestor(WindowFromPoint(pt), GA_ROOT);
                panel.contains(over as isize) || our_studio(over)
            };
            if self.esc.poll()
                || (fg != 0
                    && fg != t.hwnd
                    && fg != self.fg
                    && !our_studio(fg as HWND)
                    && !panel.contains(fg))
                || (pressed && !over_panel)
            {
                self.interrupted = true
            }
            if fg == t.hwnd {
                self.fg = fg
            }
            self.interrupted
        }
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        if self.active() {
            unsafe {
                UnhookWinEvent(self.hook);
            }
        }
    }
}
pub struct Node {
    pub label: String,
    pub role: &'static str,
    pub action: &'static str,
    pub state: Option<bool>,
    pub rect: [i32; 4],
    pub id: String,
    pub selector: String,
    pub enabled: bool,
    pub duplicate: bool,
    element: IUIAutomationElement,
}
impl Node {
    pub fn row(&self) -> Value {
        json!({"label":self.label,"role":self.role,"action":self.action,"value":self.state,"ref":self.id,"enabled":self.enabled,"ambiguous":self.duplicate})
    }
    pub fn matches_text(&self, text: &str) -> bool {
        if self.action != "fill" {
            return false;
        }
        unsafe {
            self.element
                .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .and_then(|p| p.CurrentValue())
                .is_ok_and(|v| v.iter().copied().eq(text.encode_utf16()))
        }
    }
    // Choose a single transport before dispatch. Some Win32 providers wait for an
    // interactive foreground desktop inside Toggle/Invoke. BM_CLICK targets the
    // exact child HWND and never moves the pointer or changes the input desktop.
    pub fn dispatch(&self, step: &Step, link: &Link) -> R<&'static str> {
        if matches!(self.action, "toggle" | "invoke" | "fill") {
            if let Some(v) = unsafe { self.dialog_action(step, link) }? {
                return Ok(v);
            }
        }
        if !link.live() {
            return Err("interrupted".into());
        }
        // A provider error does not prove that the action was not applied.
        let _ = self.perform(step);
        Ok("uia")
    }
    unsafe fn dialog_action(&self, step: &Step, link: &Link) -> R<Option<&'static str>> {
        let root = link.target.hwnd as HWND;
        let class_name = |h: HWND| {
            let mut buf = [0u16; 64];
            let count = GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32);
            String::from_utf16_lossy(&buf[..count as usize])
        };
        if class_name(root) != "#32770" {
            return Ok(None);
        }
        let Ok(native) = self.element.CurrentNativeWindowHandle() else {
            return Ok(None);
        };
        let h = native.0 as HWND;
        if h.is_null() {
            return Ok(None);
        }
        let class = class_name(h);
        let style = GetWindowLongW(h, GWL_STYLE);
        let Some(method) = dialog_method(self.action, &class, style) else {
            return Ok(None);
        };
        let belongs = || {
            let mut pid = 0;
            GetWindowThreadProcessId(h, &mut pid) != 0
                && pid == link.target.pid
                && IsChild(root, h) != 0
                && GetAncestor(h, GA_ROOT) == root
                && IsWindowEnabled(h) != 0
                && IsWindowVisible(h) != 0
                && class_name(h) == class
                && GetWindowLongW(h, GWL_STYLE) == style
                && link.live()
        };
        if !belongs() {
            return Err("stale_ref".into());
        }
        let send = |message, data| {
            let mut result = 0usize;
            (SendMessageTimeoutW(
                h,
                message,
                0,
                data,
                SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
                950,
                &mut result,
            ) != 0)
                .then_some(result)
        };
        if self.action == "toggle" {
            let current = send(BM_GETCHECK, 0).ok_or("uia_read")?;
            if current > 1 || self.state != Some(current == 1) || step.desired != Some(current == 0)
            {
                return Err("precondition".into());
            }
        }
        if !belongs() {
            return Err("stale_ref".into());
        }
        if self.action == "fill" {
            let data: Vec<u16> = step
                .text
                .as_deref()
                .ok_or("precondition")?
                .encode_utf16()
                .chain([0])
                .collect();
            let _ = send(WM_SETTEXT, data.as_ptr() as LPARAM);
        } else {
            let _ = send(BM_CLICK, 0);
        }
        // The message may have reached the control even on timeout. Never fall
        // back to another write. The caller verifies via a new UIA observation.
        Ok(Some(method))
    }
    fn perform(&self, step: &Step) -> ComResult<()> {
        let desired = step.desired;
        unsafe {
            match self.action {
                "fill" => self
                    .element
                    .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)?
                    .SetValue(&windows::core::BSTR::from(
                        step.text.as_deref().unwrap_or_default(),
                    )),
                "toggle" => self
                    .element
                    .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)?
                    .Toggle(),
                "select" => self
                    .element
                    .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                        UIA_SelectionItemPatternId,
                    )?
                    .Select(),
                "expand" => {
                    let a = self
                        .element
                        .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                            UIA_ExpandCollapsePatternId,
                        )?;
                    if desired == Some(true) {
                        a.Expand()
                    } else {
                        a.Collapse()
                    }
                }
                "invoke" => self
                    .element
                    .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?
                    .Invoke(),
                _ => unreachable!(),
            }
        }
    }
}
unsafe fn runtime_id(el: &IUIAutomationElement) -> Option<Vec<i32>> {
    let sa = el.GetRuntimeId().ok()?;
    if sa.is_null() {
        return None;
    }
    let result = (|| {
        let start = SafeArrayGetLBound(sa, 1).ok()?;
        let end = SafeArrayGetUBound(sa, 1).ok()?;
        if end < start || end.checked_sub(start)? > 63 {
            return None;
        }
        let mut ids = vec![];
        for i in start..=end {
            let mut id = 0i32;
            SafeArrayGetElement(sa, &i, (&mut id as *mut i32).cast()).ok()?;
            ids.push(id)
        }
        Some(ids)
    })();
    let _ = SafeArrayDestroy(sa);
    result
}
#[derive(Default, Serialize)]
pub struct Scan {
    other_process: usize,
    offscreen: usize,
    other_type: usize,
    no_bounds: usize,
    outside: usize,
    no_runtime_id: usize,
    unreadable: usize,
}
unsafe fn read_node(el: IUIAutomationElement, link: &Link, scan: &mut Scan) -> Option<Node> {
    scan.unreadable += 1;
    if el.CurrentProcessId().ok()? as u32 != link.target.pid {
        scan.other_process += 1;
        scan.unreadable -= 1;
        return None;
    }
    if el.CurrentIsOffscreen().ok()?.as_bool() {
        scan.offscreen += 1;
        scan.unreadable -= 1;
        return None;
    }
    let role = match el.CurrentControlType().ok()?.0 {
        50000 => "按钮",
        50002 => "复选框",
        50003 => "组合框",
        50004 => "输入框",
        50005 => "链接",
        50007 => "列表项",
        50011 => "菜单项",
        50013 => "单选项",
        50019 => "选项卡",
        50024 => "树节点",
        _ => {
            scan.other_type += 1;
            scan.unreadable -= 1;
            return None;
        }
    };
    let protected = el.CurrentIsPassword().ok()?.as_bool();
    let aid = el.CurrentAutomationId().unwrap_or_default().to_string();
    let mut label = if protected {
        "系统密码框".to_owned()
    } else {
        el.CurrentName().unwrap_or_default().to_string()
    };
    if role == "选项卡" && link.target.app.eq_ignore_ascii_case("chrome.exe") {
        label = fast::tab_label(&label).to_owned();
    }
    if label.trim().is_empty() {
        label = if aid.trim().is_empty() {
            role.to_owned()
        } else {
            format!("{role} {aid}")
        }
    }
    let label = label
        .trim()
        .chars()
        .take(200)
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect::<String>();
    let r = el.CurrentBoundingRectangle().ok()?;
    if r.left >= r.right || r.top >= r.bottom {
        scan.no_bounds += 1;
        scan.unreadable -= 1;
        return None;
    }
    // Exclude title-bar and other non-client controls such as the system Close button.
    let hwnd = link.target.hwnd as HWND;
    let mut client = RECT::default();
    let mut point = POINT {
        x: r.left.midpoint(r.right),
        y: r.top.midpoint(r.bottom),
    };
    if GetClientRect(hwnd, &mut client) == 0
        || windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut point) == 0
        || point.x < 0
        || point.y < 0
        || point.x >= client.right
        || point.y >= client.bottom
    {
        scan.outside += 1;
        scan.unreadable -= 1;
        return None;
    }
    let enabled = el.CurrentIsEnabled().ok()?.as_bool();
    let (action, state) = if protected {
        ("guide", None)
    } else if role == "输入框" {
        if el
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .and_then(|p| p.CurrentIsReadOnly())
            .is_ok_and(|v| !v.as_bool())
        {
            ("fill", None)
        } else {
            ("guide", None)
        }
    } else if let Ok(p) = el.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
    {
        (
            "toggle",
            match p.CurrentToggleState().ok()?.0 {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            },
        )
    } else if let Ok(p) =
        el.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
    {
        ("select", Some(p.CurrentIsSelected().ok()?.as_bool()))
    } else if let Ok(p) =
        el.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
    {
        (
            "expand",
            match p.CurrentExpandCollapseState().ok()?.0 {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            },
        )
    } else if el
        .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
        .is_ok()
    {
        ("invoke", None)
    } else {
        ("guide", None)
    };
    scan.unreadable -= 1;
    let Some(rid) = runtime_id(&el) else {
        scan.no_runtime_id += 1;
        return None;
    };

    let id = hash(&json!([link.nonce, rid, aid, label, role, action]).to_string());
    // Numeric Windows Forms ids may be recycled HWNDs. Use exact label + role + action,
    // rejecting every duplicate in the current view. Keep stable non-numeric ids too.
    let anchor = if aid.bytes().all(|b| b.is_ascii_digit()) {
        ""
    } else {
        aid.as_str()
    };
    let selector = hash(&json!([link.target.identity, anchor, label, role, action]).to_string());
    Some(Node {
        selector,
        label,
        role,
        action,
        state,
        rect: [r.left, r.top, r.right, r.bottom],
        enabled,
        id,
        duplicate: false,
        element: el,
    })
}
pub struct View {
    pub nodes: Vec<Node>,
    pub truncated: bool,
    pub visited: i32,
    pub scan: Scan,
}
impl View {
    pub fn find(&self, id: &str) -> R<&Node> {
        if self.truncated {
            return Err("incomplete".into());
        }
        let n = self.nodes.iter().find(|n| n.id == id).ok_or("stale_ref")?;
        if n.duplicate {
            return Err("ambiguous".into());
        }
        Ok(n)
    }
    pub fn visible(&self, label: &str) -> usize {
        self.nodes.iter().filter(|n| n.label == label).count()
    }
}
pub struct Reader(IUIAutomation);
impl Reader {
    pub fn new() -> R<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED)
                .ok()
                .map_err(|_| "uia_init")?;
            CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
                .map(Self)
                .map_err(|_| "uia_init".into())
        }
    }
    pub fn read(&self, link: &Link) -> R<View> {
        link.target.check()?;
        let read = || unsafe {
            let root = self.0.ElementFromHandle(Handle(link.target.hwnd as _))?;
            let items = root.FindAll(TreeScope_Descendants, &self.0.RawViewCondition()?)?;
            let count = items.Length()?;
            let mut nodes = Vec::new();
            let mut scan = Scan::default();
            let mut visited = 0;
            let mut truncated = count > 4096;
            for i in 0..count.min(4096) {
                visited += 1;
                if let Some(n) = read_node(items.GetElement(i)?, link, &mut scan) {
                    if nodes.len() == 256 {
                        truncated = true;
                        break;
                    }
                    nodes.push(n);
                }
            }
            for i in 0..nodes.len() {
                nodes[i].duplicate = nodes.iter().enumerate().any(|(j, n)| {
                    i != j
                        && (n.id == nodes[i].id
                            || (n.label == nodes[i].label && n.role == nodes[i].role))
                });
            }
            ComResult::Ok(View {
                nodes,
                truncated,
                visited,
                scan,
            })
        };
        let view = read().map_err(|_| "uia_read")?;
        link.target.check()?;
        Ok(view)
    }
}

fn dialog_method(action: &str, class: &str, style: i32) -> Option<&'static str> {
    match (action, class, style & BS_TYPEMASK) {
        ("toggle", "Button", BS_AUTOCHECKBOX | BS_CHECKBOX)
        | ("invoke", "Button", BS_PUSHBUTTON | BS_DEFPUSHBUTTON) => Some("win32_button"),
        ("fill", "Edit", _) if style & (ES_READONLY | ES_PASSWORD) == 0 => Some("win32_edit"),
        _ => None,
    }
}
#[cfg(test)]
mod dialog_tests {
    use super::*;
    #[test]
    fn dispatch_requires_matching_action_class_and_style() {
        assert_eq!(
            dialog_method("toggle", "Button", BS_AUTOCHECKBOX | 0x50000000),
            Some("win32_button")
        );
        assert_eq!(
            dialog_method("invoke", "Button", BS_DEFPUSHBUTTON),
            Some("win32_button")
        );
        assert_eq!(dialog_method("fill", "Edit", 0x80), Some("win32_edit"));
        for (action, class, style) in [
            ("toggle", "Button", BS_AUTO3STATE),
            ("invoke", "Button", BS_CHECKBOX),
            ("toggle", "Custom", BS_CHECKBOX),
            ("fill", "Edit", ES_PASSWORD),
            ("fill", "Edit", ES_READONLY),
            ("fill", "ComboBox", 0),
        ] {
            assert!(dialog_method(action, class, style).is_none());
        }
    }
}
