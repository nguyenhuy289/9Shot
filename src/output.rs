//! Đưa ảnh ra ngoài: clipboard, file PNG/JPG, hộp thoại lưu.
use crate::gfx::Canvas;
use crate::util::{timestamp, wide};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{GlobalFree, HWND};
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::UI::Controls::Dialogs::*;

pub fn png(img: &Canvas) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, img.w as u32, img.h as u32);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.set_compression(png::Compression::Fast);
    let mut w = e.write_header().map_err(|e| e.to_string())?;
    w.write_image_data(&img.to_rgb()).map_err(|e| e.to_string())?;
    w.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

/// Bitmap 24 bit (CF_DIB): định dạng mọi ứng dụng Windows đều dán được.
pub fn dib24(img: &Canvas) -> Vec<u8> {
    let stride = ((img.w * 3 + 3) / 4 * 4) as usize;
    let size = stride * img.h as usize;
    let mut v = Vec::with_capacity(40 + size);
    v.extend_from_slice(&40u32.to_le_bytes());
    v.extend_from_slice(&img.w.to_le_bytes());
    v.extend_from_slice(&img.h.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&24u16.to_le_bytes());
    v.extend_from_slice(&0u32.to_le_bytes());
    v.extend_from_slice(&(size as u32).to_le_bytes());
    v.extend_from_slice(&[0; 16]);
    for y in (0..img.h).rev() {
        let o = (y * img.w) as usize;
        for p in &img.px[o..o + img.w as usize] {
            v.extend_from_slice(&p.to_le_bytes()[..3]);
        }
        v.resize(v.len() + stride - img.w as usize * 3, 0);
    }
    v
}

unsafe fn put(fmt: u32, data: &[u8]) -> bool {
    let h = GlobalAlloc(GMEM_MOVEABLE as _, data.len());
    if h.is_null() {
        return false;
    }
    let p = GlobalLock(h) as *mut u8;
    if p.is_null() {
        GlobalFree(h);
        return false;
    }
    std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
    GlobalUnlock(h);
    if SetClipboardData(fmt, h as _).is_null() {
        GlobalFree(h);
        return false;
    }
    true
}

unsafe fn open_clipboard(owner: HWND) -> bool {
    // Ứng dụng khác có thể đang giữ clipboard trong chốc lát.
    for _ in 0..20 {
        if OpenClipboard(owner) != 0 {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    false
}

pub fn copy(owner: HWND, img: &Canvas) -> Result<(), String> {
    let dib = dib24(img);
    let png = png(img)?;
    unsafe {
        if !open_clipboard(owner) {
            return Err("Clipboard đang bị ứng dụng khác giữ".into());
        }
        EmptyClipboard();
        let ok = put(8 /* CF_DIB */, &dib);
        put(RegisterClipboardFormatW(wide("PNG").as_ptr()), &png);
        CloseClipboard();
        if ok {
            Ok(())
        } else {
            Err("Không ghi được ảnh vào clipboard".into())
        }
    }
}

pub fn clipboard_text(owner: HWND) -> Option<String> {
    unsafe {
        if !open_clipboard(owner) {
            return None;
        }
        let h = GetClipboardData(13 /* CF_UNICODETEXT */);
        let mut out = None;
        if !h.is_null() {
            let p = GlobalLock(h as _) as *const u16;
            if !p.is_null() {
                let mut n = 0;
                while *p.add(n) != 0 {
                    n += 1;
                }
                out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)));
                GlobalUnlock(h as _);
            }
        }
        CloseClipboard();
        out
    }
}

pub fn save(img: &Canvas, path: &Path) -> Result<(), String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let data = if ext == "jpg" || ext == "jpeg" {
        let (w, h) = (u16::try_from(img.w), u16::try_from(img.h));
        let (Ok(w), Ok(h)) = (w, h) else { return Err("Ảnh quá lớn cho định dạng JPG".into()) };
        let mut out = Vec::new();
        jpeg_encoder::Encoder::new(&mut out, 92)
            .encode(&img.to_rgb(), w, h, jpeg_encoder::ColorType::Rgb)
            .map_err(|e| e.to_string())?;
        out
    } else {
        png(img)?
    };
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("Không tạo được thư mục {}: {e}", d.display()))?;
    }
    std::fs::write(path, data).map_err(|e| format!("Không ghi được {}: {e}", path.display()))
}

/// Tên theo thời gian, thêm (2), (3)… nếu trùng.
pub fn auto_path(dir: &Path) -> PathBuf {
    let base = format!("9Shot_{}", timestamp());
    let mut p = dir.join(format!("{base}.png"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{base}_{n}.png"));
        n += 1;
    }
    p
}

pub fn ask_path(owner: HWND, dir: &Path) -> Option<PathBuf> {
    let _ = std::fs::create_dir_all(dir);
    let mut buf = [0u16; 1024];
    crate::util::copy_wide(&mut buf, &format!("9Shot_{}", timestamp()));
    let filter = wide("Ảnh PNG (*.png)\0*.png\0Ảnh JPG (*.jpg)\0*.jpg\0");
    let (dir, title, ext) = (wide(&dir.to_string_lossy()), wide("Lưu ảnh chụp"), wide("png"));
    unsafe {
        let mut o: OPENFILENAMEW = std::mem::zeroed();
        o.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        o.hwndOwner = owner;
        o.lpstrFilter = filter.as_ptr();
        o.nFilterIndex = 1;
        o.lpstrFile = buf.as_mut_ptr();
        o.nMaxFile = buf.len() as u32;
        o.lpstrInitialDir = dir.as_ptr();
        o.lpstrTitle = title.as_ptr();
        o.lpstrDefExt = ext.as_ptr();
        o.lpfnHook = None;
        o.pvReserved = null_mut();
        o.Flags = OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER;
        if GetSaveFileNameW(&mut o) == 0 {
            return None;
        }
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..n])))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dib_dung_kich_thuoc_va_mau() {
        let mut c = Canvas::new(3, 2);
        c.px[0] = 0xFF112233; // góc trên trái
        let d = dib24(&c);
        assert_eq!(d.len(), 40 + 12 * 2);
        assert_eq!(&d[40 + 12..40 + 15], &[0x33, 0x22, 0x11]); // dòng trên nằm cuối
    }
}
