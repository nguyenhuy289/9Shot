//! Lớp phủ toàn màn hình: chọn vùng rồi chỉnh sửa ngay tại chỗ.
use crate::annot::{Annot, Kind, Pt, Tool};
use crate::capture::{self, Shot};
use crate::gfx::{Canvas, Rect, Rgb};
use crate::output;
use crate::text::TextEngine;
use crate::ui::{self, Bar, BarState, Btn, ACCENT};
use crate::util::{dib_header, wide};
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const MAG_COLS: i32 = 21;
const MAG_ROWS: i32 = 13;
const CARET_TIMER: usize = 1;

#[derive(Clone, Copy, PartialEq)]
enum Action {
    None,
    Close,
    Copy,
    Save,
    SaveAs,
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    None,
    /// Đang kéo tạo vùng chọn mới từ điểm này.
    NewSel((i32, i32)),
    MoveSel { from: (i32, i32), orig: Rect },
    /// Bit 1 trái, 2 trên, 4 phải, 8 dưới.
    Resize { edges: u8, from: (i32, i32), orig: Rect },
    Draw,
    MoveAnnot { last: (i32, i32), moved: bool },
}

struct Edit {
    idx: usize,
    caret: usize,
    before: Option<String>,
}

#[derive(Clone, PartialEq, Default)]
struct View {
    hole: Rect,
    ready: bool,
    label: Rect,
    label_text: String,
    bar: Bar,
    bar_key: String,
    tip: Rect,
    tip_text: &'static str,
    mag: Rect,
    outline: Rect,
    scale: f32,
}

pub struct Overlay {
    hwnd: HWND,
    shot: Shot,
    /// Ảnh gốc đã gộp chú thích.
    comp: Canvas,
    back: Canvas,
    te: TextEngine,
    annots: Vec<Annot>,
    undo: Vec<Vec<Annot>>,
    redo: Vec<Vec<Annot>>,
    painted: Rect,
    stale: bool,
    sel: Option<Rect>,
    drag: Drag,
    tool: Tool,
    color: Rgb,
    marker_color: Rgb,
    width: f32,
    hover: Option<Btn>,
    mouse: (i32, i32),
    selected: Option<usize>,
    edit: Option<Edit>,
    high: u16,
    caret_on: bool,
    view: View,
}

#[derive(Clone, Copy)]
struct Prefs {
    color: Rgb,
    marker: Rgb,
    width: f32,
}

thread_local! {
    static OV: RefCell<Option<Box<Overlay>>> = const { RefCell::new(None) };
    static OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Nhớ màu và độ dày giữa các lần chụp.
    static PREFS: std::cell::Cell<Prefs> =
        const { std::cell::Cell::new(Prefs { color: ui::COLORS[0], marker: ui::COLORS[2], width: 4.0 }) };
}

/// Mở lớp phủ. `full` = chọn sẵn nguyên màn hình đang có con trỏ.
pub fn open(full: bool) {
    if OPEN.replace(true) {
        return;
    }
    let Some(shot) = capture::take() else {
        OPEN.set(false);
        crate::notify("Không chụp được màn hình", "Hãy thử lại.", None);
        return;
    };
    unsafe {
        // Menu khay còn mở sẽ giữ chuột, làm lớp phủ không nhận được thao tác.
        EndMenu();
        let inst = GetModuleHandleW(null());
        let cls = wide("9ShotOverlay");
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: inst,
            lpszClassName: cls.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_CROSS),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        let (w, h) = (shot.image.w, shot.image.h);
        let origin = shot.origin;
        let title = wide("9Shot");
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW, cls.as_ptr(), title.as_ptr(), WS_POPUP,
            origin.0, origin.1, w, h, null_mut(), null_mut(), inst, null(),
        );
        if hwnd.is_null() {
            OPEN.set(false);
            return;
        }
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        let mouse = (pt.x - origin.0, pt.y - origin.1);
        let p = PREFS.get();
        let comp = shot.image.clone();
        let sel = full.then(|| shot.monitor_at(mouse).rect);
        let mut o = Box::new(Overlay {
            hwnd,
            back: Canvas::new(w, h),
            comp,
            shot,
            te: TextEngine::new(),
            annots: vec![],
            undo: vec![],
            redo: vec![],
            painted: Rect::EMPTY,
            stale: false,
            sel,
            drag: Drag::None,
            tool: Tool::Move,
            color: p.color,
            marker_color: p.marker,
            width: p.width,
            hover: None,
            mouse,
            selected: None,
            edit: None,
            high: 0,
            caret_on: true,
            view: View::default(),
        });
        o.view = o.make_view();
        OV.with(|c| *c.borrow_mut() = Some(o));
        ShowWindow(hwnd, SW_SHOW);
        focus(hwnd);
        UpdateWindow(hwnd);
    }
}

unsafe fn focus(hwnd: HWND) {
    SetForegroundWindow(hwnd);
    let fg = GetForegroundWindow();
    if fg != hwnd && !fg.is_null() {
        // Chụp hẹn giờ không đi kèm thao tác phím nên Windows có thể chặn việc lấy tiêu điểm.
        let other = GetWindowThreadProcessId(fg, null_mut());
        let me = GetCurrentThreadId();
        AttachThreadInput(me, other, 1);
        SetForegroundWindow(hwnd);
        AttachThreadInput(me, other, 0);
    }
    SetFocus(hwnd);
}

