//! Android dynamic partitions ("super").
//!
//! The phone's `vendor`, `vendor_dlkm`, `odm` and `system` partitions are not
//! real GPT partitions: they live inside one big `super` partition, described
//! by "liblp" metadata. Android's first-stage init reads that metadata and
//! creates a device-mapper `linear` device for each one. Vanguard has to do
//! the same to reach the vendor kernel modules and firmware. This crate parses
//! the metadata (format 10.x, as written by AOSP liblp) and creates the
//! mappings. Nothing here ever writes to the `super` partition.

pub mod dm;

use std::io::{self, Read, Seek, SeekFrom};

pub const SECTOR: u64 = 512;
pub const RESERVED_BYTES: u64 = 4096;
pub const GEOMETRY_SIZE: u64 = 4096;
pub const GEOMETRY_MAGIC: u32 = 0x616c_4467;
pub const HEADER_MAGIC: u32 = 0x414c_5030;
pub const MAJOR_VERSION: u16 = 10;
pub const TARGET_LINEAR: u32 = 0;
pub const TARGET_ZERO: u32 = 1;
pub const PARTITION_ATTR_READONLY: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Geometry {
    pub metadata_max_size: u32,
    pub metadata_slot_count: u32,
    pub logical_block_size: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extent {
    pub num_sectors: u64,
    pub target_type: u32,
    /// Physical start sector on the block device (for linear extents).
    pub target_data: u64,
    pub target_source: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Partition {
    pub name: String,
    pub attributes: u32,
    pub extents: Vec<Extent>,
}

impl Partition {
    pub fn size_bytes(&self) -> u64 {
        self.extents.iter().map(|e| e.num_sectors * SECTOR).sum()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Metadata {
    pub geometry: Geometry,
    pub major: u16,
    pub minor: u16,
    pub partitions: Vec<Partition>,
    pub block_devices: Vec<String>,
}

impl Metadata {
    pub fn partition(&self, name: &str) -> Option<&Partition> {
        self.partitions.iter().find(|p| p.name == name)
    }
}

fn bad(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

struct Cursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Cursor { buf, pos: 0 }
    }
    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|e| *e <= self.buf.len())
            .ok_or_else(|| bad("metadata truncated"))?;
        let s = &self.buf[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn u16(&mut self) -> io::Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn name(&mut self) -> io::Result<String> {
        let raw = self.take(36)?;
        let end = raw.iter().position(|b| *b == 0).unwrap_or(raw.len());
        String::from_utf8(raw[..end].to_vec()).map_err(|_| bad("partition name is not UTF-8"))
    }
}

/// Parses the geometry block (4096 bytes at offset 4096 of `super`).
pub fn parse_geometry(buf: &[u8]) -> io::Result<Geometry> {
    let mut c = Cursor::new(buf);
    if c.u32()? != GEOMETRY_MAGIC {
        return Err(bad("bad geometry magic (is this the super partition?)"));
    }
    let struct_size = c.u32()?;
    if struct_size < 52 {
        return Err(bad("geometry struct too small"));
    }
    c.take(32)?; // sha256 checksum
    let g = Geometry {
        metadata_max_size: c.u32()?,
        metadata_slot_count: c.u32()?,
        logical_block_size: c.u32()?,
    };
    if g.metadata_slot_count == 0 || g.metadata_max_size == 0 || !g.metadata_max_size.is_multiple_of(512) {
        return Err(bad("implausible geometry"));
    }
    Ok(g)
}

#[derive(Clone, Copy)]
struct Table {
    offset: u32,
    num: u32,
    entry_size: u32,
}

/// Parses one metadata slot (header + tables).
pub fn parse_metadata(geometry: Geometry, buf: &[u8]) -> io::Result<Metadata> {
    let mut c = Cursor::new(buf);
    if c.u32()? != HEADER_MAGIC {
        return Err(bad("bad metadata header magic"));
    }
    let major = c.u16()?;
    let minor = c.u16()?;
    if major != MAJOR_VERSION {
        return Err(bad(format!("unsupported metadata version {major}.{minor}")));
    }
    let header_size = c.u32()? as usize;
    c.take(32)?; // header checksum
    let tables_size = c.u32()? as usize;
    c.take(32)?; // tables checksum
    let mut table = || -> io::Result<Table> {
        Ok(Table {
            offset: c.u32()?,
            num: c.u32()?,
            entry_size: c.u32()?,
        })
    };
    let partitions_t = table()?;
    let extents_t = table()?;
    let _groups_t = table()?;
    let devices_t = table()?;

    let tables = buf
        .get(header_size..header_size + tables_size)
        .ok_or_else(|| bad("tables out of range"))?;
    let entries = |t: Table, min: u32| -> io::Result<Vec<&[u8]>> {
        if t.num > 0 && t.entry_size < min {
            return Err(bad("table entry too small"));
        }
        (0..t.num)
            .map(|i| {
                let start = t.offset as usize + i as usize * t.entry_size as usize;
                tables
                    .get(start..start + t.entry_size as usize)
                    .ok_or_else(|| bad("table entry out of range"))
            })
            .collect()
    };

    let mut extents = Vec::new();
    for e in entries(extents_t, 24)? {
        let mut c = Cursor::new(e);
        extents.push(Extent {
            num_sectors: c.u64()?,
            target_type: c.u32()?,
            target_data: c.u64()?,
            target_source: c.u32()?,
        });
    }

    let mut partitions = Vec::new();
    for p in entries(partitions_t, 52)? {
        let mut c = Cursor::new(p);
        let name = c.name()?;
        let attributes = c.u32()?;
        let first = c.u32()? as usize;
        let num = c.u32()? as usize;
        let ex = extents
            .get(first..first + num)
            .ok_or_else(|| bad(format!("{name}: extent index out of range")))?;
        partitions.push(Partition {
            name,
            attributes,
            extents: ex.to_vec(),
        });
    }

    let mut block_devices = Vec::new();
    for d in entries(devices_t, 64)? {
        let mut c = Cursor::new(d);
        c.take(8 + 4 + 4 + 8)?;
        block_devices.push(c.name()?);
    }

    Ok(Metadata {
        geometry,
        major,
        minor,
        partitions,
        block_devices,
    })
}

/// Maps an A/B slot suffix to a metadata slot number, as liblp does.
pub fn slot_number(suffix: &str) -> u32 {
    match suffix {
        "_b" => 1,
        _ => 0,
    }
}

/// Reads the metadata for `slot` from a super partition (or image file).
/// Tries the primary copy, then the backup copy.
pub fn read<R: Read + Seek>(dev: &mut R, slot: u32) -> io::Result<Metadata> {
    let mut gbuf = vec![0u8; GEOMETRY_SIZE as usize];
    let mut geometry = None;
    for off in [RESERVED_BYTES, RESERVED_BYTES + GEOMETRY_SIZE] {
        dev.seek(SeekFrom::Start(off))?;
        dev.read_exact(&mut gbuf)?;
        if let Ok(g) = parse_geometry(&gbuf) {
            geometry = Some(g);
            break;
        }
    }
    let g = geometry.ok_or_else(|| bad("no valid geometry found"))?;
    if slot >= g.metadata_slot_count {
        return Err(bad(format!("slot {slot} not present (super has {})", g.metadata_slot_count)));
    }
    let primary = RESERVED_BYTES + 2 * GEOMETRY_SIZE + slot as u64 * g.metadata_max_size as u64;
    let backup = RESERVED_BYTES
        + 2 * GEOMETRY_SIZE
        + g.metadata_slot_count as u64 * g.metadata_max_size as u64
        + slot as u64 * g.metadata_max_size as u64;
    let mut mbuf = vec![0u8; g.metadata_max_size as usize];
    let mut last = bad("unreachable");
    for off in [primary, backup] {
        dev.seek(SeekFrom::Start(off))?;
        dev.read_exact(&mut mbuf)?;
        match parse_metadata(g.clone(), &mbuf) {
            Ok(m) => return Ok(m),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Builds a device-mapper table ("start length target params" rows) for a
/// partition on block device `major:minor`.
pub fn dm_table(p: &Partition, major: u32, minor: u32) -> io::Result<Vec<dm::Target>> {
    let mut start = 0;
    let mut out = Vec::new();
    for e in &p.extents {
        let target = match e.target_type {
            TARGET_LINEAR => {
                if e.target_source != 0 {
                    return Err(bad(format!("{}: extents on a second block device are not supported yet", p.name)));
                }
                dm::Target {
                    start,
                    length: e.num_sectors,
                    kind: "linear".into(),
                    params: format!("{major}:{minor} {}", e.target_data),
                }
            }
            TARGET_ZERO => dm::Target {
                start,
                length: e.num_sectors,
                kind: "zero".into(),
                params: String::new(),
            },
            t => return Err(bad(format!("{}: unknown extent type {t}", p.name))),
        };
        start += e.num_sectors;
        out.push(target);
    }
    Ok(out)
}

#[cfg(test)]
pub mod testimage {
    //! Builds a tiny synthetic super image in liblp's on-disk format.

    use super::*;

    fn name36(s: &str) -> [u8; 36] {
        let mut b = [0u8; 36];
        b[..s.len()].copy_from_slice(s.as_bytes());
        b
    }

    pub fn build(parts: &[(&str, &[(u64, u64)])]) -> Vec<u8> {
        let max = 65536u32;
        let slots = 2u32;
        let mut img = vec![0u8; (RESERVED_BYTES + 2 * GEOMETRY_SIZE) as usize + (2 * slots * max) as usize];
        let mut geo = Vec::new();
        geo.extend(GEOMETRY_MAGIC.to_le_bytes());
        geo.extend(52u32.to_le_bytes());
        geo.extend([0u8; 32]);
        geo.extend(max.to_le_bytes());
        geo.extend(slots.to_le_bytes());
        geo.extend(4096u32.to_le_bytes());
        // Corrupt primary geometry to prove the backup is used.
        img[8192..8192 + geo.len()].copy_from_slice(&geo);

        let mut ptab = Vec::new();
        let mut etab = Vec::new();
        let mut next_extent = 0u32;
        for (name, extents) in parts {
            ptab.extend(name36(name));
            ptab.extend(PARTITION_ATTR_READONLY.to_le_bytes());
            ptab.extend(next_extent.to_le_bytes());
            ptab.extend((extents.len() as u32).to_le_bytes());
            ptab.extend(0u32.to_le_bytes());
            for (sectors, phys) in *extents {
                etab.extend(sectors.to_le_bytes());
                etab.extend(TARGET_LINEAR.to_le_bytes());
                etab.extend(phys.to_le_bytes());
                etab.extend(0u32.to_le_bytes());
                next_extent += 1;
            }
        }
        let gtab = {
            let mut g = name36("default").to_vec();
            g.extend([0u8; 12]);
            g
        };
        let mut dtab = Vec::new();
        dtab.extend(2048u64.to_le_bytes());
        dtab.extend(0u32.to_le_bytes());
        dtab.extend(0u32.to_le_bytes());
        dtab.extend((1u64 << 30).to_le_bytes());
        dtab.extend(name36("super"));
        dtab.extend(0u32.to_le_bytes());

        let header_size = 128u32;
        let mut tables = Vec::new();
        let poff = 0u32;
        tables.extend(&ptab);
        let eoff = tables.len() as u32;
        tables.extend(&etab);
        let goff = tables.len() as u32;
        tables.extend(&gtab);
        let doff = tables.len() as u32;
        tables.extend(&dtab);

        let mut h = Vec::new();
        h.extend(HEADER_MAGIC.to_le_bytes());
        h.extend(MAJOR_VERSION.to_le_bytes());
        h.extend(0u16.to_le_bytes());
        h.extend(header_size.to_le_bytes());
        h.extend([0u8; 32]);
        h.extend((tables.len() as u32).to_le_bytes());
        h.extend([0u8; 32]);
        for (off, n, sz) in [
            (poff, parts.len() as u32, 52u32),
            (eoff, next_extent, 24),
            (goff, 1, 48),
            (doff, 1, 64),
        ] {
            h.extend(off.to_le_bytes());
            h.extend(n.to_le_bytes());
            h.extend(sz.to_le_bytes());
        }
        h.resize(header_size as usize, 0);
        h.extend(&tables);
        // Slot 1 ("_b") primary copy.
        let at = (RESERVED_BYTES + 2 * GEOMETRY_SIZE) as usize + max as usize;
        img[at..at + h.len()].copy_from_slice(&h);
        img
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_synthetic_super() {
        let img = testimage::build(&[("vendor_b", &[(100, 4096), (50, 9000)]), ("vendor_dlkm_b", &[(8, 20000)])]);
        let m = read(&mut std::io::Cursor::new(&img), slot_number("_b")).unwrap();
        assert_eq!(m.geometry.metadata_slot_count, 2);
        assert_eq!(m.block_devices, vec!["super"]);
        let v = m.partition("vendor_b").unwrap();
        assert_eq!(v.size_bytes(), 150 * 512);
        let t = dm_table(v, 259, 17).unwrap();
        assert_eq!(t.len(), 2);
        assert_eq!((t[1].start, t[1].length, t[1].params.as_str()), (100, 50, "259:17 9000"));
        assert!(m.partition("vendor_dlkm_b").is_some());
    }

    #[test]
    fn empty_slot_is_an_error() {
        let img = testimage::build(&[("vendor_b", &[(1, 1)])]);
        assert!(read(&mut std::io::Cursor::new(&img), 0).is_err());
    }

    #[test]
    fn rejects_garbage() {
        let img = vec![0u8; 200_000];
        assert!(read(&mut std::io::Cursor::new(&img), 0).is_err());
    }
}
