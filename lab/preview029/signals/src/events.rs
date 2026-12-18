//! Short-lived accessibility counters: no global registration, no text or keyboard events.
use serde_json::{json, Value};
use std::{
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    thread::sleep,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::HWND,
    UI::{
        Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK},
        WindowsAndMessaging::*,
    },
};
static ROOT: AtomicUsize = AtomicUsize::new(0);
static COUNTS: [AtomicUsize; 5] = [const { AtomicUsize::new(0) }; 5];
const EVENTS: [u32; 5] = [
    EVENT_OBJECT_SHOW,
    EVENT_OBJECT_HIDE,
    EVENT_OBJECT_REORDER,
    EVENT_OBJECT_LIVEREGIONCHANGED,
    EVENT_SYSTEM_FOREGROUND,
];
unsafe extern "system" fn counted(
    _: HWINEVENTHOOK,
    event: u32,
    w: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let root = HWND(ROOT.load(Relaxed) as *mut _);
    if root.0.is_null() || w.0.is_null() || (w != root && !IsChild(root, w).as_bool()) {
        return;
    }
    if let Some(i) = EVENTS.iter().position(|&e| e == event) {
        COUNTS[i].fetch_add(1, Relaxed);
    }
}
fn owner(h: HWND, pid: u32) -> bool {
    if h.0.is_null() || pid == 0 {
        return false;
    }
    let mut actual = 0;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut actual));
    }
    actual == pid
}
pub fn watch(window: usize, pid: u32, seconds: u64) -> Value {
    let h = HWND(window as *mut _);
    if !owner(h, pid) || !(2..=8).contains(&seconds) {
        return json!({"error":"invalid target or duration"});
    }
    let mut hooks = vec![];
    ROOT.store(window, Relaxed);
    let start = Instant::now();
    unsafe {
        for event in EVENTS {
            let hh = SetWinEventHook(
                event,
                event,
                None,
                Some(counted),
                pid,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            if !hh.is_invalid() {
                hooks.push(hh)
            }
        }
        let mut m = MSG::default();
        while start.elapsed() < Duration::from_secs(seconds) && owner(h, pid) {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
            sleep(Duration::from_millis(20));
        }
        let registered = hooks.len();
        let removed = hooks
            .into_iter()
            .map(|e| UnhookWinEvent(e).as_bool() as usize)
            .sum::<usize>();
        ROOT.store(0, Relaxed);
        let c = COUNTS.each_ref().map(|v| v.load(Relaxed));
        json!({"registered":registered,"removed":removed,"windowStillValid":owner(h,pid),"seconds":seconds,"show":c[0],"hide":c[1],"reorder":c[2],"liveRegion":c[3],"foreground":c[4],"messageContentsRead":false,"messageCountInferred":false})
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_systemwide() {
        assert!(watch(1, 0, 3).get("error").is_some())
    }
    #[test]
    fn requires_valid_window() {
        assert!(watch(0, 3333, 10).get("error").is_some())
    }
}
