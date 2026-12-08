//! The Vanguard design language, in one place.
//!
//! Vanguard borrows iOS's calm, glassy feel but not its look:
//! - a generated "aurora horizon" wallpaper instead of photos,
//! - a stacked, left-aligned lock-screen clock with tinted minutes,
//! - soft-square icons with a diagonal two-tone fill and a lit top edge,
//! - a floating glass "shelf" for the dock,
//! - an app switcher ("Recents") that is the Vanguard dialer's Favorites
//!   carousel applied to apps (see switcher.rs); cards are flicked up to close.
//!
//! Sizes are in points. The screen is 400 points wide on every device; on
//! the phone's 1200-pixel panel one point is 3 pixels.

use vg_gfx::Rgb;

/// Logical screen width in points.
pub const WIDTH_PT: f32 = 400.0;

pub const INK: Rgb = Rgb::hex(0x0b0f1e);
pub const SURFACE: Rgb = Rgb::hex(0x10152a);
pub const CARD: Rgb = Rgb::hex(0x1a2036);
pub const CARD_HI: Rgb = Rgb::hex(0x252c47);
pub const SEPARATOR: Rgb = Rgb::hex(0x2c3452);
pub const WHITE: Rgb = Rgb::hex(0xffffff);
pub const TEXT_DIM: Rgb = Rgb::hex(0xa3abc7);
/// Vanguard's accent: "signal teal".
pub const ACCENT: Rgb = Rgb::hex(0x3ddcc4);
/// Tint for the lock-screen minutes.
pub const ACCENT_SOFT: Rgb = Rgb::hex(0xa6f4e8);
pub const AMBER: Rgb = Rgb::hex(0xffb547);
pub const GOOD: Rgb = Rgb::hex(0x40d67a);
pub const WARN: Rgb = Rgb::hex(0xfac446);
pub const BAD: Rgb = Rgb::hex(0xf05252);
pub const IDLE: Rgb = Rgb::hex(0x7a80a0);

pub const STATUS_BAR_H: f32 = 44.0;
pub const ICON: f32 = 64.0;
/// Icon corner radius as a fraction of its size (a soft square, not a squircle).
pub const ICON_ROUND: f32 = 0.28;
pub const GRID_COLS: usize = 4;
pub const GRID_ROWS: usize = 5;
pub const GRID_TOP: f32 = 78.0;
pub const GRID_ROW_PITCH: f32 = 106.0;
pub const GRID_SIDE: f32 = 30.0;
pub const DOCK_H: f32 = 92.0;
pub const DOCK_SIDE: f32 = 14.0;
pub const DOCK_BOTTOM: f32 = 22.0;
pub const DOCK_ROUND: f32 = 34.0;
/// Height of the strip at the bottom of the screen where a swipe up is a
/// system gesture rather than a touch for the app.
pub const EDGE_ZONE: f32 = 34.0;
pub const HOME_BAR_W: f32 = 132.0;
pub const CARD_ROUND: f32 = 24.0;
/// Corner radius of a full-screen app (the panel's own corners).
pub const SCREEN_ROUND: f32 = 0.0;
