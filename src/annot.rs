//! Các đối tượng chú thích: vẽ, tính khung bao, dò trúng, di chuyển.
use crate::gfx::{Canvas, Rect, Rgb};
use crate::text::TextEngine;
use tiny_skia::{BlendMode, LineCap, LineJoin, PathBuilder, Stroke};

pub type Pt = (f32, f32);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Move,
    Pen,
    Line,
    Arrow,
    Rect,
    Ellipse,
    Marker,
    Text,
    Number,
    Mosaic,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Kind {
    Pen(Vec<Pt>),
    Marker(Vec<Pt>),
    Line(Pt, Pt),
    Arrow(Pt, Pt),
    Rect(Pt, Pt),
    Ellipse(Pt, Pt),
    Mosaic(Pt, Pt),
    Text(Pt, String),
    Number(Pt, u32),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Annot {
    pub kind: Kind,
    pub color: Rgb,
    pub width: f32,
    /// Tỉ lệ DPI lúc tạo, để cỡ chữ đồng đều giữa các màn hình.
    pub scale: f32,
}

fn bbox(pts: &[Pt], pad: f32) -> Rect {
    let mut r = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in pts {
        r = (r.0.min(p.0), r.1.min(p.1), r.2.max(p.0), r.3.max(p.1));
    }
    Rect::new(
        (r.0 - pad).floor() as i32,
        (r.1 - pad).floor() as i32,
        (r.2 + pad).ceil() as i32 + 1,
        (r.3 + pad).ceil() as i32 + 1,
    )
}

fn seg_dist(p: Pt, a: Pt, b: Pt) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l = dx * dx + dy * dy;
    let t = if l == 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l).clamp(0.0, 1.0) };
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

/// Chữ trắng hay đen dễ đọc hơn trên nền này.
pub fn on_color(c: Rgb) -> Rgb {
    let l = c[0] as u32 * 299 + c[1] as u32 * 587 + c[2] as u32 * 114;
    if l > 160_000 {
        [20, 20, 20]
    } else {
        [255, 255, 255]
    }
}

impl Annot {
    pub fn text_size(&self) -> i32 {
        ((12.0 + self.width * 4.0) * self.scale).round() as i32
    }
    pub fn stroke_w(&self) -> f32 {
        match self.kind {
            Kind::Marker(_) => (10.0 + self.width * 3.0) * self.scale,
            _ => self.width * self.scale,
        }
    }
    fn radius(&self) -> f32 {
        (10.0 + self.width * 1.6) * self.scale
    }
    fn head(&self) -> f32 {
        (10.0 + self.width * 3.2) * self.scale
    }

    pub fn bounds(&self, te: &TextEngine) -> Rect {
        let w = self.stroke_w();
        match &self.kind {
            Kind::Pen(p) | Kind::Marker(p) => bbox(p, w / 2.0 + 2.0),
            Kind::Line(a, b) | Kind::Rect(a, b) | Kind::Ellipse(a, b) => bbox(&[*a, *b], w / 2.0 + 2.0),
            Kind::Arrow(a, b) => bbox(&[*a, *b], self.head() * 0.6 + 2.0),
            Kind::Mosaic(a, b) => bbox(&[*a, *b], 0.0),
            Kind::Number(p, _) => bbox(&[*p], self.radius() + 3.0),
            Kind::Text(p, s) => {
                let size = self.text_size();
                let lh = te.line_height(size, true);
                let w = s.split('\n').map(|l| te.width(l, size, true)).max().unwrap_or(0);
                let n = s.split('\n').count() as i32;
                Rect::size(p.0 as i32, p.1 as i32, w.max(lh / 3), lh * n).inflate(6)
            }
        }
    }

    pub fn translate(&mut self, dx: f32, dy: f32) {
        let mv = |p: &mut Pt| {
            p.0 += dx;
            p.1 += dy;
        };
        match &mut self.kind {
            Kind::Pen(v) | Kind::Marker(v) => v.iter_mut().for_each(mv),
            Kind::Line(a, b) | Kind::Arrow(a, b) | Kind::Rect(a, b) | Kind::Ellipse(a, b) | Kind::Mosaic(a, b) => {
                mv(a);
                mv(b);
            }
            Kind::Text(p, _) | Kind::Number(p, _) => mv(p),
        }
    }

    pub fn hit(&self, p: Pt, te: &TextEngine) -> bool {
        let tol = self.stroke_w() / 2.0 + 5.0 * self.scale;
        match &self.kind {
            Kind::Pen(v) | Kind::Marker(v) => {
                v.len() == 1 && seg_dist(p, v[0], v[0]) <= tol || v.windows(2).any(|s| seg_dist(p, s[0], s[1]) <= tol)
            }
            Kind::Line(a, b) | Kind::Arrow(a, b) => seg_dist(p, *a, *b) <= tol,
            Kind::Rect(a, b) => {
                let c = [*a, (b.0, a.1), *b, (a.0, b.1)];
                (0..4).any(|i| seg_dist(p, c[i], c[(i + 1) % 4]) <= tol)
            }
            Kind::Ellipse(a, b) => {
                let (cx, cy) = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
                let (rx, ry) = (((b.0 - a.0) / 2.0).abs().max(1.0), ((b.1 - a.1) / 2.0).abs().max(1.0));
                let pts: Vec<Pt> = (0..=48)
                    .map(|i| {
                        let t = i as f32 / 48.0 * std::f32::consts::TAU;
                        (cx + rx * t.cos(), cy + ry * t.sin())
                    })
                    .collect();
                pts.windows(2).any(|s| seg_dist(p, s[0], s[1]) <= tol)
            }
            Kind::Mosaic(..) | Kind::Text(..) | Kind::Number(..) => {
                self.bounds(te).contains((p.0 as i32, p.1 as i32))
            }
        }
    }

