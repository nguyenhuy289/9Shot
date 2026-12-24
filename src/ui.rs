//! Thanh công cụ nổi: bố cục, biểu tượng vector, chú giải.
use crate::annot::Tool;
use crate::gfx::{round_rect, Canvas, Rect, Rgb};
use crate::text::TextEngine;
use tiny_skia::{BlendMode, LineCap, LineJoin, PathBuilder, Stroke};

pub const ACCENT: Rgb = [59, 130, 246];
const BG: Rgb = [31, 35, 43];
const EDGE: Rgb = [68, 75, 89];
const HOVER: Rgb = [55, 62, 75];
const FG: Rgb = [232, 236, 243];
const OFF: Rgb = [104, 112, 128];

pub const COLORS: [Rgb; 8] = [
    [239, 68, 68],
    [249, 115, 22],
    [250, 204, 21],
    [34, 197, 94],
    [59, 130, 246],
    [168, 85, 247],
    [17, 24, 39],
    [255, 255, 255],
];
pub const WIDTHS: [f32; 4] = [2.0, 4.0, 7.0, 12.0];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Btn {
    Tool(Tool),
    Undo,
    Redo,
    Close,
    SaveAs,
    Save,
    Copy,
    Color(usize),
    Width(usize),
}

pub fn tip(b: Btn) -> &'static str {
    match b {
        Btn::Tool(Tool::Move) => "Chọn / di chuyển (V)",
        Btn::Tool(Tool::Pen) => "Bút vẽ (P)",
        Btn::Tool(Tool::Line) => "Đường thẳng (L)",
        Btn::Tool(Tool::Arrow) => "Mũi tên (A)",
        Btn::Tool(Tool::Rect) => "Khung chữ nhật (R)",
        Btn::Tool(Tool::Ellipse) => "Hình elip (E)",
        Btn::Tool(Tool::Marker) => "Bút dạ quang (H)",
        Btn::Tool(Tool::Text) => "Ghi chữ (T)",
        Btn::Tool(Tool::Number) => "Đánh số thứ tự (N)",
        Btn::Tool(Tool::Mosaic) => "Che thông tin (M)",
        Btn::Undo => "Hoàn tác (Ctrl+Z)",
        Btn::Redo => "Làm lại (Ctrl+Y)",
        Btn::Close => "Huỷ (Esc)",
        Btn::SaveAs => "Lưu thành… (Ctrl+Shift+S)",
        Btn::Save => "Lưu nhanh (Ctrl+S)",
        Btn::Copy => "Sao chép (Enter)",
        Btn::Color(_) => "Đổi màu",
        Btn::Width(_) => "Đổi độ dày (lăn chuột)",
    }
}

const ROW: &[Option<Btn>] = &[
    Some(Btn::Tool(Tool::Move)),
    Some(Btn::Tool(Tool::Arrow)),
    Some(Btn::Tool(Tool::Rect)),
    Some(Btn::Tool(Tool::Ellipse)),
    Some(Btn::Tool(Tool::Line)),
    Some(Btn::Tool(Tool::Pen)),
    Some(Btn::Tool(Tool::Marker)),
    Some(Btn::Tool(Tool::Text)),
    Some(Btn::Tool(Tool::Number)),
    Some(Btn::Tool(Tool::Mosaic)),
    None,
    Some(Btn::Undo),
    Some(Btn::Redo),
    None,
    Some(Btn::Close),
    Some(Btn::SaveAs),
    Some(Btn::Save),
    Some(Btn::Copy),
];

#[derive(Clone, PartialEq, Default)]
pub struct Bar {
    pub main: Rect,
    pub opts: Rect,
    pub btns: Vec<(Btn, Rect)>,
}

fn px(v: f32, s: f32) -> i32 {
    (v * s).round() as i32
}

