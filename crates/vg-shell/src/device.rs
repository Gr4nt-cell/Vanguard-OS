//! The phone front end: panel output, touch and button input, and a
//! [`Platform`] that reads real hardware status.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use vg_gfx::Canvas;
use vg_panel::input::{self, TouchDevice};
use vg_panel::keys::{KeyDevice, KeyEvent, KEY_POWER};
use vg_panel::Output;
use vg_shell::apps::{self, AppEntry};
use vg_shell::{Key, Launch, Link, Platform, RowState, Shell, StatusRow, SystemStatus};
use vg_sys::status::{self, State};
use vg_sys::{error, info, warn};

const APPS_DIR: &str = "/etc/vanguard/apps";

enum Event {
    Touch(Vec<input::Touch>),
    Key(KeyEvent),
}

struct Phone {
    display: String,
}

fn read_trim(p: &str) -> Option<String> {
    std::fs::read_to_string(p)
        .ok()
        .map(|s| s.trim_matches(|c: char| c.is_whitespace() || c == '\0').to_string())
        .filter(|s| !s.is_empty())
}

fn row_state(s: State) -> RowState {
    match s {
        State::Pending => RowState::Pending,
        State::Working => RowState::Working,
        State::Up => RowState::Up,
        State::Failed => RowState::Failed,
    }
}

/// The phone's battery, from the kernel's power-supply class.
fn battery() -> (Option<u8>, bool) {
    let base = Path::new("/sys/class/power_supply");
    let dir = ["battery", "bms", "qcom-battery"]
        .iter()
        .map(|n| base.join(n))
        .find(|p| p.join("capacity").exists());
    let Some(dir) = dir else { return (None, false) };
    let level = read_trim(&dir.join("capacity").to_string_lossy()).and_then(|s| s.parse::<u8>().ok());
    let charging = read_trim(&dir.join("status").to_string_lossy()).is_some_and(|s| s == "Charging" || s == "Full");
    (level, charging)
}

impl Platform for Phone {
    fn now(&self) -> chrono::DateTime<chrono::FixedOffset> {
        chrono::Local::now().fixed_offset()
    }

    fn status(&mut self) -> SystemStatus {
        let (ts, td) = status::get("touch");
        let (ws, wd) = status::get("netd");
        let (ms, md) = status::get("radiod");
        let (battery, charging) = battery();
        let link = |s: State| match s {
            State::Up => Link::Connected,
            State::Working => Link::Searching,
            _ => Link::Off,
        };
        // The modem being up is not the same as having a mobile network:
        // registration comes with the radio service in step 4.
        let cell = match ms {
            State::Up | State::Working => Link::Searching,
            _ => Link::Off,
        };
        let row = |label: &str, s: State, d: String| StatusRow {
            label: label.into(),
            state: row_state(s),
            detail: d,
        };
        SystemStatus {
            battery,
            charging,
            wifi: link(ws),
            wifi_detail: wd.clone(),
            cell,
            cell_detail: if ms == State::Up {
                "Modem up, no network yet".into()
            } else {
                md.clone()
            },
            rows: vec![
                row("Display", State::Up, self.display.clone()),
                row("Touch", ts, td),
                row("Wi-Fi", ws, wd),
                row("Modem", ms, md),
            ],
        }
    }

    fn device_info(&mut self) -> Vec<(String, String)> {
        let mut v = Vec::new();
        if let Some(m) = read_trim("/sys/firmware/devicetree/base/model") {
            v.push(("Board".into(), m));
        }
        if let Some(k) = read_trim("/proc/sys/kernel/osrelease") {
            v.push(("Kernel".into(), k));
        }
        if let Some(mem) = std::fs::read_to_string("/proc/meminfo").ok().and_then(|m| {
            m.lines()
                .find(|l| l.starts_with("MemTotal:"))
                .and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
        }) {
            v.push(("Memory".into(), format!("{:.1} GB", mem as f64 / 1024.0 / 1024.0)));
        }
        v.push(("Screen".into(), self.display.clone()));
        if let Some(a) = read_trim("/etc/alpine-release") {
            v.push(("Alpine base".into(), a));
        }
        v.push(("System".into(), format!("Vanguard OS {}", env!("CARGO_PKG_VERSION"))));
        v
    }

