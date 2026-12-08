//! Status files: each service writes one line to `/run/vanguard/status/<name>`
//! in the form `<state> <detail>`, which the boot screen and `vgctl` show.

use std::io;
use std::path::PathBuf;

pub const DEFAULT_DIR: &str = "/run/vanguard/status";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Pending,
    Working,
    Up,
    Failed,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Pending => "pending",
            State::Working => "working",
            State::Up => "up",
            State::Failed => "failed",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "working" => State::Working,
            "up" => State::Up,
            "failed" => State::Failed,
            _ => State::Pending,
        }
    }
}

fn dir() -> PathBuf {
    std::env::var_os("VANGUARD_STATUS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| DEFAULT_DIR.into())
}

/// Atomically replaces the status file for `name`.
pub fn set(name: &str, state: State, detail: &str) -> io::Result<()> {
    let d = dir();
    std::fs::create_dir_all(&d)?;
    let tmp = d.join(format!(".{name}.tmp"));
    std::fs::write(&tmp, format!("{} {}\n", state.as_str(), detail.replace('\n', " ")))?;
    std::fs::rename(tmp, d.join(name))
}

/// Reads the status for `name`; missing files read as pending.
pub fn get(name: &str) -> (State, String) {
    match std::fs::read_to_string(dir().join(name)) {
        Ok(text) => {
            let line = text.lines().next().unwrap_or("");
            let (s, d) = line.split_once(' ').unwrap_or((line, ""));
            (State::parse(s), d.to_string())
        }
        Err(_) => (State::Pending, String::new()),
    }
}

/// Lists all status entries, sorted by name.
pub fn all() -> Vec<(String, State, String)> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir()) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let (s, d) = get(&name);
            out.push((name, s, d));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}