fn key(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(vk as i32) < 0 }
}

fn f(p: (i32, i32)) -> Pt {
    (p.0 as f32, p.1 as f32)
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let action = OV.with(|c| {
        let mut c = c.try_borrow_mut().ok()?;
        let o = c.as_deref_mut()?;
        o.message(msg, wp, lp)
    });
    match action {
        Some(a) => {
            run(h, a);
            LRESULT::from(msg == WM_SETCURSOR || msg == WM_ERASEBKGND)
        }
        None => {
            if msg == WM_DESTROY {
                OV.with(|c| c.borrow_mut().take());
                OPEN.set(false);
            }
            DefWindowProcW(h, msg, wp, lp)
        }
    }
}

/// Chạy khi không còn giữ trạng thái, vì hộp thoại và DestroyWindow gửi ngược message về cửa sổ.
fn run(h: HWND, a: Action) {
    if a == Action::None {
        return;
    }
    let img = OV.with(|c| c.borrow_mut().as_deref_mut().and_then(|o| o.result()));
    let cfg_dir = crate::save_dir();
    if a == Action::Close {
        unsafe { DestroyWindow(h) };
        return;
    }
    let Some(img) = img else { return };
    let path = match a {
        Action::SaveAs => match output::ask_path(h, &cfg_dir) {
            Some(p) => Some(p),
            None => {
                unsafe { SetFocus(h) };
                return;
            }
        },
        Action::Save => Some(output::auto_path(&cfg_dir)),
        _ => None,
    };
    let res = match &path {
        Some(p) => output::save(&img, p),
        None => output::copy(h, &img),
    };
    match res {
        Ok(()) => {
            unsafe { DestroyWindow(h) };
            if let Some(p) = path {
                crate::notify("Đã lưu ảnh", &p.display().to_string(), Some(p.clone()));
            }
        }
        // Giữ nguyên lớp phủ để không mất phần đang sửa.
        Err(e) => unsafe {
            MessageBoxW(h, wide(&e).as_ptr(), wide("9Shot").as_ptr(), MB_ICONERROR);
            SetFocus(h);
        },
    }
}

impl Overlay {
    // ---------- Xử lý message ----------

