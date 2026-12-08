//! Android Verified Boot (AVB) metadata, read-only.
//!
//! Why it matters for Vanguard: even with an unlocked bootloader, the
//! bootloader reads a partition like `init_boot` by asking AVB how big the
//! image is, and AVB answers with the `image_size` recorded in the hash
//! descriptor in `vbmeta`. An image larger than that can be cut short when
//! loaded, so a bigger Vanguard ramdisk would arrive truncated.

use std::io;

fn bad(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

fn be32(b: &[u8], o: usize) -> io::Result<u32> {
    b.get(o..o + 4)
        .map(|s| u32::from_be_bytes(s.try_into().unwrap()))
        .ok_or_else(|| bad("AVB data truncated"))
}
fn be64(b: &[u8], o: usize) -> io::Result<u64> {
    b.get(o..o + 8)
        .map(|s| u64::from_be_bytes(s.try_into().unwrap()))
        .ok_or_else(|| bad("AVB data truncated"))
}

/// The footer at the very end of a partition image that carries AVB data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Footer {
    pub original_image_size: u64,
    pub vbmeta_offset: u64,
    pub vbmeta_size: u64,
}

pub fn footer(img: &[u8]) -> Option<Footer> {
    if img.len() < 64 {
        return None;
    }
    let f = &img[img.len() - 64..];
    if &f[..4] != b"AVBf" {
        return None;
    }
    Some(Footer {
        original_image_size: be64(f, 12).ok()?,
        vbmeta_offset: be64(f, 20).ok()?,
        vbmeta_size: be64(f, 28).ok()?,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HashDescriptor {
    pub partition: String,
    pub image_size: u64,
    pub algorithm: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VbMeta {
    pub flags: u32,
    pub rollback_index: u64,
    pub hashes: Vec<HashDescriptor>,
    /// Partitions verified through their own vbmeta (chain descriptors).
    pub chained: Vec<String>,
}

impl VbMeta {
    pub fn verification_disabled(&self) -> bool {
        self.flags & 2 != 0
    }
    pub fn hashtree_disabled(&self) -> bool {
        self.flags & 1 != 0
    }
}

/// Parses a vbmeta blob (a vbmeta partition, or the blob a footer points to).
pub fn parse_vbmeta(b: &[u8]) -> io::Result<VbMeta> {
    if b.len() < 256 || &b[..4] != b"AVB0" {
        return Err(bad("not a vbmeta image (missing AVB0 magic)"));
    }
    let auth_size = be64(b, 12)? as usize;
    let aux_start = 256 + auth_size;
    let desc_off = be64(b, 96)? as usize;
    let desc_size = be64(b, 104)? as usize;
    let rollback_index = be64(b, 112)?;
    let flags = be32(b, 120)?;
    let descs = b
        .get(aux_start + desc_off..aux_start + desc_off + desc_size)
        .ok_or_else(|| bad("descriptors out of range"))?;

    let mut hashes = Vec::new();
    let mut chained = Vec::new();
    let mut o = 0;
    while o + 16 <= descs.len() {
        let tag = be64(descs, o)?;
        let len = be64(descs, o + 8)? as usize;
        let body = descs.get(o + 16..o + 16 + len).ok_or_else(|| bad("descriptor out of range"))?;
        match tag {
            // Hash descriptor.
            2 => {
                let image_size = be64(body, 0)?;
                let alg = &body[8..40];
                let algorithm = String::from_utf8_lossy(&alg[..alg.iter().position(|c| *c == 0).unwrap_or(32)]).to_string();
                let name_len = be32(body, 40)? as usize;
                let name_off = 8 + 32 + 4 * 4 + 60;
                let partition = String::from_utf8_lossy(body.get(name_off..name_off + name_len).unwrap_or_default()).to_string();
                hashes.push(HashDescriptor {
                    partition,
                    image_size,
                    algorithm,
                });
            }
            // Chain partition descriptor.
            4 => {
                let name_len = be32(body, 4)? as usize;
                let name_off = 4 + 4 + 4 + 4 + 60;
                chained.push(String::from_utf8_lossy(body.get(name_off..name_off + name_len).unwrap_or_default()).to_string());
            }
            _ => {}
        }
        o += 16 + len;
    }
    Ok(VbMeta {
        flags,
        rollback_index,
        hashes,
        chained,
    })
}

/// Reads vbmeta from either a vbmeta image or a partition image with a footer.
pub fn read(img: &[u8]) -> io::Result<(Option<Footer>, VbMeta)> {
    if let Some(f) = footer(img) {
        let start = f.vbmeta_offset as usize;
        let blob = img
            .get(start..start + f.vbmeta_size as usize)
            .ok_or_else(|| bad("footer points outside the image"))?;
        return Ok((Some(f), parse_vbmeta(blob)?));
    }
    Ok((None, parse_vbmeta(img)?))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Builds an unsigned vbmeta blob with one hash and one chain descriptor.
    pub fn vbmeta(flags: u32) -> Vec<u8> {
        let mut descs = Vec::new();
        let mut hash = Vec::new();
        hash.extend(2_000_000u64.to_be_bytes());
        let mut alg = [0u8; 32];
        alg[..6].copy_from_slice(b"sha256");
        hash.extend(alg);
        hash.extend((b"init_boot".len() as u32).to_be_bytes());
        hash.extend(32u32.to_be_bytes());
        hash.extend(32u32.to_be_bytes());
        hash.extend(0u32.to_be_bytes());
        hash.extend([0u8; 60]);
        hash.extend(b"init_boot");
        hash.extend([0u8; 64]);
        while hash.len() % 8 != 0 {
            hash.push(0);
        }
        descs.extend(2u64.to_be_bytes());
        descs.extend((hash.len() as u64).to_be_bytes());
        descs.extend(&hash);
        let mut chain = Vec::new();
        chain.extend(2u32.to_be_bytes());
        chain.extend((b"vbmeta_system".len() as u32).to_be_bytes());
        chain.extend(0u32.to_be_bytes());
        chain.extend(0u32.to_be_bytes());
        chain.extend([0u8; 60]);
        chain.extend(b"vbmeta_system");
        while chain.len() % 8 != 0 {
            chain.push(0);
        }
        descs.extend(4u64.to_be_bytes());
        descs.extend((chain.len() as u64).to_be_bytes());
        descs.extend(&chain);

        let mut h = vec![0u8; 256];
        h[..4].copy_from_slice(b"AVB0");
        h[20..28].copy_from_slice(&(descs.len() as u64).to_be_bytes()); // aux size
        h[96..104].copy_from_slice(&0u64.to_be_bytes());
        h[104..112].copy_from_slice(&(descs.len() as u64).to_be_bytes());
        h[112..120].copy_from_slice(&7u64.to_be_bytes());
        h[120..124].copy_from_slice(&flags.to_be_bytes());
        h.extend(descs);
        h
    }

    #[test]
    fn reads_vbmeta_image() {
        let (f, m) = read(&vbmeta(0)).unwrap();
        assert!(f.is_none());
        assert_eq!(m.rollback_index, 7);
        assert_eq!(
            m.hashes,
            vec![HashDescriptor {
                partition: "init_boot".into(),
                image_size: 2_000_000,
                algorithm: "sha256".into()
            }]
        );
        assert_eq!(m.chained, vec!["vbmeta_system"]);
        assert!(!m.verification_disabled());
        assert!(read(&vbmeta(3)).unwrap().1.verification_disabled());
    }

    #[test]
    fn reads_footer() {
        let blob = vbmeta(0);
        let mut img = vec![0u8; 8192];
        img.extend(&blob);
        img.resize(16384, 0);
        let n = img.len();
        let f = &mut img[n - 64..];
        f[..4].copy_from_slice(b"AVBf");
        f[12..20].copy_from_slice(&5000u64.to_be_bytes());
        f[20..28].copy_from_slice(&8192u64.to_be_bytes());
        f[28..36].copy_from_slice(&(blob.len() as u64).to_be_bytes());
        let (f, m) = read(&img).unwrap();
        assert_eq!(f.unwrap().original_image_size, 5000);
        assert_eq!(m.hashes[0].partition, "init_boot");
    }
}
