//! Writes "newc" cpio archives, the format the kernel unpacks as initramfs.
//! Everything is stored as owned by root with a fixed mtime, in sorted order,
//! so the same tree always produces the same bytes.

use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

pub struct Writer<W: Write> {
    out: W,
    written: u64,
    ino: u32,
}

impl<W: Write> Writer<W> {
    pub fn new(out: W) -> Self {
        Writer { out, written: 0, ino: 1 }
    }

    fn raw(&mut self, b: &[u8]) -> io::Result<()> {
        self.out.write_all(b)?;
        self.written += b.len() as u64;
        Ok(())
    }

    fn align4(&mut self) -> io::Result<()> {
        let pad = (4 - (self.written % 4) as usize) % 4;
        self.raw(&[0u8; 3][..pad])
    }

    /// Adds one entry. `mode` includes the file type bits (S_IFREG etc).
    pub fn entry(&mut self, name: &str, mode: u32, data: &[u8]) -> io::Result<()> {
        let name = name.trim_start_matches('/');
        let name = if name.is_empty() { "." } else { name };
        let fields = [self.ino, mode, 0, 0, 1, 0, data.len() as u32, 0, 0, 0, 0, name.len() as u32 + 1, 0];
        self.ino += 1;
        let mut hdr = String::from("070701");
        for f in fields {
            hdr.push_str(&format!("{f:08x}"));
        }
        self.raw(hdr.as_bytes())?;
        self.raw(name.as_bytes())?;
        self.raw(&[0])?;
        self.align4()?;
        self.raw(data)?;
        self.align4()
    }

    pub fn dir(&mut self, name: &str, perm: u32) -> io::Result<()> {
        self.entry(name, 0o040000 | perm, &[])
    }
    pub fn file(&mut self, name: &str, perm: u32, data: &[u8]) -> io::Result<()> {
        self.entry(name, 0o100000 | perm, data)
    }
    pub fn symlink(&mut self, name: &str, target: &str) -> io::Result<()> {
        self.entry(name, 0o120777, target.as_bytes())
    }

    /// Adds a whole directory tree. Device nodes, sockets and FIFOs are skipped
    /// (devtmpfs provides /dev at boot).
    pub fn tree(&mut self, root: &Path) -> io::Result<()> {
        let mut stack = vec![root.to_path_buf()];
        let mut entries = Vec::new();
        while let Some(dir) = stack.pop() {
            for e in std::fs::read_dir(&dir)? {
                let p = e?.path();
                let md = std::fs::symlink_metadata(&p)?;
                if md.is_dir() {
                    stack.push(p.clone());
                }
                entries.push(p);
            }
        }
        entries.sort();
        for p in entries {
            let rel = p.strip_prefix(root).unwrap().to_string_lossy().to_string();
            let md = std::fs::symlink_metadata(&p)?;
            let perm = md.permissions().mode() & 0o7777;
            let ft = md.file_type();
            if ft.is_dir() {
                self.dir(&rel, perm)?;
            } else if ft.is_symlink() {
                self.symlink(&rel, &std::fs::read_link(&p)?.to_string_lossy())?;
            } else if ft.is_file() {
                self.file(&rel, perm, &std::fs::read(&p)?)?;
            } else {
                eprintln!("cpio: skipping special file {rel} (mode {:o})", md.mode());
            }
        }
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<W> {
        self.entry("TRAILER!!!", 0, &[])?;
        let pad = (512 - (self.written % 512) as usize) % 512;
        self.raw(&vec![0u8; pad])?;
        Ok(self.out)
    }
}

/// Lists entry names in a newc archive (used by tests and `vg-bootimg ls`).
pub fn list(mut b: &[u8]) -> io::Result<Vec<(String, u32, usize)>> {
    let mut out = Vec::new();
    let total = b.len();
    loop {
        if b.len() < 110 || &b[..6] != b"070701" {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "bad cpio header"));
        }
        let field = |i: usize| u32::from_str_radix(std::str::from_utf8(&b[6 + i * 8..14 + i * 8]).unwrap_or("x"), 16);
        let bad = |_| io::Error::new(io::ErrorKind::InvalidData, "bad cpio field");
        let mode = field(1).map_err(bad)?;
        let size = field(6).map_err(bad)? as usize;
        let namesize = field(11).map_err(bad)? as usize;
        let name = String::from_utf8_lossy(&b[110..110 + namesize - 1]).to_string();
        let consumed = total - b.len();
        let data_start = (consumed + 110 + namesize).div_ceil(4) * 4 - consumed;
        let next = (consumed + data_start + size).div_ceil(4) * 4 - consumed;
        if name == "TRAILER!!!" {
            return Ok(out);
        }
        out.push((name, mode, size));
        b = b
            .get(next..)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "cpio truncated"))?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_lists() {
        let mut w = Writer::new(Vec::new());
        w.dir("etc", 0o755).unwrap();
        w.file("/init", 0o755, b"\x7fELF...").unwrap();
        w.symlink("bin/sh", "/bin/busybox").unwrap();
        let bytes = w.finish().unwrap();
        assert_eq!(bytes.len() % 512, 0);
        let l = list(&bytes).unwrap();
        assert_eq!(l.iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), vec!["etc", "init", "bin/sh"]);
        assert_eq!(l[1], ("init".into(), 0o100755, 7));
    }

    #[test]
    fn tree_is_deterministic() {
        let d = std::env::temp_dir().join(format!("vgcpio-{}", std::process::id()));
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        std::fs::write(d.join("a/b/f"), "x").unwrap();
        std::os::unix::fs::symlink("f", d.join("a/b/l")).unwrap();
        let build = || {
            let mut w = Writer::new(Vec::new());
            w.tree(&d).unwrap();
            w.finish().unwrap()
        };
        let one = build();
        assert_eq!(one, build());
        let names: Vec<_> = list(&one).unwrap().into_iter().map(|e| e.0).collect();
        assert_eq!(names, vec!["a", "a/b", "a/b/f", "a/b/l"]);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