    /// Trả về None khi muốn để Windows xử lý mặc định.
    fn message(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<Action> {
        let pos = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
        let mut act = Action::None;
        match msg {
            WM_PAINT => {
                self.paint();
                return Some(act);
            }
            WM_ERASEBKGND => return Some(act),
            WM_SETCURSOR => {
                self.set_cursor();
                return Some(act);
            }
            WM_DISPLAYCHANGE => return Some(Action::Close),
            WM_CLOSE => return Some(Action::Close),
            WM_MOUSEMOVE => self.mouse_move(pos),
            WM_LBUTTONDOWN => {
                unsafe { SetCapture(self.hwnd) };
                act = self.mouse_down(pos);
            }
            WM_LBUTTONUP => {
                self.mouse_up(pos);
                unsafe { ReleaseCapture() };
            }
            WM_LBUTTONDBLCLK => act = self.double_click(pos),
            WM_RBUTTONUP => act = self.right_click(),
            WM_MOUSEWHEEL => {
                let d = ((wp >> 16) & 0xFFFF) as i16;
                if self.sel.is_some() {
                    self.set_width((self.width + if d > 0 { 1.0 } else { -1.0 }).clamp(1.0, 30.0));
                }
            }
            WM_KEYDOWN => act = self.key_down(wp as u16),
            WM_CHAR => self.char_in(wp as u16),
            WM_TIMER if wp == CARET_TIMER => {
                self.caret_on = !self.caret_on;
                let r = self.caret_rect();
                self.invalidate(r);
                return Some(act);
            }
            _ => return None,
        }
        self.sync();
        Some(act)
    }

    fn ready(&self) -> bool {
        self.sel.is_some() && !matches!(self.drag, Drag::NewSel(_))
    }

    fn scale(&self) -> f32 {
        let p = self.sel.map_or(self.mouse, |s| (s.x1 - 1, s.y1 - 1));
        self.shot.monitor_at(p).scale
    }

    fn handles(&self, s: &Rect) -> [(u8, (i32, i32)); 8] {
        let (mx, my) = ((s.x0 + s.x1) / 2, (s.y0 + s.y1) / 2);
        [
            (3, (s.x0, s.y0)),
            (6, (s.x1 - 1, s.y0)),
            (9, (s.x0, s.y1 - 1)),
            (12, (s.x1 - 1, s.y1 - 1)),
            (2, (mx, s.y0)),
            (8, (mx, s.y1 - 1)),
            (1, (s.x0, my)),
            (4, (s.x1 - 1, my)),
        ]
    }

    fn handle_at(&self, p: (i32, i32)) -> Option<u8> {
        let s = self.sel?;
        let t = (8.0 * self.scale()) as i32;
        self.handles(&s).iter().find(|(_, c)| (c.0 - p.0).abs() <= t && (c.1 - p.1).abs() <= t).map(|h| h.0)
    }

    fn button_at(&self, p: (i32, i32)) -> Option<Btn> {
        self.view.bar.btns.iter().find(|(_, r)| r.contains(p)).map(|b| b.0)
    }

    fn on_bar(&self, p: (i32, i32)) -> bool {
        self.view.bar.main.contains(p) || self.view.bar.opts.contains(p)
    }

    fn annot_at(&self, p: (i32, i32)) -> Option<usize> {
        if !self.sel?.contains(p) {
            return None;
        }
        self.annots.iter().rposition(|a| a.hit(f(p), &self.te))
    }

    fn window_at(&self, p: (i32, i32)) -> Rect {
        let b = self.shot.image.bounds();
        let r = self.shot.windows.iter().find(|r| r.contains(p)).map(|r| r.intersect(&b));
        r.unwrap_or(self.shot.monitor_at(p).rect)
    }

    fn mouse_move(&mut self, p: (i32, i32)) {
        let shift = key(VK_SHIFT);
        self.mouse = p;
        let bounds = self.shot.image.bounds();
        match self.drag {
            Drag::None => {
                self.hover = if self.ready() { self.button_at(p) } else { None };
            }
            Drag::NewSel(a) => {
                if (p.0 - a.0).abs() > 3 || (p.1 - a.1).abs() > 3 {
                    self.sel = Some(Rect::corners(a, p).intersect(&bounds));
                }
            }
            Drag::MoveSel { from, orig } => {
                self.sel = Some(orig.offset(p.0 - from.0, p.1 - from.1).clamp_into(&bounds));
            }
            Drag::Resize { edges, from, orig } => {
                let (dx, dy) = (p.0 - from.0, p.1 - from.1);
                let mut r = orig;
                if edges & 1 != 0 { r.x0 += dx }
                if edges & 2 != 0 { r.y0 += dy }
                if edges & 4 != 0 { r.x1 += dx }
                if edges & 8 != 0 { r.y1 += dy }
                let r = Rect::new(r.x0.min(r.x1), r.y0.min(r.y1), r.x0.max(r.x1), r.y0.max(r.y1)).intersect(&bounds);
                if r.w() >= 2 && r.h() >= 2 {
                    self.sel = Some(r);
                }
            }
            Drag::Draw => {
                let q = f(p);
                if let Some(a) = self.annots.last_mut() {
                    match &mut a.kind {
                        Kind::Pen(v) | Kind::Marker(v) => {
                            if shift {
                                // Giữ Shift: kẻ thẳng ngang/dọc từ điểm đầu.
                                v.truncate(1);
                                v.push(snap(v[0], q, false));
                            } else if v.last().is_none_or(|l| (l.0 - q.0).hypot(l.1 - q.1) >= 1.5) {
                                v.push(q);
                            }
                        }
                        Kind::Line(s, e) | Kind::Arrow(s, e) => *e = if shift { snap(*s, q, true) } else { q },
                        Kind::Rect(s, e) | Kind::Ellipse(s, e) | Kind::Mosaic(s, e) => {
                            *e = if shift {
                                let d = (q.0 - s.0).abs().max((q.1 - s.1).abs());
                                (s.0 + d.copysign(q.0 - s.0), s.1 + d.copysign(q.1 - s.1))
                            } else {
                                q
                            }
                        }
                        Kind::Number(c, _) | Kind::Text(c, _) => *c = q,
                    }
                    self.stale = true;
                }
            }
            Drag::MoveAnnot { last, moved } => {
                let (dx, dy) = (p.0 - last.0, p.1 - last.1);
                if dx == 0 && dy == 0 {
                    return;
                }
                if !moved && self.edit.is_none() {
                    self.push_undo();
                }
                if let Some(a) = self.selected.and_then(|i| self.annots.get_mut(i)) {
                    a.translate(dx as f32, dy as f32);
                    self.stale = true;
                }
                self.drag = Drag::MoveAnnot { last: p, moved: true };
            }
        }
    }

    fn mouse_down(&mut self, p: (i32, i32)) -> Action {
        self.mouse = p;
        let Some(sel) = self.sel else {
            self.drag = Drag::NewSel(p);
            return Action::None;
        };
        if let Some(b) = self.button_at(p) {
            return self.press(b);
        }
        if self.on_bar(p) {
            return Action::None;
        }
        if let Some(e) = &self.edit {
            let i = e.idx;
            if self.annots[i].bounds(&self.te).contains(p) {
                self.selected = Some(i);
                self.drag = Drag::MoveAnnot { last: p, moved: false };
                return Action::None;
            }
            self.commit_text();
            if self.tool == Tool::Text {
                return Action::None;
            }
        }
        if let Some(edges) = self.handle_at(p) {
            self.drag = Drag::Resize { edges, from: p, orig: sel };
            return Action::None;
        }
        if self.tool == Tool::Move {
            self.selected = self.annot_at(p);
            self.drag = if let Some(i) = self.selected {
                self.adopt(i);
                Drag::MoveAnnot { last: p, moved: false }
            } else if sel.contains(p) {
                Drag::MoveSel { from: p, orig: sel }
            } else {
                Drag::NewSel(p)
            };
            return Action::None;
        }
        if !sel.contains(p) {
            return Action::None;
        }
        self.selected = None;
        let q = f(p);
        let kind = match self.tool {
            Tool::Pen => Kind::Pen(vec![q]),
            Tool::Marker => Kind::Marker(vec![q]),
            Tool::Line => Kind::Line(q, q),
            Tool::Arrow => Kind::Arrow(q, q),
            Tool::Rect => Kind::Rect(q, q),
            Tool::Ellipse => Kind::Ellipse(q, q),
            Tool::Mosaic => Kind::Mosaic(q, q),
            Tool::Text => Kind::Text(q, String::new()),
            Tool::Number => {
                let max = self.annots.iter().filter_map(|a| if let Kind::Number(_, n) = a.kind { Some(n) } else { None });
                Kind::Number(q, max.max().unwrap_or(0) + 1)
            }
            Tool::Move => return Action::None,
        };
        self.push_undo();
        self.annots.push(Annot { kind, color: self.cur_color(), width: self.width, scale: self.scale() });
        self.stale = true;
        if self.tool == Tool::Text {
            let i = self.annots.len() - 1;
            let lh = self.te.line_height(self.annots[i].text_size(), true);
            self.annots[i].translate(0.0, -(lh / 2) as f32);
            self.start_edit(i, None);
        } else {
            self.drag = Drag::Draw;
        }
        Action::None
    }

    fn mouse_up(&mut self, p: (i32, i32)) {
        self.mouse = p;
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::NewSel(a) => {
                let tiny = (p.0 - a.0).abs() <= 3 && (p.1 - a.1).abs() <= 3;
                if tiny && self.sel.is_none() {
                    self.sel = Some(self.window_at(p));
                }
            }
            Drag::Draw => {
                let tiny = |a: &Pt, b: &Pt| (a.0 - b.0).abs() < 3.0 && (a.1 - b.1).abs() < 3.0;
                let drop = match self.annots.last().map(|a| &a.kind) {
                    Some(Kind::Line(a, b) | Kind::Arrow(a, b)) => tiny(a, b),
                    Some(Kind::Rect(a, b) | Kind::Ellipse(a, b) | Kind::Mosaic(a, b)) => tiny(a, b),
                    _ => false,
                };
                if drop {
                    self.annots.pop();
                    self.undo.pop();
                    self.stale = true;
                }
            }
            _ => {}
        }
        self.hover = if self.ready() { self.button_at(p) } else { None };
    }

