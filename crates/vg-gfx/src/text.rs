//! Text with the Inter typeface (SIL Open Font License, see fonts/OFL.txt),
//! rasterised by fontdue and cached per glyph and size.

use crate::canvas::Canvas;
use crate::geom::Rgb;
use fontdue::{Font, FontSettings, Metrics};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
    Regular,
    Medium,
    Semibold,
    /// Inter Display Light: for large numerals such as the lock-screen clock.
    DisplayLight,
}

const FACES: [Face; 4] = [Face::Regular, Face::Medium, Face::Semibold, Face::DisplayLight];

fn bytes(f: Face) -> &'static [u8] {
    match f {
        Face::Regular => include_bytes!("../fonts/Inter-Regular.otf"),
        Face::Medium => include_bytes!("../fonts/Inter-Medium.otf"),
        Face::Semibold => include_bytes!("../fonts/Inter-SemiBold.otf"),
        Face::DisplayLight => include_bytes!("../fonts/InterDisplay-Light.otf"),
    }
}

type Key = (Face, char, u32);

pub struct Fonts {
    fonts: HashMap<Face, Font>,
    cache: HashMap<Key, (Metrics, Vec<u8>)>,
}

impl Default for Fonts {
    fn default() -> Self {
        Self::new()
    }
}

/// Sizes are cached in quarter pixels so animated text does not fill memory.
fn quant(size: f32) -> u32 {
    (size * 4.0).round().max(4.0) as u32
}

impl Fonts {
    pub fn new() -> Self {
        let fonts = FACES
            .iter()
            .map(|&f| (f, Font::from_bytes(bytes(f), FontSettings::default()).expect("embedded font")))
            .collect();
        Fonts {
            fonts,
            cache: HashMap::new(),
        }
    }

    fn glyph(&mut self, face: Face, ch: char, size: f32) -> &(Metrics, Vec<u8>) {
        let key = (face, ch, quant(size));
        if !self.cache.contains_key(&key) {
            if self.cache.len() > 6000 {
                self.cache.clear();
            }
            let g = self.fonts[&face].rasterize(ch, key.2 as f32 / 4.0);
            self.cache.insert(key, g);
        }
        &self.cache[&key]
    }

    fn kern(&self, face: Face, a: char, b: char, size: f32) -> f32 {
        self.fonts[&face].horizontal_kern(a, b, quant(size) as f32 / 4.0).unwrap_or(0.0)
    }

    /// Width of `text` in pixels, with `tracking` extra pixels between letters.
    pub fn measure(&mut self, face: Face, size: f32, text: &str, tracking: f32) -> f32 {
        let mut w = 0.0;
        let mut prev = None;
        for ch in text.chars() {
            if let Some(p) = prev {
                w += self.kern(face, p, ch, size) + tracking;
            }
            w += self.glyph(face, ch, size).0.advance_width;
            prev = Some(ch);
        }
        w
    }

    /// Height of capital letters above the baseline, in pixels.
    pub fn cap_height(&mut self, face: Face, size: f32) -> f32 {
        self.glyph(face, 'H', size).0.height as f32
    }

    /// Draws `text` with its baseline at `baseline` and left edge at `x`.
    /// Returns the width drawn.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        c: &mut Canvas,
        face: Face,
        size: f32,
        x: f32,
        baseline: f32,
        text: &str,
        color: Rgb,
        alpha: f32,
        tracking: f32,
    ) -> f32 {
        if alpha <= 0.002 || size < 1.0 {
            return 0.0;
        }
        let (cx0, cy0, cx1, cy1) = c.clip_bounds();
        let mut pen = x;
        let mut prev = None;
        for ch in text.chars() {
            if let Some(p) = prev {
                pen += self.kern(face, p, ch, size) + tracking;
            }
            let (m, bmp) = self.glyph(face, ch, size);
            let gx = (pen + m.xmin as f32).round() as i64;
            let gy = (baseline - m.height as f32 - m.ymin as f32).round() as i64;
            for row in 0..m.height {
                let y = gy + row as i64;
                if y < cy0 as i64 || y >= cy1 as i64 {
                    continue;
                }
                for col in 0..m.width {
                    let xx = gx + col as i64;
                    if xx < cx0 as i64 || xx >= cx1 as i64 {
                        continue;
                    }
                    let a = bmp[row * m.width + col];
                    if a > 0 {
                        c.blend(xx as usize, y as usize, color, a as f32 / 255.0 * alpha);
                    }
                }
            }
            pen += m.advance_width;
            prev = Some(ch);
        }
        pen - x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_and_measures() {
        let mut f = Fonts::new();
        let w = f.measure(Face::Regular, 20.0, "Vanguard", 0.0);
        assert!(w > 60.0 && w < 120.0, "width {w}");
        let mut c = Canvas::new(200, 40);
        f.draw(&mut c, Face::Semibold, 20.0, 4.0, 30.0, "Vanguard", Rgb(255, 255, 255), 1.0, 0.0);
        assert!(c.px.contains(&0xffffff));
        assert!(f.cap_height(Face::DisplayLight, 100.0) > 60.0);
    }
}
