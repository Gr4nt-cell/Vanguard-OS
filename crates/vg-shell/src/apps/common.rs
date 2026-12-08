//! Pieces shared by the built-in apps.

use crate::gesture::{Phase, Pointer};
use crate::theme::*;
use crate::ui::{Fill, Painter};
use vg_gfx::{Face, Rect, Rgb};

pub fn background(p: &mut Painter, w: f32, h: f32) {
    p.rrect(Rect::new(0.0, 0.0, w, h), 0.0, Fill::Vertical(SURFACE, INK), 1.0);
}

/// Large left-aligned page title.
pub fn title(p: &mut Painter, text: &str, y: f32) {
    p.text(Face::Semibold, 32.0, 22.0, y, text, WHITE, 1.0);
}

/// A grouped list: rounded card with label/value rows and separators.
/// Returns the y below the group.
pub fn group(p: &mut Painter, w: f32, y: f32, header: &str, rows: &[(String, String, Option<Rgb>)]) -> f32 {
    let mut y = y;
    if !header.is_empty() {
        p.text(Face::Semibold, 13.0, 36.0, y + 14.0, &header.to_uppercase(), TEXT_DIM, 0.9);
        y += 24.0;
    }
    let row_h = 50.0;
    let card = Rect::new(16.0, y, w - 32.0, row_h * rows.len() as f32);
    p.rrect(card, 18.0, Fill::Solid(CARD), 1.0);
    for (i, (label, value, dot)) in rows.iter().enumerate() {
        let ry = y + i as f32 * row_h;
        if i > 0 {
            p.rrect(Rect::new(card.x + 18.0, ry, card.w - 18.0, 0.7), 0.0, Fill::Solid(SEPARATOR), 1.0);
        }
        let mut lx = card.x + 18.0;
        if let Some(c) = dot {
            p.circle(lx + 5.0, ry + row_h / 2.0, 5.0, Fill::Solid(*c), 1.0);
            lx += 20.0;
        }
        let lw = p.text(Face::Medium, 16.0, lx, ry + 31.0, label, WHITE, 1.0);
        let room = card.right() - 18.0 - (lx + lw + 16.0);
        let v = p.fit(Face::Regular, 15.0, value, room.max(20.0));
        p.text_right(Face::Regular, 15.0, card.right() - 18.0, ry + 31.0, &v, TEXT_DIM, 1.0);
    }
    card.bottom() + 26.0
}

/// Vertical scrolling for a page taller than the screen.
#[derive(Default)]
pub struct Scroller {
    pub offset: f32,
    start: Option<(f32, f32)>,
    pub content_h: f32,
}

impl Scroller {
    /// Returns true if the offset changed.
    pub fn pointer(&mut self, e: &Pointer, view_h: f32) -> bool {
        let max = (self.content_h - view_h).max(0.0);
        match e.phase {
            Phase::Down => {
                self.start = Some((e.y, self.offset));
                false
            }
            Phase::Move => match self.start {
                Some((y0, o0)) => {
                    self.offset = (o0 - (e.y - y0)).clamp(0.0, max);
                    true
                }
                None => false,
            },
            Phase::Up => {
                self.start = None;
                false
            }
        }
    }
}
