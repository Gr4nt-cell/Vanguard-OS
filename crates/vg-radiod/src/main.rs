//! vanguard-radiod: modem bring-up, first half.
//!
//! This step gets the modem processor running and binder ready:
//!   1. mounts binderfs, which the Android-built radio HAL will need, and
//!      links /dev/binder, /dev/hwbinder and /dev/vndbinder
//!   2. finds the modem's remote processor in sysfs and starts it with the
//!      firmware from the phone's own `modem` partition
//!   3. watches it and reports its state on the boot screen
//!
//! Calls and SMS come in the next step: the vendor radio HAL runs in a small
//! sandbox with the phone's Android libraries, and a Rust client talks to it
//! over binder from here.

use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vg_sys::status::{self, State};
use vg_sys::{info, warn};

const NAME: &str = "radiod";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    /// remoteproc names that identify the modem, matched case-insensitively.
    #[serde(default = "names")]
    remoteproc_names: Vec<String>,
    /// Start the modem if it is offline.
    #[serde(default = "yes")]
    start: bool,
    /// sysfs files to write "1" to first (vendor-specific boot switches).
    #[serde(default)]
    power_on: Vec<String>,
    #[serde(default = "sixty")]
    boot_timeout_secs: u64,
}

fn names() -> Vec<String> {
    ["modem", "mpss", "mss"].map(String::from).to_vec()
}
fn yes() -> bool {
    true
}
fn sixty() -> u64 {
    60
}

fn mount_binderfs() -> Result<(), String> {
    vg_sys::fs::mount_once("binder", "/dev/binderfs", "binder", 0, Some("max=1048576,stats=global"))
        .map_err(|e| format!("binderfs: {e}"))?;
    let mut missing = Vec::new();
    for dev in ["binder", "hwbinder", "vndbinder"] {
        let src = format!("/dev/binderfs/{dev}");
        if Path::new(&src).exists() {
            let link = format!("/dev/{dev}");
            if !Path::new(&link).exists() {
                let _ = std::os::unix::fs::symlink(&src, &link);
            }
        } else {
            missing.push(dev);
        }
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!("binderfs is missing {}", missing.join(", ")))
    }
}

/// Finds the modem's remoteproc directory, e.g. /sys/class/remoteproc/remoteproc2.
fn find_modem(names: &[String]) -> Option<(PathBuf, String)> {
    let rd = std::fs::read_dir("/sys/class/remoteproc").ok()?;
    let mut all = Vec::new();
    for e in rd.flatten() {
        let name = vg_sys::fs::read_attr(e.path().join("name")).unwrap_or_default();
        all.push(name.clone());
        let lower = name.to_lowercase();
        if names.iter().any(|n| lower.contains(&n.to_lowercase())) {
            return Some((e.path(), name));
        }
    }
    info!(
        "remote processors present: {}",
        if all.is_empty() { "none".into() } else { all.join(", ") }
    );
    None
}

fn state(dir: &Path) -> String {
    vg_sys::fs::read_attr(dir.join("state")).unwrap_or_else(|_| "unknown".into())
}

fn main() {
    vg_sys::log::init("vanguard-radiod");
    let path = "/etc/vanguard/radio.toml";
    let cfg: Config = match std::fs::read_to_string(path) {
        Ok(t) => toml::from_str(&t).unwrap_or_else(|e| {
            warn!("{path}: {e}; using defaults");
            toml::from_str("").unwrap()
        }),
        Err(_) => toml::from_str("").unwrap(),
    };
    let _ = status::set(NAME, State::Working, "preparing binder");

    let binder = match mount_binderfs() {
        Ok(()) => "binder ok".to_string(),
        Err(e) => {
            warn!("{e}");
            e
        }
    };

    for p in &cfg.power_on {
        if let Err(e) = vg_sys::fs::write_attr(p, "1") {
            warn!("{p}: {e}");
        }
    }

    let deadline = Instant::now() + Duration::from_secs(cfg.boot_timeout_secs);
    let (dir, name) = loop {
        if let Some(found) = find_modem(&cfg.remoteproc_names) {
            break found;
        }
        if Instant::now() > deadline {
            let msg = format!("no modem processor found; {binder}");
            let _ = status::set(NAME, State::Failed, &msg);
            // Nothing to watch. Sleep rather than exit so init doesn't loop.
            loop {
                std::thread::sleep(Duration::from_secs(3600));
            }
        }
        let _ = status::set(NAME, State::Working, "looking for modem");
        std::thread::sleep(Duration::from_secs(1));
    };
    let fw = vg_sys::fs::read_attr(dir.join("firmware")).unwrap_or_default();
    info!("modem is {} ({name}), firmware {fw:?}, state {}", dir.display(), state(&dir));

    if cfg.start && state(&dir) == "offline" {
        let _ = status::set(NAME, State::Working, "starting modem");
        if let Err(e) = vg_sys::fs::write_attr(&dir.join("state").to_string_lossy(), "start") {
            warn!("starting modem: {e}");
        }
    }

    let mut last = String::new();
    loop {
        let s = state(&dir);
        let (st, detail) = match s.as_str() {
            "running" => (State::Up, format!("{name} running; {binder}")),
            "crashed" => (State::Failed, format!("{name} crashed")),
            "offline" if Instant::now() > deadline => (State::Failed, format!("{name} offline")),
            other => (State::Working, format!("{name} {other}")),
        };
        if detail != last {
            info!("modem: {detail}");
            let _ = status::set(NAME, st, &detail);
            last = detail;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}
