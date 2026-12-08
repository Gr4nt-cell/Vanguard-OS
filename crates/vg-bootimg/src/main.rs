//! `vg-bootimg`: inspect and build the boot images Vanguard is flashed or
//! `fastboot boot`ed with.
//!
//!   vg-bootimg info <boot.img | vendor_boot.img>
//!   vg-bootimg vendor-ramdisk <vendor_boot.img> <out>
//!   vg-bootimg avb-info <vbmeta.img | partition.img>
//!   vg-bootimg avb-size <vbmeta.img | partition.img> <partition>
//!   vg-bootimg ramdisk-format <boot.img | init_boot.img | vendor_boot.img>
//!   vg-bootimg extract-kernel <boot.img> <out>
//!   vg-bootimg cpio <dir> <out.cpio>
//!   vg-bootimg ls <ramdisk.cpio>
//!   vg-bootimg pack --base <stock-boot.img> --ramdisk <cpio> [--cmdline "..."] [--append-cmdline "..."] -o <out.img>

use std::process::ExitCode;
use vg_bootimg::{avb, compression, cpio, BootImage, VendorBoot};

fn usage() -> ExitCode {
    eprintln!(
        "usage:\n  vg-bootimg info <boot.img | vendor_boot.img>\n  vg-bootimg vendor-ramdisk <vendor_boot.img> <out>\n  vg-bootimg avb-info <vbmeta.img | partition.img>\n  vg-bootimg avb-size <vbmeta.img | partition.img> <partition>\n  vg-bootimg ramdisk-format <boot.img | vendor_boot.img>\n  vg-bootimg extract-kernel <boot.img> <out>\n  vg-bootimg cpio <dir> <out.cpio>\n  vg-bootimg ls <ramdisk.cpio>\n  vg-bootimg pack --base <stock-boot.img> --ramdisk <cpio> [--cmdline STR] [--append-cmdline STR] -o <out.img>"
    );
    ExitCode::from(2)
}

