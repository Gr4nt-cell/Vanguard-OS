//! Logging to the kernel ring buffer (`/dev/kmsg`) and stderr.
//!
//! On the phone there is no display or disk during early boot, so everything
//! goes to the kernel log. That log survives a warm reboot in pstore/ramoops,
//! so a failed boot can still be read back from HyperOS or the next Vanguard boot.

use std::fs::OpenOptions;
use std::io::Write;
use std::sync::Mutex;

static SINK: Mutex<Option<Sink>> = Mutex::new(None);

struct Sink {
    tag: String,
    kmsg: Option<std::fs::File>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Error = 3,
    Warn = 4,
    Info = 6,
    Debug = 7,
}

/// Sets the tag printed before each line and opens `/dev/kmsg` if it exists.
/// Safe to call again (for example after `/dev` has been mounted).
pub fn init(tag: &str) {
    let kmsg = OpenOptions::new().write(true).open("/dev/kmsg").ok();
    *SINK.lock().unwrap() = Some(Sink {
        tag: tag.to_string(),
        kmsg,
    });
}

pub fn write(level: Level, msg: std::fmt::Arguments<'_>) {
    let mut guard = SINK.lock().unwrap();
    let (tag, kmsg) = match guard.as_mut() {
        Some(s) => (s.tag.clone(), s.kmsg.as_mut()),
        None => ("vanguard".to_string(), None),
    };
    let line = format!("{tag}: {msg}");
    if let Some(k) = kmsg {
        // One write() per record, which is what /dev/kmsg expects.
        let _ = k.write_all(format!("<{}>{}\n", level as u8, line).as_bytes());
    }
    let _ = writeln!(std::io::stderr(), "[{level:?}] {line}");
}

#[macro_export]
macro_rules! info { ($($t:tt)*) => { $crate::log::write($crate::log::Level::Info, format_args!($($t)*)) } }
#[macro_export]
macro_rules! warn { ($($t:tt)*) => { $crate::log::write($crate::log::Level::Warn, format_args!($($t)*)) } }
#[macro_export]
macro_rules! error { ($($t:tt)*) => { $crate::log::write($crate::log::Level::Error, format_args!($($t)*)) } }
#[macro_export]
macro_rules! debug { ($($t:tt)*) => { $crate::log::write($crate::log::Level::Debug, format_args!($($t)*)) } }
