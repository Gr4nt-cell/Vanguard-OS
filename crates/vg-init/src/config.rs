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
    #[serde(default)]
    pub bringup: BringupConfig,
}

/// How far hardware bring-up goes. Lower stages are for first tests on new
/// hardware: "usb" only loads the vendor_boot modules and offers the USB shell,
/// so everything else can be tried by hand from there.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "kebab-case")]
pub enum Stage {
    Usb,
    Partitions,
    #[default]
    Full,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BringupConfig {
    #[serde(default)]
    pub stage: Stage,
    /// Written to /proc/sys/kernel/panic first thing. 0 makes a kernel panic
    /// hang instead of rebooting, which tells a hang apart from a reset.
    #[serde(default)]
    pub kernel_panic_reboot_secs: Option<i32>,
}

fn default_hostname() -> String {
    "vanguard".into()
}

#[derive(Clone, Debug, Deserialize)]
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
    vec![
        "vendor:/vendor".into(),
        "vendor_dlkm:/vendor_dlkm".into(),
        "system_dlkm:/system_dlkm".into(),
        "odm:/odm".into(),
    ]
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
    /// List files read from the first directory (the vendor_boot ramdisk),
    /// in order. The default is what Android's own first stage loads in a
    /// normal boot. modules.load.recovery is a superset meant for recovery
    /// and may hang a normal boot, so it is opt-in.
    #[serde(default = "default_first_stage_lists")]
    pub first_stage_lists: Vec<String>,
    /// USB controller modules (with their modules.dep dependencies). On the
    /// Xiaomi 17 Pro Max they are only listed in modules.load.recovery.
    #[serde(default = "default_early")]
    pub early: Vec<String>,
    /// Load `early` before the first-stage lists. Off by default: the USB
    /// PHYs need the clocks, regulators and interconnects that
    /// modules.load brings up, as in Android's own order.
    #[serde(default)]
    pub early_first: bool,
}

fn default_first_stage_lists() -> Vec<String> {
    vec!["modules.load".into()]
}

/// The Xiaomi 17 Pro Max USB controller (a600000.dwc3): its PHYs and
/// repeaters first, then the Qualcomm glue driver.
fn default_early() -> Vec<String> {
    [
        "phy_msm_snps_eusb2",
        "phy_msm_m31_eusb2",
        "phy_qcom_eusb2_repeater",
        "phy_qcom_m31_eusb2",
        "repeater",
        "repeater_qti_pmic_eusb2",
        "phy_msm_ssusb_qmp",
        "dwc3_msm",
    ]
    .map(String::from)
    .to_vec()
}

impl Default for ModuleConfig {
    fn default() -> Self {
        ModuleConfig {
            dirs: default_module_dirs(),
            blocklist: Vec::new(),
            first_stage_lists: default_first_stage_lists(),
            early: default_early(),
            early_first: false,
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
        assert_eq!(c.partitions.logical.len(), 4);
        assert_eq!(c.bringup.stage, Stage::Full);
        let c: InitConfig = toml::from_str("hostname = \"x\"\n[usb]\nserial_console = false\n[partitions]\nlogical = []\n").unwrap();
        assert!(!c.usb.serial_console && c.partitions.logical.is_empty() && c.hostname == "x");
        assert!(toml::from_str::<InitConfig>("hostnme = \"x\"").is_err());
        let c: InitConfig = toml::from_str("[bringup]\nstage = \"usb\"\nkernel_panic_reboot_secs = 0\n").unwrap();
        assert_eq!((c.bringup.stage, c.bringup.kernel_panic_reboot_secs), (Stage::Usb, Some(0)));
        assert!(Stage::Usb < Stage::Partitions && Stage::Partitions < Stage::Full);
    }
}
