//! Recents, Vanguard's app switcher, modelled on the Favorites carousel of
//! the Vanguard dialer (ios-dialer: `CallsScreen.js` FavoritesRow + `Wheel.js`):
//!
//! - Cards sit in slots along one row. The centred card is full size and
//!   fully opaque; one slot out they are drawn at 84% size and 85% opacity,
//!   two slots out at 66% and 55%. Exactly five cards show, and the two
//!   outer ones end flush with the row's edges:
//!   `slot = (viewport - 0.66 * card) / 4`.
//! - The row flings like a list and settles with a card in the middle
//!   (not one card per swipe). With five or more apps it wraps around
//!   endlessly, like the dialer's wheel.
//! - Each card is a tall rounded poster with a thin glass edge, a dark
//!   shade at the bottom, and the name and a small second line over it.
//!   It shrinks slightly while pressed. Tap opens the app.
//! - Vanguard adds: flick a card up to close the app.

use vg_gfx::Rect;

/// Side inset of the row (the dialer's SIDE).
pub const SIDE: f32 = 16.0;
pub const SCALES: [f32; 5] = [0.66, 0.84, 1.0, 0.84, 0.66];
pub const OPACITY: [f32; 5] = [0.55, 0.85, 1.0, 0.85, 0.55];
/// Card corner radius, as on the dialer's contact cards.
pub const RADIUS: f32 = 22.0;
/// Below this many apps the row stops at its ends instead of wrapping.
pub const WRAP_FROM: usize = 5;

pub fn viewport(w: f32) -> f32 {
    w - 2.0 * SIDE
}

/// Full-size (centred) card: half the screen wide, the screen's shape.
pub fn card_size(w: f32, h: f32) -> (f32, f32) {
    let cw = (w * 0.5).round();
    (cw, cw * h / w)
}

pub fn slot_width(w: f32, h: f32) -> f32 {
    let (cw, _) = card_size(w, h);
    (viewport(w) - SCALES[0] * cw) / 4.0
}

/// Vertical centre of the row.
pub fn row_cy(h: f32) -> f32 {
    h * 0.47
}

fn ramp(table: &[f32; 5], rel: f32) -> f32 {
    let x = (rel + 2.0).clamp(0.0, 4.0);
    let i = (x.floor() as usize).min(3);
    let t = x - i as f32;
    table[i] + (table[i + 1] - table[i]) * t
}

/// Where a card `rel` slots from the centre is drawn (it may be fractional
/// while the row moves), and its opacity.
pub fn place(rel: f32, w: f32, h: f32) -> (Rect, f32) {
    let (cw, ch) = card_size(w, h);
    let s = ramp(&SCALES, rel);
    let cx = w / 2.0 + rel * slot_width(w, h);
    // Past the outer slots cards fade away rather than pile up at the edge.
    let beyond = ((rel.abs() - 2.0) / 0.6).clamp(0.0, 1.0);
    (Rect::centered(cx, row_cy(h), cw * s, ch * s), ramp(&OPACITY, rel) * (1.0 - beyond))
}

/// Distance in slots from the row position `pos` to slot `i`, taking the
/// shortest way round when the row wraps.
pub fn rel(i: f32, pos: f32, n: usize) -> f32 {
    let mut d = i - pos;
    if n >= WRAP_FROM {
        let n = n as f32;
        d = (d % n + n) % n;
        if d > n / 2.0 {
            d -= n;
        }
    }
    d
}

/// The slot to settle on after a fling: the row coasts about half a second
/// (the dialer's "normal" deceleration), then snaps to the nearest card.
pub fn settle(pos: f32, velocity_slots: f32, n: usize) -> f32 {
    let target = (pos + velocity_slots * 0.5).round();
    if n >= WRAP_FROM {
        target
    } else {
        target.clamp(0.0, n.saturating_sub(1) as f32)
    }
}

/// "Now", "4 min ago", "2 h ago": the small line under each card's name.
pub fn age(secs: f64) -> String {
    let m = (secs / 60.0).floor() as i64;
    if m < 1 {
        "Now".into()
    } else if m < 60 {
        format!("{m} min ago")
    } else {
        format!("{} h ago", m / 60)
    }
}

pub fn clear_button(w: f32, h: f32) -> Rect {
    Rect::centered(w / 2.0, h - 70.0, 128.0, 40.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outer_cards_end_flush_with_the_row() {
        let (w, h) = (400.0, 868.0);
        let (left, _) = place(-2.0, w, h);
        let (right, _) = place(2.0, w, h);
        assert!((left.x - SIDE).abs() < 0.01, "{}", left.x);
        assert!((right.right() - (w - SIDE)).abs() < 0.01);
        let (mid, a) = place(0.0, w, h);
        assert_eq!(a, 1.0);
        assert_eq!(mid.w, card_size(w, h).0);
    }

    #[test]
    fn wraps_the_short_way_round() {
        assert_eq!(rel(0.0, 5.0, 6), 1.0);
        assert_eq!(rel(5.0, 0.0, 6), -1.0);
        // Fewer than five apps: no wrapping.
        assert_eq!(rel(0.0, 2.0, 3), -2.0);
    }

    #[test]
    fn fling_settles_on_a_card() {
        assert_eq!(settle(0.2, 0.0, 3), 0.0);
        assert_eq!(settle(0.0, 8.0, 3), 2.0);
        assert_eq!(settle(0.0, 8.0, 9), 4.0);
    }
}
