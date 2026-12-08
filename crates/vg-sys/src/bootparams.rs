//! Boot parameters. Android bootloaders pass `androidboot.*` values either on
//! the kernel command line or, on GKI kernels like this phone's, in
//! `/proc/bootconfig`. This reads both.

use std::collections::HashMap;

#[derive(Debug, Default, Clone)]
pub struct BootParams {
    pub values: HashMap<String, String>,
}

impl BootParams {
    pub fn load() -> Self {
        let cmdline = std::fs::read_to_string("/proc/cmdline").unwrap_or_default();
        let bootconfig = std::fs::read_to_string("/proc/bootconfig").unwrap_or_default();
        Self::parse(&cmdline, &bootconfig)
    }

    pub fn parse(cmdline: &str, bootconfig: &str) -> Self {
        let mut values = HashMap::new();
        for word in split_cmdline(cmdline) {
            if let Some((k, v)) = word.split_once('=') {
                values.insert(k.to_string(), v.trim_matches('"').to_string());
            } else {
                values.insert(word, String::new());
            }
        }
        // bootconfig lines look like: androidboot.slot_suffix = "_a"
        for line in bootconfig.lines() {
            if let Some((k, v)) = line.split_once('=') {
                values.insert(k.trim().to_string(), v.trim().trim_matches('"').to_string());
            }
        }
        BootParams { values }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    /// The active A/B slot suffix ("_a" or "_b"), or "" on non-A/B devices.
    pub fn slot_suffix(&self) -> String {
        if let Some(s) = self.get("androidboot.slot_suffix") {
            return s.to_string();
        }
        match self.get("androidboot.slot") {
            Some(s) if !s.is_empty() => format!("_{s}"),
            _ => String::new(),
        }
    }
}

fn split_cmdline(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in s.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                cur.push(c);
            }
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_from_bootconfig() {
        let p = BootParams::parse("console=ttyMSM0 quiet foo=\"a b\"", "androidboot.slot_suffix = \"_b\"\n");
        assert_eq!(p.slot_suffix(), "_b");
        assert_eq!(p.get("foo"), Some("a b"));
        assert_eq!(p.get("quiet"), Some(""));
    }

    #[test]
    fn slot_from_cmdline() {
        assert_eq!(BootParams::parse("androidboot.slot=a", "").slot_suffix(), "_a");
        assert_eq!(BootParams::parse("", "").slot_suffix(), "");
    }
}