    fn double_click(&mut self, p: (i32, i32)) -> Action {
        if self.button_at(p).is_none() && !self.on_bar(p) && self.sel.is_some() {
            if let Some(i) = self.annot_at(p) {
                if let Kind::Text(_, s) = &self.annots[i].kind {
                    if self.edit.is_none() {
                        let s = s.clone();
                        self.push_undo();
                        self.adopt(i);
                        self.start_edit(i, Some(s));
                    }
                    return Action::None;
                }
            } else if self.tool == Tool::Move && self.sel.is_some_and(|s| s.contains(p)) {
                return Action::Copy;
            }
        }
        unsafe { SetCapture(self.hwnd) };
        self.mouse_down(p)
    }

    fn right_click(&mut self) -> Action {
        if self.drag != Drag::None {
            return Action::None;
        }
        if self.sel.is_none() {
            return Action::Close;
        }
        if self.edit.is_some() {
            self.commit_text();
        } else if self.tool != Tool::Move || self.selected.is_some() {
            self.tool = Tool::Move;
            self.selected = None;
        } else if self.annots.is_empty() {
            self.sel = None;
            self.hover = None;
        }
        Action::None
    }

    fn press(&mut self, b: Btn) -> Action {
        if !matches!(b, Btn::Color(_) | Btn::Width(_)) {
            self.commit_text();
        }
        match b {
            Btn::Tool(t) => {
                self.tool = t;
                self.selected = None;
            }
            Btn::Undo => self.step(true),
            Btn::Redo => self.step(false),
            Btn::Close => return Action::Close,
            Btn::SaveAs => return Action::SaveAs,
            Btn::Save => return Action::Save,
            Btn::Copy => return Action::Copy,
            Btn::Color(i) => self.set_color(ui::COLORS[i]),
            Btn::Width(i) => self.set_width(ui::WIDTHS[i]),
        }
        Action::None
    }

