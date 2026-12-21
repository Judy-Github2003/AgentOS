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
        Some(Target {
            hwnd: id,
            pid,
            started: ((created.dwHighDateTime as u64) << 32) | created.dwLowDateTime as u64,
            app,
        })
    }
}
unsafe extern "system" fn collect(w: HWND, items: LPARAM) -> i32 {
    let out = &mut *(items as *mut Vec<Value>);
    if GetWindowTextLengthW(w) > 0
        && GetWindowLongPtrW(w, GWL_EXSTYLE) & WS_EX_TOOLWINDOW as isize == 0
    {
        if let Some(t) = identify(w as isize) {
            let mut title = [0u16; 128];
            let n = GetWindowTextW(w, title.as_mut_ptr(), 128);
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
    pub fn poll(&mut self, t: &Target) -> bool {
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
            if self.esc.poll()
                || (fg != 0 && fg != t.hwnd && fg != self.fg)
                || GetAsyncKeyState(1) < 0
                || GetAsyncKeyState(2) < 0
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
    pub enabled: bool,
    pub duplicate: bool,
    element: IUIAutomationElement,
}
impl Node {
    pub fn row(&self) -> Value {
        json!({"label":self.label,"role":self.role,"action":self.action,"value":self.state,"ref":self.id,"enabled":self.enabled,"ambiguous":self.duplicate})
    }
    pub fn perform(&self, desired: Option<bool>) -> ComResult<()> {
        unsafe {
            match self.action {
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
unsafe fn read_node(el: IUIAutomationElement, link: &Link) -> Option<Node> {
    if el.CurrentProcessId().ok()? as u32 != link.target.pid
        || el.CurrentIsOffscreen().ok()?.as_bool()
        || el.CurrentIsPassword().ok()?.as_bool()
    {
        return None;
    }
    let role = match el.CurrentControlType().ok()?.0 {
        50000 => "按钮",
        50002 => "复选框",
        50003 => "组合框",
        50005 => "链接",
        50007 => "列表项",
        50011 => "菜单项",
        50013 => "单选项",
        50019 => "选项卡",
        50024 => "树节点",
        _ => return None,
    };
    let label = el.CurrentName().ok()?.to_string().trim().to_owned();
    if label.is_empty()
        || label.len() > 180
        || label.chars().any(char::is_control)
        || label.contains('@')
    {
        return None;
    }
    let r = el.CurrentBoundingRectangle().ok()?;
    if r.left >= r.right || r.top >= r.bottom {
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
        return None;
    }
    let enabled = el.CurrentIsEnabled().ok()?.as_bool();
    let (action, state) =
        if let Ok(p) = el.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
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
        } else if let Ok(p) = el
            .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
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
    let rid = runtime_id(&el)?;
    let aid = el.CurrentAutomationId().ok()?.to_string();
    let id = hash(&json!([link.nonce, rid, aid, label, role, action]).to_string());
    Some(Node {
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
            let mut truncated = count > 4096;
            for i in 0..count.min(4096) {
                if let Some(n) = read_node(items.GetElement(i)?, link) {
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
                visited: count.min(4096),
            })
        };
        let view = read().map_err(|_| "uia_read")?;
        link.target.check()?;
        Ok(view)
    }
}
