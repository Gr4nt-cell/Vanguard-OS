//! The pixel buffer and its drawing operations.

#![allow(clippy::too_many_arguments, clippy::needless_range_loop)]

use crate::geom::{Rect, Rgb};

/// How a shape is coloured.
#[derive(Clone, Copy)]
pub enum Paint<'a> {
    Solid(Rgb),
    /// Linear gradient from `c0` at (x0, y0) to `c1` at (x1, y1), in pixels.
    Linear {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        c0: Rgb,
        c1: Rgb,
    },
    /// Frosted glass: takes the pixel at the same position from `image` (a
    /// blurred copy of what lies behind) and mixes `tint` over it by `amount`.
    Backdrop {
        image: &'a Canvas,
        tint: Rgb,
        amount: f32,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    /// Cheapest; fine while something is moving.
    Nearest,
    Bilinear,
}

pub struct Canvas {
    pub w: usize,
    pub h: usize,
    /// XRGB8888, row-major, no padding.
    pub px: Vec<u32>,
    clip: (usize, usize, usize, usize),
}

/// Signed distance from (x, y) to a rounded box centred on (cx, cy) with half
/// sizes (hw, hh) and corner radius r. Negative inside.
#[inline]
fn sd_round_box(x: f32, y: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let r = r.min(hw).min(hh).max(0.0);
    let qx = (x - cx).abs() - (hw - r);
    let qy = (y - cy).abs() - (hh - r);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
}

/// Mixes `c` into one pixel with opacity `a`.
#[inline]
fn blend_px(d: &mut u32, c: Rgb, a: f32) {
    if a <= 0.002 {
        return;
    }
    if a >= 0.998 {
        *d = c.pack();
        return;
    }
    // Integer blend: fast enough for full-screen layers on a phone CPU.
    let a = (a * 256.0) as u32;
    let ia = 256 - a;
    let s = c.pack();
    let rb = (((*d & 0xff00ff) * ia + (s & 0xff00ff) * a) >> 8) & 0xff00ff;
    let g = (((*d & 0x00ff00) * ia + (s & 0x00ff00) * a) >> 8) & 0x00ff00;
    *d = rb | g;
}

fn threads() -> usize {
    static N: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *N.get_or_init(|| std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(8))
}