    fn key_down(&mut self, vk: VIRTUAL_KEY) -> Action {
        let (ctrl, shift, alt) = (key(VK_CONTROL), key(VK_SHIFT), key(VK_MENU));
        if self.drag != Drag::None {
            return if vk == VK_ESCAPE { Action::Close } else { Action::None };
        }
        if ctrl && !alt {
            if self.sel.is_none() && vk != VK_A {
                return Action::None;
            }
            match vk {
                VK_C if self.edit.is_none() || !shift => return Action::Copy,
                VK_S => return if shift { Action::SaveAs } else { Action::Save },
                VK_V if self.edit.is_some() => {
                    if let Some(t) = output::clipboard_text(self.hwnd) {
                        self.insert(&t.replace('\r', "").replace('\t', "    "));
                    }
                }
                VK_Z => {
                    self.commit_text();
                    self.step(!shift);
                }
                VK_Y => {
                    self.commit_text();
                    self.step(false);
                }
                VK_A if self.edit.is_none() => self.sel = Some(self.shot.monitor_at(self.mouse).rect),
                VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN if self.edit.is_none() => {
                    if let Some(s) = &mut self.sel {
                        let d = if shift { 10 } else { 1 };
                        match vk {
                            VK_LEFT => s.x1 = (s.x1 - d).max(s.x0 + 2),
                            VK_RIGHT => s.x1 += d,
                            VK_UP => s.y1 = (s.y1 - d).max(s.y0 + 2),
                            _ => s.y1 += d,
                        }
                        *s = s.intersect(&self.shot.image.bounds());
                    }
                }
                _ => {}
            }
            return Action::None;
        }
        if self.edit.is_some() {
            self.edit_key(vk);
            return Action::None;
        }
        match vk {
            VK_ESCAPE => return Action::Close,
            _ if self.sel.is_none() || alt => {}
            VK_RETURN => return Action::Copy,
            VK_DELETE | VK_BACK => {
                if let Some(i) = self.selected.take() {
                    self.push_undo();
                    self.annots.remove(i);
                    self.stale = true;
                }
            }
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => {
                let d = if shift { 10 } else { 1 };
                let (dx, dy) = match vk {
                    VK_LEFT => (-d, 0),
                    VK_RIGHT => (d, 0),
                    VK_UP => (0, -d),
                    _ => (0, d),
                };
                if let Some(i) = self.selected {
                    self.push_undo();
                    self.annots[i].translate(dx as f32, dy as f32);
                    self.stale = true;
                } else if let Some(s) = self.sel {
                    self.sel = Some(s.offset(dx, dy).clamp_into(&self.shot.image.bounds()));
                }
            }
            _ => {
                let t = match vk {
                    VK_V => Tool::Move,
                    VK_P => Tool::Pen,
                    VK_L => Tool::Line,
                    VK_A => Tool::Arrow,
                    VK_R => Tool::Rect,
                    VK_E => Tool::Ellipse,
                    VK_H => Tool::Marker,
                    VK_T => Tool::Text,
                    VK_N => Tool::Number,
                    VK_M => Tool::Mosaic,
                    _ => return Action::None,
                };
                self.tool = t;
                self.selected = None;
            }
        }
        Action::None
    }

    // ---------- Gõ chữ ----------

    fn start_edit(&mut self, idx: usize, before: Option<String>) {
        let caret = before.as_ref().map_or(0, |s| s.chars().count());
        self.edit = Some(Edit { idx, caret, before });
        self.selected = None;
        self.caret_on = true;
        self.stale = true;
        unsafe { SetTimer(self.hwnd, CARET_TIMER, 530, None) };
    }

    /// Bộ gõ (Unikey, EVKey…) gửi phím xoá lùi rồi ký tự Unicode, nên chỉ cần xử lý đúng WM_CHAR.
    fn char_in(&mut self, u: u16) {
        if self.edit.is_none() {
            return;
        }
        if (0xD800..0xDC00).contains(&u) {
            self.high = u;
            return;
        }
        let ch = if (0xDC00..0xE000).contains(&u) {
            char::decode_utf16([self.high, u]).next().and_then(|r| r.ok())
        } else {
            char::from_u32(u as u32)
        };
        match ch {
            Some('\u{8}') => self.erase(true),
            Some('\r') => self.insert("\n"),
            Some(c) if !c.is_control() => self.insert(c.encode_utf8(&mut [0; 4])),
            _ => {}
        }
    }

    fn with_text(&mut self, g: impl FnOnce(&mut Vec<char>, &mut usize)) {
        if let Some(e) = &mut self.edit {
            if let Kind::Text(_, s) = &mut self.annots[e.idx].kind {
                let mut v: Vec<char> = s.chars().collect();
                g(&mut v, &mut e.caret);
                *s = v.into_iter().collect();
            }
        }
        self.caret_on = true;
        self.stale = true;
    }

    fn insert(&mut self, t: &str) {
        self.with_text(|v, c| {
            for ch in t.chars() {
                v.insert(*c, ch);
                *c += 1;
            }
        });
    }

    fn erase(&mut self, back: bool) {
        self.with_text(|v, c| {
            if back && *c > 0 {
                *c -= 1;
                v.remove(*c);
            } else if !back && *c < v.len() {
                v.remove(*c);
            }
        });
    }

    fn edit_key(&mut self, vk: VIRTUAL_KEY) {
        let line_start = |v: &[char], c: usize| v[..c].iter().rposition(|&x| x == '\n').map_or(0, |i| i + 1);
        let line_end = |v: &[char], c: usize| v[c..].iter().position(|&x| x == '\n').map_or(v.len(), |i| c + i);
        match vk {
            VK_ESCAPE => self.commit_text(),
            VK_DELETE => self.erase(false),
            VK_LEFT => self.with_text(|_, c| *c = c.saturating_sub(1)),
            VK_RIGHT => self.with_text(|v, c| *c = (*c + 1).min(v.len())),
            VK_HOME => self.with_text(|v, c| *c = line_start(v, *c)),
            VK_END => self.with_text(|v, c| *c = line_end(v, *c)),
            VK_UP => self.with_text(|v, c| {
                let s = line_start(v, *c);
                if s > 0 {
                    let p = line_start(v, s - 1);
                    *c = (p + (*c - s)).min(s - 1);
                }
            }),
            VK_DOWN => self.with_text(|v, c| {
                let (s, e) = (line_start(v, *c), line_end(v, *c));
                if e < v.len() {
                    *c = (e + 1 + (*c - s)).min(line_end(v, e + 1));
                }
            }),
            _ => {}
        }
    }

