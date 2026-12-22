//! Small, non-activating progress window. The native thread only sends user
//! intent. Only the execution engine may acknowledge a pause or resume.
use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
    time::Duration,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::*,
            Input::KeyboardAndMouse::{ReleaseCapture, SetCapture},
            WindowsAndMessaging::*,
        },
    },
};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Pause,
    Resume,
    Stop,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Stage {
    Running,
    Checking,
    Paused,
}
type Area = [i32; 4];
#[derive(Copy, Clone, PartialEq, Eq)]
struct Update {
    step: usize,
    stage: Stage,
    rect: Option<Area>,
}

pub struct Hud {
    handle: isize,
    tx: Sender<Option<Update>>,
    rx: Receiver<Command>,
    last: Cell<Option<Update>>,
    worker: Option<JoinHandle<()>>,
}

impl Hud {
    pub fn new(hwnd: isize, total: usize) -> Self {
        let (tx, updates) = mpsc::channel();
        let (commands, rx) = mpsc::channel();
        let (ready, id) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("AgentOS Desktop progress".into())
            .spawn(move || unsafe { run(hwnd as HWND, total.max(1), updates, commands, ready) })
            .ok();
        let handle = id.recv_timeout(Duration::from_secs(1)).unwrap_or_default();
        Self {
            handle,
            tx,
            rx,
            last: Cell::new(None),
            worker,
        }
    }
    pub fn update(&self, step: usize, stage: &str, rect: Option<Area>) {
        let stage = match stage {
            "paused" => Stage::Paused,
            "checking" => Stage::Checking,
            _ => Stage::Running,
        };
        let next = Some(Update { step, stage, rect });
        if self.last.replace(next) != next {
            let _ = self.tx.send(next);
        }
    }
    pub fn poll(&self) -> Option<Command> {
        self.rx.try_recv().ok()
    }
    pub fn contains(&self, hwnd: isize) -> bool {
        hwnd != 0 && self.handle == hwnd
    }
}
impl Drop for Hud {
    fn drop(&mut self) {
        let _ = self.tx.send(None);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

const SIZE: (i32, i32) = (350, 62);
const PRIMARY: Area = [204, 13, 266, 49];
const STOP: Area = [274, 13, 338, 49];
#[derive(Copy, Clone, PartialEq)]
struct Frame {
    dpi: u32,
    progress: Update,
    total: usize,
}
fn scaled(px: i32, dpi: u32) -> i32 {
    (px * dpi as i32 + 48) / 96
}
fn overlap(a: Area, b: Area) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}
/// Prefer the margin just outside the app. Maximized windows use a free
/// corner. If no placement avoids the target, leave the control exposed.
fn position(work: Area, app: Area, avoid: Option<Area>, dpi: u32) -> Option<Area> {
    let [l, t, r, b] = work;
    let (w, h, g) = (scaled(SIZE.0, dpi), scaled(SIZE.1, dpi), scaled(10, dpi));
    if r - l < w + g * 2 || b - t < h + g * 2 {
        return None;
    }
    let x = (app[0].midpoint(app[2]) - w / 2).clamp(l + g, r - g - w);
    let y = (app[1].midpoint(app[3]) - h / 2).clamp(t + g, b - g - h);
    [
        (x, app[1] - h - g),
        (x, app[3] + g),
        (app[2] + g, y),
        (app[0] - g - w, y),
        (x, b - g - h),
        (x, t + g),
        (l + g, t + g),
        (r - w - g, t + g),
        (l + g, b - h - g),
        (r - w - g, b - h - g),
    ]
    .into_iter()
    .map(|(x, y)| [x, y, x + w, y + h])
    .find(|&a| {
        a[0] >= l + g
            && a[1] >= t + g
            && a[2] <= r - g
            && a[3] <= b - g
            && !avoid.is_some_and(|rect| overlap(a, rect))
    })
}

impl Frame {
    fn hit(self, x: i32, y: i32) -> Option<Command> {
        let within = |area: Area| {
            let [l, t, r, b] = area.map(|p| scaled(p, self.dpi));
            x >= l && x < r && y >= t && y < b
        };
        if within(STOP) {
            Some(Command::Stop)
        } else if within(PRIMARY) {
            Some(if self.progress.stage == Stage::Paused {
                Command::Resume
            } else {
                Command::Pause
            })
        } else {
            None
        }
    }

