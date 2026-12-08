//! vanguard-netd: Wi-Fi bring-up.
//!
//! Qualcomm's Wi-Fi driver on this phone is a vendor kernel module that
//! speaks the standard nl80211 interface once its firmware is loaded, so the
//! normal Linux tools work on top of it. netd powers the chip on, waits for
//! the interface, then runs Alpine's `wpa_supplicant` and busybox `udhcpc`,
//! and reports the address on the boot screen. If either tool exits, netd
//! exits too and init restarts it with backoff.

use serde::Deserialize;
use std::ffi::CStr;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use vg_sys::status::{self, State};
use vg_sys::{error, info, warn};

const NAME: &str = "netd";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    #[serde(default = "wlan0")]
    interface: String,
    /// Extra module files to load first (Qualcomm loads its Wi-Fi driver
    /// from init scripts, not modules.load, on some phones).
    #[serde(default)]
    modules: Vec<String>,
    /// sysfs files to write "1" to before the interface appears.
    #[serde(default)]
    power_on: Vec<String>,
    #[serde(default = "thirty")]
    interface_timeout_secs: u64,
    #[serde(default)]
    network: Vec<Network>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Network {
    ssid: String,
    /// Leave out for open networks.
    psk: Option<String>,
}

fn wlan0() -> String {
    "wlan0".into()
}
fn thirty() -> u64 {
    30
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn supplicant_conf(nets: &[Network]) -> String {
    let mut out = String::from("ctrl_interface=/run/wpa_supplicant\nupdate_config=0\n");
    for n in nets {
        out.push_str(&format!("network={{\n\tssid={}\n", quote(&n.ssid)));
        match &n.psk {
            Some(p) => out.push_str(&format!("\tpsk={}\n", quote(p))),
            None => out.push_str("\tkey_mgmt=NONE\n"),
        }
        out.push_str("}\n");
    }
    out
}

/// IPv4 address of `iface`, if it has one.
fn ipv4(iface: &str) -> Option<String> {
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    if unsafe { libc::getifaddrs(&mut list) } != 0 {
        return None;
    }
    let mut cur = list;
    let mut found = None;
    while !cur.is_null() {
        let ifa = unsafe { &*cur };
        let name = unsafe { CStr::from_ptr(ifa.ifa_name) }.to_string_lossy();
        if name == iface && !ifa.ifa_addr.is_null() && unsafe { (*ifa.ifa_addr).sa_family } as i32 == libc::AF_INET {
            let sin = unsafe { &*(ifa.ifa_addr as *const libc::sockaddr_in) };
            found = Some(std::net::Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr)).to_string());
            break;
        }
        cur = ifa.ifa_next;
    }
    unsafe { libc::freeifaddrs(list) };
    found
}

fn spawn(args: &[&str]) -> std::io::Result<Child> {
    info!("running {}", args.join(" "));
    Command::new(args[0]).args(&args[1..]).stdin(Stdio::null()).spawn()
}

fn fail(msg: &str) -> ! {
    error!("{msg}");
    let _ = status::set(NAME, State::Failed, msg);
    std::process::exit(1);
}

fn main() {
    vg_sys::log::init("vanguard-netd");
    let path = std::env::var("VANGUARD_WIFI_CONFIG").unwrap_or_else(|_| "/etc/vanguard/wifi.toml".into());
    let cfg: Config = match std::fs::read_to_string(&path) {
        Ok(t) => toml::from_str(&t).unwrap_or_else(|e| fail(&format!("{path}: {e}"))),
        Err(_) => toml::from_str("").unwrap(),
    };
    let _ = status::set(NAME, State::Working, "powering on");

    for m in &cfg.modules {
        match vg_sys::module::load_module(Path::new(m), "") {
            Ok(_) => info!("loaded {m}"),
            Err(e) => warn!("module {m}: {e}"),
        }
    }
    for p in &cfg.power_on {
        if let Err(e) = vg_sys::fs::write_attr(p, "1") {
            warn!("power on via {p}: {e}");
        }
    }

    let iface = &cfg.interface;
    let sys = format!("/sys/class/net/{iface}");
    let deadline = Instant::now() + Duration::from_secs(cfg.interface_timeout_secs);
    while !Path::new(&sys).exists() {
        if Instant::now() > deadline {
            fail(&format!("no {iface} interface"));
        }
        let _ = status::set(NAME, State::Working, &format!("waiting for {iface}"));
        std::thread::sleep(Duration::from_millis(500));
    }
    let mac = vg_sys::fs::read_attr(format!("{sys}/address")).unwrap_or_default();
    info!("{iface} is present (mac {mac})");

    if cfg.network.is_empty() {
        let _ = status::set(NAME, State::Working, &format!("{iface} ready; add a network to wifi.toml"));
        // Nothing to join. Stay alive so init does not restart us in a loop.
        loop {
            std::thread::sleep(Duration::from_secs(3600));
        }
    }

    let conf = "/run/vanguard/wpa_supplicant.conf";
    let written = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(conf)
        .and_then(|mut f| f.write_all(supplicant_conf(&cfg.network).as_bytes()));
    if let Err(e) = written {
        fail(&format!("writing {conf}: {e}"));
    }

    let _ = status::set(NAME, State::Working, &format!("joining {}", cfg.network[0].ssid));
    let mut supplicant =
        spawn(&["wpa_supplicant", "-i", iface, "-D", "nl80211", "-c", conf]).unwrap_or_else(|e| fail(&format!("wpa_supplicant: {e}")));
    let mut dhcp = spawn(&["udhcpc", "-i", iface, "-f", "-R", "-t", "0"]).unwrap_or_else(|e| fail(&format!("udhcpc: {e}")));

    let mut last = String::new();
    loop {
        let exited = match (supplicant.try_wait(), dhcp.try_wait()) {
            (Ok(Some(st)), _) => Some(("wpa_supplicant", st)),
            (_, Ok(Some(st))) => Some(("udhcpc", st)),
            _ => None,
        };
        if let Some((name, st)) = exited {
            let _ = supplicant.kill();
            let _ = dhcp.kill();
            fail(&format!("{name} exited ({st})"));
        }
        let (state, detail) = match ipv4(iface) {
            Some(ip) => (State::Up, ip),
            None => (State::Working, format!("joining {}", cfg.network[0].ssid)),
        };
        if detail != last {
            info!("{iface}: {} {detail}", state.as_str());
            let _ = status::set(NAME, state, &detail);
            last = detail;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_supplicant_config() {
        let nets = vec![
            Network {
                ssid: "Home \"5G\"".into(),
                psk: Some("pa\\ss".into()),
            },
            Network {
                ssid: "Cafe".into(),
                psk: None,
            },
        ];
        let c = supplicant_conf(&nets);
        assert!(c.contains("ssid=\"Home \\\"5G\\\"\""));
        assert!(c.contains("psk=\"pa\\\\ss\""));
        assert!(c.contains("key_mgmt=NONE"));
    }

    #[test]
    fn parses_config() {
        let c: Config = toml::from_str("[[network]]\nssid = \"a\"\npsk = \"b\"\n").unwrap();
        assert_eq!(c.interface, "wlan0");
        assert_eq!(c.network.len(), 1);
        assert_eq!(ipv4("lo").as_deref(), Some("127.0.0.1"));
    }
}
