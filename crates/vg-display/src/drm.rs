//! Kernel mode setting with "dumb" buffers: the simplest way to put pixels on
//! a DRM display without any GPU driver. Works on the phone's display driver
//! (msm/sde) and on QEMU's virtio-gpu.

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use vg_sys::ioctl::{io as io_, iowr};

#[repr(C)]
#[derive(Default)]
struct CardRes {
    fb_id_ptr: u64,
    crtc_id_ptr: u64,
    connector_id_ptr: u64,
    encoder_id_ptr: u64,
    count_fbs: u32,
    count_crtcs: u32,
    count_connectors: u32,
    count_encoders: u32,
    min_width: u32,
    max_width: u32,
    min_height: u32,
    max_height: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct ModeInfo {
    pub clock: u32,
    pub hdisplay: u16,
    pub hsync_start: u16,
    pub hsync_end: u16,
    pub htotal: u16,
    pub hskew: u16,
    pub vdisplay: u16,
    pub vsync_start: u16,
    pub vsync_end: u16,
    pub vtotal: u16,
    pub vscan: u16,
    pub vrefresh: u32,
    pub flags: u32,
    pub type_: u32,
    pub name: [u8; 32],
}

#[repr(C)]
#[derive(Default)]
struct GetConnector {
    encoders_ptr: u64,
    modes_ptr: u64,
    props_ptr: u64,
    prop_values_ptr: u64,
    count_modes: u32,
    count_props: u32,
    count_encoders: u32,
    encoder_id: u32,
    connector_id: u32,
    connector_type: u32,
    connector_type_id: u32,
    connection: u32,
    mm_width: u32,
    mm_height: u32,
    subpixel: u32,
    pad: u32,
}

#[repr(C)]
#[derive(Default)]
struct GetEncoder {
    encoder_id: u32,
    encoder_type: u32,
    crtc_id: u32,
    possible_crtcs: u32,
    possible_clones: u32,
}

#[repr(C)]
#[derive(Default)]
struct Crtc {
    set_connectors_ptr: u64,
    count_connectors: u32,
    crtc_id: u32,
    fb_id: u32,
    x: u32,
    y: u32,
    gamma_size: u32,
    mode_valid: u32,
    mode: ModeInfo,
}

#[repr(C)]
#[derive(Default)]
struct CreateDumb {
    height: u32,
    width: u32,
    bpp: u32,
    flags: u32,
    handle: u32,
    pitch: u32,
    size: u64,
}

#[repr(C)]
#[derive(Default)]
struct MapDumb {
    handle: u32,
    pad: u32,
    offset: u64,
}

#[repr(C)]
#[derive(Default)]
struct FbCmd {
    fb_id: u32,
    width: u32,
    height: u32,
    pitch: u32,
    bpp: u32,
    depth: u32,
    handle: u32,
}

#[repr(C)]
#[derive(Default)]
struct FbDirty {
    fb_id: u32,
    flags: u32,
    color: u32,
    num_clips: u32,
    clips_ptr: u64,
}

const _: () = assert!(std::mem::size_of::<ModeInfo>() == 68);
const _: () = assert!(std::mem::size_of::<Crtc>() == 104);
const _: () = assert!(std::mem::size_of::<GetConnector>() == 80);

const SET_MASTER: libc::c_ulong = io_(b'd', 0x1e);
const GETRESOURCES: libc::c_ulong = iowr::<CardRes>(b'd', 0xA0);
const SETCRTC: libc::c_ulong = iowr::<Crtc>(b'd', 0xA2);
const GETENCODER: libc::c_ulong = iowr::<GetEncoder>(b'd', 0xA6);
const GETCONNECTOR: libc::c_ulong = iowr::<GetConnector>(b'd', 0xA7);
const ADDFB: libc::c_ulong = iowr::<FbCmd>(b'd', 0xAE);
const DIRTYFB: libc::c_ulong = iowr::<FbDirty>(b'd', 0xB1);
const CREATE_DUMB: libc::c_ulong = iowr::<CreateDumb>(b'd', 0xB2);
const MAP_DUMB: libc::c_ulong = iowr::<MapDumb>(b'd', 0xB3);

const CONNECTED: u32 = 1;
const MODE_TYPE_PREFERRED: u32 = 1 << 3;

fn ioctl<T>(f: &File, req: libc::c_ulong, arg: &mut T) -> io::Result<()> {
    loop {
        let r = unsafe { libc::ioctl(f.as_raw_fd(), req as _, arg as *mut T) };
        if r == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

const CONNECTOR_NAMES: &[&str] = &[
    "Unknown",
    "VGA",
    "DVI-I",
    "DVI-D",
    "DVI-A",
    "Composite",
    "SVIDEO",
    "LVDS",
    "Component",
    "DIN",
    "DP",
    "HDMI-A",
    "HDMI-B",
    "TV",
    "eDP",
    "Virtual",
    "DSI",
    "DPI",
    "Writeback",
    "SPI",
    "USB",
];

pub struct Display {
    file: File,
    pub width: u32,
    pub height: u32,
    /// Pitch in bytes.
    pub pitch: u32,
    fb_id: u32,
    map: *mut u8,
    size: usize,
    pub description: String,
}

impl Display {
    pub fn open(path: &str) -> io::Result<Self> {
        let file = std::fs::OpenOptions::new().read(true).write(true).open(path)?;
        let _ = ioctl(&file, SET_MASTER, &mut ());

        let mut res = CardRes::default();
        ioctl(&file, GETRESOURCES, &mut res)?;
        let mut crtcs = vec![0u32; res.count_crtcs as usize];
        let mut conns = vec![0u32; res.count_connectors as usize];
        let mut encs = vec![0u32; res.count_encoders as usize];
        let mut res2 = CardRes {
            crtc_id_ptr: crtcs.as_mut_ptr() as u64,
            connector_id_ptr: conns.as_mut_ptr() as u64,
            encoder_id_ptr: encs.as_mut_ptr() as u64,
            count_crtcs: res.count_crtcs,
            count_connectors: res.count_connectors,
            count_encoders: res.count_encoders,
            ..Default::default()
        };
        ioctl(&file, GETRESOURCES, &mut res2)?;

        for &conn_id in &conns {
            let mut c = GetConnector {
                connector_id: conn_id,
                ..Default::default()
            };
            if ioctl(&file, GETCONNECTOR, &mut c).is_err() || c.connection != CONNECTED || c.count_modes == 0 {
                continue;
            }
            let mut modes = vec![ModeInfo::default(); c.count_modes as usize];
            let mut conn_encs = vec![0u32; c.count_encoders as usize];
            let mut c2 = GetConnector {
                connector_id: conn_id,
                modes_ptr: modes.as_mut_ptr() as u64,
                count_modes: c.count_modes,
                encoders_ptr: conn_encs.as_mut_ptr() as u64,
                count_encoders: c.count_encoders,
                ..Default::default()
            };
            ioctl(&file, GETCONNECTOR, &mut c2)?;
            modes.truncate(c2.count_modes.min(c.count_modes) as usize);
            let Some(mode) = modes.iter().find(|m| m.type_ & MODE_TYPE_PREFERRED != 0).or(modes.first()).copied() else {
                continue;
            };

            let crtc_id = Self::pick_crtc(&file, c2.encoder_id, &conn_encs, &crtcs).ok_or_else(|| io::Error::other("no usable CRTC"))?;
            let name = CONNECTOR_NAMES.get(c.connector_type as usize).unwrap_or(&"?");
            let description = format!(
                "{name}-{} {}x{}@{}",
                c.connector_type_id, mode.hdisplay, mode.vdisplay, mode.vrefresh
            );
            return Self::setup(file, conn_id, crtc_id, mode, description);
        }
        Err(io::Error::new(io::ErrorKind::NotFound, "no connected display with modes"))
    }

    fn pick_crtc(file: &File, current_encoder: u32, encoders: &[u32], crtcs: &[u32]) -> Option<u32> {
        if current_encoder != 0 {
            let mut e = GetEncoder {
                encoder_id: current_encoder,
                ..Default::default()
            };
            if ioctl(file, GETENCODER, &mut e).is_ok() && e.crtc_id != 0 {
                return Some(e.crtc_id);
            }
        }
        for &enc in encoders {
            let mut e = GetEncoder {
                encoder_id: enc,
                ..Default::default()
            };
            if ioctl(file, GETENCODER, &mut e).is_err() {
                continue;
            }
            if let Some((_, id)) = crtcs.iter().enumerate().find(|(i, _)| e.possible_crtcs & (1 << i) != 0) {
                return Some(*id);
            }
        }
        None
    }

    fn setup(file: File, conn_id: u32, crtc_id: u32, mode: ModeInfo, description: String) -> io::Result<Self> {
        let (w, h) = (mode.hdisplay as u32, mode.vdisplay as u32);
        let mut dumb = CreateDumb {
            width: w,
            height: h,
            bpp: 32,
            ..Default::default()
        };
        ioctl(&file, CREATE_DUMB, &mut dumb)?;
        let mut fb = FbCmd {
            width: w,
            height: h,
            pitch: dumb.pitch,
            bpp: 32,
            depth: 24,
            handle: dumb.handle,
            ..Default::default()
        };
        ioctl(&file, ADDFB, &mut fb)?;
        let mut map = MapDumb {
            handle: dumb.handle,
            ..Default::default()
        };
        ioctl(&file, MAP_DUMB, &mut map)?;
        let size = dumb.size as usize;
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                map.offset as i64,
            )
        };
        if ptr == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        unsafe { std::ptr::write_bytes(ptr as *mut u8, 0, size) };
        let mut conn = conn_id;
        let mut crtc = Crtc {
            set_connectors_ptr: &mut conn as *mut u32 as u64,
            count_connectors: 1,
            crtc_id,
            fb_id: fb.fb_id,
            mode_valid: 1,
            mode,
            ..Default::default()
        };
        ioctl(&file, SETCRTC, &mut crtc)?;
        Ok(Display {
            file,
            width: w,
            height: h,
            pitch: dumb.pitch,
            fb_id: fb.fb_id,
            map: ptr as *mut u8,
            size,
            description,
        })
    }

    /// Copies a full XRGB8888 frame to the scanout buffer and flushes it.
    pub fn present(&mut self, frame: &[u32]) {
        let row = self.width as usize;
        for y in 0..self.height as usize {
            let dst = unsafe { self.map.add(y * self.pitch as usize) as *mut u32 };
            unsafe { std::ptr::copy_nonoverlapping(frame[y * row..].as_ptr(), dst, row) };
        }
        // Needed by virtual GPUs and command-mode panels; harmless elsewhere.
        let mut d = FbDirty {
            fb_id: self.fb_id,
            ..Default::default()
        };
        let _ = ioctl(&self.file, DIRTYFB, &mut d);
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.map as *mut _, self.size) };
    }
}
