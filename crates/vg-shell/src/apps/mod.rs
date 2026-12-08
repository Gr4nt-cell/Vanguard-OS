//! The app registry and the apps built into the shell.
//!
//! Each app is a small TOML file in `/etc/vanguard/apps/`:
//!
//! ```toml
//! id = "browser"
//! name = "Aura"
//! icon = "browser"                  # a built-in glyph (see icons.rs)
//! colors = ["#5aa8ff", "#3d4bff"]   # icon gradient, top-left to bottom-right
//! exec = ["/usr/bin/aura-browser"]  # a separate program, or:
//! # builtin = "settings"            # an app drawn by the shell itself
//! dock = true
//! order = 20
//! ```
//!
//! The same files ship in `config/etc/vanguard/apps/` and are compiled in as
//! defaults, so the shell always has a home screen. Files on the device add
//! apps or replace a default with the same `id`.

mod calculator;
mod clock;
mod common;
mod placeholder;
mod settings;
mod system;

use crate::platform::{Launch, SystemStatus};
use crate::ui::Painter;
use crate::Pointer;
use chrono::{DateTime, FixedOffset};
use serde::Deserialize;
use vg_gfx::Rgb;

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub colors: Vec<String>,
    #[serde(default)]
    pub exec: Vec<String>,
    #[serde(default)]
    pub builtin: Option<String>,
    #[serde(default)]
    pub dock: bool,
    #[serde(default = "default_order")]
    pub order: i32,
    #[serde(default)]
    pub hidden: bool,
}

fn default_order() -> i32 {
    100
}

impl AppEntry {
    /// The icon's two gradient colours.
    pub fn tints(&self) -> (Rgb, Rgb) {
        let c = |i: usize, d: Rgb| self.colors.get(i).and_then(|s| Rgb::parse(s)).unwrap_or(d);
        let a = c(0, Rgb::hex(0x6b7393));
        (a, c(1, a.scale(0.6)))
    }
}

const DEFAULTS: &[(&str, &str)] = &[
    ("phone.toml", include_str!("../../../../config/etc/vanguard/apps/phone.toml")),
    ("browser.toml", include_str!("../../../../config/etc/vanguard/apps/browser.toml")),
    ("settings.toml", include_str!("../../../../config/etc/vanguard/apps/settings.toml")),
    ("clock.toml", include_str!("../../../../config/etc/vanguard/apps/clock.toml")),
    (
        "calculator.toml",
        include_str!("../../../../config/etc/vanguard/apps/calculator.toml"),
    ),
    ("system.toml", include_str!("../../../../config/etc/vanguard/apps/system.toml")),
];

pub fn parse(text: &str) -> Result<AppEntry, String> {
    toml::from_str(text).map_err(|e| e.to_string())
}

/// The compiled-in apps.
pub fn defaults() -> Vec<AppEntry> {
    let mut v: Vec<AppEntry> = DEFAULTS
        .iter()
        .map(|(n, t)| parse(t).unwrap_or_else(|e| panic!("{n}: {e}")))
        .collect();
    sort(&mut v);
    v
}

fn sort(v: &mut [AppEntry]) {
    v.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.name.cmp(&b.name)));
}

/// Defaults plus every `*.toml` in `dir` (which may be missing). Returns the
/// apps and one message per file that could not be read.
pub fn load(dir: &std::path::Path) -> (Vec<AppEntry>, Vec<String>) {
    let mut apps = defaults();
    let mut errors = Vec::new();
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "toml"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    for f in files {
        match std::fs::read_to_string(&f).map_err(|e| e.to_string()).and_then(|t| parse(&t)) {
            Ok(app) => match apps.iter_mut().find(|a| a.id == app.id) {
                Some(slot) => *slot = app,
                None => apps.push(app),
            },
            Err(e) => errors.push(format!("{}: {e}", f.display())),
        }
    }
    apps.retain(|a| !a.hidden);
    sort(&mut apps);
    (apps, errors)
}

/// What an app gets each time it draws.
pub struct AppCtx<'a> {
    pub now: DateTime<FixedOffset>,
    pub status: &'a SystemStatus,
    pub info: &'a [(String, String)],
    /// Screen size in points.
    pub w: f32,
    pub h: f32,
}

/// An app drawn by the shell. Step 4 adds apps that are separate programs
/// drawing their own windows; they will sit behind this same interface.
pub trait AppView {
    fn draw(&mut self, p: &mut Painter, cx: &AppCtx);
    /// A touch inside the app, in points. Returns true if it must redraw.
    fn pointer(&mut self, _e: &Pointer, _cx: &AppCtx) -> bool {
        false
    }
    /// True if the app changes every second (a ticking clock).
    fn ticks(&self) -> bool {
        false
    }
}

/// Makes the view for an app: a built-in one, or the placeholder that
/// stands in for an app's own window until step 4.
pub fn make_view(app: &AppEntry, launch: Option<Launch>) -> Box<dyn AppView> {
    match app.builtin.as_deref() {
        Some("settings") => Box::new(settings::Settings::default()),
        Some("clock") => Box::new(clock::Clock),
        Some("calculator") => Box::new(calculator::Calculator::default()),
        Some("system") => Box::new(system::System),
        _ => Box::new(placeholder::Placeholder::new(app.clone(), launch)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_parse() {
        let d = defaults();
        assert!(d.iter().any(|a| a.id == "phone" && a.dock));
        assert!(d.iter().any(|a| a.id == "browser" && a.dock));
        for a in &d {
            assert!(a.builtin.is_some() || !a.exec.is_empty(), "{} has nothing to run", a.id);
        }
    }

    #[test]
    fn device_files_override_defaults() {
        let dir = std::env::temp_dir().join(format!("vg-apps-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("browser.toml"),
            "id = \"browser\"\nname = \"Aura Nightly\"\nexec = [\"/opt/aura\"]\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("notes.toml"),
            "id = \"notes\"\nname = \"Notes\"\nexec = [\"/usr/bin/notes\"]\n",
        )
        .unwrap();
        std::fs::write(dir.join("bad.toml"), "id = 3").unwrap();
        let (apps, errors) = load(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(apps.iter().find(|a| a.id == "browser").unwrap().name, "Aura Nightly");
        assert!(apps.iter().any(|a| a.id == "notes"));
        assert_eq!(errors.len(), 1);
    }
}
