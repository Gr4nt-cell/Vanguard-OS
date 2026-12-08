//! Encoding of Linux ioctl request numbers (the generic layout used on arm64
//! and x86_64).

const NRBITS: u32 = 8;
const TYPEBITS: u32 = 8;
const SIZEBITS: u32 = 14;
const NRSHIFT: u32 = 0;
const TYPESHIFT: u32 = NRSHIFT + NRBITS;
const SIZESHIFT: u32 = TYPESHIFT + TYPEBITS;
const DIRSHIFT: u32 = SIZESHIFT + SIZEBITS;

pub const NONE: u32 = 0;
pub const WRITE: u32 = 1;
pub const READ: u32 = 2;

pub const fn ioc(dir: u32, ty: u8, nr: u8, size: usize) -> libc::c_ulong {
    ((dir << DIRSHIFT) | ((ty as u32) << TYPESHIFT) | ((nr as u32) << NRSHIFT) | ((size as u32) << SIZESHIFT)) as libc::c_ulong
}
pub const fn io(ty: u8, nr: u8) -> libc::c_ulong {
    ioc(NONE, ty, nr, 0)
}
pub const fn ior<T>(ty: u8, nr: u8) -> libc::c_ulong {
    ioc(READ, ty, nr, std::mem::size_of::<T>())
}
pub const fn iow<T>(ty: u8, nr: u8) -> libc::c_ulong {
    ioc(WRITE, ty, nr, std::mem::size_of::<T>())
}
pub const fn iowr<T>(ty: u8, nr: u8) -> libc::c_ulong {
    ioc(READ | WRITE, ty, nr, std::mem::size_of::<T>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_kernel_headers() {
        // DM_DEV_CREATE = _IOWR(0xfd, 3, struct dm_ioctl /* 312 bytes */)
        assert_eq!(ioc(READ | WRITE, 0xfd, 3, 312), 0xc138_fd03);
        // DRM_IOCTL_SET_MASTER = _IO('d', 0x1e)
        assert_eq!(io(b'd', 0x1e), 0x641e);
        // EVIOCGABS(0x35) = _IOR('E', 0x40 + 0x35, struct input_absinfo /* 24 */)
        assert_eq!(ioc(READ, b'E', 0x75, 24), 0x8018_4575);
    }
}
