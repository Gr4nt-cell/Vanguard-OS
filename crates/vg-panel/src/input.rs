//! Touchscreen input through evdev. Supports the multi-touch "type B"
//! protocol that phone touch controllers use, and single-touch absolute
//! devices (such as QEMU's virtual tablet) for testing.

use std::fs::File;
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::sync::mpsc::Sender;
use vg_sys::ioctl::{ioc, READ};

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const SYN_REPORT: u16 = 0;
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_MT_SLOT: u16 = 0x2f;
const ABS_MT_POSITION_X: u16 = 0x35;
const ABS_MT_POSITION_Y: u16 = 0x36;
const ABS_MT_TRACKING_ID: u16 = 0x39;
const BTN_LEFT: u16 = 0x110;
const BTN_TOUCH: u16 = 0x14a;
const MAX_SLOTS: usize = 10;

#[repr(C)]
#[derive(Default)]
struct AbsInfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

#[repr(C)]
struct InputEvent {
    tv_sec: libc::c_long,
    tv_usec: libc::c_long,
    type_: u16,
    code: u16,
    value: i32,
}

/// One finger, with coordinates normalised to 0.0..=1.0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touch {
    pub id: usize,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug)]
pub enum Event {
    Frame(Vec<Touch>),
    Device(String),
}

fn bits(f: &File, ev: u16, len: usize) -> Vec<u8> {
    let mut buf = vec![0u8; len];
    let req = ioc(READ, b'E', 0x20 + ev as u8, len);
    if unsafe { libc::ioctl(f.as_raw_fd(), req as _, buf.as_mut_ptr()) } < 0 {
        buf.clear();
    }
    buf
}

fn has(bits: &[u8], code: u16) -> bool {
    bits.get(code as usize / 8).is_some_and(|b| b & (1 << (code % 8)) != 0)
}

fn absinfo(f: &File, code: u16) -> (i32, i32) {
    let mut a = AbsInfo::default();
    let req = ioc(READ, b'E', 0x40 + code as u8, std::mem::size_of::<AbsInfo>());
    unsafe { libc::ioctl(f.as_raw_fd(), req as _, &mut a) };
    (a.minimum, a.maximum.max(a.minimum + 1))
}

fn name(f: &File) -> String {
    let mut buf = [0u8; 128];
    let req = ioc(READ, b'E', 0x06, buf.len());
    let n = unsafe { libc::ioctl(f.as_raw_fd(), req as _, buf.as_mut_ptr()) };
    if n <= 0 {
        return "unknown".into();
    }
    String::from_utf8_lossy(&buf[..buf.iter().position(|b| *b == 0).unwrap_or(n as usize)]).to_string()
}

pub struct TouchDevice {
    file: File,
    pub name: String,
    multitouch: bool,
    x: (i32, i32),
    y: (i32, i32),
}

impl TouchDevice {
    /// Opens `path` if it is a touchscreen or absolute pointer.
    pub fn open(path: &str) -> io::Result<Option<Self>> {
        let file = File::open(path)?;
        let abs = bits(&file, EV_ABS, 8);
        let (multitouch, xc, yc) = if has(&abs, ABS_MT_POSITION_X) {
            (true, ABS_MT_POSITION_X, ABS_MT_POSITION_Y)
        } else if has(&abs, ABS_X) && has(&abs, ABS_Y) {
            (false, ABS_X, ABS_Y)
        } else {
            return Ok(None);
        };
        let name = name(&file);
        let (x, y) = (absinfo(&file, xc), absinfo(&file, yc));
        Ok(Some(TouchDevice {
            file,
            name,
            multitouch,
            x,
            y,
        }))
    }

    /// Finds every touch-capable device under /dev/input.
    pub fn scan() -> Vec<Self> {
        let mut out = Vec::new();
        let mut paths: Vec<_> = std::fs::read_dir("/dev/input")
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("event")))
                    .collect()
            })
            .unwrap_or_default();
        paths.sort();
        for p in paths {
            if let Ok(Some(d)) = TouchDevice::open(&p.to_string_lossy()) {
                out.push(d);
            }
        }
        out
    }

    fn norm(v: i32, (min, max): (i32, i32)) -> f32 {
        ((v - min) as f32 / (max - min) as f32).clamp(0.0, 1.0)
    }

    /// Reads events forever, sending one frame per SYN_REPORT.
    pub fn run(mut self, tx: Sender<Event>) {
        let _ = tx.send(Event::Device(self.name.clone()));
        let mut slots: [Option<(i32, i32)>; MAX_SLOTS] = [None; MAX_SLOTS];
        let mut slot = 0usize;
        let mut pressed = false;
        let mut pos = (0, 0);
        let size = std::mem::size_of::<InputEvent>();
        let mut buf = vec![0u8; size * 64];
        loop {
            let n = match self.file.read(&mut buf) {
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return,
            };
            for chunk in buf[..n].chunks_exact(size) {
                let ev = unsafe { std::ptr::read_unaligned(chunk.as_ptr() as *const InputEvent) };
                match (ev.type_, ev.code) {
                    (EV_ABS, ABS_MT_SLOT) => slot = (ev.value.max(0) as usize).min(MAX_SLOTS - 1),
                    (EV_ABS, ABS_MT_TRACKING_ID) => slots[slot] = if ev.value < 0 { None } else { Some(slots[slot].unwrap_or((0, 0))) },
                    (EV_ABS, ABS_MT_POSITION_X) => {
                        if let Some(s) = slots[slot].as_mut() {
                            s.0 = ev.value
                        }
                    }
                    (EV_ABS, ABS_MT_POSITION_Y) => {
                        if let Some(s) = slots[slot].as_mut() {
                            s.1 = ev.value
                        }
                    }
                    (EV_ABS, ABS_X) if !self.multitouch => pos.0 = ev.value,
                    (EV_ABS, ABS_Y) if !self.multitouch => pos.1 = ev.value,
                    (EV_KEY, BTN_TOUCH | BTN_LEFT) if !self.multitouch => pressed = ev.value != 0,
                    (EV_SYN, SYN_REPORT) => {
                        let touches: Vec<Touch> = if self.multitouch {
                            slots
                                .iter()
                                .enumerate()
                                .filter_map(|(id, s)| {
                                    s.map(|(x, y)| Touch {
                                        id,
                                        x: Self::norm(x, self.x),
                                        y: Self::norm(y, self.y),
                                    })
                                })
                                .collect()
                        } else if pressed {
                            vec![Touch {
                                id: 0,
                                x: Self::norm(pos.0, self.x),
                                y: Self::norm(pos.1, self.y),
                            }]
                        } else {
                            vec![]
                        };
                        if tx.send(Event::Frame(touches)).is_err() {
                            return;
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}