/// Đặt thanh công cụ sát vùng chọn: ưu tiên phía dưới, rồi phía trên, cuối cùng là bên trong.
pub fn layout(sel: &Rect, mon: &Rect, s: f32, with_opts: bool, with_colors: bool) -> Bar {
    let (b, pad, gap, sep) = (px(34.0, s), px(5.0, s), px(2.0, s), px(11.0, s));
    let h = b + pad * 2;
    let n = ROW.iter().flatten().count() as i32;
    let seps = ROW.len() as i32 - n;
    let w = pad * 2 + n * b + (n - 1) * gap + seps * sep;
    let space = px(8.0, s);
    let oh = px(36.0, s);
    let total = h + px(6.0, s) + oh;
    let vis = sel.intersect(mon);
    let below = vis.y1 + space;
    let (y, up) = if below + total <= mon.y1 {
        (below, false)
    } else if vis.y0 - space - total >= mon.y0 {
        (vis.y0 - space - h, true)
    } else {
        (vis.y1 - space - h, true)
    };
    let main = Rect::size(vis.x1 - w, y, w, h).clamp_into(&mon.inflate(-px(4.0, s)));
    let mut out = Bar { main, ..Default::default() };
    let mut x = main.x0 + pad;
    for it in ROW {
        match it {
            Some(k) => {
                out.btns.push((*k, Rect::size(x, main.y0 + pad, b, b)));
                x += b + gap;
            }
            None => x += sep,
        }
    }
    if with_opts {
        let c = px(26.0, s);
        let nc = if with_colors { COLORS.len() as i32 } else { 0 };
        let nw = WIDTHS.len() as i32;
        let ow = pad * 2 + (nw + nc) * c + if nc > 0 { sep } else { 0 };
        let oy = if up { main.y0 - px(6.0, s) - oh } else { main.y1 + px(6.0, s) };
        out.opts = Rect::size(main.x0, oy, ow, oh);
        let mut x = main.x0 + pad;
        let y = oy + (oh - c) / 2;
        for i in 0..nw {
            out.btns.push((Btn::Width(i as usize), Rect::size(x, y, c, c)));
            x += c;
        }
        x += sep;
        for i in 0..nc {
            out.btns.push((Btn::Color(i as usize), Rect::size(x, y, c, c)));
            x += c;
        }
    }
    out
}

pub struct BarState {
    pub tool: Tool,
    pub hover: Option<Btn>,
    pub color: Rgb,
    pub width: f32,
    pub can_undo: bool,
    pub can_redo: bool,
}

pub fn draw(cv: &mut Canvas, te: &TextEngine, bar: &Bar, st: &BarState, s: f32) {
    panel(cv, bar.main, 9.0 * s);
    if !bar.opts.is_empty() {
        panel(cv, bar.opts, 8.0 * s);
    }
    for (b, r) in &bar.btns {
        let hover = st.hover == Some(*b);
        match b {
            Btn::Color(i) => {
                let c = COLORS[*i];
                let (cx, cy) = center(r);
                if c == st.color {
                    circle(cv, cx, cy, 11.0 * s, FG);
                    circle(cv, cx, cy, 9.3 * s, BG);
                } else {
                    circle(cv, cx, cy, if hover { 10.0 } else { 8.6 } * s, EDGE);
                }
                circle(cv, cx, cy, if c == st.color { 7.6 } else { 7.8 } * s, c);
            }
            Btn::Width(i) => {
                let on = WIDTHS[*i] == st.width;
                if on || hover {
                    cv.fill_path(&round_rect(r.inflate(-1), 6.0 * s), if on { ACCENT } else { HOVER }, 255);
                }
                let (cx, cy) = center(r);
                circle(cv, cx, cy, [2.0, 3.2, 5.0, 7.2][*i] * s, FG);
            }
            _ => {
                let active = *b == Btn::Tool(st.tool) || *b == Btn::Copy;
                let enabled = match b {
                    Btn::Undo => st.can_undo,
                    Btn::Redo => st.can_redo,
                    _ => true,
                };
                if active {
                    let c = if hover { [96, 156, 250] } else { ACCENT };
                    cv.fill_path(&round_rect(*r, 7.0 * s), c, 255);
                } else if hover && enabled {
                    cv.fill_path(&round_rect(*r, 7.0 * s), HOVER, 255);
                }
                let c = if !enabled { OFF } else if active { [255; 3] } else { FG };
                icon(cv, te, *b, r, c);
            }
        }
    }
}