    fn commit_text(&mut self) {
        let Some(e) = self.edit.take() else { return };
        unsafe { KillTimer(self.hwnd, CARET_TIMER) };
        self.stale = true;
        let Kind::Text(_, s) = &self.annots[e.idx].kind else { return };
        if s.trim().is_empty() {
            self.annots.remove(e.idx);
            self.selected = None;
            if e.before.is_none() {
                self.undo.pop();
            }
        } else if self.undo.last() == Some(&self.annots) {
            self.undo.pop();
        }
    }

    fn caret_rect(&self) -> Rect {
        let Some(e) = &self.edit else { return Rect::EMPTY };
        let a = &self.annots[e.idx];
        let Kind::Text(p, s) = &a.kind else { return Rect::EMPTY };
        let pre: String = s.chars().take(e.caret).collect();
        let (n, last) = (pre.matches('\n').count() as i32, pre.rsplit('\n').next().unwrap_or(""));
        let size = a.text_size();
        let lh = self.te.line_height(size, true);
        let t = (2.0 * a.scale).round() as i32;
        Rect::size(p.0 as i32 + self.te.width(last, size, true), p.1 as i32 + n * lh, t, lh)
    }

    // ---------- Chú thích ----------

    fn push_undo(&mut self) {
        self.undo.push(self.annots.clone());
        self.redo.clear();
    }

    fn step(&mut self, back: bool) {
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some(a) = from.pop() {
            to.push(std::mem::replace(&mut self.annots, a));
            self.selected = None;
            self.stale = true;
        }
    }

    fn cur_color(&self) -> Rgb {
        let marker = match self.target() {
            Some(i) => matches!(self.annots[i].kind, Kind::Marker(_)),
            None => self.tool == Tool::Marker,
        };
        if marker {
            self.marker_color
        } else {
            self.color
        }
    }

    /// Đối tượng sẽ nhận thay đổi màu/độ dày.
    fn target(&self) -> Option<usize> {
        self.edit.as_ref().map(|e| e.idx).or(self.selected).filter(|&i| i < self.annots.len())
    }

    /// Thanh tuỳ chọn hiện đúng màu và độ dày của đối tượng vừa chọn.
    fn adopt(&mut self, i: usize) {
        let a = &self.annots[i];
        self.width = a.width;
        if matches!(a.kind, Kind::Marker(_)) {
            self.marker_color = a.color;
        } else if !matches!(a.kind, Kind::Mosaic(..)) {
            self.color = a.color;
        }
    }

    fn set_color(&mut self, c: Rgb) {
        let marker = match self.target() {
            Some(i) => matches!(self.annots[i].kind, Kind::Marker(_)),
            None => self.tool == Tool::Marker,
        };
        if marker {
            self.marker_color = c;
        } else {
            self.color = c;
        }
        self.change_target(|a| a.color = c);
    }

    fn set_width(&mut self, w: f32) {
        self.width = w;
        self.change_target(|a| a.width = w);
    }

    fn change_target(&mut self, g: impl FnOnce(&mut Annot)) {
        if let Some(i) = self.target() {
            if self.edit.is_none() {
                self.push_undo();
            }
            g(&mut self.annots[i]);
            self.stale = true;
        }
        PREFS.set(Prefs { color: self.color, marker: self.marker_color, width: self.width });
    }

    fn rebuild(&mut self) {
        let img = self.shot.image.bounds();
        let now = self.annots.iter().fold(Rect::EMPTY, |r, a| r.union(&a.bounds(&self.te))).intersect(&img);
        self.comp.copy_from(&self.shot.image, self.painted);
        for a in &self.annots {
            a.draw(&mut self.comp, &self.te);
        }
        let dirty = self.painted.union(&now);
        self.painted = now;
        self.stale = false;
        self.invalidate(dirty);
    }

    fn result(&mut self) -> Option<Canvas> {
        self.commit_text();
        self.sync();
        Some(self.comp.crop(self.sel?))
    }

    // ---------- Vẽ ----------

    fn make_view(&self) -> View {
        let ready = self.ready();
        let s = self.scale();
        let px = |v: f32| (v * s).round() as i32;
        let hole = self.sel.unwrap_or_else(|| self.window_at(self.mouse));
        let mon = self.shot.monitor_at((hole.x1 - 1, hole.y1 - 1)).rect;
        let mut v = View { hole, ready, scale: s, ..Default::default() };

        v.label_text = format!("{} × {}", hole.w(), hole.h());
        let (lw, lh) = ui::label_size(&self.te, &v.label_text, s);
        let ly = if hole.y0 - lh - px(6.0) >= mon.y0 { hole.y0 - lh - px(6.0) } else { hole.y0 + px(8.0) };
        let lx = if ly > hole.y0 { hole.x0 + px(8.0) } else { hole.x0 };
        v.label = Rect::size(lx, ly, lw, lh).clamp_into(&mon);

        // Khi đang kéo thì ẩn thanh công cụ cho thoáng, trừ lúc vẽ.
        let quiet = matches!(self.drag, Drag::NewSel(_) | Drag::Resize { .. } | Drag::MoveSel { .. });
        if ready && !quiet {
            let mosaic = match self.target() {
                Some(i) => matches!(self.annots[i].kind, Kind::Mosaic(..)),
                None => self.tool == Tool::Mosaic,
            };
            let opts = self.tool != Tool::Move || self.target().is_some();
            v.bar = ui::layout(&hole, &mon, s, opts, !mosaic);
            v.bar_key = format!(
                "{:?}{:?}{:?}{}{}{}",
                self.tool, self.hover, self.cur_color(), self.width, self.undo.is_empty(), self.redo.is_empty()
            );
            if let Some((b, r)) = self.hover.and_then(|h| v.bar.btns.iter().find(|x| x.0 == h)) {
                v.tip_text = ui::tip(*b);
                let (w, h) = ui::label_size(&self.te, v.tip_text, s);
                let all = v.bar.main.union(&v.bar.opts);
                let y = if all.y1 + px(6.0) + h <= mon.y1 { all.y1 + px(6.0) } else { all.y0 - px(6.0) - h };
                v.tip = Rect::size((r.x0 + r.x1 - w) / 2, y, w, h).clamp_into(&mon);
            }
        }
        if !ready || matches!(self.drag, Drag::Resize { .. }) {
            let z = px(7.0);
            let (w, h) = (MAG_COLS * z + 2, MAG_ROWS * z + 2 + px(24.0));
            let m = self.shot.monitor_at(self.mouse).rect;
            let g = px(18.0);
            let x = if self.mouse.0 + g + w <= m.x1 { self.mouse.0 + g } else { self.mouse.0 - g - w };
            let y = if self.mouse.1 + g + h <= m.y1 { self.mouse.1 + g } else { self.mouse.1 - g - h };
            v.mag = Rect::size(x, y, w, h);
        }
        if let Some(i) = self.target() {
            v.outline = self.annots[i].bounds(&self.te);
        }
        v
    }

