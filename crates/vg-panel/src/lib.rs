//! Screen and input for Vanguard's on-device UI processes.
//!
//! `Output` finds a usable panel (DRM/KMS first, `/dev/fb0` as fallback);
//! `input` reads touchscreens, `keys` reads hardware buttons. Both the boot
//! screen (`vanguard-display`) and the shell (`vanguard-shell`) use this.

pub mod drm;
pub mod fbdev;
pub mod input;
pub mod keys;

pub enum Output {
    Drm(drm::Display),
    Fb(fbdev::Framebuffer),
}

impl Output {
    pub fn size(&self) -> (u32, u32) {
        match self {
            Output::Drm(d) => (d.width, d.height),
            Output::Fb(f) => (f.width, f.height),
        }
    }

    /// Shows one full XRGB8888 frame of `size()` pixels.
    pub fn present(&mut self, frame: &[u32]) {
        match self {
            Output::Drm(d) => d.present(frame),
            Output::Fb(f) => f.present(frame),
        }
    }

    /// Opens the first connected DRM card, else `/dev/fb0`. Returns the output
    /// and a short description such as "DSI-1 1200x2608@120 on /dev/dri/card0".
    pub fn open_any() -> Result<(Output, String), String> {
        let mut errors = Vec::new();
        let mut cards: Vec<_> = std::fs::read_dir("/dev/dri")
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("card")))
                    .collect()
            })
            .unwrap_or_default();
        cards.sort();
        for card in cards {
            let path = card.to_string_lossy().to_string();
            match drm::Display::open(&path) {
                Ok(d) => {
                    let desc = format!("{} on {path}", d.description);
                    return Ok((Output::Drm(d), desc));
                }
                Err(e) => errors.push(format!("{path}: {e}")),
            }
        }
        match fbdev::Framebuffer::open("/dev/fb0") {
            Ok(f) => {
                let desc = format!("fbdev {}x{}", f.width, f.height);
                Ok((Output::Fb(f), desc))
            }
            Err(e) => {
                errors.push(format!("/dev/fb0: {e}"));
                Err(errors.join("; "))
            }
        }
    }
}
