//! The lock screen: date, a stacked clock (hours over minutes, left
//! aligned), a glass card with the phone's status, and the unlock hint.

use crate::platform::{Link, SystemStatus};
use crate::theme::*;
use crate::ui::{Fill, Painter};
use chrono::{DateTime, Datelike, FixedOffset, Timelike};
use vg_gfx::{Face, Rect};

pub fn date_line(now: &DateTime<FixedOffset>) -> String {
    format!("{} {} {}", now.format("%A"), now.day(), now.format("%B"))
}

fn summary(s: &SystemStatus) -> String {
    let wifi = match s.wifi {
        Link::Connected => format!("Wi-Fi: {}", s.wifi_detail),
        Link::Searching => "Wi-Fi: searching".to_string(),
        Link::Off => "Wi-Fi off".to_string(),
    };
    let cell = match s.cell {
        Link::Connected => format!("Mobile: {}", s.cell_detail),
        Link::Searching => format!("Mobile: {}", if s.cell_detail.is_empty() { "searching" } else { &s.cell_detail }),
        Link::Off => "Mobile off".to_string(),
    };
    format!("{wifi}  ·  {cell}")
}

/// `hint` is seconds since the lock screen appeared (drives the hint's
/// gentle bounce for the first few seconds).
pub fn draw(p: &mut Painter, w: f32, h: f32, now: &DateTime<FixedOffset>, s: &SystemStatus, hint: f32) {
    let left = 28.0;
    p.text(Face::Semibold, 17.0, left + 2.0, 112.0, &date_line(now), WHITE, 0.82);

    let hours = format!("{:02}", now.hour());
    let minutes = format!("{:02}", now.minute());
    let size = 150.0;
    p.text_tracked(Face::DisplayLight, size, left - 6.0, 248.0, &hours, WHITE, 1.0, -4.0);
    p.text_tracked(Face::DisplayLight, size, left - 6.0, 378.0, &minutes, ACCENT_SOFT, 1.0, -4.0);

    // Status card.
    let card = Rect::new(18.0, 428.0, w - 36.0, 84.0);
    p.rrect(card, 22.0, Fill::Glass(WHITE, 0.10), 1.0);
    p.rrect_stroke(card, 22.0, 0.8, Fill::Solid(WHITE), 0.12);
    let icon = Rect::new(card.x + 14.0, card.y + 14.0, 30.0, 30.0);
    crate::icons::draw(p, "vanguard", (ACCENT, vg_gfx::Rgb::hex(0x167f93)), icon, 1.0);
    p.text(Face::Semibold, 15.0, icon.right() + 12.0, card.y + 26.0, "Vanguard", WHITE, 1.0);
    p.text_right(Face::Regular, 13.0, card.right() - 16.0, card.y + 26.0, "now", TEXT_DIM, 1.0);
    let text_w = card.right() - 16.0 - (icon.right() + 12.0);
    let line = summary(s);
    let lines = p.wrap(Face::Regular, 14.0, &line, text_w);
    for (i, l) in lines.iter().take(2).enumerate() {
        p.text(
            Face::Regular,
            14.0,
            icon.right() + 12.0,
            card.y + 48.0 + i as f32 * 19.0,
            l,
            WHITE,
            0.78,
        );
    }

    // Unlock hint: a chevron that bobs for the first few seconds.
    let bob = if hint < 3.0 {
        (hint * 5.0).sin().abs() * 6.0 * (1.0 - hint / 3.0)
    } else {
        0.0
    };
    let cy = h - 74.0 - bob;
    p.polyline(
        &[(w / 2.0 - 9.0, cy + 4.0), (w / 2.0, cy - 3.0), (w / 2.0 + 9.0, cy + 4.0)],
        2.6,
        WHITE,
        0.7,
    );
    p.text_centered(Face::Medium, 15.0, w / 2.0, h - 44.0, "Swipe up to unlock", WHITE, 0.7);
}