    fn invalidate(&self, r: Rect) {
        let r = r.intersect(&self.shot.image.bounds());
        if !r.is_empty() {
            let r = RECT { left: r.x0, top: r.y0, right: r.x1, bottom: r.y1 };
            unsafe { InvalidateRect(self.hwnd, &r, 0) };
        }
    }

    /// So khung hình mới với khung cũ và chỉ yêu cầu vẽ lại phần thay đổi.
    fn sync(&mut self) {
        if self.stale {
            self.rebuild();
        }
        let n = self.make_view();
        let o = std::mem::replace(&mut self.view, n.clone());
        let pad = (6.0 * n.scale.max(o.scale)) as i32 + 1;
        if (o.hole, o.ready) != (n.hole, n.ready) {
            self.invalidate(o.hole.inflate(pad));
            self.invalidate(n.hole.inflate(pad));
        }
        if (o.label, &o.label_text) != (n.label, &n.label_text) {
            self.invalidate(o.label);
            self.invalidate(n.label);
        }
        if o.bar != n.bar || o.bar_key != n.bar_key {
            for r in [o.bar.main, o.bar.opts, n.bar.main, n.bar.opts] {
                self.invalidate(r);
            }
        }
        if (o.tip, o.tip_text) != (n.tip, n.tip_text) {
            self.invalidate(o.tip);
            self.invalidate(n.tip);
        }
        if o.mag != n.mag {
            self.invalidate(o.mag);
            self.invalidate(n.mag);
        }
        if o.outline != n.outline {
            self.invalidate(o.outline);
            self.invalidate(n.outline);
        }
    }

