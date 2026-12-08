//! Reboot and power-off.

use crate::{check, cstr};
use std::io;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PowerAction {
    PowerOff,
    Reboot,
    /// Reboot with an argument such as "bootloader" (fastboot) or "recovery".
    RebootTo(String),
}

impl PowerAction {
    pub fn parse(words: &[&str]) -> Option<Self> {
        match words {
            ["poweroff"] => Some(Self::PowerOff),
            ["reboot"] => Some(Self::Reboot),
            ["reboot", target] => Some(Self::RebootTo(target.to_string())),
            _ => None,
        }
    }
}

/// Syncs disks and performs the action. Only returns on failure.
pub fn execute(action: &PowerAction) -> io::Error {
    unsafe { libc::sync() };
    let res = match action {
        PowerAction::PowerOff => check(unsafe { libc::reboot(libc::LINUX_REBOOT_CMD_POWER_OFF) }),
        PowerAction::Reboot => check(unsafe { libc::reboot(libc::LINUX_REBOOT_CMD_RESTART) }),
        PowerAction::RebootTo(arg) => match cstr(arg) {
            Ok(a) => unsafe {
                check(libc::syscall(
                    libc::SYS_reboot,
                    libc::LINUX_REBOOT_MAGIC1,
                    libc::LINUX_REBOOT_MAGIC2,
                    libc::LINUX_REBOOT_CMD_RESTART2,
                    a.as_ptr(),
                ) as libc::c_int)
            },
            Err(e) => Err(e),
        },
    };
    res.err().unwrap_or_else(|| io::Error::other("reboot returned"))
}
