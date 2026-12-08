//! Mounting and small filesystem helpers.

use crate::{check, cstr};
use std::io;
use std::path::Path;

pub use libc::{MS_NODEV, MS_NOEXEC, MS_NOSUID, MS_RDONLY, MS_RELATIME};

/// `mount(2)`. `data` is the filesystem-specific option string.
pub fn mount(source: &str, target: &str, fstype: &str, flags: libc::c_ulong, data: Option<&str>) -> io::Result<()> {
    std::fs::create_dir_all(target)?;
    let s = cstr(source)?;
    let t = cstr(target)?;
    let f = cstr(fstype)?;
    let d = data.map(cstr).transpose()?;
    let dp = d.as_ref().map_or(std::ptr::null(), |d| d.as_ptr() as *const libc::c_void);
    check(unsafe { libc::mount(s.as_ptr(), t.as_ptr(), f.as_ptr(), flags, dp) })?;
    Ok(())
}

/// Mounts unless something is already mounted there (EBUSY is not an error).
pub fn mount_once(source: &str, target: &str, fstype: &str, flags: libc::c_ulong, data: Option<&str>) -> io::Result<()> {
    if is_mountpoint(target) {
        return Ok(());
    }
    match mount(source, target, fstype, flags, data) {
        Err(e) if e.raw_os_error() == Some(libc::EBUSY) => Ok(()),
        r => r,
    }
}

/// Tries each filesystem type in turn and returns the one that worked.
pub fn mount_any(source: &str, target: &str, fstypes: &[&str], flags: libc::c_ulong) -> io::Result<String> {
    let mut last = io::Error::new(io::ErrorKind::InvalidInput, "no filesystem types given");
    for fs in fstypes {
        match mount(source, target, fs, flags, None) {
            Ok(()) => return Ok(fs.to_string()),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// True if `path` appears as a mount point in /proc/self/mountinfo.
pub fn is_mountpoint(path: &str) -> bool {
    let Ok(info) = std::fs::read_to_string("/proc/self/mountinfo") else {
        return false;
    };
    let want = path.trim_end_matches('/');
    let want = if want.is_empty() { "/" } else { want };
    info.lines().any(|l| l.split(' ').nth(4) == Some(want))
}

/// `mknod(2)` for a block device node.
pub fn mknod_block(path: &str, major: u32, minor: u32) -> io::Result<()> {
    let p = cstr(path)?;
    if let Some(parent) = Path::new(path).parent() {
        std::fs::create_dir_all(parent)?;
    }
    let _ = std::fs::remove_file(path);
    let dev = libc::makedev(major, minor);
    check(unsafe { libc::mknod(p.as_ptr(), libc::S_IFBLK | 0o600, dev) })?;
    Ok(())
}

/// Writes a short value to a sysfs/procfs attribute.
pub fn write_attr(path: &str, value: &str) -> io::Result<()> {
    std::fs::write(path, value)
}

/// Reads a sysfs attribute and trims whitespace.
pub fn read_attr(path: impl AsRef<Path>) -> io::Result<String> {
    Ok(std::fs::read_to_string(path)?.trim().to_string())
}

/// Finds a block device by its GPT partition name (for example `super` or
/// `modem_a`) by scanning sysfs, so no ueventd or /dev/block/by-name is needed.
/// Returns `(devname, major, minor)`, e.g. `("sda17", 8, 17)`.
pub fn find_partition(partname: &str) -> Option<(String, u32, u32)> {
    let dir = std::fs::read_dir("/sys/class/block").ok()?;
    for entry in dir.flatten() {
        let uevent = std::fs::read_to_string(entry.path().join("uevent")).unwrap_or_default();
        let mut name = None;
        let mut devname = None;
        let (mut major, mut minor) = (None, None);
        for line in uevent.lines() {
            match line.split_once('=') {
                Some(("PARTNAME", v)) => name = Some(v.to_string()),
                Some(("DEVNAME", v)) => devname = Some(v.to_string()),
                Some(("MAJOR", v)) => major = v.parse().ok(),
                Some(("MINOR", v)) => minor = v.parse().ok(),
                _ => {}
            }
        }
        if name.as_deref() == Some(partname) {
            return Some((devname?, major?, minor?));
        }
    }
    None
}
