//! Software drawing into an XRGB8888 frame: gradients, anti-aliased rounded
//! rectangles, circles, thick lines and pixel text.

#![allow(clippy::too_many_arguments)]

use crate::font;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub fn lerp(self, o: Rgb, t: f32) -> Rgb {
        let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Rgb(m(self.0, o.0), m(self.1, o.1), m(self.2, o.2))
    }
    fn pack(self) -> u32 {
        ((self.0 as u32) << 16) | ((self.1 as u32) << 8) | self.2 as u32
    }
}

pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

impl Canvas {
    pub fn new(w: usize, h: usize) -> Self {
        Canvas { w, h, px: vec![0; w * h] }
    }

    #[inline]
    fn blend(&mut self, x: usize, y: usize, c: Rgb, a: f32) {
        if a <= 0.0 {
            return;
        }
        let i = y * self.w + x;
        if a >= 1.0 {
            self.px[i] = c.pack();
            return;
        }
        let d = self.px[i];
        let bg = Rgb((d >> 16) as u8, (d >> 8) as u8, d as u8);
        self.px[i] = bg.lerp(c, a).pack();
    }

    pub fn vertical_gradient(&mut self, top: Rgb, bottom: Rgb) {
        for y in 0..self.h {
            let c = top.lerp(bottom, y as f32 / (self.h.max(2) - 1) as f32).pack();
            self.px[y * self.w..(y + 1) * self.w].fill(c);
        }
    }

    /// Calls `f(x, y)` → coverage for every pixel in the clipped box.
    fn shade(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: Rgb, alpha: f32, f: impl Fn(f32, f32) -> f32) {
        let xs = (x0.floor().max(0.0) as usize).min(self.w);
        let xe = (x1.ceil().max(0.0) as usize).min(self.w);
        let ys = (y0.floor().max(0.0) as usize).min(self.h);
        let ye = (y1.ceil().max(0.0) as usize).min(self.h);
        for y in ys..ye {
            for x in xs..xe {
                let cov = f(x as f32 + 0.5, y as f32 + 0.5).clamp(0.0, 1.0);
                self.blend(x, y, c, cov * alpha);
            }
        }
    }

    /// Filled rounded rectangle centred on (cx, cy).
    pub fn rounded_rect(&mut self, cx: f32, cy: f32, w: f32, h: f32, r: f32, c: Rgb, alpha: f32) {
        let (hw, hh) = (w / 2.0, h / 2.0);
        self.shade(cx - hw - 1.0, cy - hh - 1.0, cx + hw + 1.0, cy + hh + 1.0, c, alpha, |x, y| {
            let qx = (x - cx).abs() - (hw - r);
            let qy = (y - cy).abs() - (hh - r);
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
            0.5 - outside
        });
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, c: Rgb, alpha: f32) {
        self.shade(cx - r - 1.0, cy - r - 1.0, cx + r + 1.0, cy + r + 1.0, c, alpha, |x, y| {
            r + 0.5 - ((x - cx).powi(2) + (y - cy).powi(2)).sqrt()
        });
    }

    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, width: f32, c: Rgb, alpha: f32) {
        self.shade(cx - r - 1.0, cy - r - 1.0, cx + r + 1.0, cy + r + 1.0, c, alpha, |x, y| {
            let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
            width / 2.0 + 0.5 - (d - (r - width / 2.0)).abs()
        });
    }

    /// Thick line with round caps.
    pub fn line(&mut self, (ax, ay): (f32, f32), (bx, by): (f32, f32), width: f32, c: Rgb, alpha: f32) {
        let r = width / 2.0;
        let (dx, dy) = (bx - ax, by - ay);
        let len2 = (dx * dx + dy * dy).max(1e-6);
        self.shade(
            ax.min(bx) - r - 1.0,
            ay.min(by) - r - 1.0,
            ax.max(bx) + r + 1.0,
            ay.max(by) + r + 1.0,
            c,
            alpha,
            |x, y| {
                let t = (((x - ax) * dx + (y - ay) * dy) / len2).clamp(0.0, 1.0);
                let (px, py) = (ax + t * dx - x, ay + t * dy - y);
                r + 0.5 - (px * px + py * py).sqrt()
            },
        );
    }

    /// Width in pixels of `text` at `scale`.
    pub fn text_width(text: &str, scale: usize) -> usize {
        let n = text.chars().count();
        if n == 0 {
            0
        } else {
            (n * 6 - 1) * scale
        }
    }

    /// Draws text with its top-left corner at (x, y).
    pub fn text(&mut self, x: usize, y: usize, text: &str, scale: usize, c: Rgb, alpha: f32) {
        for (i, ch) in text.chars().enumerate() {
            let rows = font::glyph(ch);
            for (ry, bits) in rows.iter().enumerate() {
                for rx in 0..5 {
                    if bits & (0x10 >> rx) == 0 {
                        continue;
                    }
                    let px = x + (i * 6 + rx) * scale;
                    let py = y + ry * scale;
                    for yy in py..(py + scale).min(self.h) {
                        for xx in px..(px + scale).min(self.w) {
                            self.blend(xx, yy, c, alpha);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_stay_in_bounds_and_paint() {
        let mut c = Canvas::new(64, 48);
        c.vertical_gradient(Rgb(0, 0, 0), Rgb(0, 0, 255));
        assert_eq!(c.px[0], 0);
        assert_eq!(c.px[47 * 64], 0xff);
        c.circle(-5.0, -5.0, 20.0, Rgb(255, 0, 0), 1.0);
        c.line((0.0, 0.0), (200.0, 200.0), 4.0, Rgb(0, 255, 0), 1.0);
        c.rounded_rect(32.0, 24.0, 20.0, 10.0, 4.0, Rgb(255, 255, 255), 1.0);
        assert_eq!(c.px[24 * 64 + 32], 0xffffff);
        c.text(60, 44, "VANGUARD", 3, Rgb(255, 255, 255), 1.0);
        assert_eq!(Canvas::text_width("AB", 2), 22);
    }
}