    fn launch(&mut self, app: &AppEntry) -> Launch {
        let Some(prog) = app.exec.first() else {
            return Launch::Missing("no program set".into());
        };
        if !Path::new(prog).exists() {
            return Launch::Missing(format!("{prog} is not installed"));
        }
        match Command::new(prog)
            .args(&app.exec[1..])
            .env("VANGUARD_APP_ID", &app.id)
            .stdin(Stdio::null())
            .spawn()
        {
            Ok(mut child) => {
                let pid = child.id();
                info!("started {} as pid {pid}", app.id);
                // Reap it when it exits so it does not linger as a zombie.
                let id = app.id.clone();
                std::thread::spawn(move || {
                    let st = child.wait();
                    info!("{id} exited: {st:?}");
                });
                Launch::Started(format!("pid {pid}"))
            }
            Err(e) => Launch::Failed(e.to_string()),
        }
    }
}

pub fn main() {
    vg_sys::log::init("vanguard-shell");
    let _ = status::set("display", State::Working, "opening display");

    // The panel driver may still be probing right after boot: retry a while.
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
    let touch = TouchDevice::scan();
    let names: Vec<String> = touch.iter().map(|d| d.name.clone()).collect();
    if touch.is_empty() {
        warn!("no touchscreen found under /dev/input");
        let _ = status::set("touch", State::Failed, "no touch device");
    } else {
        let _ = status::set("touch", State::Up, &names.join(", "));
    }
    for d in touch {
        let (itx, irx) = mpsc::channel();
        let tx = tx.clone();
        std::thread::spawn(move || d.run(itx));
        std::thread::spawn(move || {
            for ev in irx {
                if let input::Event::Frame(f) = ev {
                    if tx.send(Event::Touch(f)).is_err() {
                        return;
                    }
                }
            }
        });
    }
    for k in KeyDevice::scan() {
        info!("buttons: {}", k.name);
        let (ktx, krx) = mpsc::channel();
        let tx = tx.clone();
        std::thread::spawn(move || k.run(ktx));
        std::thread::spawn(move || {
            for ev in krx {
                if tx.send(Event::Key(ev)).is_err() {
                    return;
                }
            }
        });
    }
    drop(tx);

    let (apps, errors) = apps::load(Path::new(APPS_DIR));
    for e in errors {
        warn!("app file skipped: {e}");
    }
    let short = desc.split(" on ").next().unwrap_or(&desc).to_string();
    let mut shell = Shell::new(w as usize, h as usize, apps, Box::new(Phone { display: short }));
    let mut canvas = Canvas::new(w as usize, h as usize);
    let epoch = Instant::now();
    let (fw, fh) = (w as f32, h as f32);
    let handle = |shell: &mut Shell, ev: Event, t: f64| match ev {
        Event::Touch(f) => {
            let pts: Vec<(usize, f32, f32)> = f.iter().map(|p| (p.id, p.x * fw, p.y * fh)).collect();
            shell.touches(&pts, t);
        }
        Event::Key(k) if k.code == KEY_POWER && k.pressed => shell.key(Key::Power),
        Event::Key(_) => {}
    };
    loop {
        let t = epoch.elapsed().as_secs_f64();
        if shell.update(t) {
            shell.render(&mut canvas);
            out.present(&canvas.px);
        }
        let wait = Duration::from_secs_f64(shell.next_wake());
        match rx.recv_timeout(wait) {
            Ok(ev) => {
                let t = epoch.elapsed().as_secs_f64();
                handle(&mut shell, ev, t);
                // Take everything already queued so drawing keeps up with the finger.
                while let Ok(ev) = rx.try_recv() {
                    handle(&mut shell, ev, epoch.elapsed().as_secs_f64());
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => std::thread::sleep(wait),
        }
    }
}
