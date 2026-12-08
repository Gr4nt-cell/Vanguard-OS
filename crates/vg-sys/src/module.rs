//! Kernel module loading the way Android's first-stage init does it: modules
//! are listed, already in dependency order, in a `modules.load` file next to
//! the `.ko` files, and `modules.blocklist` names modules to skip.

use crate::cstr;
use std::collections::{HashMap, HashSet};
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

fn blocklist_for(dir: &Path, extra: &HashSet<String>) -> HashSet<String> {
    let mut block = std::fs::read_to_string(dir.join("modules.blocklist"))
        .map(|t| parse_blocklist(&t))
        .unwrap_or_default();
    block.extend(extra.iter().cloned());
    block
}

/// Resolves a list entry or modules.dep path to a file in `dir`.
fn resolve(dir: &Path, entry: &str) -> PathBuf {
    let path: PathBuf = if entry.starts_with('/') { entry.into() } else { dir.join(entry) };
    // Lists may name "foo.ko" while the file sits elsewhere in the directory.
    if path.exists() {
        path
    } else {
        dir.join(Path::new(entry).file_name().unwrap_or_default())
    }
}

fn load_entries(dir: &Path, entries: &[String], block: &HashSet<String>, report: &mut LoadReport) {
    for entry in entries {
        if block.contains(&module_name(entry)) {
            report.skipped += 1;
            continue;
        }
        match load_module(&resolve(dir, entry), "") {
            Ok(true) => report.loaded += 1,
            Ok(false) => report.already += 1,
            Err(e) => report.failed.push((entry.clone(), e.to_string())),
        }
    }
}

/// Loads every module named in `<dir>/<list>` (e.g. `modules.load` or
/// `modules.load.recovery`), in order. Failures are collected rather than
/// fatal: on a phone a few modules always fail without Android's
/// userspace, and the rest must still load.
pub fn load_list_file(dir: &Path, list: &str, extra_blocklist: &HashSet<String>) -> io::Result<LoadReport> {
    let text = std::fs::read_to_string(dir.join(list))?;
    let mut report = LoadReport::default();
    load_entries(dir, &parse_load_list(&text), &blocklist_for(dir, extra_blocklist), &mut report);
    Ok(report)
}

/// Loads `<dir>/modules.load`.
pub fn load_list(dir: &Path, extra_blocklist: &HashSet<String>) -> io::Result<LoadReport> {
    load_list_file(dir, "modules.load", extra_blocklist)
}

/// Parses `modules.dep` ("path.ko: dep1.ko dep2.ko") into module name ->
/// (path, dependency paths).
pub fn parse_dep(text: &str) -> HashMap<String, (String, Vec<String>)> {
    let mut out = HashMap::new();
    for line in text.lines() {
        if let Some((m, deps)) = line.split_once(':') {
            let m = m.trim();
            if m.is_empty() {
                continue;
            }
            out.insert(module_name(m), (m.to_string(), deps.split_whitespace().map(String::from).collect()));
        }
    }
    out
}

/// Orders `names` and everything they depend on (per modules.dep) so each
/// module comes after its dependencies. Unknown names are returned as-is
/// ("<name>.ko") so loading reports them as missing.
pub fn with_dependencies(dep: &HashMap<String, (String, Vec<String>)>, names: &[String]) -> Vec<String> {
    fn visit(n: &str, dep: &HashMap<String, (String, Vec<String>)>, seen: &mut HashSet<String>, out: &mut Vec<String>) {
        let key = module_name(n);
        if !seen.insert(key.clone()) {
            return;
        }
        match dep.get(&key) {
            Some((path, deps)) => {
                for d in deps {
                    visit(d, dep, seen, out);
                }
                out.push(path.clone());
            }
            None => out.push(format!("{key}.ko")),
        }
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for n in names {
        visit(n, dep, &mut seen, &mut out);
    }
    out
}

/// Loads specific modules by name from `dir`, with their modules.dep
/// dependencies first. Used to bring up USB before the full lists.
pub fn load_named(dir: &Path, names: &[String], extra_blocklist: &HashSet<String>) -> LoadReport {
    let mut dep = std::fs::read_to_string(dir.join("modules.dep"))
        .map(|t| parse_dep(&t))
        .unwrap_or_default();
    // Modules missing from modules.dep: find the file by module name, since
    // file names use '-' where module names use '_'.
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let file = e.file_name().to_string_lossy().to_string();
            if file.contains(".ko") {
                dep.entry(module_name(&file)).or_insert_with(|| (file.clone(), Vec::new()));
            }
        }
    }
    let mut report = LoadReport::default();
    load_entries(
        dir,
        &with_dependencies(&dep, names),
        &blocklist_for(dir, extra_blocklist),
        &mut report,
    );
    report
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
    fn dependency_order() {
        let dep = parse_dep(
            "/lib/modules/dwc3-msm.ko: /lib/modules/repeater.ko /lib/modules/phy-generic.ko\n/lib/modules/repeater.ko: /lib/modules/phy-generic.ko\n/lib/modules/phy-generic.ko:\n",
        );
        let order = with_dependencies(&dep, &["dwc3_msm".to_string(), "phy_generic".to_string(), "ghost".to_string()]);
        assert_eq!(
            order,
            vec![
                "/lib/modules/phy-generic.ko",
                "/lib/modules/repeater.ko",
                "/lib/modules/dwc3-msm.ko",
                "ghost.ko"
            ]
        );
    }

    #[test]
    fn named_modules_found_without_modules_dep() {
        let d = std::env::temp_dir().join(format!("vg-mod-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("phy-msm-snps-eusb2.ko"), b"not a module").unwrap();
        let r = load_named(&d, &["phy_msm_snps_eusb2".to_string()], &HashSet::new());
        // Found (so the kernel was asked and refused it), not "No such file".
        assert_eq!(r.failed.len(), 1);
        assert_eq!(r.failed[0].0, "phy-msm-snps-eusb2.ko");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn lists() {
        let bl = parse_blocklist("blocklist qca-cld3.ko\n# x\nblocklist  msm_drm\n");
        assert!(bl.contains("qca_cld3") && bl.contains("msm_drm"));
        assert_eq!(parse_load_list("a.ko\n\n# c\nb/c.ko\n"), vec!["a.ko", "b/c.ko"]);
    }
}
