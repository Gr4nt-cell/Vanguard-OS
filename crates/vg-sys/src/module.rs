//! Kernel module loading the way Android's first-stage init does it: modules
//! are listed, already in dependency order, in a `modules.load` file next to
//! the `.ko` files, and `modules.blocklist` names modules to skip.

use crate::cstr;
use std::collections::HashSet;
use std::io;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};

/// Outcome of loading one `modules.load` list.
#[derive(Debug, Default)]
pub struct LoadReport {
    pub loaded: usize,
    pub already: usize,
    pub skipped: usize,
    pub failed: Vec<(String, String)>,
}

/// Loads one module file with `finit_module(2)`. Returns Ok(false) if it was already loaded.
pub fn load_module(path: &Path, params: &str) -> io::Result<bool> {
    let file = std::fs::File::open(path)?;
    let params = cstr(params)?;
    let mut flags = 0;
    if path.extension().is_some_and(|e| e == "zst" || e == "xz" || e == "gz") {
        flags |= 4; // MODULE_INIT_COMPRESSED_FILE
    }
    let ret = unsafe { libc::syscall(libc::SYS_finit_module, file.as_raw_fd(), params.as_ptr(), flags) };
    if ret == 0 {
        return Ok(true);
    }
    let err = io::Error::last_os_error();
    if err.raw_os_error() == Some(libc::EEXIST) {
        Ok(false)
    } else {
        Err(err)
    }
}

/// Module name as the kernel sees it: file stem with '-' folded to '_'.
pub fn module_name(file: &str) -> String {
    let base = file.rsplit('/').next().unwrap_or(file);
    let stem = base.split(".ko").next().unwrap_or(base);
    stem.replace('-', "_")
}

/// Parses a `modules.blocklist` file ("blocklist <name>" per line).
pub fn parse_blocklist(text: &str) -> HashSet<String> {
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("blocklist"))
        .map(|n| module_name(n.trim()))
        .collect()
}

/// Parses a `modules.load` file into module paths relative to its directory.
pub fn parse_load_list(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(String::from)
        .collect()
}

/// Loads every module named in `<dir>/modules.load`, in order. Failures are
/// collected rather than fatal: on a phone a few modules always fail without
/// Android's userspace, and the rest must still load.
pub fn load_list(dir: &Path, extra_blocklist: &HashSet<String>) -> io::Result<LoadReport> {
    let list = std::fs::read_to_string(dir.join("modules.load"))?;
    let mut block = std::fs::read_to_string(dir.join("modules.blocklist"))
        .map(|t| parse_blocklist(&t))
        .unwrap_or_default();
    block.extend(extra_blocklist.iter().cloned());

    let mut report = LoadReport::default();
    for entry in parse_load_list(&list) {
        if block.contains(&module_name(&entry)) {
            report.skipped += 1;
            continue;
        }
        let path: PathBuf = if entry.starts_with('/') {
            entry.clone().into()
        } else {
            dir.join(&entry)
        };
        // modules.load may name "foo.ko" while the file sits in a sub-directory.
        let path = if path.exists() {
            path
        } else {
            dir.join(Path::new(&entry).file_name().unwrap_or_default())
        };
        match load_module(&path, "") {
            Ok(true) => report.loaded += 1,
            Ok(false) => report.already += 1,
            Err(e) => report.failed.push((entry, e.to_string())),
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(module_name("kernel/drivers/foo-bar.ko"), "foo_bar");
        assert_eq!(module_name("virtio_gpu.ko.zst"), "virtio_gpu");
    }

    #[test]
    fn lists() {
        let bl = parse_blocklist("blocklist qca-cld3.ko\n# x\nblocklist  msm_drm\n");
        assert!(bl.contains("qca_cld3") && bl.contains("msm_drm"));
        assert_eq!(parse_load_list("a.ko\n\n# c\nb/c.ko\n"), vec!["a.ko", "b/c.ko"]);
    }
}