/// Distance from p to segment ab.
#[inline]
fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (pax, pay, bax, bay) = (px - ax, py - ay, bx - ax, by - ay);
    let len2 = bax * bax + bay * bay;
    let h = if len2 > 0.0 {
        ((pax * bax + pay * bay) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    ((pax - bax * h).powi(2) + (pay - bay * h).powi(2)).sqrt()
}

/// The part of row `y` (a pixel centre) that lies fully inside the rounded
/// rectangle, with a pixel of margin for anti-aliasing.
#[inline]
fn inner_span(r: Rect, radius: f32, y: f32) -> Option<(f32, f32)> {
    if y - 0.5 < r.y || y + 0.5 > r.bottom() {
        return None;
    }
    let rad = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    let d = if y < r.y + rad {
        r.y + rad - (y - 0.5)
    } else if y > r.bottom() - rad {
        (y + 0.5) - (r.bottom() - rad)
    } else {
        0.0
    };
    if d >= rad && rad > 0.0 {
        return None;
    }
    let inset = rad - (rad * rad - d * d).max(0.0).sqrt();
    Some((r.x + inset + 1.0, r.right() - inset - 1.0))
}

impl Canvas {
    pub fn new(w: usize, h: usize) -> Self {
        Canvas {
            w,
            h,
            px: vec![0; w * h],
            clip: (0, 0, w, h),
        }
    }

    pub fn fill(&mut self, c: Rgb) {
        self.px.fill(c.pack());
    }

    /// Copies all pixels from a canvas of the same size.
    pub fn copy_from(&mut self, o: &Canvas) {
        assert_eq!((self.w, self.h), (o.w, o.h));
        self.px.copy_from_slice(&o.px);
    }

    /// Limits drawing to `r` (in pixels) until [`Canvas::reset_clip`].
    pub fn set_clip(&mut self, r: Rect) {
        let x0 = (r.x.max(0.0) as usize).min(self.w);
        let y0 = (r.y.max(0.0) as usize).min(self.h);
        let x1 = (r.right().ceil().max(0.0) as usize).clamp(x0, self.w);
        let y1 = (r.bottom().ceil().max(0.0) as usize).clamp(y0, self.h);
        self.clip = (x0, y0, x1, y1);
    }

    /// The current clip as (x0, y0, x1, y1) pixel bounds, end exclusive.
    pub fn clip_bounds(&self) -> (usize, usize, usize, usize) {
        self.clip
    }

    pub fn reset_clip(&mut self) {
        self.clip = (0, 0, self.w, self.h);
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize) -> Rgb {
        Rgb::unpack(self.px[y * self.w + x])
    }

    /// Mixes colour `c` into pixel (x, y) with opacity `a`. (x, y) must be in bounds.
    #[inline]
    pub fn blend(&mut self, x: usize, y: usize, c: Rgb, a: f32) {
        let i = y * self.w + x;
        blend_px(&mut self.px[i], c, a);
    }

    /// Runs `f(y, row)` for rows `ys..ye`, split across CPU cores when the
    /// area is large enough to be worth it.
    fn par_rows(&mut self, ys: usize, ye: usize, area: usize, f: impl Fn(usize, &mut [u32]) + Sync) {
        let w = self.w;
        if ye <= ys {
            return;
        }
        let n = threads();
        let rows = &mut self.px[ys * w..ye * w];
        if n <= 1 || area < 150_000 {
            for (i, row) in rows.chunks_mut(w).enumerate() {
                f(ys + i, row);
            }
            return;
        }
        let band = (ye - ys).div_ceil(n);
        std::thread::scope(|sc| {
            for (bi, chunk) in rows.chunks_mut(band * w).enumerate() {
                let f = &f;
                sc.spawn(move || {
                    for (i, row) in chunk.chunks_mut(w).enumerate() {
                        f(ys + bi * band + i, row);
                    }
                });
            }
        });
    }

    /// Darkens (or with a white `c`, lightens) a whole rectangle without anti-aliasing.
    pub fn wash(&mut self, r: Rect, c: Rgb, a: f32) {
        let (x0, y0, x1, y1) = self.clip_box(r.x, r.y, r.right(), r.bottom());
        for y in y0..y1 {
            for x in x0..x1 {
                self.blend(x, y, c, a);
            }
        }
    }

    fn clip_box(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> (usize, usize, usize, usize) {
        let (cx0, cy0, cx1, cy1) = self.clip;
        let f = |v: f32, lo: usize, hi: usize| (v.max(0.0) as usize).clamp(lo, hi);
        (
            f(x0.floor(), cx0, cx1),
            f(y0.floor(), cy0, cy1),
            f(x1.ceil(), cx0, cx1),
            f(y1.ceil(), cy0, cy1),
        )
    }

    /// Fills every pixel in the box whose centre has coverage `cov(x, y)` > 0.
    pub fn shade(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, paint: Paint, alpha: f32, cov: impl Fn(f32, f32) -> f32 + Sync) {
        self.shade_spans(x0, y0, x1, y1, paint, alpha, cov, |_| None);
    }

    /// Like [`Canvas::shade`], but `inner(y)` may name an x range of row `y`
    /// that is fully covered, which is filled without evaluating `cov`.
    /// Large shapes then cost little more than a memory fill.
    #[allow(clippy::too_many_arguments)]
    pub fn shade_spans(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        paint: Paint,
        alpha: f32,
        cov: impl Fn(f32, f32) -> f32 + Sync,
        inner: impl Fn(f32) -> Option<(f32, f32)> + Sync,
    ) {
        if alpha <= 0.002 {
            return;
        }
        let (xs, ys, xe, ye) = self.clip_box(x0, y0, x1, y1);
        let grad = match paint {
            Paint::Linear { x0, y0, x1, y1, .. } => {
                let (dx, dy) = (x1 - x0, y1 - y0);
                let l2 = (dx * dx + dy * dy).max(1e-6);
                Some((x0, y0, dx / l2, dy / l2))
            }
            _ => None,
        };
        let vertical = matches!(paint, Paint::Linear { x0, x1, .. } if x0 == x1);
        let area = (xe - xs) * (ye.saturating_sub(ys));
        self.par_rows(ys, ye, area, |y, row| {
            let fy = y as f32 + 0.5;
            // Vertical gradients are one colour per row.
            let row_color = match paint {
                Paint::Solid(c) => Some(c),
                Paint::Linear { c0, c1, .. } if vertical => {
                    let (_, gy, _, ky) = grad.unwrap();
                    Some(c0.lerp(c1, (fy - gy) * ky))
                }
                _ => None,
            };
            let (is, ie) = match inner(fy) {
                Some((a, b)) if b > a => (
                    (a.ceil().max(0.0) as usize).clamp(xs, xe),
                    (b.floor().max(0.0) as usize).clamp(xs, xe),
                ),
                _ => (xe, xe),
            };
            for x in xs..xe {
                let fx = x as f32 + 0.5;
                let c = if x >= is && x < ie { 1.0 } else { cov(fx, fy).clamp(0.0, 1.0) };
                if c <= 0.0 {
                    continue;
                }
                let color = match (row_color, paint) {
                    (Some(c), _) => c,
                    (None, Paint::Linear { c0, c1, .. }) => {
                        let (gx, gy, kx, ky) = grad.unwrap();
                        c0.lerp(c1, (fx - gx) * kx + (fy - gy) * ky)
                    }
                    (None, Paint::Backdrop { image, tint, amount }) => {
                        let bx = x.min(image.w - 1);
                        let by = y.min(image.h - 1);
                        image.get(bx, by).lerp(tint, amount)
                    }
                    (None, Paint::Solid(c)) => c,
                };
                blend_px(&mut row[x], color, c * alpha);
            }
        });
    }

    /// Filled rounded rectangle.
    pub fn rounded_rect(&mut self, r: Rect, radius: f32, paint: Paint, alpha: f32) {
        let (cx, cy, hw, hh) = (r.cx(), r.cy(), r.w / 2.0, r.h / 2.0);
        self.shade_spans(
            r.x - 1.0,
            r.y - 1.0,
            r.right() + 1.0,
            r.bottom() + 1.0,
            paint,
            alpha,
            |x, y| 0.5 - sd_round_box(x, y, cx, cy, hw, hh, radius),
            |y| inner_span(r, radius, y),
        );
    }

    /// Outline of a rounded rectangle, `width` pixels thick, drawn inside `r`.
    pub fn rounded_rect_stroke(&mut self, r: Rect, radius: f32, width: f32, paint: Paint, alpha: f32) {
        let (cx, cy, hw, hh) = (r.cx(), r.cy(), r.w / 2.0, r.h / 2.0);
        self.shade(r.x - 1.0, r.y - 1.0, r.right() + 1.0, r.bottom() + 1.0, paint, alpha, |x, y| {
            let d = sd_round_box(x, y, cx, cy, hw, hh, radius);
            (0.5 - d).min(0.5 + d + width)
        });
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, paint: Paint, alpha: f32) {
        self.shade(cx - r - 1.0, cy - r - 1.0, cx + r + 1.0, cy + r + 1.0, paint, alpha, |x, y| {
            r + 0.5 - ((x - cx).powi(2) + (y - cy).powi(2)).sqrt()
        });
    }

    /// Circle outline of radius `r` (to the middle of the line).
    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, width: f32, paint: Paint, alpha: f32) {
        let o = r + width / 2.0 + 1.0;
        self.shade(cx - o, cy - o, cx + o, cy + o, paint, alpha, |x, y| {
            let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
            width / 2.0 + 0.5 - (d - r).abs()
        });
    }

    /// Arc of radius `r` from angle `a0` to `a1` (radians, clockwise from
    /// 3 o'clock since y points down), with round ends.
    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, width: f32, a0: f32, a1: f32, paint: Paint, alpha: f32) {
        let o = r + width / 2.0 + 1.0;
        let (lo, hi) = if a0 <= a1 { (a0, a1) } else { (a1, a0) };
        let mid = (lo + hi) / 2.0;
        let half = (hi - lo) / 2.0;
        let (e0x, e0y) = (cx + r * lo.cos(), cy + r * lo.sin());
        let (e1x, e1y) = (cx + r * hi.cos(), cy + r * hi.sin());
        self.shade(cx - o, cy - o, cx + o, cy + o, paint, alpha, |x, y| {
            let (dx, dy) = (x - cx, y - cy);
            let a = dy.atan2(dx);
            // Angle difference from the arc's middle, wrapped to -pi..pi.
            let mut da = a - mid;
            while da > std::f32::consts::PI {
                da -= std::f32::consts::TAU;
            }
            while da < -std::f32::consts::PI {
                da += std::f32::consts::TAU;
            }
            let d = if da.abs() <= half {
                ((dx * dx + dy * dy).sqrt() - r).abs()
            } else {
                let d0 = ((x - e0x).powi(2) + (y - e0y).powi(2)).sqrt();
                let d1 = ((x - e1x).powi(2) + (y - e1y).powi(2)).sqrt();
                d0.min(d1)
            };
            width / 2.0 + 0.5 - d
        });
    }

    /// Thick line with round caps.
    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32, paint: Paint, alpha: f32) {
        let r = width / 2.0;
        let (x0, x1) = (a.0.min(b.0) - r - 1.0, a.0.max(b.0) + r + 1.0);
        let (y0, y1) = (a.1.min(b.1) - r - 1.0, a.1.max(b.1) + r + 1.0);
        self.shade(x0, y0, x1, y1, paint, alpha, |x, y| r + 0.5 - sd_segment(x, y, a.0, a.1, b.0, b.1));
    }

    /// Connected thick lines with round joins, drawn as one shape (no
    /// double-blending at the joins).
    pub fn polyline(&mut self, pts: &[(f32, f32)], width: f32, paint: Paint, alpha: f32) {
        if pts.len() < 2 {
            return;
        }
        let r = width / 2.0;
        let x0 = pts.iter().map(|p| p.0).fold(f32::MAX, f32::min) - r - 1.0;
        let x1 = pts.iter().map(|p| p.0).fold(f32::MIN, f32::max) + r + 1.0;
        let y0 = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min) - r - 1.0;
        let y1 = pts.iter().map(|p| p.1).fold(f32::MIN, f32::max) + r + 1.0;
        self.shade(x0, y0, x1, y1, paint, alpha, |x, y| {
            let d = pts
                .windows(2)
                .map(|s| sd_segment(x, y, s[0].0, s[0].1, s[1].0, s[1].1))
                .fold(f32::MAX, f32::min);
            r + 0.5 - d
        });
    }

    /// Filled convex polygon (points in either winding order).
    pub fn convex(&mut self, pts: &[(f32, f32)], paint: Paint, alpha: f32) {
        if pts.len() < 3 {
            return;
        }
        let x0 = pts.iter().map(|p| p.0).fold(f32::MAX, f32::min) - 1.0;
        let x1 = pts.iter().map(|p| p.0).fold(f32::MIN, f32::max) + 1.0;
        let y0 = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min) - 1.0;
        let y1 = pts.iter().map(|p| p.1).fold(f32::MIN, f32::max) + 1.0;
        // Signed area tells the winding so edge normals can point outwards.
        let area: f32 = (0..pts.len())
            .map(|i| {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                a.0 * b.1 - b.0 * a.1
            })
            .sum();
        let s = if area > 0.0 { 1.0 } else { -1.0 };
        let edges: Vec<(f32, f32, f32)> = (0..pts.len())
            .map(|i| {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let l = (dx * dx + dy * dy).sqrt().max(1e-6);
                // Outward normal (nx, ny) and offset c: distance = nx*x + ny*y - c.
                let (nx, ny) = (s * dy / l, -s * dx / l);
                (nx, ny, nx * a.0 + ny * a.1)
            })
            .collect();
        self.shade(x0, y0, x1, y1, paint, alpha, |x, y| {
            let d = edges.iter().map(|&(nx, ny, c)| nx * x + ny * y - c).fold(f32::MIN, f32::max);
            0.5 - d
        });
    }

    /// Draws all of `src` scaled into `dst`, clipped to a rounded rectangle.
    pub fn blit(&mut self, src: &Canvas, dst: Rect, radius: f32, alpha: f32, filter: Filter) {
        if alpha <= 0.002 || dst.w < 1.0 || dst.h < 1.0 {
            return;
        }
        // Exact 1:1 copy.
        if radius <= 0.0
            && alpha >= 0.998
            && dst.x == 0.0
            && dst.y == 0.0
            && src.w == self.w
            && src.h == self.h
            && dst.w as usize == self.w
            && dst.h as usize == self.h
            && self.clip == (0, 0, self.w, self.h)
        {
            self.px.copy_from_slice(&src.px);
            return;
        }
        let (xs, ys, xe, ye) = self.clip_box(dst.x, dst.y, dst.right(), dst.bottom());
        let (cx, cy, hw, hh) = (dst.cx(), dst.cy(), dst.w / 2.0, dst.h / 2.0);
        let kx = src.w as f32 / dst.w;
        let ky = src.h as f32 / dst.h;
        let (sw, sh) = (src.w as i32, src.h as i32);
        // Source column for each destination column (nearest).
        let near_x: Vec<usize> = (xs..xe)
            .map(|x| (((x as f32 + 0.5 - dst.x) * kx).max(0.0) as usize).min(src.w - 1))
            .collect();
        let edge_cov = |fx: f32, fy: f32| -> f32 {
            if radius > 0.0 {
                (0.5 - sd_round_box(fx, fy, cx, cy, hw, hh, radius)).clamp(0.0, 1.0)
            } else {
                // Soft edges for sub-pixel positions.
                let ex = (fx - dst.x + 0.5).min(dst.right() - fx + 0.5).clamp(0.0, 1.0);
                let ey = (fy - dst.y + 0.5).min(dst.bottom() - fy + 0.5).clamp(0.0, 1.0);
                ex * ey
            }
        };
        let a8 = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
        let area = (xe - xs) * ye.saturating_sub(ys);
        self.par_rows(ys, ye, area, |y, row| {
            let fy = y as f32 + 0.5;
            let sy = (fy - dst.y) * ky - 0.5;
            let (is, ie) = match inner_span(dst, radius.max(0.0), fy) {
                Some((a, b)) if b > a => (
                    (a.ceil().max(0.0) as usize).clamp(xs, xe),
                    (b.floor().max(0.0) as usize).clamp(xs, xe),
                ),
                _ => (xe, xe),
            };
            let srow = ((sy + 0.5).clamp(0.0, (sh - 1) as f32) as usize) * src.w;
            if filter == Filter::Nearest && is < ie {
                // Fast path: fully covered middle of the row.
                if a8 >= 255 {
                    for x in is..ie {
                        row[x] = src.px[srow + near_x[x - xs]];
                    }
                } else {
                    let ia = 256 - a8;
                    for x in is..ie {
                        let d = row[x];
                        let s = src.px[srow + near_x[x - xs]];
                        let rb = (((d & 0xff00ff) * ia + (s & 0xff00ff) * a8) >> 8) & 0xff00ff;
                        let g = (((d & 0x00ff00) * ia + (s & 0x00ff00) * a8) >> 8) & 0x00ff00;
                        row[x] = rb | g;
                    }
                }
            }
            for x in xs..xe {
                if filter == Filter::Nearest && x >= is && x < ie {
                    continue;
                }
                let fx = x as f32 + 0.5;
                let cov = if x >= is && x < ie { 1.0 } else { edge_cov(fx, fy) };
                if cov <= 0.0 {
                    continue;
                }
                let sx = (fx - dst.x) * kx - 0.5;
                let c = match filter {
                    Filter::Nearest => Rgb::unpack(src.px[srow + near_x[x - xs]]),
                    Filter::Bilinear => {
                        let x0 = sx.floor();
                        let y0 = sy.floor();
                        let (tx, ty) = (sx - x0, sy - y0);
                        let cl = |v: i32, m: i32| v.clamp(0, m - 1) as usize;
                        let (ax, bx) = (cl(x0 as i32, sw), cl(x0 as i32 + 1, sw));
                        let (ay, by) = (cl(y0 as i32, sh), cl(y0 as i32 + 1, sh));
                        let top = src.get(ax, ay).lerp(src.get(bx, ay), tx);
                        let bot = src.get(ax, by).lerp(src.get(bx, by), tx);
                        top.lerp(bot, ty)
                    }
                };
                blend_px(&mut row[x], c, cov * alpha);
            }
        });
    }

    /// Half-size copy (each pixel averages a 2x2 block).
    pub fn downsample2(&self) -> Canvas {
        let (w, h) = ((self.w / 2).max(1), (self.h / 2).max(1));
        let mut out = Canvas::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let (x0, y0) = ((2 * x).min(self.w - 1), (2 * y).min(self.h - 1));
                let (x1, y1) = ((2 * x + 1).min(self.w - 1), (2 * y + 1).min(self.h - 1));
                let p = [
                    self.px[y0 * self.w + x0],
                    self.px[y0 * self.w + x1],
                    self.px[y1 * self.w + x0],
                    self.px[y1 * self.w + x1],
                ];
                let ch = |s: u32| -> u32 { (p.iter().map(|v| (v >> s) & 0xff).sum::<u32>() + 2) / 4 };
                out.px[y * w + x] = (ch(16) << 16) | (ch(8) << 8) | ch(0);
            }
        }
        out
    }

    /// A blurred copy, for frosted glass. Works at 1/`down` resolution
    /// (a power of two) with three box-blur passes of `radius` small pixels,
    /// then scales back up.
    pub fn blurred(&self, down: usize, radius: usize) -> Canvas {
        let mut small = self.downsample2();
        let mut d = 2;
        while d < down {
            small = small.downsample2();
            d *= 2;
        }
        for _ in 0..3 {
            box_blur_h(&mut small, radius);
            box_blur_v(&mut small, radius);
        }
        let mut out = Canvas::new(self.w, self.h);
        out.blit(
            &small,
            Rect::new(0.0, 0.0, self.w as f32, self.h as f32),
            0.0,
            1.0,
            Filter::Bilinear,
        );
        out
    }
}

