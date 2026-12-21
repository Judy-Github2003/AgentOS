//! Process-local visual guide. Physical screen coordinates, no input injection.
use std::{
    mem::size_of,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{HWND, POINT, RECT, SIZE},
        Graphics::Gdi::*,
        UI::{
            HiDpi::*,
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE},
            WindowsAndMessaging::*,
        },
    },
};

/// Poll on the worker, never register a hotkey or consume the user's input.
pub struct EscapeStop {
    down: bool,
    last: Option<Instant>,
}

impl EscapeStop {
    pub fn new() -> Self {
        Self {
            down: Self::pressed(),
            last: None,
        }
    }

    fn pressed() -> bool {
        // Only VK_ESCAPE's high bit. The "recently pressed" low bit is shared.
        unsafe { GetAsyncKeyState(VK_ESCAPE.into()) < 0 }
    }

    pub fn poll(&mut self) -> bool {
        self.sample(Self::pressed(), Instant::now())
    }

    fn sample(&mut self, down: bool, now: Instant) -> bool {
        let press = down && !self.down;
        self.down = down;
        if !press {
            return false;
        }
        if self
            .last
            .is_some_and(|t| now.duration_since(t) <= Duration::from_secs(1))
        {
            self.last = None;
            true
        } else {
            self.last = Some(now);
            false
        }
    }
}

impl Default for EscapeStop {
    fn default() -> Self {
        Self::new()
    }
}

struct DpiScope(DPI_AWARENESS_CONTEXT);
impl Drop for DpiScope {
    fn drop(&mut self) {
        unsafe {
            SetThreadDpiAwarenessContext(self.0);
        }
    }
}

// This handle is always owned by the calling thread. Never wrap the target.
struct Guide(HWND);
impl Drop for Guide {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

type Identity = (u32, u32, [i32; 4]);

fn observe(hwnd: HWND, point: POINT) -> Result<Identity, String> {
    let mut bounds = RECT::default();
    let mut pid = 0;
    unsafe {
        let tid = GetWindowThreadProcessId(hwnd, &mut pid);
        if tid == 0
            || pid == 0
            || IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
            || GetWindowRect(hwnd, &mut bounds) == 0
        {
            return Err("target_changed".into());
        }
        if GetAncestor(WindowFromPoint(point), GA_ROOT) != hwnd {
            return Err("target_obscured".into());
        }
        Ok((
            pid,
            tid,
            [bounds.left, bounds.top, bounds.right, bounds.bottom],
        ))
    }
}

struct Frame {
    pos: POINT,
    size: SIZE,
    center: POINT,
    scale: f32,
}

impl Frame {
    fn new([l, t, r, b]: [i32; 4], dpi: u32) -> Result<Self, String> {
        let scale = (dpi as f32 / 96.).clamp(1., 4.);
        let pad = (16. * scale).ceil() as i32;
        let (w, h) = (r as i64 - l as i64, b as i64 - t as i64);
        // Bound the 32-bit DIB allocation even for malformed external rectangles.
        if w <= 0
            || h <= 0
            || w > 16384
            || h > 16384
            || (w + 2 * pad as i64) * (h + 2 * pad as i64) > 16 * 1024 * 1024
            || l < i32::MIN + pad
            || t < i32::MIN + pad
            || r > i32::MAX - pad
            || b > i32::MAX - pad
        {
            return Err("invalid_rect".into());
        }
        Ok(Self {
            pos: POINT {
                x: l - pad,
                y: t - pad,
            },
            size: SIZE {
                cx: w as i32 + 2 * pad,
                cy: h as i32 + 2 * pad,
            },
            center: POINT {
                x: l + w as i32 / 2,
                y: t + h as i32 / 2,
            },
            scale,
        })
    }

    // Transparent middle. Rounded blue outline with a white keyline and an
    // inward-pointing corner badge. Pixels are premultiplied BGRA for ULW_ALPHA.
    fn paint(&self, buf: &mut [u32]) {
        let (w, h) = (self.size.cx as usize, self.size.cy as usize);
        let s = self.scale;
        let (cx, cy) = (w as f32 * 0.5 / s, h as f32 * 0.5 / s);
        let inset = (16. * s).ceil() / s - 3.;
        let (rx, ry) = (cx - inset, cy - inset);
        let radius = rx.min(ry).min(6.);
        buf.fill(0);
        for y in 0..h {
            let py = (y as f32 + 0.5) / s - cy;
            for x in 0..w {
                let px = (x as f32 + 0.5) / s - cx;
                if px.abs() < rx - radius - 3. && py.abs() < ry - radius - 3. {
                    continue;
                }
                let (a, b) = (px.abs() - rx + radius, py.abs() - ry + radius);
                let edge = (a.max(0.).hypot(b.max(0.)) + a.max(b).min(0.) - radius).abs();
                let (u, v) = (px - rx, py + ry);
                let d = u.hypot(v);
                let arrow = ((u + v).abs() < 1.3 && (-3.4..3.5).contains(&u))
                    || ((u + 3.).abs() < 0.9 && (-2.0..4.).contains(&v))
                    || ((v - 3.).abs() < 0.9 && (-4.0..2.).contains(&u));
                let dist = (edge - 1.35).min(d - 8.);
                let color = if d < 7. && arrow {
                    0xffffffff
                } else if dist <= 0. {
                    0xff2164ec
                } else if dist < 1.2 {
                    0xffffffff
                } else {
                    let alpha = ((2.2 - dist) * 255.).clamp(0., 255.) as u32;
                    alpha * 0x01010101
                };
                buf[y * w + x] = color;
            }
        }
    }

