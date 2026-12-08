//! Minimal device-mapper client (the DM_* ioctls on /dev/mapper/control).

use std::io;
use std::os::fd::AsRawFd;
use vg_sys::ioctl::iowr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub start: u64,
    pub length: u64,
    pub kind: String,
    pub params: String,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DmIoctl {
    version: [u32; 3],
    data_size: u32,
    data_start: u32,
    target_count: u32,
    open_count: i32,
    flags: u32,
    event_nr: u32,
    padding: u32,
    dev: u64,
    name: [u8; 128],
    uuid: [u8; 129],
    data: [u8; 7],
}

#[repr(C)]
struct DmTargetSpec {
    sector_start: u64,
    length: u64,
    status: i32,
    next: u32,
    target_type: [u8; 16],
}

const _: () = assert!(std::mem::size_of::<DmIoctl>() == 312);
const _: () = assert!(std::mem::size_of::<DmTargetSpec>() == 40);

const DM_DEV_CREATE: libc::c_ulong = iowr::<DmIoctl>(0xfd, 3);
const DM_DEV_REMOVE: libc::c_ulong = iowr::<DmIoctl>(0xfd, 4);
const DM_DEV_SUSPEND: libc::c_ulong = iowr::<DmIoctl>(0xfd, 6);
const DM_TABLE_LOAD: libc::c_ulong = iowr::<DmIoctl>(0xfd, 9);
const DM_READONLY_FLAG: u32 = 1 << 0;

const BUF: usize = 16 * 1024;

fn header(name: &str, readonly: bool) -> io::Result<DmIoctl> {
    if name.len() >= 128 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "dm name too long"));
    }
    let mut h = DmIoctl {
        version: [4, 0, 0],
        data_size: BUF as u32,
        data_start: std::mem::size_of::<DmIoctl>() as u32,
        target_count: 0,
        open_count: 0,
        flags: if readonly { DM_READONLY_FLAG } else { 0 },
        event_nr: 0,
        padding: 0,
        dev: 0,
        name: [0; 128],
        uuid: [0; 129],
        data: [0; 7],
    };
    h.name[..name.len()].copy_from_slice(name.as_bytes());
    Ok(h)
}

fn call(ctl: &std::fs::File, req: libc::c_ulong, buf: &mut [u64]) -> io::Result<DmIoctl> {
    vg_sys::check(unsafe { libc::ioctl(ctl.as_raw_fd(), req as _, buf.as_mut_ptr()) })?;
    Ok(unsafe { std::ptr::read(buf.as_ptr() as *const DmIoctl) })
}

fn put<T>(buf: &mut [u64], offset: usize, value: &T) {
    let bytes = unsafe { std::slice::from_raw_parts(value as *const T as *const u8, std::mem::size_of::<T>()) };
    let dst = unsafe { std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, BUF) };
    dst[offset..offset + bytes.len()].copy_from_slice(bytes);
}

fn put_bytes(buf: &mut [u64], offset: usize, bytes: &[u8]) {
    let dst = unsafe { std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, BUF) };
    dst[offset..offset + bytes.len()].copy_from_slice(bytes);
}

/// Creates (or re-uses) a read-only dm device `name` with the given table and
/// returns its (major, minor).
pub fn create(name: &str, targets: &[Target], readonly: bool) -> io::Result<(u32, u32)> {
    let ctl = std::fs::OpenOptions::new().read(true).write(true).open("/dev/mapper/control")?;
    let mut buf = vec![0u64; BUF / 8];

    // 1. Create the device.
    put(&mut buf, 0, &header(name, readonly)?);
    let created = match call(&ctl, DM_DEV_CREATE, &mut buf) {
        Ok(h) => h,
        Err(e) if e.raw_os_error() == Some(libc::EBUSY) => {
            // Already exists from an earlier attempt: remove and recreate.
            put(&mut buf, 0, &header(name, readonly)?);
            let _ = call(&ctl, DM_DEV_REMOVE, &mut buf);
            put(&mut buf, 0, &header(name, readonly)?);
            call(&ctl, DM_DEV_CREATE, &mut buf)?
        }
        Err(e) => return Err(e),
    };

    // 2. Load the table.
    buf.iter_mut().for_each(|w| *w = 0);
    let mut h = header(name, readonly)?;
    h.target_count = targets.len() as u32;
    let mut off = std::mem::size_of::<DmIoctl>();
    for t in targets {
        let params = t.params.as_bytes();
        let spec_len = std::mem::size_of::<DmTargetSpec>() + params.len() + 1;
        let next = (spec_len + 7) & !7;
        if off + next > BUF {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "dm table too large"));
        }
        let mut ty = [0u8; 16];
        ty[..t.kind.len()].copy_from_slice(t.kind.as_bytes());
        put(
            &mut buf,
            off,
            &DmTargetSpec {
                sector_start: t.start,
                length: t.length,
                status: 0,
                next: next as u32,
                target_type: ty,
            },
        );
        put_bytes(&mut buf, off + std::mem::size_of::<DmTargetSpec>(), params);
        off += next;
    }
    put(&mut buf, 0, &h);
    call(&ctl, DM_TABLE_LOAD, &mut buf)?;

    // 3. Resume (activate) it.
    buf.iter_mut().for_each(|w| *w = 0);
    put(&mut buf, 0, &header(name, readonly)?);
    call(&ctl, DM_DEV_SUSPEND, &mut buf)?;

    Ok(decode_dev(created.dev))
}

/// The kernel returns dm device numbers in "huge" encoding.
pub fn decode_dev(dev: u64) -> (u32, u32) {
    let major = ((dev >> 8) & 0xfff) as u32;
    let minor = ((dev & 0xff) | ((dev >> 12) & 0xfff00)) as u32;
    (major, minor)
}

#[cfg(test)]
mod tests {
    #[test]
    fn decodes_dev() {
        // major 253, minor 3
        assert_eq!(super::decode_dev((253 << 8) | 3), (253, 3));
        // minor 300 needs the high bits
        let dev = (300 & 0xff) | (253 << 8) | ((300 & !0xff) << 12);
        assert_eq!(super::decode_dev(dev), (253, 300));
    }
}