    pub fn draw(&self, cv: &mut Canvas, te: &TextEngine) {
        let w = self.stroke_w();
        let stroke = Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
        let mut pb = PathBuilder::new();
        match &self.kind {
            Kind::Pen(v) | Kind::Marker(v) => {
                pb.move_to(v[0].0, v[0].1);
                if v.len() < 3 {
                    let l = v[v.len() - 1];
                    pb.line_to(l.0 + 0.01, l.1);
                } else {
                    for i in 1..v.len() - 1 {
                        let m = ((v[i].0 + v[i + 1].0) / 2.0, (v[i].1 + v[i + 1].1) / 2.0);
                        pb.quad_to(v[i].0, v[i].1, m.0, m.1);
                    }
                    let l = v[v.len() - 1];
                    pb.line_to(l.0, l.1);
                }
                let mode = if matches!(self.kind, Kind::Marker(_)) { BlendMode::Multiply } else { BlendMode::SourceOver };
                if let Some(p) = pb.finish() {
                    cv.stroke_path(&p, self.color, &stroke, mode);
                }
            }
            Kind::Line(a, b) => {
                pb.move_to(a.0, a.1);
                pb.line_to(b.0 + 0.01, b.1);
                if let Some(p) = pb.finish() {
                    cv.stroke_path(&p, self.color, &stroke, BlendMode::SourceOver);
                }
            }
            Kind::Arrow(a, b) => {
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let len = dx.hypot(dy);
                if len < 1.0 {
                    return;
                }
                let (ux, uy) = (dx / len, dy / len);
                let head = self.head().min(len);
                let at = |along: f32, side: f32| (a.0 + ux * along - uy * side, a.1 + uy * along + ux * side);
                // Thân thuôn dần về đuôi, đầu tam giác hơi khía vào.
                let (hb, neck) = (len - head, len - head * 0.82);
                let pts = [
                    at(0.0, w * 0.22),
                    at(neck, w * 0.55),
                    at(hb, head * 0.5),
                    at(len, 0.0),
                    at(hb, -head * 0.5),
                    at(neck, -w * 0.55),
                    at(0.0, -w * 0.22),
                ];
                pb.move_to(pts[0].0, pts[0].1);
                pts[1..].iter().for_each(|p| pb.line_to(p.0, p.1));
                pb.close();
                if let Some(p) = pb.finish() {
                    cv.fill_path(&p, self.color, 255);
                }
            }
            Kind::Rect(a, b) => {
                let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
                let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
                let p = crate::gfx::round_rect_f(x0, y0, x1, y1, 2.0 * self.scale);
                cv.stroke_path(&p, self.color, &stroke, BlendMode::SourceOver);
            }
            Kind::Ellipse(a, b) => {
                let r = tiny_skia::Rect::from_ltrb(a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1));
                if let Some(p) = r.and_then(PathBuilder::from_oval) {
                    cv.stroke_path(&p, self.color, &stroke, BlendMode::SourceOver);
                }
            }
            Kind::Mosaic(a, b) => {
                let r = Rect::corners((a.0 as i32, a.1 as i32), (b.0 as i32, b.1 as i32));
                cv.mosaic(r, ((6.0 + self.width * 2.0) * self.scale) as i32);
            }
            Kind::Number(p, n) => {
                let r = self.radius();
                if let Some(c) = PathBuilder::from_circle(p.0, p.1, r + 1.5 * self.scale) {
                    cv.fill_path(&c, on_color(self.color), 255);
                }
                if let Some(c) = PathBuilder::from_circle(p.0, p.1, r) {
                    cv.fill_path(&c, self.color, 255);
                }
                let m = te.render(&n.to_string(), (r * 1.25) as i32, true);
                cv.blend_mask(
                    (p.0 - m.w as f32 / 2.0).round() as i32,
                    (p.1 - m.h as f32 / 2.0).round() as i32,
                    &m,
                    on_color(self.color),
                );
            }
            Kind::Text(p, s) => {
                let size = self.text_size();
                let lh = te.line_height(size, true);
                for (i, l) in s.split('\n').enumerate() {
                    if !l.is_empty() {
                        let m = te.render(l, size, true);
                        cv.blend_mask(p.0 as i32, p.1 as i32 + lh * i as i32, &m, self.color);
                    }
                }
            }
        }
    }
}
