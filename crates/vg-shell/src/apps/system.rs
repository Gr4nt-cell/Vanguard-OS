//! System: live status of each hardware block, the same facts the step-2
//! boot screen shows, refreshed every second.

use super::common;
use super::{AppCtx, AppView};
use crate::platform::RowState;
use crate::theme::*;
use crate::ui::{Fill, Painter};
use vg_gfx::{Face, Rect};

pub struct System;

impl AppView for System {
    fn draw(&mut self, p: &mut Painter, cx: &AppCtx) {
        let (w, h) = (cx.w, cx.h);
        common::background(p, w, h);
        common::title(p, "System", 104.0);
        p.text(
            Face::Regular,
            15.0,
            22.0,
            130.0,
            "Hardware status, updated every second",
            TEXT_DIM,
            1.0,
        );
        let mut y = 154.0;
        for row in &cx.status.rows {
            let (color, word) = match row.state {
                RowState::Up => (GOOD, "Up"),
                RowState::Working => (WARN, "Starting"),
                RowState::Failed => (BAD, "Failed"),
                RowState::Pending => (IDLE, "Waiting"),
            };
            let lines = p.wrap(Face::Regular, 14.5, &row.detail, w - 32.0 - 40.0);
            let lines: Vec<_> = lines.into_iter().take(3).collect();
            let card_h = 54.0 + lines.len() as f32 * 20.0;
            let card = Rect::new(16.0, y, w - 32.0, card_h);
            p.rrect(card, 18.0, Fill::Solid(CARD), 1.0);
            p.circle(card.x + 24.0, card.y + 27.0, 6.0, Fill::Solid(color), 1.0);
            p.text(Face::Semibold, 17.0, card.x + 40.0, card.y + 33.0, &row.label, WHITE, 1.0);
            let tag_w = p.measure(Face::Semibold, 12.5, word) + 20.0;
            let tag = Rect::new(card.right() - 16.0 - tag_w, card.y + 15.0, tag_w, 24.0);
            p.rrect(tag, 12.0, Fill::Solid(color), 0.18);
            p.text_centered(Face::Semibold, 12.5, tag.cx(), tag.y + 16.5, word, color, 1.0);
            for (i, l) in lines.iter().enumerate() {
                p.text(
                    Face::Regular,
                    14.5,
                    card.x + 40.0,
                    card.y + 58.0 + i as f32 * 20.0,
                    l,
                    TEXT_DIM,
                    1.0,
                );
            }
            y = card.bottom() + 12.0;
        }
        if cx.status.rows.is_empty() {
            p.text(Face::Regular, 15.0, 22.0, y + 20.0, "No status reported yet.", TEXT_DIM, 1.0);
        }
        p.text_centered(
            Face::Regular,
            13.0,
            w / 2.0,
            h - 48.0,
            &cx.now.format("Last checked %H:%M:%S").to_string(),
            TEXT_DIM,
            0.8,
        );
    }

    fn ticks(&self) -> bool {
        true
    }
}
