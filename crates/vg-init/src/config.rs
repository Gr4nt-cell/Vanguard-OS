//! `/etc/vanguard/init.toml`: what init does before starting services.

use serde::Deserialize;

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct InitConfig {
    #[serde(default = "default_hostname")]
    pub hostname: String,
    #[serde(default)]
    pub usb: UsbConfig,
    #[serde(default)]
    pub partitions: PartitionConfig,
    #[serde(default)]
    pub modules: ModuleConfig,
    #[serde(default)]
    pub firmware: FirmwareConfig,
}

fn default_hostname() -> String {
    "vanguard".into()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UsbConfig {
    /// Expose a USB serial console (CDC ACM) so a computer can get a shell.
    #[serde(default = "t")]
    pub serial_console: bool,
    #[serde(default = "default_vid")]
    pub vendor_id: String,
    #[serde(default = "default_pid")]
    pub product_id: String,
    #[serde(default = "default_product")]
    pub product: String,
}

impl Default for UsbConfig {
    fn default() -> Self {
        UsbConfig {
            serial_console: true,
            vendor_id: default_vid(),
            product_id: default_pid(),
            product: default_product(),
        }
    }
}

fn t() -> bool {
    true
}
// Linux Foundation "multifunction composite gadget" IDs, as used for
// development gadgets; computers load their generic ACM driver for it.
fn default_vid() -> String {
    "0x1d6b".into()
}
fn default_pid() -> String {
    "0x0104".into()
}
fn default_product() -> String {
    "Vanguard OS".into()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartitionConfig {
    /// Logical partitions inside `super` to map and mount read-only, as
    /// "name:mountpoint". The slot suffix (_a/_b) is added automatically.
    #[serde(default = "default_logical")]
    pub logical: Vec<String>,
    /// Physical partitions to mount read-only, as "name:mountpoint:fstype[,fstype]".
    #[serde(default = "default_physical")]
    pub physical: Vec<String>,
}

impl Default for PartitionConfig {
    fn default() -> Self {
        PartitionConfig {
            logical: default_logical(),
            physical: default_physical(),
        }
    }
}

fn default_logical() -> Vec<String> {
    vec!["vendor:/vendor".into(), "vendor_dlkm:/vendor_dlkm".into(), "odm:/odm".into()]
}

fn default_physical() -> Vec<String> {
    vec![
        "modem:/vendor/firmware_mnt:vfat".into(),
        "dsp:/vendor/dsp:ext4,erofs".into(),
        "bluetooth:/vendor/bt_firmware:vfat".into(),
    ]
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModuleConfig {
    /// Directories holding a modules.load list, loaded in this order.
    #[serde(default = "default_module_dirs")]
    pub dirs: Vec<String>,
    /// Extra module names never to load.
    #[serde(default)]
    pub blocklist: Vec<String>,
}

impl Default for ModuleConfig {
    fn default() -> Self {
        ModuleConfig {
            dirs: default_module_dirs(),
            blocklist: Vec::new(),
        }
    }
}

fn default_module_dirs() -> Vec<String> {
    vec![
        "/lib/modules".into(),
        "/vendor_dlkm/lib/modules".into(),
        "/vendor/lib/modules".into(),
    ]
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirmwareConfig {
    /// Directories whose files are linked into /lib/firmware, first match wins
    /// (Android's ueventd searches the same places).
    #[serde(default = "default_fw")]
    pub search: Vec<String>,
}

impl Default for FirmwareConfig {
    fn default() -> Self {
        FirmwareConfig { search: default_fw() }
    }
}

fn default_fw() -> Vec<String> {
    vec![
        "/odm/firmware".into(),
        "/vendor/firmware".into(),
        "/vendor/firmware_mnt/image".into(),
        "/vendor/firmware_mnt".into(),
        "/vendor/dsp".into(),
        "/vendor/bt_firmware/image".into(),
    ]
}

impl InitConfig {
    pub fn load(path: &str) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(t) => toml::from_str(&t).map_err(|e| format!("{path}: {e}")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(toml::from_str("").unwrap()),
            Err(e) => Err(format!("{path}: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_overrides() {
        let c: InitConfig = toml::from_str("").unwrap();
        assert_eq!(c.hostname, "vanguard");
        assert!(c.usb.serial_console);
        assert_eq!(c.partitions.logical.len(), 3);
        let c: InitConfig = toml::from_str("hostname = \"x\"\n[usb]\nserial_console = false\n[partitions]\nlogical = []\n").unwrap();
        assert!(!c.usb.serial_console && c.partitions.logical.is_empty() && c.hostname == "x");
        assert!(toml::from_str::<InitConfig>("hostnme = \"x\"").is_err());
    }
}
