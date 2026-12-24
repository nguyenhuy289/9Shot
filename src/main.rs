#![windows_subsystem = "windows"]
//! 9Shot: chụp màn hình Windows và chỉnh sửa trực tiếp trên vùng chụp.
//! File này lo phần nền: biểu tượng khay, phím tắt, menu, khởi động cùng Windows.

mod annot;
mod capture;
mod config;
mod gfx;
mod output;
mod overlay;
mod text;
mod ui;
mod util;

use config::Config;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use util::{copy_wide, wide};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "9ShotTray";
const WM_TRAY: u32 = WM_APP + 1;
const WM_CAPTURE: u32 = WM_APP + 2;
const DELAY_TIMER: usize = 7;

const ID_REGION: usize = 1;
const ID_FULL: usize = 2;
const ID_DELAY: usize = 3;
const ID_FOLDER: usize = 4;
const ID_AUTORUN: usize = 5;
const ID_CONFIG: usize = 6;
const ID_RELOAD: usize = 7;
const ID_EXIT: usize = 8;

thread_local! {
    static MAIN: Cell<HWND> = const { Cell::new(null_mut()) };
    static CFG: RefCell<Option<Config>> = const { RefCell::new(None) };
    static LAST_FILE: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    static TASKBAR_MSG: Cell<u32> = const { Cell::new(0) };
}

fn cfg() -> Config {
    CFG.with(|c| c.borrow_mut().get_or_insert_with(Config::load).clone())
}

pub fn save_dir() -> PathBuf {
    cfg().dir
}

fn main() {
    unsafe {
        let name = wide(CLASS);
        let _mutex = CreateMutexW(null(), 1, wide("Local\\9ShotSingleInstance").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // Mở lần hai: bảo bản đang chạy chụp luôn.
            let h = FindWindowW(name.as_ptr(), null());
            if !h.is_null() {
                let mut pid = 0;
                GetWindowThreadProcessId(h, &mut pid);
                AllowSetForegroundWindow(pid);
                PostMessageW(h, WM_CAPTURE, 0, 0);
            }
            return;
        }
        let inst = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: inst,
            lpszClassName: name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        let title = wide("9Shot");
        let h = CreateWindowExW(
            0, name.as_ptr(), title.as_ptr(), 0, 0, 0, 0, 0, null_mut(), null_mut(), inst, null(),
        );
        if h.is_null() {
            return;
        }
        MAIN.set(h);
        TASKBAR_MSG.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
        tray(NIM_ADD, None);
        bind_hotkeys(true);

        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        tray(NIM_DELETE, None);
    }
}

fn tray(op: NOTIFY_ICON_MESSAGE, balloon: Option<(&str, &str)>) {
    unsafe {
        let mut n: NOTIFYICONDATAW = std::mem::zeroed();
        n.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        n.hWnd = MAIN.get();
        n.uID = 1;
        n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        n.uCallbackMessage = WM_TRAY;
        n.hIcon = LoadIconW(GetModuleHandleW(null()), 1 as _);
        copy_wide(&mut n.szTip, "9Shot - bấm để chụp màn hình");
        if let Some((t, m)) = balloon {
            n.uFlags |= NIF_INFO;
            n.dwInfoFlags = NIIF_USER;
            copy_wide(&mut n.szInfoTitle, t);
            copy_wide(&mut n.szInfo, m);
        }
        Shell_NotifyIconW(op, &n);
    }
}

/// Thông báo ở góc màn hình; bấm vào sẽ mở vị trí `file` nếu có.
pub fn notify(title: &str, msg: &str, file: Option<PathBuf>) {
    LAST_FILE.with(|f| *f.borrow_mut() = file);
    tray(NIM_MODIFY, Some((title, msg)));
}

fn bind_hotkeys(first: bool) {
    let c = cfg();
    let h = MAIN.get();
    let mut ok = vec![];
    let mut bad = vec![];
    for (id, s) in [(ID_REGION, &c.region), (9, &c.region_alt), (ID_FULL, &c.full)] {
        unsafe { UnregisterHotKey(h, id as i32) };
        if s.is_empty() {
            continue;
        }
        let done = config::parse_hotkey(s)
            .is_some_and(|k| unsafe { RegisterHotKey(h, id as i32, k.mods | MOD_NOREPEAT as u32, k.vk) != 0 });
        if done {
            if id != ID_FULL {
                ok.push(s.as_str());
            }
        } else {
            bad.push(s.as_str());
        }
    }
    if !bad.is_empty() {
        let alt = if ok.is_empty() { "biểu tượng ở khay".to_string() } else { ok.join(" hoặc ") };
        notify(
            "Phím tắt đang bị chiếm hoặc sai",
            &format!("Không dùng được: {}. Hãy dùng {alt}, hoặc đổi trong Cấu hình.", bad.join(", ")),
            None,
        );
    } else if first && !autorun() {
        notify("9Shot đang chạy", &format!("Bấm {} để chụp màn hình.", ok.join(" hoặc ")), None);
    } else if !first {
        notify("Đã nạp lại cấu hình", "Phím tắt mới đã có hiệu lực.", None);
    }
}

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

