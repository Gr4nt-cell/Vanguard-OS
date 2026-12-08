//! Thin, safe wrappers over the Linux interfaces that Vanguard's system
//! services share: kernel logging, mounts, module loading, ioctls, reboot,
//! status files and the Android boot parameters the phone's bootloader passes.

pub mod bootparams;
pub mod fs;
pub mod ioctl;
pub mod log;
pub mod module;
pub mod power;
pub mod status;

use std::ffi::CString;
use std::io;

/// Turns a libc return value into an `io::Result`.
pub fn check(ret: libc::c_int) -> io::Result<libc::c_int> {
    if ret < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(ret)
    }
}

/// Converts a Rust string into a C string, mapping interior NULs to an error.
pub fn cstr(s: &str) -> io::Result<CString> {
    CString::new(s).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "string contains NUL"))
}
