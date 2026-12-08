//! USB debug gadget through configfs: a serial console (CDC ACM, shows up as
//! /dev/ttyACM0 on Linux/macOS or a COM port on Windows) plus a USB network
//! interface (CDC NCM) for later ssh/telnet access.

use crate::config::UsbConfig;
use std::path::Path;
use std::time::{Duration, Instant};
use vg_sys::{info, warn};

const GADGET: &str = "/sys/kernel/config/usb_gadget/vanguard";

fn first_udc() -> Option<String> {
    std::fs::read_dir("/sys/class/udc")
        .ok()?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .next()
}

fn w(path: &str, v: &str) -> std::io::Result<()> {
    std::fs::write(path, v)
}

/// Creates and binds the gadget. Waits up to `wait` for a USB device
/// controller to appear (its driver may still be probing).
pub fn setup(cfg: &UsbConfig, wait: Duration) -> bool {
    if !Path::new("/sys/kernel/config/usb_gadget").exists() {
        warn!("usb: configfs usb_gadget is not available in this kernel");
        return false;
    }
    let deadline = Instant::now() + wait;
    let udc = loop {
        if let Some(u) = first_udc() {
            break u;
        }
        if Instant::now() >= deadline {
            warn!("usb: no USB device controller found yet");
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    };

    let res = (|| -> std::io::Result<Vec<&'static str>> {
        std::fs::create_dir_all(format!("{GADGET}/strings/0x409"))?;
        std::fs::create_dir_all(format!("{GADGET}/configs/c.1/strings/0x409"))?;
        w(&format!("{GADGET}/idVendor"), &cfg.vendor_id)?;
        w(&format!("{GADGET}/idProduct"), &cfg.product_id)?;
        w(&format!("{GADGET}/bcdDevice"), "0x0100")?;
        w(&format!("{GADGET}/bcdUSB"), "0x0200")?;
        // "Miscellaneous / IAD" class: tells Windows to group each function's
        // interfaces, so the serial port and network show up without drivers.
        w(&format!("{GADGET}/bDeviceClass"), "0xEF")?;
        w(&format!("{GADGET}/bDeviceSubClass"), "0x02")?;
        w(&format!("{GADGET}/bDeviceProtocol"), "0x01")?;
        let serial = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default();
        w(
            &format!("{GADGET}/strings/0x409/serialnumber"),
            serial.trim().split('-').next().unwrap_or("vanguard"),
        )?;
        w(&format!("{GADGET}/strings/0x409/manufacturer"), "Vanguard")?;
        w(&format!("{GADGET}/strings/0x409/product"), &cfg.product)?;
        w(&format!("{GADGET}/configs/c.1/strings/0x409/configuration"), "Vanguard debug")?;
        w(&format!("{GADGET}/configs/c.1/MaxPower"), "500")?;

        let mut functions = Vec::new();
        for f in ["acm.usb0", "ncm.usb0"] {
            let fdir = format!("{GADGET}/functions/{f}");
            if std::fs::create_dir_all(&fdir).is_err() {
                warn!("usb: function {f} is not supported by this kernel");
                continue;
            }
            let link = format!("{GADGET}/configs/c.1/{f}");
            if !Path::new(&link).exists() {
                std::os::unix::fs::symlink(&fdir, &link)?;
            }
            functions.push(f);
        }
        // Unbind first in case Android's leftovers or an earlier try is bound.
        let _ = w(&format!("{GADGET}/UDC"), "\n");
        w(&format!("{GADGET}/UDC"), &udc)?;
        Ok(functions)
    })();

    match res {
        Ok(f) if !f.is_empty() => {
            info!("usb: gadget bound to {udc} with {}", f.join(", "));
            true
        }
        Ok(_) => {
            warn!("usb: no gadget functions available");
            false
        }
        Err(e) => {
            warn!("usb: gadget setup failed: {e}");
            false
        }
    }
}

/// Sets up the gadget from a background thread as soon as a USB device
/// controller appears, so the USB shell comes up while modules are still
/// loading (or even if a later bring-up step hangs).
pub fn spawn_watcher(cfg: UsbConfig) {
    let _ = std::thread::Builder::new().name("usb".into()).spawn(move || {
        let start = Instant::now();
        let mut tries = 0;
        while start.elapsed() < Duration::from_secs(300) {
            if first_udc().is_some() {
                tries += 1;
                if setup(&cfg, Duration::ZERO) {
                    let _ = vg_sys::status::set("usb", vg_sys::status::State::Up, "serial console on ttyGS0");
                    return;
                }
                if tries >= 5 {
                    break;
                }
                std::thread::sleep(Duration::from_secs(2));
            } else {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        warn!("usb: giving up on the USB console");
        let _ = vg_sys::status::set("usb", vg_sys::status::State::Failed, "no USB device controller");
    });
}