    unsafe fn upload(&self, window: HWND) -> Result<(), String> {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return Err("overlay_unavailable".into());
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: self.size.cx,
                biHeight: -self.size.cy,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let mut ok = false;
        if !bmp.is_null() && !bits.is_null() {
            let old = SelectObject(dc, bmp);
            if !old.is_null() {
                let count = (self.size.cx * self.size.cy) as usize;
                self.paint(std::slice::from_raw_parts_mut(bits.cast(), count));
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                ok = UpdateLayeredWindow(
                    window,
                    null_mut(),
                    &self.pos,
                    &self.size,
                    dc,
                    &POINT::default(),
                    0,
                    &blend,
                    ULW_ALPHA,
                ) != 0;
                SelectObject(dc, old);
            }
        }
        DeleteDC(dc);
        if !bmp.is_null() {
            DeleteObject(bmp);
        }
        if ok {
            Ok(())
        } else {
            Err("overlay_unavailable".into())
        }
    }
}

/// Display one fixed guide on a dedicated worker. The caller can invalidate
/// it earlier when a control moves within a stationary target window.
pub fn show(
    rect: [i32; 4],
    target: isize,
    duration_ms: u32,
    cancelled: impl Fn() -> bool,
) -> Result<(), String> {
    let hwnd = target as HWND;
    let mut stop = EscapeStop::new();
    if cancelled() {
        return Err("cancelled".into());
    }
    if hwnd.is_null() || duration_ms == 0 {
        return Err("invalid_rect".into());
    }
    let prev = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    if prev.is_null() {
        return Err("overlay_unavailable".into());
    }
    let _scope = DpiScope(prev);
    let frame = Frame::new(rect, unsafe { GetDpiForWindow(hwnd) })?;
    let identity = observe(hwnd, frame.center)?;
    let [l, t, r, b] = identity.2;
    if rect[0] < l || rect[1] < t || rect[2] > r || rect[3] > b {
        return Err("invalid_rect".into());
    }
    let guide = unsafe {
        let overlay = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("STATIC"),
            null(),
            WS_POPUP | WS_DISABLED,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        if overlay.is_null() {
            return Err("overlay_unavailable".into());
        }
        let guide = Guide(overlay);
        frame.upload(guide.0)?;
        guide
    };

    let mut validate = || -> Result<(), String> {
        if cancelled() || stop.poll() {
            return Err("cancelled".into());
        }
        if observe(hwnd, frame.center)? != identity {
            return Err("target_changed".into());
        }
        Ok(())
    };
    validate()?;
    let shown = unsafe {
        SetWindowPos(
            guide.0,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOMOVE,
        )
    };
    if shown == 0 {
        return Err("overlay_unavailable".into());
    }
    let start = Instant::now();
    let duration = Duration::from_millis(duration_ms as u64);
    loop {
        validate()?;
        let left = duration.saturating_sub(start.elapsed());
        if left.is_zero() {
            return Ok(());
        }
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, guide.0, 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    PostQuitMessage(msg.wParam as i32);
                    return Err("cancelled".into());
                }
                DispatchMessageW(&msg);
            }
            if IsWindowVisible(guide.0) == 0 {
                return Err("cancelled".into());
            }
        }
        std::thread::sleep(left.min(Duration::from_millis(16)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_distinct_presses_within_one_second() {
        let mut stop = EscapeStop {
            down: false,
            last: None,
        };
        let t = Instant::now();
        assert!(!stop.sample(true, t));
        assert!(!stop.sample(true, t + Duration::from_millis(20)));
        assert!(!stop.sample(false, t + Duration::from_millis(201)));
        assert!(!stop.sample(true, t + Duration::from_millis(1100)));
        assert!(!stop.sample(false, t + Duration::from_millis(1180)));
        assert!(stop.sample(true, t + Duration::from_millis(1300)));
        assert!(!stop.sample(true, t + Duration::from_millis(1400)));
        assert!(!stop.sample(false, t + Duration::from_millis(1500)));
        assert!(!stop.sample(true, t + Duration::from_millis(1600)));
    }

    #[test]
    fn rejects_overflow_and_impossible_frames() {
        for rect in [
            [0, 0, 0, 1],
            [0, 1, 1, 0],
            [i32::MIN, -1, 0, 0],
            [0, 1, 1, i32::MAX],
            [0, 0, 8192, 8192],
        ] {
            assert!(Frame::new(rect, 96).is_err());
        }
    }

    #[test]
    fn accepts_negative_monitor_coordinates_and_keeps_center_clear() {
        for dpi in [96, 120, 144, 192] {
            let f = Frame::new([-1200, 100, -1100, 162], dpi).unwrap();
            assert_eq!((f.center.x, f.center.y), (-1150, 131));
            let mut pixels = vec![0u32; (f.size.cx * f.size.cy) as usize];
            f.paint(&mut pixels);
            let middle = (f.size.cy / 2 * f.size.cx + f.size.cx / 2) as usize;
            assert_eq!(pixels[middle], 0);
            assert!(pixels.contains(&0xff2164ec));
            assert!(pixels.contains(&0xffffffff));
            assert_eq!(pixels[0], 0);
        }
    }
}