fn autorun() -> bool {
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER, wide(RUN).as_ptr(), wide("9Shot").as_ptr(), RRF_RT_REG_SZ,
            null_mut(), null_mut(), null_mut(),
        ) == 0
    }
}

fn set_autorun(on: bool) {
    unsafe {
        if on {
            let Ok(exe) = std::env::current_exe() else { return };
            let v = wide(&format!("\"{}\"", exe.display()));
            RegSetKeyValueW(
                HKEY_CURRENT_USER, wide(RUN).as_ptr(), wide("9Shot").as_ptr(), REG_SZ,
                v.as_ptr() as _, (v.len() * 2) as u32,
            );
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), wide("9Shot").as_ptr());
        }
    }
}

fn shell_open(target: &str, args: &str) {
    let (t, a) = (wide(target), wide(args));
    let args = if args.is_empty() { null() } else { a.as_ptr() };
    unsafe { ShellExecuteW(null_mut(), wide("open").as_ptr(), t.as_ptr(), args, null(), SW_SHOWNORMAL) };
}

fn menu(h: HWND) {
    let c = cfg();
    unsafe {
        let m = CreatePopupMenu();
        let add = |id: usize, t: &str, checked: bool| {
            AppendMenuW(m, MF_STRING | if checked { MF_CHECKED } else { 0 }, id, wide(t).as_ptr());
        };
        let sep = || {
            AppendMenuW(m, MF_SEPARATOR, 0, null());
        };
        let hint = |t: &str, k: &str| if k.is_empty() { t.to_string() } else { format!("{t}\t{k}") };
        add(ID_REGION, &hint("Chụp vùng", &c.region), false);
        add(ID_FULL, &hint("Chụp toàn màn hình", &c.full), false);
        add(ID_DELAY, "Chụp sau 3 giây", false);
        sep();
        add(ID_FOLDER, "Mở thư mục ảnh", false);
        add(ID_AUTORUN, "Khởi động cùng Windows", autorun());
        add(ID_CONFIG, "Cấu hình…", false);
        add(ID_RELOAD, "Nạp lại cấu hình", false);
        sep();
        add(ID_EXIT, "Thoát", false);
        SetMenuDefaultItem(m, ID_REGION as u32, 0);
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        SetForegroundWindow(h);
        let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, h, null()) as usize;
        DestroyMenu(m);
        PostMessageW(h, WM_NULL, 0, 0);
        match id {
            // Đợi menu biến mất hẳn rồi mới chụp.
            ID_REGION | ID_FULL => {
                SetTimer(h, DELAY_TIMER, 200, None);
                FULL.set(id == ID_FULL);
            }
            ID_DELAY => {
                SetTimer(h, DELAY_TIMER, 3000, None);
                FULL.set(false);
            }
            ID_FOLDER => {
                let _ = std::fs::create_dir_all(&c.dir);
                shell_open(&c.dir.to_string_lossy(), "");
            }
            ID_AUTORUN => set_autorun(!autorun()),
            ID_CONFIG => shell_open("notepad.exe", &format!("\"{}\"", config::path().display())),
            ID_RELOAD => {
                CFG.with(|c| *c.borrow_mut() = None);
                bind_hotkeys(false);
            }
            ID_EXIT => {
                DestroyWindow(h);
            }
            _ => {}
        }
    }
}

thread_local! {
    static FULL: Cell<bool> = const { Cell::new(false) };
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => overlay::open(wp == ID_FULL),
        WM_CAPTURE => overlay::open(false),
        WM_TIMER if wp == DELAY_TIMER => {
            KillTimer(h, DELAY_TIMER);
            overlay::open(FULL.get());
        }
        WM_TRAY => match lp as u32 {
            WM_LBUTTONUP => overlay::open(false),
            WM_RBUTTONUP => menu(h),
            NIN_BALLOONUSERCLICK => {
                if let Some(p) = LAST_FILE.with(|f| f.borrow().clone()) {
                    shell_open("explorer.exe", &format!("/select,\"{}\"", p.display()));
                }
            }
            _ => {}
        },
        WM_DESTROY => PostQuitMessage(0),
        // Explorer khởi động lại thì phải thêm lại biểu tượng khay.
        _ if msg != 0 && msg == TASKBAR_MSG.get() => tray(NIM_ADD, None),
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    0
}