fn box_blur_line(src: &[u32], dst: &mut [u32], r: usize) {
    let n = src.len();
    if n == 0 {
        return;
    }
    let ch = |v: u32, s: u32| (v >> s) & 0xff;
    let win = (2 * r + 1) as u32;
    let at = |i: isize| src[i.clamp(0, n as isize - 1) as usize];
    let (mut sr, mut sg, mut sb) = (0u32, 0u32, 0u32);
    for i in -(r as isize)..=(r as isize) {
        let v = at(i);
        sr += ch(v, 16);
        sg += ch(v, 8);
        sb += ch(v, 0);
    }
    for i in 0..n {
        dst[i] = ((sr / win) << 16) | ((sg / win) << 8) | (sb / win);
        let add = at(i as isize + r as isize + 1);
        let sub = at(i as isize - r as isize);
        sr = sr + ch(add, 16) - ch(sub, 16);
        sg = sg + ch(add, 8) - ch(sub, 8);
        sb = sb + ch(add, 0) - ch(sub, 0);
    }
}

fn box_blur_h(c: &mut Canvas, r: usize) {
    let mut tmp = vec![0u32; c.w];
    for y in 0..c.h {
        let row = &mut c.px[y * c.w..(y + 1) * c.w];
        box_blur_line(row, &mut tmp, r);
        row.copy_from_slice(&tmp);
    }
}

