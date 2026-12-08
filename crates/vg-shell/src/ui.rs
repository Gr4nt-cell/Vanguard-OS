//! `Painter`: drawing in points, with a zoom/offset/opacity transform so
//! whole layers (home screen, lock screen, app cards) can be animated.

use vg_gfx::{Canvas, Face, Filter, Fonts, Paint, Rect, Rgb};

#[derive(Clone, Copy)]
pub enum Fill {
    Solid(Rgb),
    /// Top to bottom.
    Vertical(Rgb, Rgb),
    /// Top-left to bottom-right.
    Diagonal(Rgb, Rgb),
    /// Frosted glass: the blurred wallpaper with `tint` mixed in by `amount`.
    Glass(Rgb, f32),
}

pub struct Painter<'a> {
    pub canvas: &'a mut Canvas,
    pub fonts: &'a mut Fonts,
    /// Blurred wallpaper, for `Fill::Glass`.
    pub glass: &'a Canvas,
    /// Pixels per point.
    pub scale: f32,
    ox: f32,
    oy: f32,
    k: f32,
    pub alpha: f32,
}

impl<'a> Painter<'a> {
    pub fn new(canvas: &'a mut Canvas, fonts: &'a mut Fonts, glass: &'a Canvas, scale: f32) -> Self {
        Painter {
            canvas,
            fonts,
            glass,
            scale,
            ox: 0.0,
            oy: 0.0,
            k: 1.0,
            alpha: 1.0,
        }
    }

