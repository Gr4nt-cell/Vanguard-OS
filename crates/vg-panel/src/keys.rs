//! Hardware buttons (power, volume) through evdev.

use std::fs::File;
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::sync::mpsc::Sender;
use vg_sys::ioctl::{ioc, READ};

const EV_KEY: u16 = 1;
pub const KEY_VOLUMEDOWN: u16 = 114;
pub const KEY_VOLUMEUP: u16 = 115;
pub const KEY_POWER: u16 = 116;
/// Buttons Vanguard listens for.
const WANTED: [u16; 3] = [KEY_POWER, KEY_VOLUMEUP, KEY_VOLUMEDOWN];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub code: u16,
    pub pressed: bool,
}

#[repr(C)]
struct InputEvent {
    tv_sec: libc::c_long,
    tv_usec: libc::c_long,
    type_: u16,
    code: u16,
    value: i32,
}

pub struct KeyDevice {
    file: File,
    pub name: String,
}

fn has(bits: &[u8], code: u16) -> bool {
    bits.get(code as usize / 8).is_some_and(|b| b & (1 << (code % 8)) != 0)
}

impl KeyDevice {
    /// Every input device under /dev/input that has a power or volume button.
    /// On Qualcomm phones these are usually "qpnp_pon" and "gpio-keys".
    pub fn scan() -> Vec<Self> {
        let mut paths: Vec<_> = std::fs::read_dir("/dev/input")
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("event")))
                    .collect()
            })
            .unwrap_or_default();
        paths.sort();
        let mut out = Vec::new();
        for p in paths {
            let Ok(file) = File::open(&p) else { continue };
            let mut keybits = vec![0u8; 96];
            let req = ioc(READ, b'E', 0x20 + EV_KEY as u8, keybits.len());
            if unsafe { libc::ioctl(file.as_raw_fd(), req as _, keybits.as_mut_ptr()) } < 0 {
                continue;
            }
            if !WANTED.iter().any(|k| has(&keybits, *k)) {
                continue;
            }
            let mut buf = [0u8; 128];
            let req = ioc(READ, b'E', 0x06, buf.len());
            let n = unsafe { libc::ioctl(file.as_raw_fd(), req as _, buf.as_mut_ptr()) };
            let name = if n > 0 {
                String::from_utf8_lossy(&buf[..buf.iter().position(|b| *b == 0).unwrap_or(n as usize)]).to_string()
            } else {
                p.to_string_lossy().to_string()
            };
            out.push(KeyDevice { file, name });
        }
        out
    }

    /// Reads forever, sending presses and releases of the wanted buttons
    /// (auto-repeat is dropped).
    pub fn run(mut self, tx: Sender<KeyEvent>) {
        let size = std::mem::size_of::<InputEvent>();
        let mut buf = vec![0u8; size * 32];
        loop {
            let n = match self.file.read(&mut buf) {
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return,
            };
            for chunk in buf[..n].chunks_exact(size) {
                let ev = unsafe { std::ptr::read_unaligned(chunk.as_ptr() as *const InputEvent) };
                if ev.type_ == EV_KEY && WANTED.contains(&ev.code) && ev.value != 2 {
                    let k = KeyEvent {
                        code: ev.code,
                        pressed: ev.value == 1,
                    };
                    if tx.send(k).is_err() {
                        return;
                    }
                }
            }
        }
    }
}
