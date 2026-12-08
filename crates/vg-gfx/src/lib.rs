//! Vanguard's 2D software renderer.
//!
//! Everything draws into a [`Canvas`] of XRGB8888 pixels, the format the
//! phone's DRM scanout buffer and desktop windows both take. Shapes are
//! drawn from signed distance functions, so every edge is anti-aliased and
//! shapes scale smoothly during animations. A GPU path (Mesa turnip) can
//! replace this later without changing the shell's drawing code.

mod canvas;
mod geom;
pub mod text;

pub use canvas::{Canvas, Filter, Paint};
pub use geom::{Rect, Rgb};
pub use text::{Face, Fonts};