    /// A painter for a layer zoomed by `z` about (cx, cy) and faded by `alpha`.
    pub fn zoomed(&mut self, cx: f32, cy: f32, z: f32, alpha: f32) -> Painter<'_> {
        let (px, py) = (self.x(cx), self.y(cy));
        let k = self.k * z;
        Painter {
            canvas: self.canvas,
            fonts: self.fonts,
            glass: self.glass,
            scale: self.scale,
            ox: px - cx * self.scale * k,
            oy: py - cy * self.scale * k,
            k,
            alpha: self.alpha * alpha,
        }
    }

    /// A painter for a layer moved by (dx, dy) points and faded by `alpha`.
    pub fn shifted(&mut self, dx: f32, dy: f32, alpha: f32) -> Painter<'_> {
        let f = self.scale * self.k;
        Painter {
            canvas: self.canvas,
            fonts: self.fonts,
            glass: self.glass,
            scale: self.scale,
            ox: self.ox + dx * f,
            oy: self.oy + dy * f,
            k: self.k,
            alpha: self.alpha * alpha,
        }
    }

    #[inline]
    pub fn x(&self, x: f32) -> f32 {
        self.ox + x * self.scale * self.k
    }

    #[inline]
    pub fn y(&self, y: f32) -> f32 {
        self.oy + y * self.scale * self.k
    }

    #[inline]
    pub fn d(&self, v: f32) -> f32 {
        v * self.scale * self.k
    }

    pub fn px_rect(&self, r: Rect) -> Rect {
        Rect::new(self.x(r.x), self.y(r.y), self.d(r.w), self.d(r.h))
    }

    fn paint(&self, f: Fill, px: Rect) -> Paint<'a> {
        match f {
            Fill::Solid(c) => Paint::Solid(c),
            Fill::Vertical(a, b) => Paint::Linear {
                x0: px.x,
                y0: px.y,
                x1: px.x,
                y1: px.bottom(),
                c0: a,
                c1: b,
            },
            Fill::Diagonal(a, b) => Paint::Linear {
                x0: px.x,
                y0: px.y,
                x1: px.right(),
                y1: px.bottom(),
                c0: a,
                c1: b,
            },
            Fill::Glass(tint, amount) => Paint::Backdrop {
                image: self.glass,
                tint,
                amount,
            },
        }
    }

    pub fn clip(&mut self, r: Rect) {
        let px = self.px_rect(r);
        self.canvas.set_clip(px);
    }

    pub fn unclip(&mut self) {
        self.canvas.reset_clip();
    }

    pub fn rrect(&mut self, r: Rect, radius: f32, f: Fill, alpha: f32) {
        let px = self.px_rect(r);
        let paint = self.paint(f, px);
        self.canvas.rounded_rect(px, self.d(radius), paint, alpha * self.alpha);
    }

    pub fn rrect_stroke(&mut self, r: Rect, radius: f32, width: f32, f: Fill, alpha: f32) {
        let px = self.px_rect(r);
        let paint = self.paint(f, px);
        self.canvas
            .rounded_rect_stroke(px, self.d(radius), self.d(width).max(1.0), paint, alpha * self.alpha);
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, f: Fill, alpha: f32) {
        let px = self.px_rect(Rect::centered(cx, cy, 2.0 * r, 2.0 * r));
        let paint = self.paint(f, px);
        self.canvas.circle(self.x(cx), self.y(cy), self.d(r), paint, alpha * self.alpha);
    }

    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, width: f32, c: Rgb, alpha: f32) {
        self.canvas.ring(
            self.x(cx),
            self.y(cy),
            self.d(r),
            self.d(width),
            Paint::Solid(c),
            alpha * self.alpha,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, width: f32, a0: f32, a1: f32, c: Rgb, alpha: f32) {
        self.canvas.arc(
            self.x(cx),
            self.y(cy),
            self.d(r),
            self.d(width),
            a0,
            a1,
            Paint::Solid(c),
            alpha * self.alpha,
        );
    }

    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32, c: Rgb, alpha: f32) {
        let (pa, pb) = ((self.x(a.0), self.y(a.1)), (self.x(b.0), self.y(b.1)));
        self.canvas.line(pa, pb, self.d(width), Paint::Solid(c), alpha * self.alpha);
    }

    pub fn polyline(&mut self, pts: &[(f32, f32)], width: f32, c: Rgb, alpha: f32) {
        let v: Vec<_> = pts.iter().map(|p| (self.x(p.0), self.y(p.1))).collect();
        self.canvas.polyline(&v, self.d(width), Paint::Solid(c), alpha * self.alpha);
    }

    pub fn convex(&mut self, pts: &[(f32, f32)], c: Rgb, alpha: f32) {
        let v: Vec<_> = pts.iter().map(|p| (self.x(p.0), self.y(p.1))).collect();
        self.canvas.convex(&v, Paint::Solid(c), alpha * self.alpha);
    }

    /// Draws `src` scaled into `r` with rounded corners.
    pub fn image(&mut self, src: &Canvas, r: Rect, radius: f32, alpha: f32, filter: Filter) {
        let px = self.px_rect(r);
        self.canvas.blit(src, px, self.d(radius), alpha * self.alpha, filter);
    }

    pub fn measure(&mut self, face: Face, size: f32, s: &str) -> f32 {
        let px = self.d(size);
        if px < 0.5 {
            return 0.0;
        }
        self.fonts.measure(face, px, s, 0.0) / (self.scale * self.k)
    }

    /// Text with its baseline at `baseline`, starting at `x`. Returns the
    /// width in points.
    #[allow(clippy::too_many_arguments)]
    pub fn text_tracked(&mut self, face: Face, size: f32, x: f32, baseline: f32, s: &str, c: Rgb, alpha: f32, tracking: f32) -> f32 {
        let w = self.fonts.draw(
            self.canvas,
            face,
            self.d(size),
            self.x(x),
            self.y(baseline),
            s,
            c,
            alpha * self.alpha,
            self.d(tracking),
        );
        w / (self.scale * self.k)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, face: Face, size: f32, x: f32, baseline: f32, s: &str, c: Rgb, alpha: f32) -> f32 {
        self.text_tracked(face, size, x, baseline, s, c, alpha, 0.0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text_centered(&mut self, face: Face, size: f32, cx: f32, baseline: f32, s: &str, c: Rgb, alpha: f32) {
        let w = self.measure(face, size, s);
        self.text(face, size, cx - w / 2.0, baseline, s, c, alpha);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text_right(&mut self, face: Face, size: f32, right: f32, baseline: f32, s: &str, c: Rgb, alpha: f32) {
        let w = self.measure(face, size, s);
        self.text(face, size, right - w, baseline, s, c, alpha);
    }

    /// Shortens `s` with an ellipsis so it fits in `max_w` points.
    pub fn fit(&mut self, face: Face, size: f32, s: &str, max_w: f32) -> String {
        if self.measure(face, size, s) <= max_w {
            return s.to_string();
        }
        let mut chars: Vec<char> = s.chars().collect();
        while !chars.is_empty() {
            chars.pop();
            let t: String = chars.iter().collect::<String>() + "…";
            if self.measure(face, size, &t) <= max_w {
                return t;
            }
        }
        String::new()
    }

    /// Splits `s` into lines no wider than `max_w`.
    pub fn wrap(&mut self, face: Face, size: f32, s: &str, max_w: f32) -> Vec<String> {
        let mut lines = Vec::new();
        let mut cur = String::new();
        for word in s.split_whitespace() {
            let cand = if cur.is_empty() {
                word.to_string()
            } else {
                format!("{cur} {word}")
            };
            if self.measure(face, size, &cand) <= max_w || cur.is_empty() {
                cur = cand;
            } else {
                lines.push(std::mem::take(&mut cur));
                cur = word.to_string();
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
        lines
    }
}