fn panel(cv: &mut Canvas, r: Rect, rad: f32) {
    cv.fill_path(&round_rect(r, rad), EDGE, 255);
    cv.fill_path(&round_rect(r.inflate(-1), rad - 1.0), BG, 255);
}

fn center(r: &Rect) -> (f32, f32) {
    ((r.x0 + r.x1) as f32 / 2.0, (r.y0 + r.y1) as f32 / 2.0)
}

fn circle(cv: &mut Canvas, x: f32, y: f32, r: f32, c: Rgb) {
    if let Some(p) = PathBuilder::from_circle(x, y, r) {
        cv.fill_path(&p, c, 255);
    }
}

/// Biểu tượng vẽ trên lưới 24x24.
fn icon(cv: &mut Canvas, te: &TextEngine, b: Btn, r: &Rect, c: Rgb) {
    let k = r.w() as f32 * 0.62 / 24.0;
    let (cx, cy) = center(r);
    let at = |x: f32, y: f32| (cx + (x - 12.0) * k, cy + (y - 12.0) * k);
    let st = |w: f32| Stroke { width: w * k, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
    let poly = |cv: &mut Canvas, pts: &[(f32, f32)], close: bool, fill: bool| {
        let mut p = PathBuilder::new();
        for (i, q) in pts.iter().enumerate() {
            let q = at(q.0, q.1);
            if i == 0 {
                p.move_to(q.0, q.1)
            } else {
                p.line_to(q.0, q.1)
            }
        }
        if close {
            p.close();
        }
        if let Some(p) = p.finish() {
            if fill {
                cv.fill_path(&p, c, 255);
            }
            cv.stroke_path(&p, c, &st(if fill { 1.0 } else { 2.2 }), BlendMode::SourceOver);
        }
    };
    let rrect = |cv: &mut Canvas, x0: f32, y0: f32, x1: f32, y1: f32, rad: f32| {
        let (a, b) = (at(x0, y0), at(x1, y1));
        let p = crate::gfx::round_rect_f(a.0, a.1, b.0, b.1, rad * k);
        cv.stroke_path(&p, c, &st(2.2), BlendMode::SourceOver);
    };
    let letter = |cv: &mut Canvas, t: &str, size: f32| {
        let m = te.render(t, (size * k) as i32, true);
        cv.blend_mask((cx - m.w as f32 / 2.0).round() as i32, (cy - m.h as f32 / 2.0).round() as i32, &m, c);
    };
    match b {
        Btn::Tool(Tool::Move) => {
            poly(cv, &[(5., 3.), (19.5, 11.5), (12.8, 13.2), (9.2, 19.8)], true, true)
        }
        Btn::Tool(Tool::Arrow) => {
            poly(cv, &[(4.5, 19.5), (19., 5.)], false, false);
            poly(cv, &[(9.5, 4.5), (19.5, 4.5), (19.5, 14.5)], false, false);
        }
        Btn::Tool(Tool::Rect) => rrect(cv, 3., 5., 21., 19., 2.),
        Btn::Tool(Tool::Ellipse) => {
            let p = at(12., 12.);
            if let Some(p) = PathBuilder::from_circle(p.0, p.1, 9. * k) {
                cv.stroke_path(&p, c, &st(2.2), BlendMode::SourceOver);
            }
        }
        Btn::Tool(Tool::Line) => poly(cv, &[(4.5, 19.5), (19.5, 4.5)], false, false),
        Btn::Tool(Tool::Pen) => {
            poly(cv, &[(4., 20.), (5.2, 15.), (16.5, 3.7), (20.3, 7.5), (9., 18.8)], true, false);
            poly(cv, &[(14., 6.2), (17.8, 10.)], false, false);
        }
        Btn::Tool(Tool::Marker) => {
            poly(cv, &[(8., 12.5), (15.5, 3.5), (20.5, 8.), (12.5, 16.5)], true, false);
            poly(cv, &[(8., 12.5), (12.5, 16.5), (9.5, 18.), (6., 17.5)], true, true);
            poly(cv, &[(3., 21.5), (17., 21.5)], false, false);
        }
        Btn::Tool(Tool::Text) => {
            poly(cv, &[(5., 7.5), (5., 4.5), (19., 4.5), (19., 7.5)], false, false);
            poly(cv, &[(12., 4.5), (12., 20.)], false, false);
            poly(cv, &[(9., 20.), (15., 20.)], false, false);
        }
        Btn::Tool(Tool::Number) => {
            let p = at(12., 12.);
            if let Some(p) = PathBuilder::from_circle(p.0, p.1, 10. * k) {
                cv.stroke_path(&p, c, &st(2.0), BlendMode::SourceOver);
            }
            letter(cv, "1", 15.0);
        }
        Btn::Tool(Tool::Mosaic) => {
            for i in 0..9 {
                if i % 2 == 0 {
                    let (x, y) = (3.0 + (i % 3) as f32 * 6.2, 3.0 + (i / 3) as f32 * 6.2);
                    poly(cv, &[(x, y), (x + 5.6, y), (x + 5.6, y + 5.6), (x, y + 5.6)], true, true);
                }
            }
        }
        Btn::Undo | Btn::Redo => {
            let f = |x: f32| if b == Btn::Undo { x } else { 24.0 - x };
            poly(cv, &[(f(8.5), 3.5), (f(3.5), 8.5), (f(8.5), 13.5)], false, false);
            let mut p = PathBuilder::new();
            let (a, q, d, e, g) = (at(f(4.), 8.5), at(f(14.5), 8.5), at(f(20.5), 8.5), at(f(20.5), 20.), at(f(14.), 20.));
            p.move_to(a.0, a.1);
            p.line_to(q.0, q.1);
            p.cubic_to(d.0, d.1, e.0, e.1, g.0, g.1);
            let z = at(f(9.5), 20.);
            p.line_to(z.0, z.1);
            if let Some(p) = p.finish() {
                cv.stroke_path(&p, c, &st(2.2), BlendMode::SourceOver);
            }
        }
        Btn::Close => {
            poly(cv, &[(5.5, 5.5), (18.5, 18.5)], false, false);
            poly(cv, &[(18.5, 5.5), (5.5, 18.5)], false, false);
        }
        Btn::Save => {
            poly(cv, &[(12., 3.), (12., 15.)], false, false);
            poly(cv, &[(6.8, 10.), (12., 15.2), (17.2, 10.)], false, false);
            poly(cv, &[(3.5, 16.), (3.5, 20.5), (20.5, 20.5), (20.5, 16.)], false, false);
        }
        Btn::SaveAs => {
            poly(cv, &[(3., 19.5), (3., 4.5), (9., 4.5), (11.5, 7.5), (21., 7.5), (21., 19.5)], true, false);
            poly(cv, &[(8.5, 13.5), (15.5, 13.5)], false, false);
            poly(cv, &[(12., 10.), (12., 17.)], false, false);
        }
        Btn::Copy => {
            rrect(cv, 8.5, 8.5, 20.5, 20.5, 2.5);
            poly(cv, &[(5., 15.5), (3.5, 15.5), (3.5, 3.5), (15.5, 3.5), (15.5, 5.)], false, false);
        }
        Btn::Color(_) | Btn::Width(_) => {}
    }
}

/// Nhãn chữ nhỏ trên nền tối.
pub fn label_size(te: &TextEngine, t: &str, s: f32) -> (i32, i32) {
    let f = px(13.0, s);
    (te.width(t, f, false) + px(14.0, s), te.line_height(f, false) + px(7.0, s))
}

pub fn draw_label(cv: &mut Canvas, te: &TextEngine, r: Rect, t: &str, s: f32) {
    panel(cv, r, 5.0 * s);
    let f = px(13.0, s);
    let m = te.render(t, f, false);
    cv.blend_mask(r.x0 + px(7.0, s), r.y0 + (r.h() - m.h) / 2, &m, FG);
}
