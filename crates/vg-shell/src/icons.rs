//! App icons: a soft square with a diagonal two-tone fill, a lit top edge,
//! and a white glyph drawn from shapes (so it is sharp at any size).

use crate::theme::{ICON_ROUND, WHITE};
use crate::ui::{Fill, Painter};
use std::f32::consts::PI;
use vg_gfx::{Rect, Rgb};

/// Draws a whole icon in `r` (a square).
pub fn draw(p: &mut Painter, glyph: &str, tints: (Rgb, Rgb), r: Rect, alpha: f32) {
    let radius = r.w * ICON_ROUND;
    p.rrect(r, radius, Fill::Diagonal(tints.0, tints.1), alpha);
    // Lit top edge: a thin highlight only on the upper part of the outline.
    let hi = Rect::new(r.x, r.y, r.w, r.h);
    p.clip(Rect::new(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h * 0.45));
    p.rrect_stroke(hi, radius, (r.w / 64.0).max(0.6), Fill::Solid(WHITE), alpha * 0.35);
    p.unclip();
    draw_glyph(p, glyph, tints, r.cx(), r.cy(), r.w, alpha);
}

/// The glyph alone, centred on (cx, cy) for an icon `s` points wide.
pub fn draw_glyph(p: &mut Painter, glyph: &str, tints: (Rgb, Rgb), cx: f32, cy: f32, s: f32, alpha: f32) {
    let w = WHITE;
    match glyph {
        "phone" => {
            // Handset: a thick quarter arc with rounded ear and mouth pieces.
            let (ox, oy) = (cx + 0.10 * s, cy - 0.10 * s);
            let r = 0.24 * s;
            p.arc(ox, oy, r, 0.13 * s, PI * 0.52, PI * 0.98, w, alpha);
            for a in [PI * 0.50, PI * 1.0] {
                let (ex, ey) = (ox + r * a.cos(), oy + r * a.sin());
                // Pads point back towards the arc's centre-line direction.
                let (tx, ty) = (-(a.sin()), a.cos());
                let sgn = if a > PI * 0.75 { 1.0 } else { -1.0 };
                let len = 0.07 * s;
                p.line((ex, ey), (ex + sgn * tx * len, ey + sgn * ty * len), 0.17 * s, w, alpha);
            }
        }
        "browser" => {
            let r = 0.29 * s;
            p.ring(cx, cy, r, 0.05 * s, w, alpha);
            let a = -PI / 4.0;
            let (dx, dy) = (a.cos(), a.sin());
            let (nx, ny) = (-dy, dx);
            let (l, h) = (0.20 * s, 0.065 * s);
            let tip = (cx + dx * l, cy + dy * l);
            let tail = (cx - dx * l, cy - dy * l);
            let s1 = (cx + nx * h, cy + ny * h);
            let s2 = (cx - nx * h, cy - ny * h);
            p.convex(&[tip, s1, (cx, cy), s2], w, alpha);
            p.convex(&[tail, s2, (cx, cy), s1], w, alpha * 0.55);
            p.circle(cx, cy, 0.03 * s, Fill::Solid(tints.1), alpha);
        }
        "settings" => {
            for i in 0..8 {
                let a = i as f32 * PI / 4.0;
                let (dx, dy) = (a.cos(), a.sin());
                let (nx, ny) = (-dy, dx);
                let (r0, r1, hw) = (0.18 * s, 0.33 * s, 0.065 * s);
                p.convex(
                    &[
                        (cx + dx * r0 + nx * hw, cy + dy * r0 + ny * hw),
                        (cx + dx * r1 + nx * hw * 0.8, cy + dy * r1 + ny * hw * 0.8),
                        (cx + dx * r1 - nx * hw * 0.8, cy + dy * r1 - ny * hw * 0.8),
                        (cx + dx * r0 - nx * hw, cy + dy * r0 - ny * hw),
                    ],
                    w,
                    alpha,
                );
            }
            p.circle(cx, cy, 0.25 * s, Fill::Solid(w), alpha);
            p.circle(cx, cy, 0.10 * s, Fill::Solid(tints.0.lerp(tints.1, 0.5)), alpha);
        }
        "system" => {
            let pts: Vec<(f32, f32)> = [
                (-0.32, 0.04),
                (-0.15, 0.04),
                (-0.07, -0.20),
                (0.03, 0.24),
                (0.11, -0.06),
                (0.17, 0.04),
                (0.32, 0.04),
            ]
            .iter()
            .map(|(x, y)| (cx + x * s, cy + y * s))
            .collect();
            p.polyline(&pts, 0.07 * s, w, alpha);
        }
        "clock" => {
            p.ring(cx, cy, 0.30 * s, 0.045 * s, w, alpha);
            for i in 0..12 {
                let a = i as f32 * PI / 6.0;
                let (r0, r1) = if i % 3 == 0 { (0.20, 0.25) } else { (0.225, 0.25) };
                p.line(
                    (cx + a.cos() * r0 * s, cy + a.sin() * r0 * s),
                    (cx + a.cos() * r1 * s, cy + a.sin() * r1 * s),
                    0.02 * s,
                    w,
                    alpha * 0.8,
                );
            }
            p.line((cx, cy), (cx, cy - 0.17 * s), 0.05 * s, w, alpha);
            p.line((cx, cy), (cx + 0.12 * s, cy + 0.04 * s), 0.05 * s, w, alpha);
            p.line(
                (cx, cy + 0.05 * s),
                (cx - 0.04 * s, cy - 0.21 * s),
                0.018 * s,
                crate::theme::AMBER,
                alpha,
            );
            p.circle(cx, cy, 0.035 * s, Fill::Solid(crate::theme::AMBER), alpha);
        }
        "calculator" => {
            let k = 0.15 * s;
            let gap = 0.035 * s;
            let ink = tints.1.scale(0.85);
            for (i, sym) in ["+", "-", "x", "="].iter().enumerate() {
                let (col, row) = ((i % 2) as f32, (i / 2) as f32);
                let bx = cx - k - gap / 2.0 + col * (k + gap) + k / 2.0;
                let by = cy - k - gap / 2.0 + row * (k + gap) + k / 2.0;
                let cell = Rect::centered(bx, by, k, k);
                p.rrect(cell, k * 0.3, Fill::Solid(w), alpha);
                let (a, t) = (k * 0.28, 0.025 * s);
                match *sym {
                    "+" => {
                        p.line((bx - a, by), (bx + a, by), t, ink, alpha);
                        p.line((bx, by - a), (bx, by + a), t, ink, alpha);
                    }
                    "-" => p.line((bx - a, by), (bx + a, by), t, ink, alpha),
                    "x" => {
                        p.line((bx - a * 0.8, by - a * 0.8), (bx + a * 0.8, by + a * 0.8), t, ink, alpha);
                        p.line((bx - a * 0.8, by + a * 0.8), (bx + a * 0.8, by - a * 0.8), t, ink, alpha);
                    }
                    _ => {
                        p.line((bx - a, by - a * 0.4), (bx + a, by - a * 0.4), t, ink, alpha);
                        p.line((bx - a, by + a * 0.4), (bx + a, by + a * 0.4), t, ink, alpha);
                    }
                }
            }
        }
        "vanguard" => {
            // The Vanguard mark: a chevron "V" with a lit dot.
            let pts = [(cx - 0.22 * s, cy - 0.16 * s), (cx, cy + 0.20 * s), (cx + 0.22 * s, cy - 0.16 * s)];
            p.polyline(&pts, 0.09 * s, w, alpha);
            p.circle(cx, cy - 0.20 * s, 0.05 * s, Fill::Solid(w), alpha);
        }
        _ => {
            // Unknown glyph: four dots.
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                p.circle(cx + dx * 0.1 * s, cy + dy * 0.1 * s, 0.07 * s, Fill::Solid(w), alpha);
            }
        }
    }
}
