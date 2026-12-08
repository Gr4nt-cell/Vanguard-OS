//! Legacy framebuffer (/dev/fb0) fallback, for kernels that expose the
//! bootloader's framebuffer (simplefb) but no usable DRM device.

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Bitfield {
    offset: u32,
    length: u32,
    msb_right: u32,
}

#[repr(C)]
#[derive(Default)]
struct VarInfo {
    xres: u32,
    yres: u32,
    xres_virtual: u32,
    yres_virtual: u32,
    xoffset: u32,
    yoffset: u32,
    bits_per_pixel: u32,
    grayscale: u32,
    red: Bitfield,
    green: Bitfield,
    blue: Bitfield,
    transp: Bitfield,
    rest: [u32; 20],
}

#[repr(C)]
struct FixInfo {
    id: [u8; 16],
    smem_start: libc::c_ulong,
    smem_len: u32,
    type_: u32,
    type_aux: u32,
    visual: u32,
    xpanstep: u16,
    ypanstep: u16,
    ywrapstep: u16,
    line_length: u32,
    mmio_start: libc::c_ulong,
    mmio_len: u32,
    accel: u32,
    capabilities: u16,
    reserved: [u16; 2],
}

const _: () = assert!(std::mem::size_of::<VarInfo>() == 160);

pub struct Framebuffer {
    _file: File,
    pub width: u32,
    pub height: u32,
    stride: usize,
    swap_rb: bool,
    map: *mut u8,
    size: usize,
}

impl Framebuffer {
    pub fn open(path: &str) -> io::Result<Self> {
        let file = std::fs::OpenOptions::new().read(true).write(true).open(path)?;
        let mut var = VarInfo::default();
        let mut fix: FixInfo = unsafe { std::mem::zeroed() };
        vg_sys::check(unsafe { libc::ioctl(file.as_raw_fd(), 0x4600 as _, &mut var) })?;
        vg_sys::check(unsafe { libc::ioctl(file.as_raw_fd(), 0x4602 as _, &mut fix) })?;
        if var.bits_per_pixel != 32 {
            return Err(io::Error::other(format!(
                "{path}: {} bits per pixel is not supported",
                var.bits_per_pixel
            )));
        }
        let size = fix.smem_len as usize;
        let map = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if map == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(Framebuffer {
            _file: file,
            width: var.xres,
            height: var.yres,
            stride: fix.line_length as usize,
            swap_rb: var.red.offset == 0,
            map: map as *mut u8,
            size,
        })
    }

    pub fn present(&mut self, frame: &[u32]) {
        let w = self.width as usize;
        for y in 0..self.height as usize {
            let dst = unsafe { self.map.add(y * self.stride) as *mut u32 };
            for x in 0..w {
                let mut p = frame[y * w + x];
                if self.swap_rb {
                    p = (p & 0xff00_ff00) | ((p >> 16) & 0xff) | ((p & 0xff) << 16);
                }
                unsafe { dst.add(x).write_volatile(p) };
            }
        }
    }
}

impl Drop for Framebuffer {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.map as *mut _, self.size) };
    }
}
