//! The Vanguard boot screen: wallpaper, logo, one status row per hardware
//! block, and a glow under each finger so touch can be checked by eye.

use crate::canvas::{Canvas, Rgb};
use vg_panel::input::Touch;
use vg_sys::status::State;

pub struct Row {
    pub label: &'static str,
    pub state: State,
    pub detail: String,
}

const TOP: Rgb = Rgb(10, 14, 34);
const BOTTOM: Rgb = Rgb(44, 22, 70);
const WHITE: Rgb = Rgb(255, 255, 255);
const ACCENT: Rgb = Rgb(94, 234, 212);

fn state_color(s: State) -> Rgb {
    match s {
        State::Pending => Rgb(120, 124, 140),
        State::Working => Rgb(250, 196, 70),
        State::Up => Rgb(64, 214, 120),
        State::Failed => Rgb(240, 82, 82),
    }
}

/// Fits `text` into `max_chars`, cutting the end.
fn clip(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        text.chars().take(max_chars.saturating_sub(1)).chain(std::iter::once('.')).collect()
    }
}

pub fn draw(c: &mut Canvas, rows: &[Row], touches: &[Touch]) {
    let (w, h) = (c.w as f32, c.h as f32);
    let unit = w.min(h);
    c.vertical_gradient(TOP, BOTTOM);

    // Soft light behind the logo.
    let (lx, ly) = (w / 2.0, h * 0.30);
    c.circle(lx, ly, unit * 0.42, ACCENT, 0.04);
    c.circle(lx, ly, unit * 0.30, ACCENT, 0.05);

    // Logo: a glassy rounded tile with a "V" chevron.
    let s = unit * 0.34;
    c.rounded_rect(lx, ly, s, s, s * 0.23, WHITE, 0.10);
    c.rounded_rect(lx, ly - s * 0.004, s * 0.985, s * 0.985, s * 0.225, TOP, 0.35);
    let stroke = s * 0.10;
    let (l, m, r) = ((lx - s * 0.24, ly - s * 0.18), (lx, ly + s * 0.20), (lx + s * 0.24, ly - s * 0.18));
    c.line(l, m, stroke, WHITE, 1.0);
    c.line(m, r, stroke, WHITE, 1.0);
    c.circle(lx, ly - s * 0.18, s * 0.045, ACCENT, 1.0);

    // Wordmark.
    let scale = ((unit / 120.0) as usize).max(2);
    let title = "VANGUARD";
    let tw = Canvas::text_width(title, scale) as f32;
    c.text(((w - tw) / 2.0) as usize, (ly + s * 0.70) as usize, title, scale, WHITE, 0.95);

    // Status rows: a coloured dot, the name and state, and a dimmer detail line.
    let small = (scale * 2 / 3).max(2);
    let tiny = (small * 2 / 3).max(1);
    let row_h = (small * 7 + tiny * 7) as f32 * 1.9;
    let left = w * 0.10;
    let panel_w = w * 0.80;
    let top = h * 0.60;
    let panel_h = row_h * rows.len() as f32 + row_h * 0.4;
    c.rounded_rect(
        w / 2.0,
        top + panel_h / 2.0 - row_h * 0.2,
        panel_w,
        panel_h,
        row_h * 0.35,
        WHITE,
        0.06,
    );
    let text_x = left + row_h * 0.9;
    let room = w * 0.90 - text_x;
    for (i, row) in rows.iter().enumerate() {
        let cy = top + row_h * (i as f32 + 0.5);
        c.circle(left + row_h * 0.45, cy, small as f32 * 2.4, state_color(row.state), 1.0);
        let line1_y = cy - (small * 7 + tiny * 7) as f32 * 0.6;
        let label = format!("{} {}", row.label, row.state.as_str());
        c.text(
            text_x as usize,
            line1_y as usize,
            &clip(&label, (room / (small * 6) as f32) as usize),
            small,
            WHITE,
            0.95,
        );
        if !row.detail.is_empty() {
            let line2_y = line1_y + (small * 7) as f32 * 1.35;
            c.text(
                text_x as usize,
                line2_y as usize,
                &clip(&row.detail, (room / (tiny * 6) as f32) as usize),
                tiny,
                WHITE,
                0.6,
            );
        }
    }

    // Fingers.
    for t in touches {
        let (x, y) = (t.x * w, t.y * h);
        c.circle(x, y, unit * 0.07, WHITE, 0.25);
        c.ring(x, y, unit * 0.07, unit * 0.008, WHITE, 0.9);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_phone_and_tiny_sizes() {
        let rows = vec![Row {
            label: "WIFI",
            state: State::Up,
            detail: "192.168.1.20 a very long detail string here".into(),
        }];
        for (w, h) in [(1200, 2608), (64, 48)] {
            let mut c = Canvas::new(w, h);
            draw(&mut c, &rows, &[Touch { id: 0, x: 0.5, y: 0.5 }, Touch { id: 1, x: 1.0, y: 1.0 }]);
        }
        assert_eq!(clip("abcdef", 4), "abc.");
    }
}