fn box_blur_v(c: &mut Canvas, r: usize) {
    let mut col = vec![0u32; c.h];
    let mut tmp = vec![0u32; c.h];
    for x in 0..c.w {
        for y in 0..c.h {
            col[y] = c.px[y * c.w + x];
        }
        box_blur_line(&col, &mut tmp, r);
        for y in 0..c.h {
            c.px[y * c.w + x] = tmp[y];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_rect_covers_inside_only() {
        let mut c = Canvas::new(40, 40);
        c.rounded_rect(Rect::new(10.0, 10.0, 20.0, 20.0), 4.0, Paint::Solid(Rgb(255, 255, 255)), 1.0);
        assert_eq!(c.get(20, 20), Rgb(255, 255, 255));
        assert_eq!(c.get(5, 5), Rgb(0, 0, 0));
        // Corner pixel is outside the rounding.
        assert_eq!(c.get(10, 10), Rgb(0, 0, 0));
    }

    #[test]
    fn blend_half() {
        let mut c = Canvas::new(1, 1);
        c.blend(0, 0, Rgb(200, 100, 0), 0.5);
        let p = c.get(0, 0);
        assert!((99..=101).contains(&p.0) && (49..=51).contains(&p.1));
    }

    #[test]
    fn blit_scales() {
        let mut src = Canvas::new(2, 2);
        src.fill(Rgb(10, 20, 30));
        let mut dst = Canvas::new(8, 8);
        dst.blit(&src, Rect::new(0.0, 0.0, 8.0, 8.0), 0.0, 1.0, Filter::Bilinear);
        assert_eq!(dst.get(4, 4), Rgb(10, 20, 30));
    }

    #[test]
    fn blur_keeps_flat_colour() {
        let mut c = Canvas::new(64, 64);
        c.fill(Rgb(50, 60, 70));
        let b = c.blurred(4, 3);
        assert_eq!(b.get(30, 30), Rgb(50, 60, 70));
    }

    #[test]
    fn convex_triangle() {
        let mut c = Canvas::new(20, 20);
        c.convex(&[(2.0, 2.0), (18.0, 2.0), (2.0, 18.0)], Paint::Solid(Rgb(255, 0, 0)), 1.0);
        assert_eq!(c.get(4, 4), Rgb(255, 0, 0));
        assert_eq!(c.get(16, 16), Rgb(0, 0, 0));
    }
}
