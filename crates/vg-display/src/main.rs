//! vanguard-display: Vanguard's boot screen.
//!
//! Proves the display and touch paths work on real hardware: it sets a mode
//! on the panel with DRM/KMS (or falls back to /dev/fb0), draws the Vanguard
//! boot screen with live status for display, touch, Wi-Fi and modem, and
//! draws a circle under every finger. Later this becomes the compositor.

mod canvas;
mod font;
mod scene;

use vg_panel::{input, Output};

use std::sync::mpsc;
use std::time::{Duration, Instant};
use vg_sys::status::{self, State};
use vg_sys::{error, info, warn};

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
        match Output::open_any() {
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