fn run(args: &[String]) -> Result<(), String> {
    let err = |e: std::io::Error| e.to_string();
    match args.first().map(String::as_str) {
        Some("info") if args.len() == 2 => {
            let bytes = std::fs::read(&args[1]).map_err(err)?;
            if bytes.starts_with(b"VNDRBOOT") {
                let v = VendorBoot::parse(&bytes).map_err(err)?;
                println!(
                    "vendor_boot    : header v{}, page size {}, name {:?}",
                    v.header_version, v.page_size, v.name
                );
                println!("cmdline        : {:?}", v.cmdline);
                println!(
                    "vendor ramdisk : {} bytes in {} fragment(s), starts as {}",
                    v.ramdisk.len(),
                    v.fragments,
                    compression(&v.ramdisk)
                );
                println!("dtb            : {} bytes", v.dtb_size);
                return Ok(());
            }
            let img = BootImage::parse(&bytes).map_err(err)?;
            println!("header version : v{}", img.header_version);
            println!("os version     : {}", img.os_version_string());
            println!("cmdline        : {:?}", img.cmdline);
            println!("kernel         : {} bytes, {}", img.kernel.len(), compression(&img.kernel));
            println!("ramdisk        : {} bytes, {}", img.ramdisk.len(), compression(&img.ramdisk));
            println!("signature      : {} bytes", img.signature.len());
            Ok(())
        }
        Some("avb-info") if args.len() == 2 => {
            let bytes = std::fs::read(&args[1]).map_err(err)?;
            let (footer, meta) = avb::read(&bytes).map_err(err)?;
            println!("file size            : {} bytes", bytes.len());
            match footer {
                Some(f) => println!("AVB footer           : original image size {} bytes", f.original_image_size),
                None => println!("AVB footer           : none (a vbmeta image)"),
            }
            println!(
                "flags                : {} (verification {}, hashtree {})",
                meta.flags,
                if meta.verification_disabled() { "DISABLED" } else { "on" },
                if meta.hashtree_disabled() { "DISABLED" } else { "on" }
            );
            println!("rollback index       : {}", meta.rollback_index);
            for h in &meta.hashes {
                println!(
                    "hash descriptor      : {:<14} image size {} bytes ({})",
                    h.partition, h.image_size, h.algorithm
                );
            }
            for c in &meta.chained {
                println!("chained partition    : {c}");
            }
            Ok(())
        }
        Some("avb-size") if args.len() == 3 => {
            // The number of bytes of <partition> the bootloader reads and
            // hashes: an image larger than this is cut short when loaded.
            let (_, meta) = avb::read(&std::fs::read(&args[1]).map_err(err)?).map_err(err)?;
            let h = meta
                .hashes
                .iter()
                .find(|h| h.partition == args[2])
                .ok_or_else(|| format!("no hash descriptor for {}", args[2]))?;
            println!("{}", h.image_size);
            Ok(())
        }
        Some("ramdisk-format") if args.len() == 2 => {
            let bytes = std::fs::read(&args[1]).map_err(err)?;
            let ramdisk = if bytes.starts_with(b"VNDRBOOT") {
                VendorBoot::parse(&bytes).map_err(err)?.ramdisk
            } else {
                BootImage::parse(&bytes).map_err(err)?.ramdisk
            };
            println!("{}", compression(&ramdisk));
            Ok(())
        }
        Some("vendor-ramdisk") if args.len() == 3 => {
            let v = VendorBoot::parse(&std::fs::read(&args[1]).map_err(err)?).map_err(err)?;
            std::fs::write(&args[2], &v.ramdisk).map_err(err)?;
            println!("wrote {} ({} bytes, {})", args[2], v.ramdisk.len(), compression(&v.ramdisk));
            Ok(())
        }
        Some("extract-kernel") if args.len() == 3 => {
            let img = BootImage::parse(&std::fs::read(&args[1]).map_err(err)?).map_err(err)?;
            std::fs::write(&args[2], &img.kernel).map_err(err)
        }
        Some("cpio") if args.len() == 3 => {
            let f = std::io::BufWriter::new(std::fs::File::create(&args[2]).map_err(err)?);
            let mut w = cpio::Writer::new(f);
            w.tree(std::path::Path::new(&args[1])).map_err(err)?;
            w.finish().map_err(err)?;
            Ok(())
        }
        Some("ls") if args.len() == 2 => {
            for (name, mode, size) in cpio::list(&std::fs::read(&args[1]).map_err(err)?).map_err(err)? {
                println!("{mode:06o} {size:>10} {name}");
            }
            Ok(())
        }
        Some("pack") => {
            let (mut base, mut ramdisk, mut out, mut cmdline, mut append) = (None, None, None, None, None);
            let mut it = args[1..].iter();
            while let Some(a) = it.next() {
                let v = it.next().ok_or(format!("{a} needs a value"))?;
                match a.as_str() {
                    "--base" => base = Some(v),
                    "--ramdisk" => ramdisk = Some(v),
                    "--cmdline" => cmdline = Some(v.clone()),
                    "--append-cmdline" => append = Some(v.clone()),
                    "-o" => out = Some(v),
                    _ => return Err(format!("unknown option {a}")),
                }
            }
            let (base, ramdisk, out) = (
                base.ok_or("--base is required")?,
                ramdisk.ok_or("--ramdisk is required")?,
                out.ok_or("-o is required")?,
            );
            let mut img = BootImage::parse(&std::fs::read(base).map_err(err)?).map_err(err)?;
            img.ramdisk = std::fs::read(ramdisk).map_err(err)?;
            img.signature.clear();
            if let Some(c) = cmdline {
                img.cmdline = c;
            }
            if let Some(a) = append {
                img.cmdline = if img.cmdline.is_empty() {
                    a
                } else {
                    format!("{} {a}", img.cmdline)
                };
            }
            img.header_version = img.header_version.max(4);
            std::fs::write(out, img.to_bytes().map_err(err)?).map_err(err)?;
            println!(
                "wrote {out}: stock kernel ({} bytes) + Vanguard ramdisk ({} bytes)",
                img.kernel.len(),
                img.ramdisk.len()
            );
            Ok(())
        }
        _ => Err(String::new()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e.is_empty() => usage(),
        Err(e) => {
            eprintln!("vg-bootimg: {e}");
            ExitCode::FAILURE
        }
    }
}
