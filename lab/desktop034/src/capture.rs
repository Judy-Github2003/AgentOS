//! Explicit capture of the linked HWND only. PrintWindow is synchronous, so
//! this is run in the bounded desktop worker, never in Studio's UI thread.
use super::{Link, R};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use std::{mem::size_of, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::*,
    Storage::Xps::PrintWindow,
    UI::WindowsAndMessaging::GetWindowRect,
};

// Keep the base64 response, metadata and JSON envelope inside the 2 MiB pipe.
const MAX_PNG: usize = 1400 * 1024;
const PW_RENDERFULLCONTENT: u32 = 2;

fn dimensions(rect: RECT) -> R<(i32, i32)> {
    let w = rect.right.saturating_sub(rect.left);
    let h = rect.bottom.saturating_sub(rect.top);
    if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) || w * h > 10_000_000 {
        return Err("capture_size".into());
    }
    Ok((w, h))
}

fn checked_size(link: &Link) -> R<(i32, i32)> {
    if !link.live() {
        return Err("session_changed".into());
    }
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(link.target.hwnd as HWND, &mut rect) } == 0 {
        return Err("window_changed".into());
    }
    dimensions(rect)
}

struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if !self.old.is_null() {
                SelectObject(self.dc, self.old);
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
        }
    }
}

fn encode(w: i32, h: i32, bgra: &[u8]) -> R<Value> {
    let mut rgb = Vec::with_capacity(bgra.len() / 4 * 3);
    for p in bgra.chunks_exact(4) {
        rgb.extend_from_slice(&[p[2], p[1], p[0]]);
    }
    if rgb.iter().all(|v| *v == 0) {
        return Err("capture_blank".into());
    }
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    encoder
        .write_header()
        .and_then(|mut writer| {
            writer.write_image_data(&rgb)?;
            writer.finish()
        })
        .map_err(|_| "capture_encode")?;
    if bytes.len() > MAX_PNG {
        return Err("capture_size".into());
    }
    Ok(json!({"mimeType":"image/png","data":STANDARD.encode(bytes),"width":w,"height":h}))
}

pub(super) fn window(link: &Link) -> R<Value> {
    let (w, h) = checked_size(link)?;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down, one aligned 32-bit pixel per DWORD
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    // Never obtain a desktop DC. Only the target window paints into this
    // private, zero-initialized buffer. No fallback to the visible screen.
    unsafe {
        let mut s = Surface {
            dc: CreateCompatibleDC(null_mut()),
            bitmap: null_mut(),
            old: null_mut(),
        };
        if s.dc.is_null() {
            return Err("capture_dc".into());
        }
        let mut bits = null_mut();
        s.bitmap = CreateDIBSection(s.dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if s.bitmap.is_null() || bits.is_null() {
            return Err("capture_bitmap".into());
        }
        s.old = SelectObject(s.dc, s.bitmap);
        if s.old.is_null() {
            return Err("capture_select".into());
        }
        let len = (w * h * 4) as usize;
        let pixels = bits.cast::<u8>();
        pixels.write_bytes(0, len);
        if checked_size(link)? != (w, h) {
            return Err("window_changed".into());
        }
        if PrintWindow(link.target.hwnd as HWND, s.dc, PW_RENDERFULLCONTENT) == 0 || GdiFlush() == 0
        {
            return Err("capture_unavailable".into());
        }
        if checked_size(link)? != (w, h) {
            return Err("window_changed".into());
        }
        // Borrow only until the bitmap is released. No more drawing.
        let image = encode(w, h, std::slice::from_raw_parts(pixels, len))?;
        if checked_size(link)? != (w, h) {
            return Err("window_changed".into());
        }
        Ok(image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_limits_and_negative_monitor_coordinates() {
        let rect = |left, right, bottom| RECT {
            left,
            top: 0,
            right,
            bottom,
        };
        assert_eq!(dimensions(rect(-1920, 0, 1080)).unwrap(), (1920, 1080));
        assert!(dimensions(rect(0, 3840, 2160)).is_ok());
        assert!(dimensions(rect(0, 5000, 3000)).is_err());
        assert!(dimensions(rect(0, 0, 1)).is_err());
        assert!(dimensions(rect(i32::MIN, i32::MAX, 1)).is_err());
        assert!(MAX_PNG.div_ceil(3) * 4 + 1024 < 2 * 1024 * 1024);
    }

    #[test]
    fn synthetic_bgra_to_rgb_png_is_top_down() {
        assert!(encode(1, 1, &[0, 0, 0, 255]).is_err());
        let img = encode(1, 2, &[3, 2, 1, 0, 6, 5, 4, 255]).unwrap();
        assert_eq!(img["mimeType"], "image/png");
        let raw = STANDARD.decode(img["data"].as_str().unwrap()).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(raw))
            .read_info()
            .unwrap();
        let mut buf = [0; 6];
        let frame = reader.next_frame(&mut buf).unwrap();
        assert_eq!((frame.width, frame.height), (1, 2));
        assert_eq!(buf, [1, 2, 3, 4, 5, 6]);
    }
}