    unsafe fn draw(self, dst: HDC) {
        let px = |n| scaled(n, self.dpi);
        let (w, h) = (px(SIZE.0), px(SIZE.1));
        let dc = CreateCompatibleDC(dst);
        if dc.is_null() {
            return;
        }
        let image = CreateCompatibleBitmap(dst, w, h);
        if image.is_null() {
            DeleteDC(dc);
            return;
        }
        let prev = SelectObject(dc, image);
        let brush = GetStockObject(DC_BRUSH);
        SelectObject(dc, brush);
        SelectObject(dc, GetStockObject(NULL_PEN));
        SetBkMode(dc, TRANSPARENT as i32);
        let rgb = |value: u32| value.swap_bytes() >> 8;
        let fill = |area: Area, diam: i32, color: u32| {
            let [l, t, r, b] = area.map(px);
            SetDCBrushColor(dc, rgb(color));
            RoundRect(dc, l, t, r + 1, b + 1, px(diam), px(diam));
        };
        let text = |s: &str, area: Area, color: u32, center: bool| {
            let [left, top, right, bottom] = area.map(px);
            let mut rect = RECT {
                left,
                top,
                right,
                bottom,
            };
            let words = s.encode_utf16().collect::<Vec<_>>();
            SetTextColor(dc, rgb(color));
            DrawTextW(
                dc,
                words.as_ptr(),
                words.len() as i32,
                &mut rect,
                DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | if center { DT_CENTER } else { DT_LEFT },
            );
        };
        let font = CreateFontW(
            -px(13),
            0,
            0,
            0,
            FW_MEDIUM as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            w!("Microsoft YaHei UI"),
        );
        if !font.is_null() {
            SelectObject(dc, font);
        }
        fill([0, 0, SIZE.0, SIZE.1], 0, 0x172033);
        let paused = self.progress.stage == Stage::Paused;
        let accent = if paused { 0xffbb5a } else { 0x72b2ff };
        fill([16, 18, 24, 26], 8, accent);
        let label = match self.progress.stage {
            Stage::Running => "正在操作",
            Stage::Checking => "等待读回",
            Stage::Paused => "已暂停",
        };
        text(label, [32, 8, 106, 36], 0xf3f7ff, false);
        let step = self.progress.step.clamp(1, self.total);
        text(
            &format!("第 {step} / {} 步", self.total),
            [107, 8, 191, 36],
            0xbed0ed,
            true,
        );
        fill([16, 41, 190, 45], 4, 0x354460);
        let width = (174.0 * step as f64 / self.total as f64).round() as i32;
        fill([16, 41, 16 + width.clamp(4, 174), 45], 4, 0x569fff);
        fill(PRIMARY, 16, if paused { 0x285683 } else { 0x2b4163 });
        text(
            if paused { "继续" } else { "暂停" },
            PRIMARY,
            0xd6eaff,
            true,
        );
        fill(STOP, 16, 0x472f42);
        text("停止", STOP, 0xffbdc4, true);
        BitBlt(dst, 0, 0, w, h, dc, 0, 0, SRCCOPY);
        SelectObject(dc, prev);
        DeleteDC(dc);
        DeleteObject(image);
        if !font.is_null() {
            DeleteObject(font);
        }
    }
}

// Every HUD owns its thread and exactly one window. No global hooks or handles
// to unrelated windows. Copy the frame before calling potentially reentrant APIs.
thread_local! {
    static VIEW: Cell<Option<Frame>> = const {Cell::new(None)};
    static ARMED: Cell<Option<Command>> = const {Cell::new(None)};
    static OUTPUT: RefCell<Option<Sender<Command>>> = const {RefCell::new(None)};
}
fn send(c: Command) {
    OUTPUT.with_borrow(|out| {
        if let Some(tx) = out {
            let _ = tx.send(c);
        }
    });
}

unsafe extern "system" fn wndproc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let hit = || {
        VIEW.get()
            .and_then(|f| f.hit(lp as i16 as i32, (lp >> 16) as i16 as i32))
    };
    match msg {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(window, &mut ps);
            if !dc.is_null() {
                if let Some(f) = VIEW.get() {
                    f.draw(dc)
                }
            }
            EndPaint(window, &ps);
        }
        WM_SETCURSOR => {
            let mut pt = POINT::default();
            let active = GetCursorPos(&mut pt) != 0
                && ScreenToClient(window, &mut pt) != 0
                && VIEW.get().and_then(|f| f.hit(pt.x, pt.y)).is_some();
            SetCursor(LoadCursorW(
                null_mut(),
                if active { IDC_HAND } else { IDC_ARROW },
            ));
            return 1;
        }
        WM_LBUTTONDOWN => {
            ARMED.set(hit());
            if ARMED.get().is_some() {
                SetCapture(window);
            }
        }
        WM_LBUTTONUP => {
            if let Some(c) = ARMED.take() {
                ReleaseCapture();
                if hit() == Some(c) {
                    send(c)
                }
            }
        }
        WM_CANCELMODE | WM_CAPTURECHANGED => ARMED.set(None),
        WM_CLOSE => send(Command::Stop),
        _ => return DefWindowProcW(window, msg, wp, lp),
    }
    0
}

