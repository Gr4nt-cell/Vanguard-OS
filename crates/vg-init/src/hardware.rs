//! Early hardware bring-up, done once by PID 1 before any service starts.
//!
//! The order mirrors Android's first-stage init, because the stock kernel and
//! vendor modules expect it:
//!   1. kernel filesystems (/proc, /sys, /dev ...)
//!   2. first-stage modules from the vendor ramdisk (storage, USB, ...)
//!   3. USB debug console, so a computer can get a shell as early as possible
//!   4. vendor partitions from `super` and firmware partitions, read-only
//!   5. firmware search path
//!   6. second-stage modules from vendor_dlkm (display, touch, Wi-Fi, modem ...)
//!
//! Every step logs and carries on when it fails: a half-working phone with a
//! USB shell is far more useful than one that stops at the first error.

use crate::config::{InitConfig, Stage};
use crate::{probe, usb};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use vg_sys::bootparams::BootParams;
use vg_sys::fs::{self, MS_NODEV, MS_NOEXEC, MS_NOSUID, MS_RDONLY};
use vg_sys::{error, info, warn};

pub fn mount_kernel_filesystems() {
    let n = MS_NOSUID | MS_NODEV | MS_NOEXEC;
    let mounts: &[(&str, &str, &str, libc::c_ulong, Option<&str>)] = &[
        ("proc", "/proc", "proc", n, None),
        ("sysfs", "/sys", "sysfs", n, None),
        ("devtmpfs", "/dev", "devtmpfs", MS_NOSUID, Some("mode=0755")),
        (
            "devpts",
            "/dev/pts",
            "devpts",
            MS_NOSUID | MS_NOEXEC,
            Some("gid=5,mode=620,ptmxmode=000"),
        ),
        ("tmpfs", "/dev/shm", "tmpfs", n, Some("mode=1777")),
        ("tmpfs", "/run", "tmpfs", MS_NOSUID | MS_NODEV, Some("mode=0755")),
        ("tmpfs", "/tmp", "tmpfs", MS_NOSUID | MS_NODEV, Some("mode=1777")),
        ("configfs", "/sys/kernel/config", "configfs", n, None),
        ("pstore", "/sys/fs/pstore", "pstore", n, None),
        ("cgroup2", "/sys/fs/cgroup", "cgroup2", n, None),
    ];
    for (src, dst, fstype, flags, data) in mounts {
        if let Err(e) = fs::mount_once(src, dst, fstype, *flags, *data) {
            // Can't use kmsg before /dev exists; stderr goes to the console.
            eprintln!("vanguard-init: mount {dst} ({fstype}) failed: {e}");
        }
    }
    // Let userspace log to the kernel without rate limiting during bring-up.
    let _ = fs::write_attr("/proc/sys/kernel/printk_devkmsg", "on\n");
    for d in ["/run/vanguard", "/run/log", "/var", "/var/log"] {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::os::unix::fs::symlink("/run", "/var/run");
}

/// Points stdin/stdout/stderr at /dev/console so early messages reach the
/// serial console (or the kernel console on the phone).
pub fn attach_console() {
    if let Ok(c) = std::fs::OpenOptions::new().read(true).write(true).open("/dev/console") {
        use std::os::fd::AsRawFd;
        for fd in 0..3 {
            unsafe { libc::dup2(c.as_raw_fd(), fd) };
        }
    }
}

pub fn set_hostname(name: &str) {
    if let Err(e) = vg_sys::check(unsafe { libc::sethostname(name.as_ptr() as *const _, name.len()) }) {
        warn!("sethostname: {e}");
    }
}

fn report(stage: &str, what: &str, r: &vg_sys::module::LoadReport) {
    info!(
        "{stage} modules from {what}: {} loaded, {} already present, {} blocklisted, {} failed",
        r.loaded,
        r.already,
        r.skipped,
        r.failed.len()
    );
    for (m, e) in r.failed.iter().take(40) {
        warn!("  module {m}: {e}");
    }
}

/// Loads each `list` file found in each directory, in order.
pub fn load_modules(dirs: &[String], lists: &[String], blocklist: &[String], stage: &str) -> usize {
    let block: HashSet<String> = blocklist.iter().map(|n| vg_sys::module::module_name(n)).collect();
    let mut loaded = 0;
    for dir in dirs {
        let p = Path::new(dir);
        for list in lists {
            if !p.join(list).exists() {
                continue;
            }
            match vg_sys::module::load_list_file(p, list, &block) {
                Ok(r) => {
                    report(stage, &format!("{dir}/{list}"), &r);
                    loaded += r.loaded;
                }
                Err(e) => warn!("{stage} modules from {dir}/{list}: {e}"),
            }
        }
    }
    loaded
}

/// Loads the named modules (and their dependencies) from `dir`.
pub fn load_early_modules(dir: &str, names: &[String], blocklist: &[String]) {
    if names.is_empty() || !Path::new(dir).is_dir() {
        return;
    }
    let block: HashSet<String> = blocklist.iter().map(|n| vg_sys::module::module_name(n)).collect();
    let r = vg_sys::module::load_named(Path::new(dir), names, &block);
    report("early", dir, &r);
}

fn mount_readonly(dev: &str, target: &str, fstypes: &[&str]) -> Result<String, String> {
    let mut last = String::from("no filesystem types");
    for fstype in fstypes {
        // ext4 "noload" skips journal replay, so nothing is ever written to
        // the phone's vendor partitions.
        let data = if *fstype == "ext4" { Some("noload") } else { None };
        match fs::mount(dev, target, fstype, MS_RDONLY | MS_NODEV | MS_NOSUID, data) {
            Ok(()) => return Ok(fstype.to_string()),
            Err(e) => last = format!("{fstype}: {e}"),
        }
    }
    Err(last)
}

/// Maps the logical partitions listed in the config from `super` with
/// device-mapper and mounts them read-only.
pub fn mount_super_partitions(cfg: &InitConfig, params: &BootParams) {
    let wanted: Vec<(&str, &str)> = cfg.partitions.logical.iter().filter_map(|s| s.split_once(':')).collect();
    if wanted.is_empty() {
        return;
    }
    let Some((devname, major, minor)) = fs::find_partition("super") else {
        warn!("no 'super' partition found; skipping vendor partitions (fine in QEMU)");
        return;
    };
    let suffix = params.slot_suffix();
    info!("super is /dev/{devname} ({major}:{minor}), active slot suffix {suffix:?}");
    let super_path = format!("/dev/{devname}");
    let meta = match std::fs::File::open(&super_path).and_then(|mut f| vg_lp::read(&mut f, vg_lp::slot_number(&suffix))) {
        Ok(m) => m,
        Err(e) => {
            error!("reading dynamic partition metadata from {super_path}: {e}");
            return;
        }
    };
    info!(
        "super metadata v{}.{}: {} partitions",
        meta.major,
        meta.minor,
        meta.partitions.len()
    );
    for (name, mountpoint) in wanted {
        let full = format!("{name}{suffix}");
        let Some(part) = meta.partition(&full) else {
            warn!("logical partition {full} not found in super");
            continue;
        };
        if part.extents.is_empty() {
            warn!("logical partition {full} is empty");
            continue;
        }
        let res = vg_lp::dm_table(part, major, minor)
            .and_then(|table| vg_lp::dm::create(&full, &table, true))
            .and_then(|(ma, mi)| {
                let node = format!("/dev/block/mapper/{full}");
                fs::mknod_block(&node, ma, mi)?;
                Ok(node)
            });
        match res {
            Ok(node) => match mount_readonly(&node, mountpoint, &["erofs", "ext4", "f2fs"]) {
                Ok(fstype) => info!("mounted {full} ({} MiB, {fstype}) at {mountpoint}", part.size_bytes() >> 20),
                Err(e) => error!("mount {full} at {mountpoint}: {e}"),
            },
            Err(e) => error!("map {full}: {e}"),
        }
    }
}

/// Mounts physical firmware partitions such as `modem` (the modem firmware).
pub fn mount_physical_partitions(cfg: &InitConfig, params: &BootParams) {
    let suffix = params.slot_suffix();
    for spec in &cfg.partitions.physical {
        let mut it = spec.splitn(3, ':');
        let (Some(name), Some(target), Some(types)) = (it.next(), it.next(), it.next()) else {
            warn!("bad physical partition entry {spec:?} (want name:mountpoint:fstype)");
            continue;
        };
        let found = fs::find_partition(&format!("{name}{suffix}")).or_else(|| fs::find_partition(name));
        let Some((devname, _, _)) = found else {
            info!("partition {name} not present");
            continue;
        };
        let types: Vec<&str> = types.split(',').collect();
        match mount_readonly(&format!("/dev/{devname}"), target, &types) {
            Ok(t) => info!("mounted {name} (/dev/{devname}, {t}) at {target}"),
            Err(e) => warn!("mount {name} at {target}: {e}"),
        }
    }
}

/// Builds /lib/firmware as a tree of symlinks into the vendor firmware
/// directories, so the kernel's built-in firmware loader finds files in every
/// place Android's ueventd would look. Earlier directories win.
pub fn link_firmware(search: &[String]) {
    let root = PathBuf::from("/lib/firmware");
    if let Err(e) = std::fs::create_dir_all(&root) {
        warn!("create /lib/firmware: {e}");
        return;
    }
    let mut linked = 0;
    for dir in search {
        let p = Path::new(dir);
        if p.is_dir() {
            linked += merge_links(p, &root);
        }
    }
    info!("firmware: {linked} entries linked into /lib/firmware");
}

fn merge_links(src: &Path, dst: &Path) -> usize {
    let Ok(rd) = std::fs::read_dir(src) else { return 0 };
    let mut n = 0;
    for e in rd.flatten() {
        let from = e.path();
        let to = dst.join(e.file_name());
        match std::fs::symlink_metadata(&to) {
            Err(_) => {
                if std::os::unix::fs::symlink(&from, &to).is_ok() {
                    n += 1;
                }
            }
            Ok(md) if from.is_dir() => {
                // Same directory name in two places: turn the link into a real
                // directory holding links from both.
                if md.file_type().is_symlink() && to.is_dir() {
                    let earlier = std::fs::read_link(&to).unwrap_or_default();
                    let _ = std::fs::remove_file(&to);
                    let _ = std::fs::create_dir(&to);
                    n += merge_links(&earlier, &to);
                }
                if to.is_dir() && !std::fs::symlink_metadata(&to).map(|m| m.file_type().is_symlink()).unwrap_or(true) {
                    n += merge_links(&from, &to);
                }
            }
            Ok(_) => {}
        }
    }
    n
}

/// Expands a trailing "/*" (e.g. system_dlkm keeps its modules in
/// /system_dlkm/lib/modules/<kernel version>/).
fn expand_dirs(dirs: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for d in dirs {
        match d.strip_suffix("/*") {
            Some(parent) => {
                let mut subs: Vec<String> = std::fs::read_dir(parent)
                    .map(|rd| {
                        rd.flatten()
                            .filter(|e| e.path().is_dir())
                            .map(|e| e.path().display().to_string())
                            .collect()
                    })
                    .unwrap_or_default();
                subs.sort();
                out.extend(subs);
            }
            None => out.push(d.clone()),
        }
    }
    out
}

fn stage(name: &str) {
    // Warning level so it also reaches the kernel console.
    warn!("=== stage: {name} ===");
}

/// Runs the whole bring-up sequence. Only called when running as PID 1.
pub fn bring_up(cfg: &InitConfig) {
    let params = BootParams::load();
    set_hostname(&cfg.hostname);
    info!(
        "Vanguard OS init {} starting (slot {:?}, bring-up stage {:?})",
        env!("CARGO_PKG_VERSION"),
        params.slot_suffix(),
        cfg.bringup.stage
    );

    if cfg.usb.serial_console {
        usb::spawn_watcher(cfg.usb.clone());
    }

    let first: Vec<String> = expand_dirs(&cfg.modules.dirs[..1.min(cfg.modules.dirs.len())]);
    let usb_modules = || {
        if let Some(dir) = first.first() {
            stage("USB controller modules");
            load_early_modules(dir, &cfg.modules.early, &cfg.modules.blocklist);
        }
        probe::check("early-modules");
    };
    if cfg.modules.early_first {
        usb_modules();
    }
    stage("first-stage modules");
    load_modules(&first, &cfg.modules.first_stage_lists, &cfg.modules.blocklist, "first-stage");
    probe::check("first-stage");
    if !cfg.modules.early_first {
        usb_modules();
    }
    if cfg.bringup.stage == Stage::Usb {
        stage("done (usb only)");
        let _ = vg_sys::status::set("init", vg_sys::status::State::Up, "stage usb: vendor_boot modules only");
        return;
    }

    stage("partitions");
    mount_super_partitions(cfg, &params);
    mount_physical_partitions(cfg, &params);
    link_firmware(&cfg.firmware.search);
    probe::check("partitions");
    if cfg.bringup.stage == Stage::Partitions {
        stage("done (partitions)");
        let _ = vg_sys::status::set("init", vg_sys::status::State::Up, "stage partitions: no vendor_dlkm modules");
        return;
    }

    stage("second-stage modules");
    let rest = expand_dirs(cfg.modules.dirs.get(1..).unwrap_or(&[]));
    load_modules(&rest, &["modules.load".to_string()], &cfg.modules.blocklist, "second-stage");
    probe::check("second-stage");
    stage("done (full)");
    let _ = vg_sys::status::set("init", vg_sys::status::State::Up, "all stages done");
}

#[cfg(test)]
mod tests {
    #[test]
    fn expands_globs() {
        let d = std::env::temp_dir().join(format!("vg-expand-{}", std::process::id()));
        std::fs::create_dir_all(d.join("6.12.69")).unwrap();
        let dirs = vec![format!("{}/*", d.display()), "/plain".to_string()];
        assert_eq!(
            super::expand_dirs(&dirs),
            vec![format!("{}/6.12.69", d.display()), "/plain".to_string()]
        );
        std::fs::remove_dir_all(&d).unwrap();
    }
}
