//! Android boot image and initramfs helpers.
//!
//! The Xiaomi 17 Pro Max launched with Android 16 on a GKI kernel, so its
//! `boot` partition uses boot image header v4: a 4096-byte header page,
//! then the kernel, then (optionally) a ramdisk. The bootloader loads the
//! vendor ramdisk from `vendor_boot` first and our ramdisk after it, so files
//! in our ramdisk (including `/init`) win.

pub mod avb;
pub mod cpio;

use std::io;

pub const BOOT_MAGIC: &[u8; 8] = b"ANDROID!";
pub const PAGE: usize = 4096;
const CMDLINE_LEN: usize = 1536;
const V3_HEADER: usize = 1580;
const V4_HEADER: usize = 1584;

fn bad(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BootImage {
    pub header_version: u32,
    /// Android version and security patch level, packed as in mkbootimg.
    pub os_version: u32,
    pub cmdline: String,
    pub kernel: Vec<u8>,
    pub ramdisk: Vec<u8>,
    pub signature: Vec<u8>,
}

fn pad(n: usize) -> usize {
    n.div_ceil(PAGE) * PAGE
}

fn u32_at(b: &[u8], off: usize) -> io::Result<u32> {
    b.get(off..off + 4)
        .map(|s| u32::from_le_bytes(s.try_into().unwrap()))
        .ok_or_else(|| bad("image truncated"))
}

impl BootImage {
    /// Parses a v3 or v4 boot image.
    pub fn parse(img: &[u8]) -> io::Result<Self> {
        if img.len() < PAGE || &img[..8] != BOOT_MAGIC {
            return Err(bad("not an Android boot image (missing ANDROID! magic)"));
        }
        let kernel_size = u32_at(img, 8)? as usize;
        let ramdisk_size = u32_at(img, 12)? as usize;
        let os_version = u32_at(img, 16)?;
        let header_version = u32_at(img, 40)?;
        if !(3..=4).contains(&header_version) {
            return Err(bad(format!(
                "boot image header v{header_version} is not supported (expected v3 or v4)"
            )));
        }
        let cmd = &img[44..44 + CMDLINE_LEN];
        let cmdline = String::from_utf8_lossy(&cmd[..cmd.iter().position(|b| *b == 0).unwrap_or(CMDLINE_LEN)]).to_string();
        let signature_size = if header_version == 4 {
            u32_at(img, 44 + CMDLINE_LEN)? as usize
        } else {
            0
        };

        let k_off = PAGE;
        let r_off = k_off + pad(kernel_size);
        let s_off = r_off + pad(ramdisk_size);
        let slice = |o: usize, n: usize| img.get(o..o + n).map(<[u8]>::to_vec).ok_or_else(|| bad("image truncated"));
        Ok(BootImage {
            header_version,
            os_version,
            cmdline,
            kernel: slice(k_off, kernel_size)?,
            ramdisk: slice(r_off, ramdisk_size)?,
            signature: if signature_size > 0 {
                slice(s_off, signature_size).unwrap_or_default()
            } else {
                Vec::new()
            },
        })
    }

    /// Serialises as a v4 image (or v3 if `header_version` is 3). The old
    /// signature is dropped: it would not match the new contents, and an
    /// unlocked bootloader boots unsigned images.
    pub fn to_bytes(&self) -> io::Result<Vec<u8>> {
        if self.cmdline.len() >= CMDLINE_LEN {
            return Err(bad("kernel command line too long"));
        }
        let v4 = self.header_version >= 4;
        let mut h = Vec::with_capacity(PAGE);
        h.extend_from_slice(BOOT_MAGIC);
        h.extend((self.kernel.len() as u32).to_le_bytes());
        h.extend((self.ramdisk.len() as u32).to_le_bytes());
        h.extend(self.os_version.to_le_bytes());
        h.extend((if v4 { V4_HEADER } else { V3_HEADER } as u32).to_le_bytes());
        h.extend([0u8; 16]);
        h.extend((if v4 { 4u32 } else { 3 }).to_le_bytes());
        let mut cmd = self.cmdline.as_bytes().to_vec();
        cmd.resize(CMDLINE_LEN, 0);
        h.extend(cmd);
        if v4 {
            h.extend(0u32.to_le_bytes());
        }
        h.resize(PAGE, 0);
        let mut out = h;
        for part in [&self.kernel, &self.ramdisk] {
            out.extend_from_slice(part);
            out.resize(pad(out.len()), 0);
        }
        Ok(out)
    }

    /// Human-readable Android version / patch level from `os_version`.
    pub fn os_version_string(&self) -> String {
        let v = self.os_version >> 11;
        let lvl = self.os_version & 0x7ff;
        let (a, b, c) = ((v >> 14) & 0x7f, (v >> 7) & 0x7f, v & 0x7f);
        let (y, m) = ((lvl >> 4) + 2000, lvl & 0xf);
        format!("Android {a}.{b}.{c}, patch {y}-{m:02}")
    }
}

/// The parts of a `vendor_boot` image (header v3/v4) that matter for
/// bring-up: the vendor ramdisk (first-stage kernel modules) and its cmdline.
#[derive(Debug, Clone)]
pub struct VendorBoot {
    pub header_version: u32,
    pub page_size: u32,
    pub cmdline: String,
    pub name: String,
    pub ramdisk: Vec<u8>,
    pub dtb_size: u32,
    pub fragments: u32,
}

impl VendorBoot {
    pub fn parse(img: &[u8]) -> io::Result<Self> {
        if img.len() < 2128 || &img[..8] != b"VNDRBOOT" {
            return Err(bad("not a vendor_boot image (missing VNDRBOOT magic)"));
        }
        let header_version = u32_at(img, 8)?;
        let page_size = u32_at(img, 12)? as usize;
        let ramdisk_size = u32_at(img, 24)? as usize;
        let cmd = &img[28..28 + 2048];
        let cmdline = String::from_utf8_lossy(&cmd[..cmd.iter().position(|b| *b == 0).unwrap_or(2048)]).to_string();
        let name_raw = &img[2080..2096];
        let name = String::from_utf8_lossy(&name_raw[..name_raw.iter().position(|b| *b == 0).unwrap_or(16)]).to_string();
        let header_size = u32_at(img, 2096)? as usize;
        let dtb_size = u32_at(img, 2100)?;
        let fragments = if header_version >= 4 { u32_at(img, 2116)? } else { 1 };
        if page_size == 0 || !(3..=4).contains(&header_version) {
            return Err(bad(format!("unsupported vendor_boot header v{header_version}")));
        }
        let start = header_size.div_ceil(page_size) * page_size;
        let ramdisk = img
            .get(start..start + ramdisk_size)
            .ok_or_else(|| bad("vendor_boot truncated"))?
            .to_vec();
        Ok(VendorBoot {
            header_version,
            page_size: page_size as u32,
            cmdline,
            name,
            ramdisk,
            dtb_size,
            fragments,
        })
    }
}

/// Detects the compression of a ramdisk or kernel blob by its magic bytes.
pub fn compression(b: &[u8]) -> &'static str {
    match b {
        [0x1f, 0x8b, ..] => "gzip",
        [0x02, 0x21, 0x4c, 0x18, ..] => "lz4-legacy",
        [0x04, 0x22, 0x4d, 0x18, ..] => "lz4",
        [0x28, 0xb5, 0x2f, 0xfd, ..] => "zstd",
        [b'0', b'7', b'0', b'7', b'0', b'1', ..] => "cpio (uncompressed)",
        _ if b.len() > 0x3c && &b[0x38..0x3c] == b"ARM\x64" => "arm64 Image (uncompressed)",
        [] => "empty",
        _ => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_v4() {
        let img = BootImage {
            header_version: 4,
            os_version: (16 << 25) | ((2026 - 2000) << 4 | 10),
            cmdline: "console=ttyMSM0".into(),
            kernel: vec![7u8; 5000],
            ramdisk: b"070701rest".to_vec(),
            signature: vec![],
        };
        let bytes = img.to_bytes().unwrap();
        assert_eq!(bytes.len(), PAGE * 4);
        assert_eq!(BootImage::parse(&bytes).unwrap(), img);
        assert_eq!(img.os_version_string(), "Android 16.0.0, patch 2026-10");
    }

    #[test]
    fn rejects_non_boot_images() {
        assert!(BootImage::parse(&[0u8; 8192]).is_err());
        let mut v2 = vec![0u8; 8192];
        v2[..8].copy_from_slice(BOOT_MAGIC);
        v2[40] = 2;
        assert!(BootImage::parse(&v2).is_err());
    }

    #[test]
    fn parses_vendor_boot() {
        let mut img = vec![0u8; 4096 * 3];
        img[..8].copy_from_slice(b"VNDRBOOT");
        img[8..12].copy_from_slice(&4u32.to_le_bytes());
        img[12..16].copy_from_slice(&4096u32.to_le_bytes());
        img[24..28].copy_from_slice(&6u32.to_le_bytes());
        img[28..34].copy_from_slice(b"quiet ");
        img[2080..2084].copy_from_slice(b"sm88");
        img[2096..2100].copy_from_slice(&2128u32.to_le_bytes());
        img[2116..2120].copy_from_slice(&2u32.to_le_bytes());
        img[4096..4102].copy_from_slice(b"070701");
        let v = VendorBoot::parse(&img).unwrap();
        assert_eq!(
            (v.header_version, v.fragments, v.name.as_str(), v.cmdline.as_str()),
            (4, 2, "sm88", "quiet ")
        );
        assert_eq!(v.ramdisk, b"070701");
        assert!(VendorBoot::parse(&[0u8; 4096]).is_err());
    }

    #[test]
    fn detects_compression() {
        assert_eq!(compression(&[0x1f, 0x8b, 8]), "gzip");
        assert_eq!(compression(b"070701"), "cpio (uncompressed)");
    }
}
