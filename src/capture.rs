//! Chụp toàn bộ các màn hình, liệt kê màn hình và cửa sổ đang mở.
use crate::gfx::{Canvas, Rect};
use std::ptr::null_mut;
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub struct Monitor {
    pub rect: Rect,
    pub scale: f32,
}

/// Mọi toạ độ trong đây đều tính từ góc trên trái của màn hình ảo.
pub struct Shot {
    pub origin: (i32, i32),
    pub image: Canvas,
    pub monitors: Vec<Monitor>,
    /// Từ trên xuống dưới theo thứ tự chồng lớp.
    pub windows: Vec<Rect>,
}

fn conv(r: &RECT, o: (i32, i32)) -> Rect {
    Rect::new(r.left - o.0, r.top - o.1, r.right - o.0, r.bottom - o.1)
}

struct Ctx {
    origin: (i32, i32),
    monitors: Vec<Monitor>,
    windows: Vec<Rect>,
}

unsafe extern "system" fn on_monitor(m: HMONITOR, _: HDC, r: *mut RECT, p: LPARAM) -> BOOL {
    let c = &mut *(p as *mut Ctx);
    let (mut dx, mut dy) = (96, 96);
    GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    c.monitors.push(Monitor { rect: conv(&*r, c.origin), scale: dx.max(96) as f32 / 96.0 });
    1
}

unsafe extern "system" fn on_window(h: HWND, p: LPARAM) -> BOOL {
    let c = &mut *(p as *mut Ctx);
    if IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
        return 1;
    }
    // Lớp phủ trong suốt với chuột (overlay card màn hình...) không phải thứ người dùng muốn chụp.
    if GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT as u32 != 0 {
        return 1;
    }
    let mut cloaked = 0u32;
    DwmGetWindowAttribute(h, DWMWA_CLOAKED as _, &mut cloaked as *mut _ as _, 4);
    if cloaked != 0 {
        return 1;
    }
    let mut cls = [0u16; 64];
    let n = GetClassNameW(h, cls.as_mut_ptr(), 64);
    let cls = String::from_utf16_lossy(&cls[..n.max(0) as usize]);
    if cls == "Progman" || cls == "WorkerW" {
        return 1;
    }
    let mut r: RECT = std::mem::zeroed();
    let ok = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS as _, &mut r as *mut _ as _, 16) == 0;
    if !ok || r.right <= r.left {
        GetWindowRect(h, &mut r);
    }
    let r = conv(&r, c.origin);
    if r.w() > 8 && r.h() > 8 {
        c.windows.push(r);
    }
    1
}

pub fn take() -> Option<Shot> {
    unsafe {
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if w <= 0 || h <= 0 {
            return None;
        }
        // Chụp ảnh trước tiên để giữ đúng khoảnh khắc bấm phím.
        let screen = GetDC(null_mut());
        let dc = CreateCompatibleDC(screen);
        let bi = crate::util::dib_header(w, h);
        let mut bits = null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let mut image = None;
        if !bmp.is_null() {
            let old = SelectObject(dc, bmp as _);
            if BitBlt(dc, 0, 0, w, h, screen, x, y, SRCCOPY | CAPTUREBLT) != 0 {
                GdiFlush();
                let src = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
                image = Some(Canvas { w, h, px: src.iter().map(|p| p | 0xFF00_0000).collect() });
            }
            SelectObject(dc, old);
            DeleteObject(bmp as _);
        }
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);

        let mut c = Ctx { origin: (x, y), monitors: vec![], windows: vec![] };
        EnumDisplayMonitors(null_mut(), std::ptr::null(), Some(on_monitor), &mut c as *mut _ as LPARAM);
        EnumWindows(Some(on_window), &mut c as *mut _ as LPARAM);
        let image = image?;
        if c.monitors.is_empty() {
            c.monitors.push(Monitor { rect: image.bounds(), scale: 1.0 });
        }
        Some(Shot { origin: c.origin, image, monitors: c.monitors, windows: c.windows })
    }
}

impl Shot {
    /// Màn hình chứa điểm này, hoặc màn hình gần nhất.
    pub fn monitor_at(&self, p: (i32, i32)) -> &Monitor {
        self.monitors
            .iter()
            .min_by_key(|m| {
                let r = &m.rect;
                let dx = (r.x0 - p.0).max(p.0 - r.x1 + 1).max(0) as i64;
                let dy = (r.y0 - p.1).max(p.1 - r.y1 + 1).max(0) as i64;
                dx * dx + dy * dy
            })
            .expect("luôn có ít nhất một màn hình")
    }
}
