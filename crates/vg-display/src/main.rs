//! vanguard-display: Vanguard's boot screen.
//!
//! Proves the display and touch paths work on real hardware: it sets a mode
//! on the panel with DRM/KMS (or falls back to /dev/fb0), draws the Vanguard
//! boot screen with live status for display, touch, Wi-Fi and modem, and
//! draws a circle under every finger. Later this becomes the compositor.

mod canvas;
mod drm;
mod fbdev;
mod font;
mod input;
mod scene;

use std::sync::mpsc;
use std::time::{Duration, Instant};
use vg_sys::status::{self, State};
use vg_sys::{error, info, warn};

enum Output {
    Drm(drm::Display),
    Fb(fbdev::Framebuffer),
}

impl Output {
    fn size(&self) -> (u32, u32) {
        match self {
            Output::Drm(d) => (d.width, d.height),
            Output::Fb(f) => (f.width, f.height),
        }
    }
    fn present(&mut self, frame: &[u32]) {
        match self {
            Output::Drm(d) => d.present(frame),
            Output::Fb(f) => f.present(frame),
        }
    }
}

fn open_output() -> Result<(Output, String), String> {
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

fn read_rows(display: &str) -> Vec<scene::Row> {
    let get = |name: &str| status::get(name);
    let (ts, td) = get("touch");
    let (ws, wd) = get("netd");
    let (ms, md) = get("radiod");
    vec![
        scene::Row {
            label: "DISPLAY",
            state: State::Up,
            detail: display.to_string(),
        },
        scene::Row {
            label: "TOUCH",
            state: ts,
            detail: td,
        },
        scene::Row {
            label: "WIFI",
            state: ws,
            detail: wd,
        },
        scene::Row {
            label: "MODEM",
            state: ms,
            detail: md,
        },
    ]
}

fn main() {
    vg_sys::log::init("vanguard-display");
    let _ = status::set("display", State::Working, "opening display");

    // The panel driver may still be probing right after boot: retry for a while.
    let started = Instant::now();
    let (mut out, desc) = loop {
        match open_output() {
            Ok(o) => break o,
            Err(e) if started.elapsed() < Duration::from_secs(20) => {
                let _ = status::set("display", State::Working, &format!("waiting: {e}"));
                std::thread::sleep(Duration::from_millis(500));
            }
            Err(e) => {
                error!("no display: {e}");
                let _ = status::set("display", State::Failed, &e);
                std::process::exit(1);
            }
        }
    };
    let (w, h) = out.size();
    info!("display: {desc}");
    let _ = status::set("display", State::Up, &desc);

    let (tx, rx) = mpsc::channel();
    let devices = input::TouchDevice::scan();
    let touch_names: Vec<String> = devices.iter().map(|d| d.name.clone()).collect();
    if devices.is_empty() {
        warn!("no touchscreen found under /dev/input");
        let _ = status::set("touch", State::Failed, "no touch device");
    } else {
        let _ = status::set("touch", State::Working, &format!("touch the screen - {}", touch_names.join(", ")));
    }
    for d in devices {
        let tx = tx.clone();
        std::thread::spawn(move || d.run(tx));
    }
    drop(tx);

    let short = desc.split(" on ").next().unwrap_or(&desc).to_string();
    let mut canvas = canvas::Canvas::new(w as usize, h as usize);
    let mut touches = Vec::new();
    let mut touched = false;
    let mut last_status = Instant::now() - Duration::from_secs(10);
    let mut rows = read_rows(&short);
    let mut dirty = true;
    loop {
        if dirty {
            scene::draw(&mut canvas, &rows, &touches);
            out.present(&canvas.px);
            dirty = false;
        }
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(input::Event::Frame(t)) => {
                if !touched && !t.is_empty() {
                    touched = true;
                    let _ = status::set("touch", State::Up, &touch_names.join(", "));
                    rows = read_rows(&short);
                }
                // Coalesce queued frames so drawing never falls behind the finger.
                touches = t;
                while let Ok(input::Event::Frame(t)) = rx.try_recv() {
                    touches = t;
                }
                dirty = true;
            }
            Ok(input::Event::Device(name)) => info!("touch device: {name}"),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            // No touch devices (or all of them went away): keep showing status.
            Err(mpsc::RecvTimeoutError::Disconnected) => std::thread::sleep(Duration::from_millis(500)),
        }
        if last_status.elapsed() >= Duration::from_secs(1) {
            last_status = Instant::now();
            let fresh = read_rows(&short);
            let changed = fresh.iter().zip(&rows).any(|(a, b)| a.state != b.state || a.detail != b.detail);
            if changed {
                rows = fresh;
                dirty = true;
            }
        }
    }
}
