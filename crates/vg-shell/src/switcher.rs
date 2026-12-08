//! Recents, Vanguard's app switcher: open apps as cards in a staggered
//! two-column grid, newest first. Tap a card to return to it, flick it
//! sideways to close it.

use vg_gfx::Rect;

pub const TOP: f32 = 128.0;
const SIDE: f32 = 20.0;
const GAP: f32 = 16.0;
/// The right column sits lower than the left, giving the grid its rhythm.
const STAGGER: f32 = 72.0;
/// Space above each card for its app's icon and name.
pub const LABEL_H: f32 = 34.0;
const ROW_GAP: f32 = 22.0;

pub fn card_size(w: f32, h: f32) -> (f32, f32) {
    let cw = (w - 2.0 * SIDE - GAP) / 2.0;
    (cw, cw * h / w)
}

/// Card `i` with the list scrolled by `scroll` points.
pub fn slot(i: usize, w: f32, h: f32, scroll: f32) -> Rect {
    let (cw, ch) = card_size(w, h);
    let (col, row) = (i % 2, i / 2);
    let x = SIDE + col as f32 * (cw + GAP);
    let y = TOP + LABEL_H + row as f32 * (ch + LABEL_H + ROW_GAP) + col as f32 * STAGGER - scroll;
    Rect::new(x, y, cw, ch)
}

/// How far the list can scroll with `n` cards.
pub fn max_scroll(n: usize, w: f32, h: f32) -> f32 {
    if n == 0 {
        return 0.0;
    }
    let bottom = (0..n).map(|i| slot(i, w, h, 0.0).bottom()).fold(0.0, f32::max);
    (bottom + 110.0 - h).max(0.0)
}

pub fn clear_button(w: f32, h: f32) -> Rect {
    Rect::centered(w / 2.0, h - 52.0, 128.0, 40.0)
}