unsafe fn geometry(target: HWND, avoid: Option<Area>) -> Option<(Area, u32)> {
    if IsWindowVisible(target) == 0 || IsIconic(target) != 0 {
        return None;
    }
    let mut app = RECT::default();
    if GetWindowRect(target, &mut app) == 0 {
        return None;
    }
    let monitor = MonitorFromWindow(target, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(monitor, &mut info) == 0 {
        return None;
    }
    let dpi = GetDpiForWindow(target).clamp(96, 384);
    let to_area = |r: RECT| [r.left, r.top, r.right, r.bottom];
    let coords = position(to_area(info.rcWork), to_area(app), avoid, dpi)?;
    Some((coords, dpi))
}
unsafe fn run(
    target: HWND,
    total: usize,
    rx: Receiver<Option<Update>>,
    tx: Sender<Command>,
    ready: Sender<isize>,
) {
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let instance = GetModuleHandleW(null());
    let class_name = format!(
        "AgentOS.Hud.{}\0",
        windows_sys::Win32::System::Threading::GetCurrentThreadId()
    )
    .encode_utf16()
    .collect::<Vec<_>>();
    let class = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: instance,
        lpszClassName: class_name.as_ptr(),
        ..Default::default()
    };
    if RegisterClassW(&class) == 0 {
        return;
    }
    let window = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
        class.lpszClassName,
        w!("AgentOS 桌面助手"),
        WS_POPUP,
        0,
        0,
        1,
        1,
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    if !window.is_null() {
        OUTPUT.set(Some(tx));
        let _ = ready.send(window as isize);
        let mut previous = None;
        let mut current = None;
        'listen: loop {
            while let Ok(next) = rx.try_recv() {
                match next {
                    Some(u) => current = Some(u),
                    None => break 'listen,
                }
            }
            if let Some(progress) = current {
                if let Some((area, dpi)) = geometry(target, progress.rect) {
                    let frame = Frame {
                        dpi,
                        progress,
                        total,
                    };
                    if previous != Some(area) {
                        let [x, y, r, b] = area;
                        let radius = scaled(24, dpi);
                        let mask = CreateRoundRectRgn(0, 0, r - x + 1, b - y + 1, radius, radius);
                        if !mask.is_null() && SetWindowRgn(window, mask, 0) == 0 {
                            DeleteObject(mask);
                        }
                        SetWindowPos(
                            window,
                            HWND_TOPMOST,
                            x,
                            y,
                            r - x,
                            b - y,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                        previous = Some(area);
                    }
                    if VIEW.get() != Some(frame) {
                        VIEW.set(Some(frame));
                        InvalidateRect(window, null(), 0);
                    }
                } else if previous.take().is_some() {
                    VIEW.set(None);
                    ARMED.set(None);
                    ShowWindow(window, SW_HIDE);
                }
            }
            let mut msg = MSG::default();
            for _ in 0..64 {
                if PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) == 0 {
                    break;
                }
                DispatchMessageW(&msg);
            }
            MsgWaitForMultipleObjects(0, null(), 0, 20, QS_ALLINPUT);
        }
        DestroyWindow(window);
    }
    UnregisterClassW(class.lpszClassName, instance);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn margins_and_maximized_negative_origin() {
        let work = [-1920, 0, 0, 1080];
        let app = [-1450, 300, -550, 800];
        assert!(!overlap(position(work, app, None, 144).unwrap(), app));
        let avoid = position(work, work, None, 144).unwrap();
        let second = position(work, work, Some(avoid), 144).unwrap();
        assert!(!overlap(avoid, second));
        assert!(position(work, work, Some(work), 144).is_none());
    }
    #[test]
    fn hit_testing_tracks_stage_and_dpi() {
        let mut frame = Frame {
            dpi: 144,
            total: 3,
            progress: Update {
                step: 2,
                stage: Stage::Running,
                rect: None,
            },
        };
        assert_eq!(frame.hit(352, 45), Some(Command::Pause));
        assert_eq!(frame.hit(450, 45), Some(Command::Stop));
        assert_eq!(frame.hit(400, 45), None);
        frame.progress.stage = Stage::Paused;
        assert_eq!(frame.hit(352, 45), Some(Command::Resume));
    }
}
