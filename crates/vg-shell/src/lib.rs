//! The Vanguard shell: lock screen, home screen and app switcher.
//!
//! The shell is platform independent. It takes touches, button presses and
//! a clock, and draws frames into a [`vg_gfx::Canvas`]. Three front ends
//! drive it:
//!
//! - `vanguard-shell` (this crate's binary): on the phone (or in QEMU),
//!   straight on DRM/KMS and evdev, started by vanguard-init.
//! - `vanguard-shell-desktop` (crate `vg-shell-desktop`): a window on Linux,
//!   Windows or macOS, with the mouse as a finger.
//! - The same crate's `--snapshot` mode and the tests: headless frames.
//!
//! Hardware facts (battery, Wi-Fi, modem, launching programs) come through
//! the [`Platform`] trait so the desktop can stand in for the phone.

pub mod anim;
pub mod apps;
pub mod gesture;
mod home;
pub mod icons;
mod lock;
pub mod platform;
mod shell;
mod statusbar;
mod switcher;
pub mod theme;
pub mod ui;
pub mod wallpaper;

pub use gesture::{Phase, Pointer};
pub use platform::{DemoPlatform, Launch, Link, Platform, RowState, StatusRow, SystemStatus};
pub use shell::{Key, Mode, Shell};
