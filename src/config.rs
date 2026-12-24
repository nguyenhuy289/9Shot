//! Cấu hình dạng `khoá = giá trị` trong %APPDATA%\9Shot\config.ini
use std::path::PathBuf;

pub const MOD_ALT: u32 = 1;
pub const MOD_CTRL: u32 = 2;
pub const MOD_SHIFT: u32 = 4;
pub const MOD_WIN: u32 = 8;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hotkey {
    pub mods: u32,
    pub vk: u32,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub region: String,
    pub region_alt: String,
    pub full: String,
    pub dir: PathBuf,
}

const TEMPLATE: &str = "\
; Cấu hình 9Shot. Sửa xong: chuột phải biểu tượng 9Shot ở khay > Nạp lại cấu hình.
; Phím tắt ghép bằng dấu +, ví dụ: Ctrl+Shift+S, Alt+F1, PrintScreen. Để trống là tắt.
phim_chup_vung = PrintScreen
phim_chup_vung_du_phong = Ctrl+Alt+X
phim_chup_man_hinh = Ctrl+PrintScreen
; Thư mục lưu ảnh. Để trống là Pictures\\9Shot
thu_muc_luu =
";

pub fn path() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("9Shot").join("config.ini")
}

impl Config {
    pub fn load() -> Config {
        let p = path();
        let text = std::fs::read(&p).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_else(|_| {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            // Có BOM để Notepad cũ đọc đúng tiếng Việt; xuống dòng kiểu Windows.
            let _ = std::fs::write(&p, format!("\u{feff}{}", TEMPLATE.replace('\n', "\r\n")));
            TEMPLATE.to_string()
        });
        Config::parse(&text)
    }

    pub fn parse(text: &str) -> Config {
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
        let mut c = Config {
            region: "PrintScreen".into(),
            region_alt: "Ctrl+Alt+X".into(),
            full: "Ctrl+PrintScreen".into(),
            dir: home.join("Pictures").join("9Shot"),
        };
        for line in text.trim_start_matches('\u{feff}').lines() {
            let line = line.trim();
            if line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim().to_string();
            match k.trim() {
                "phim_chup_vung" => c.region = v,
                "phim_chup_vung_du_phong" => c.region_alt = v,
                "phim_chup_man_hinh" => c.full = v,
                "thu_muc_luu" if !v.is_empty() => c.dir = PathBuf::from(v.trim_matches('"')),
                _ => {}
            }
        }
        c
    }
}

pub fn parse_hotkey(s: &str) -> Option<Hotkey> {
    let mut hk = Hotkey { mods: 0, vk: 0 };
    for part in s.split('+') {
        let p = part.trim().to_ascii_lowercase();
        match p.as_str() {
            "ctrl" | "control" => hk.mods |= MOD_CTRL,
            "alt" => hk.mods |= MOD_ALT,
            "shift" => hk.mods |= MOD_SHIFT,
            "win" => hk.mods |= MOD_WIN,
            _ if hk.vk != 0 => return None,
            "printscreen" | "prtsc" | "prtscn" => hk.vk = 0x2C,
            "pause" => hk.vk = 0x13,
            "insert" => hk.vk = 0x2D,
            "home" => hk.vk = 0x24,
            "end" => hk.vk = 0x23,
            "scrolllock" => hk.vk = 0x91,
            _ => {
                let b = p.as_bytes();
                if b.len() == 1 && b[0].is_ascii_alphanumeric() {
                    hk.vk = b[0].to_ascii_uppercase() as u32;
                } else {
                    let n: u32 = p.strip_prefix('f')?.parse().ok()?;
                    if !(1..=24).contains(&n) {
                        return None;
                    }
                    hk.vk = 0x6F + n;
                }
            }
        }
    }
    // Chữ/số trần sẽ chặn luôn việc gõ phím đó trên toàn máy.
    let bare_char = hk.mods & !MOD_SHIFT == 0 && (0x30..=0x5A).contains(&hk.vk);
    (hk.vk != 0 && !bare_char).then_some(hk)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doc_phim_tat() {
        assert_eq!(parse_hotkey("PrintScreen"), Some(Hotkey { mods: 0, vk: 0x2C }));
        assert_eq!(parse_hotkey(" ctrl + Shift + s"), Some(Hotkey { mods: 6, vk: 0x53 }));
        assert_eq!(parse_hotkey("Alt+F12"), Some(Hotkey { mods: 1, vk: 0x7B }));
        for bad in ["", "Ctrl", "A", "Shift+A", "Ctrl+A+B", "F25", "Ctrl+abc"] {
            assert_eq!(parse_hotkey(bad), None, "{bad}");
        }
    }
    #[test]
    fn doc_cau_hinh() {
        let c = Config::parse("\u{feff}; ghi chú\r\nphim_chup_vung = Alt+Q\r\nphim_chup_man_hinh =\r\nthu_muc_luu = D:\\Ảnh\r\n");
        assert_eq!(c.region, "Alt+Q");
        assert_eq!(c.full, "");
        assert_eq!(c.region_alt, "Ctrl+Alt+X");
        assert_eq!(c.dir, PathBuf::from("D:\\Ảnh"));
    }
}
