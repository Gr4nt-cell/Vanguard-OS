//! The "aurora horizon" wallpaper, generated for any screen size, and its
//! blurred copy that frosted-glass surfaces show through.

use vg_gfx::{Canvas, Filter, Rect, Rgb};

struct Glow {
    x: f32,
    y: f32,
    radius: f32,
    strength: f32,
    color: Rgb,
}

const TOP: Rgb = Rgb::hex(0x090d22);
const BOTTOM: Rgb = Rgb::hex(0x120a24);

/// Positions are fractions of the screen width (y can exceed 1.0 on tall
/// screens: it is measured in widths too, so the shapes keep their form).
const GLOWS: [Glow; 5] = [
    Glow {
        x: 0.10,
        y: 0.30,
        radius: 0.62,
        strength: 0.55,
        color: Rgb::hex(0x1fc6b0),
    },
    Glow {
        x: 0.95,
        y: 0.75,
        radius: 0.70,
        strength: 0.62,
        color: Rgb::hex(0x6a3cf0),
    },
    Glow {
        x: 0.80,
        y: 0.02,
        radius: 0.50,
        strength: 0.45,
        color: Rgb::hex(0x2a5cf5),
    },
    Glow {
        x: 0.20,
        y: 1.95,
        radius: 0.65,
        strength: 0.50,
        color: Rgb::hex(0xff8a3d),
    },
    Glow {
        x: 0.75,
        y: 1.55,
        radius: 0.40,
        strength: 0.35,
        color: Rgb::hex(0xd8407a),
    },
];

/// Renders the wallpaper at `w` x `h` pixels.
pub fn generate(w: usize, h: usize) -> Canvas {
    // Smooth content: compute at quarter size and scale up.
    let (sw, sh) = ((w / 4).max(8), (h / 4).max(8));
    let mut small = Canvas::new(sw, sh);
    let aspect = sh as f32 / sw as f32;
    for y in 0..sh {
        let v = y as f32 / (sh - 1) as f32;
        let fy = v * aspect;
        let base = TOP.lerp(BOTTOM, v);
        for x in 0..sw {
            let fx = x as f32 / (sw - 1) as f32;
            let (mut r, mut g, mut b) = (base.0 as f32, base.1 as f32, base.2 as f32);
            for gl in &GLOWS {
                let d2 = ((fx - gl.x).powi(2) + (fy - gl.y).powi(2)) / (gl.radius * gl.radius);
                let a = gl.strength * (-d2 * 2.2).exp();
                r += (gl.color.0 as f32 - r) * a;
                g += (gl.color.1 as f32 - g) * a;
                b += (gl.color.2 as f32 - b) * a;
            }
            // Vanguard's signature: a thin lit horizon line sweeping across.
            let horizon = 0.62 * aspect + 0.10 * (fx * 2.6 + 0.4).sin() - 0.05 * fx;
            let d = (fy - horizon).abs();
            let line = 0.22 * (-(d / 0.012).powi(2)).exp() + 0.10 * (-(d / 0.07).powi(2)).exp();
            // Darker below the horizon, like a landscape at dusk.
            let below = if fy > horizon {
                0.78 + 0.22 * (-(fy - horizon) * 3.0).exp()
            } else {
                1.0
            };
            r = (r * below + (200.0 - r) * line).clamp(0.0, 255.0);
            g = (g * below + (245.0 - g) * line).clamp(0.0, 255.0);
            b = (b * below + (255.0 - b) * line).clamp(0.0, 255.0);
            small.px[y * sw + x] = Rgb(r as u8, g as u8, b as u8).pack();
        }
    }
    let mut out = Canvas::new(w, h);
    out.blit(&small, Rect::new(0.0, 0.0, w as f32, h as f32), 0.0, 1.0, Filter::Bilinear);
    dither(&mut out);
    out
}

/// Breaks up 8-bit banding in the dark gradients with a tiny ordered pattern.
fn dither(c: &mut Canvas) {
    const M: [[i32; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    for y in 0..c.h {
        for x in 0..c.w {
            let n = (M[y & 3][x & 3] - 8) / 6;
            let p = c.px[y * c.w + x];
            let f = |s: u32| (((p >> s) & 0xff) as i32 + n).clamp(0, 255) as u32;
            c.px[y * c.w + x] = (f(16) << 16) | (f(8) << 8) | f(0);
        }
    }
}

/// The frosted copy: heavily blurred and slightly darkened.
pub fn glass(wall: &Canvas) -> Canvas {
    let mut g = wall.blurred(8, 5);
    for p in g.px.iter_mut() {
        *p = Rgb::unpack(*p).scale(0.8).pack();
    }
    g
}
