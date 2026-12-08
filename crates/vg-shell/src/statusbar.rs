//! The status bar: time (or the Vanguard name on the lock screen) on the
//! left; mobile signal, Wi-Fi and battery on the right.

use crate::platform::{Link, SystemStatus};
use crate::theme::*;
use crate::ui::{Fill, Painter};
use std::f32::consts::PI;
use vg_gfx::{Face, Rect};

pub fn draw(p: &mut Painter, w: f32, s: &SystemStatus, left: &str, alpha: f32) {
    let base = 29.0;
    p.text(Face::Semibold, 15.0, 26.0, base, left, WHITE, alpha);

    let mut x = w - 22.0;
    // Battery.
    if let Some(level) = s.battery {
        let body = Rect::new(x - 26.0, base - 11.5, 23.5, 12.0);
        p.rrect_stroke(body, 3.6, 1.1, Fill::Solid(WHITE), alpha * 0.55);
        p.rrect(Rect::new(x - 2.0, base - 7.5, 2.0, 4.0), 1.0, Fill::Solid(WHITE), alpha * 0.55);
        let color = if s.charging {
            GOOD
        } else if level <= 20 {
            BAD
        } else {
            WHITE
        };
        let inner = body.inset(2.2);
        let fw = (inner.w * level.min(100) as f32 / 100.0).max(1.5);
        p.rrect(Rect::new(inner.x, inner.y, fw, inner.h), 1.8, Fill::Solid(color), alpha);
        x = body.x - 5.0;
        let t = format!("{level}");
        let tw = p.measure(Face::Semibold, 12.5, &t);
        p.text(Face::Semibold, 12.5, x - tw, base - 1.0, &t, WHITE, alpha);
        x -= tw + 10.0;
    }
    // Wi-Fi: three arcs opening upwards.
    let (wx, wy) = (x - 8.0, base - 1.0);
    let lit = |i: usize| match s.wifi {
        Link::Connected => 1.0,
        Link::Searching if i == 0 => 1.0,
        _ => 0.3,
    };
    p.circle(wx, wy - 1.0, 1.6, Fill::Solid(WHITE), alpha * lit(0));
    for (i, r) in [5.0, 9.0].iter().enumerate() {
        p.arc(wx, wy, *r, 2.0, -PI * 0.75, -PI * 0.25, WHITE, alpha * lit(i + 1));
    }
    x = wx - 18.0;
    // Mobile signal: four rising bars.
    for i in 0..4 {
        let h = 4.0 + i as f32 * 2.6;
        let on = match s.cell {
            Link::Connected => true,
            Link::Searching => i == 0,
            Link::Off => false,
        };
        let bx = x - (3 - i) as f32 * 4.6;
        p.rrect(
            Rect::new(bx - 1.6, base - h - 1.0, 3.2, h),
            1.0,
            Fill::Solid(WHITE),
            alpha * if on { 1.0 } else { 0.3 },
        );
    }
}

/// The home indicator: a short bar at the bottom edge that shows where the
/// swipe-up gesture starts.
pub fn home_bar(p: &mut Painter, w: f32, h: f32, alpha: f32) {
    p.rrect(
        Rect::centered(w / 2.0, h - 9.0, HOME_BAR_W, 5.0),
        2.5,
        Fill::Solid(WHITE),
        alpha * 0.75,
    );
}
