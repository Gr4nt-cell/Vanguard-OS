//! Calculator: the four operations, percent and sign change.

use super::common;
use super::{AppCtx, AppView};
use crate::gesture::{Phase, Pointer};
use crate::theme::*;
use crate::ui::{Fill, Painter};
use vg_gfx::{Face, Rect, Rgb};

const KEYS: [[&str; 4]; 5] = [
    ["AC", "±", "%", "÷"],
    ["7", "8", "9", "×"],
    ["4", "5", "6", "−"],
    ["1", "2", "3", "+"],
    ["0", "", ".", "="],
];

#[derive(Default)]
pub struct Calculator {
    display: String,
    acc: Option<f64>,
    op: Option<char>,
    /// The next digit starts a new number.
    fresh: bool,
    pressed: Option<(usize, usize)>,
}

fn format(v: f64) -> String {
    if !v.is_finite() {
        return "Error".into();
    }
    if v == v.trunc() && v.abs() < 1e15 {
        return format!("{}", v as i64);
    }
    let s = format!("{:.10}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

impl Calculator {
    fn value(&self) -> f64 {
        self.display.parse().unwrap_or(0.0)
    }

    fn apply(&self, a: f64, op: char, b: f64) -> f64 {
        match op {
            '+' => a + b,
            '−' => a - b,
            '×' => a * b,
            '÷' => a / b,
            _ => b,
        }
    }

    /// Feeds one key. Public for tests.
    pub fn press(&mut self, key: &str) {
        if self.display.is_empty() {
            self.display = "0".into();
        }
        match key {
            "AC" => *self = Calculator::default(),
            "±" => {
                if self.display.starts_with('-') {
                    self.display.remove(0);
                } else if self.display != "0" {
                    self.display.insert(0, '-');
                }
            }
            "%" => self.display = format(self.value() / 100.0),
            "+" | "−" | "×" | "÷" => {
                let v = self.value();
                let r = match (self.acc, self.op) {
                    (Some(a), Some(o)) if !self.fresh => self.apply(a, o, v),
                    _ => v,
                };
                self.display = format(r);
                self.acc = Some(r);
                self.op = key.chars().next();
                self.fresh = true;
            }
            "=" => {
                if let (Some(a), Some(o)) = (self.acc, self.op) {
                    self.display = format(self.apply(a, o, self.value()));
                }
                self.acc = None;
                self.op = None;
                self.fresh = true;
            }
            "." => {
                if self.fresh {
                    self.display = "0".into();
                    self.fresh = false;
                }
                if !self.display.contains('.') {
                    self.display.push('.');
                }
            }
            d if d.len() == 1 && d.chars().all(|c| c.is_ascii_digit()) => {
                if self.fresh || self.display == "0" || self.display == "Error" {
                    self.display = d.into();
                    self.fresh = false;
                } else if self.display.len() < 15 {
                    self.display.push_str(d);
                }
            }
            _ => {}
        }
    }

    pub fn shown(&self) -> &str {
        if self.display.is_empty() {
            "0"
        } else {
            &self.display
        }
    }

    fn key_rect(w: f32, h: f32, row: usize, col: usize) -> Rect {
        let side = 18.0;
        let gap = 12.0;
        let kw = (w - 2.0 * side - 3.0 * gap) / 4.0;
        let kh = kw * 0.86;
        let top = h - 40.0 - 5.0 * kh - 4.0 * gap;
        let span = if row == 4 && col == 0 { 2.0 } else { 1.0 };
        Rect::new(
            side + col as f32 * (kw + gap),
            top + row as f32 * (kh + gap),
            kw * span + gap * (span - 1.0),
            kh,
        )
    }

    fn hit(w: f32, h: f32, x: f32, y: f32) -> Option<(usize, usize)> {
        for (r, row) in KEYS.iter().enumerate() {
            for (c, k) in row.iter().enumerate() {
                if !k.is_empty() && Self::key_rect(w, h, r, c).contains(x, y) {
                    return Some((r, c));
                }
            }
        }
        None
    }
}

impl AppView for Calculator {
    fn draw(&mut self, p: &mut Painter, cx: &AppCtx) {
        let (w, h) = (cx.w, cx.h);
        common::background(p, w, h);
        let top = Self::key_rect(w, h, 0, 0).y;
        let shown = self.shown().to_string();
        let mut size = 84.0;
        while size > 30.0 && p.measure(Face::DisplayLight, size, &shown) > w - 44.0 {
            size -= 4.0;
        }
        p.text_right(Face::DisplayLight, size, w - 24.0, top - 30.0, &shown, WHITE, 1.0);
        if let (Some(a), Some(o)) = (self.acc, self.op) {
            p.text_right(
                Face::Medium,
                18.0,
                w - 26.0,
                top - 30.0 - size - 4.0,
                &format!("{} {o}", format(a)),
                TEXT_DIM,
                1.0,
            );
        }
        for (r, row) in KEYS.iter().enumerate() {
            for (c, k) in row.iter().enumerate() {
                if k.is_empty() {
                    continue;
                }
                let rect = Self::key_rect(w, h, r, c);
                let is_op = c == 3;
                let selected = is_op && self.op.map(|o| o.to_string()) == Some(k.to_string()) && self.fresh;
                let (fill, ink) = if selected {
                    (Fill::Solid(WHITE), ACCENT.scale(0.6))
                } else if is_op {
                    (Fill::Diagonal(ACCENT, Rgb::hex(0x1ea8a0)), INK)
                } else if r == 0 {
                    (Fill::Solid(CARD_HI), WHITE)
                } else {
                    (Fill::Solid(CARD), WHITE)
                };
                p.rrect(rect, 22.0, fill, 1.0);
                if self.pressed == Some((r, c)) {
                    p.rrect(rect, 22.0, Fill::Solid(WHITE), 0.18);
                }
                let face = if is_op { Face::Semibold } else { Face::Medium };
                let size = if r == 0 && c < 3 { 22.0 } else { 30.0 };
                if r == 4 && c == 0 {
                    p.text(face, size, rect.x + 30.0, rect.cy() + size * 0.36, k, ink, 1.0);
                } else {
                    p.text_centered(face, size, rect.cx(), rect.cy() + size * 0.36, k, ink, 1.0);
                }
            }
        }
    }

    fn pointer(&mut self, e: &Pointer, cx: &AppCtx) -> bool {
        let hit = Self::hit(cx.w, cx.h, e.x, e.y);
        match e.phase {
            Phase::Down => self.pressed = hit,
            Phase::Move => {
                if hit != self.pressed {
                    self.pressed = None;
                }
            }
            Phase::Up => {
                if let Some((r, c)) = self.pressed.take() {
                    if hit == Some((r, c)) {
                        self.press(KEYS[r][c]);
                    }
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(keys: &[&str]) -> String {
        let mut c = Calculator::default();
        for k in keys {
            c.press(k);
        }
        c.shown().to_string()
    }

    #[test]
    fn arithmetic() {
        assert_eq!(run(&["1", "2", "+", "3", "="]), "15");
        assert_eq!(run(&["7", "×", "6", "="]), "42");
        assert_eq!(run(&["1", "÷", "4", "="]), "0.25");
        assert_eq!(run(&["2", "+", "3", "×", "4", "="]), "20");
        assert_eq!(run(&["5", "±"]), "-5");
        assert_eq!(run(&["5", "0", "%"]), "0.5");
        assert_eq!(run(&["1", "÷", "0", "="]), "Error");
    }
}