    fn paint(&mut self) {
        unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(self.hwnd, &mut ps);
            let r = ps.rcPaint;
            let clip = Rect::new(r.left, r.top, r.right, r.bottom).intersect(&self.back.bounds());
            if !clip.is_empty() {
                let clip = self.render(clip);
                let bi = dib_header(self.back.w, clip.h());
                let first = self.back.px.as_ptr().add((clip.y0 * self.back.w) as usize);
                SetDIBitsToDevice(
                    dc, clip.x0, clip.y0, clip.w() as u32, clip.h() as u32, clip.x0, 0, 0, clip.h() as u32,
                    first as _, &bi, DIB_RGB_COLORS,
                );
            }
            EndPaint(self.hwnd, &ps);
        }
    }

    fn render(&mut self, mut clip: Rect) -> Rect {
        let v = self.view.clone();
        let s = v.scale;
        let img = self.back.bounds();
        // Các khối khử răng cưa phải vẽ trọn vẹn nên nới vùng vẽ cho đủ.
        let blocks = [v.label, v.bar.main, v.bar.opts, v.tip, v.mag];
        loop {
            let n = blocks.iter().filter(|b| !b.intersect(&clip).is_empty()).fold(clip, |c, b| c.union(b)).intersect(&img);
            if n == clip {
                break;
            }
            clip = n;
        }
        let cv = &mut self.back;
        cv.copy_from(&self.comp, clip);
        let h = v.hole.intersect(&clip);
        if h.is_empty() {
            cv.dim(clip);
        } else {
            cv.dim(Rect::new(clip.x0, clip.y0, clip.x1, h.y0));
            cv.dim(Rect::new(clip.x0, h.y1, clip.x1, clip.y1));
            cv.dim(Rect::new(clip.x0, h.y0, h.x0, h.y1));
            cv.dim(Rect::new(h.x1, h.y0, clip.x1, h.y1));
        }
        let t = ((if self.sel.is_some() { 1.0 } else { 3.0 }) * s).round() as i32;
        // Viền nằm ngoài vùng chọn để không che điểm ảnh; sát mép màn hình thì lùi vào trong.
        let edge = if self.sel.is_some() { v.hole.inflate(t).intersect(&img) } else { v.hole };
        cv.frame(edge, t, &clip, ACCENT);
        if v.ready {
            let a = (4.0 * s).round() as i32;
            for (_, c) in self.handles(&v.hole) {
                let cv = &mut self.back;
                let r = Rect::new(c.0 - a, c.1 - a, c.0 + a + 1, c.1 + a + 1);
                cv.fill(r, &clip, ACCENT);
                cv.fill(r.inflate(-(1.5 * s).round() as i32), &clip, [255; 3]);
            }
        }
        let caret = self.caret_rect();
        let color = self.edit.as_ref().map(|e| self.annots[e.idx].color);
        let cv = &mut self.back;
        if !v.outline.is_empty() {
            cv.dashed(v.outline, &clip);
        }
        if let (true, Some(c)) = (self.caret_on, color) {
            cv.fill(caret, &clip, c);
        }
        let vis = |r: &Rect| !r.intersect(&clip).is_empty();
        if vis(&v.label) {
            ui::draw_label(cv, &self.te, v.label, &v.label_text, s);
        }
        if vis(&v.bar.main) || vis(&v.bar.opts) {
            let st = BarState {
                tool: self.tool,
                hover: self.hover,
                color: self.cur_color(),
                width: self.width,
                can_undo: !self.undo.is_empty(),
                can_redo: !self.redo.is_empty(),
            };
            ui::draw(&mut self.back, &self.te, &v.bar, &st, s);
        }
        if vis(&v.tip) {
            ui::draw_label(&mut self.back, &self.te, v.tip, v.tip_text, s);
        }
        if vis(&v.mag) {
            self.draw_magnifier(v.mag, s);
        }
        clip
    }

    /// Kính lúp: phóng to quanh con trỏ, kèm toạ độ và mã màu.
    fn draw_magnifier(&mut self, r: Rect, s: f32) {
        let z = (7.0 * s).round() as i32;
        let src = &self.shot.image;
        let cv = &mut self.back;
        let all = cv.bounds();
        cv.fill(r, &all, [31, 35, 43]);
        let (cx, cy) = (MAG_COLS / 2, MAG_ROWS / 2);
        let m = self.mouse;
        for j in 0..MAG_ROWS {
            for i in 0..MAG_COLS {
                let (x, y) = (m.0 + i - cx, m.1 + j - cy);
                let p = if src.bounds().contains((x, y)) { src.get(x, y) } else { 0 };
                let c = [(p >> 16) as u8, (p >> 8) as u8, p as u8];
                cv.fill(Rect::size(r.x0 + 1 + i * z, r.y0 + 1 + j * z, z, z), &all, c);
            }
        }
        let o = Rect::size(r.x0 + 1 + cx * z, r.y0 + 1 + cy * z, z, z);
        cv.frame(o.inflate(1), 1, &all, [255; 3]);
        cv.frame(o.inflate(2), 1, &all, [20; 3]);
        cv.frame(r, 1, &all, ACCENT);
        let c = if src.bounds().contains(m) { src.get(m.0, m.1) } else { 0 } & 0xFF_FFFF;
        let t = format!("{}, {}   #{c:06X}", m.0 + self.shot.origin.0, m.1 + self.shot.origin.1);
        let k = self.te.render(&t, (12.0 * s) as i32, false);
        let top = r.y0 + 1 + MAG_ROWS * z;
        cv.blend_mask(r.x0 + (r.w() - k.w) / 2, top + (r.y1 - top - k.h) / 2, &k, [232, 236, 243]);
    }

    fn set_cursor(&self) {
        let p = self.mouse;
        let id = if self.sel.is_none() {
            IDC_CROSS
        } else {
            match self.drag {
                Drag::MoveSel { .. } | Drag::MoveAnnot { .. } => IDC_SIZEALL,
                Drag::Resize { edges, .. } => edge_cursor(edges),
                Drag::NewSel(_) | Drag::Draw => IDC_CROSS,
                Drag::None if self.button_at(p).is_some() => IDC_HAND,
                Drag::None if self.on_bar(p) => IDC_ARROW,
                Drag::None => match self.handle_at(p) {
                    Some(e) => edge_cursor(e),
                    None if !self.sel.is_some_and(|s| s.contains(p)) => {
                        if self.tool == Tool::Move { IDC_CROSS } else { IDC_ARROW }
                    }
                    None => match self.tool {
                        Tool::Move => IDC_SIZEALL,
                        Tool::Text => IDC_IBEAM,
                        _ => IDC_CROSS,
                    },
                },
            }
        };
        unsafe { SetCursor(LoadCursorW(null_mut(), id)) };
    }
}

fn edge_cursor(e: u8) -> windows_sys::core::PCWSTR {
    match e {
        3 | 12 => IDC_SIZENWSE,
        6 | 9 => IDC_SIZENESW,
        2 | 8 => IDC_SIZENS,
        _ => IDC_SIZEWE,
    }
}

/// Bắt góc: 45 độ nếu `diag`, ngược lại chỉ ngang/dọc.
fn snap(a: Pt, b: Pt, diag: bool) -> Pt {
    let step = if diag { std::f32::consts::FRAC_PI_4 } else { std::f32::consts::FRAC_PI_2 };
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let ang = (dy.atan2(dx) / step).round() * step;
    let len = dx * ang.cos() + dy * ang.sin();
    (a.0 + len * ang.cos(), a.1 + len * ang.sin())
}
