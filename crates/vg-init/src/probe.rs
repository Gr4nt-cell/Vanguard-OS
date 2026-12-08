//! Boot probes for hardware with no screen output and no logs yet.
//!
//! If `/etc/vanguard/probe` names a point below, init reboots straight into
//! the bootloader (fastboot mode) when it gets there. Watching the phone land
//! in fastboot within seconds proves init reached that point, which narrows
//! down where a silent boot failure happens, one flash at a time.
//!
//! Points, in boot order: start, mounts, early-modules, first-stage,
//! partitions, second-stage, services (15 s after services start).

use std::sync::OnceLock;

fn target() -> &'static str {
    static T: OnceLock<String> = OnceLock::new();
    T.get_or_init(|| {
        std::fs::read_to_string("/etc/vanguard/probe")
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    })
}

/// Reboots to the bootloader if the probe is set to `point`.
pub fn check(point: &str) {
    if target() != point {
        return;
    }
    let _ = std::fs::write(
        "/dev/kmsg",
        format!("<3>vanguard-init: probe {point} reached, rebooting to bootloader\n"),
    );
    let err = vg_sys::power::execute(&vg_sys::power::PowerAction::RebootTo("bootloader".into()));
    let _ = std::fs::write("/dev/kmsg", format!("<3>vanguard-init: reboot bootloader failed: {err}\n"));
    // Plain reboot as a fallback: still a visible difference from a hang.
    let _ = vg_sys::power::execute(&vg_sys::power::PowerAction::Reboot);
}

#[cfg(test)]
mod tests {
    #[test]
    fn unset_probe_does_nothing() {
        super::check("start");
    }
}
