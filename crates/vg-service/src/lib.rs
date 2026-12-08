//! Service definitions for Vanguard's init.
//!
//! Each service is one TOML file in `/etc/vanguard/services/`:
//!
//! ```toml
//! name = "display"
//! exec = ["/usr/libexec/vanguard/vanguard-display"]
//! after = ["radiod"]        # start after these (ordering only)
//! restart = "always"        # always | on-failure | never
//! tty = "/dev/ttyGS0"       # optional: run on this terminal as session leader
//! [env]
//! RUST_BACKTRACE = "1"
//! ```

use serde::Deserialize;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::Path;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Restart {
    #[default]
    Always,
    OnFailure,
    Never,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ServiceDef {
    pub name: String,
    pub exec: Vec<String>,
    #[serde(default)]
    pub after: Vec<String>,
    #[serde(default)]
    pub restart: Restart,
    #[serde(default)]
    pub tty: Option<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Disabled services are parsed but never started.
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug)]
pub enum Error {
    Parse { file: String, msg: String },
    Invalid { name: String, msg: String },
    Cycle(Vec<String>),
    Duplicate(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Parse { file, msg } => write!(f, "{file}: {msg}"),
            Error::Invalid { name, msg } => write!(f, "service {name}: {msg}"),
            Error::Cycle(names) => write!(f, "dependency cycle between: {}", names.join(", ")),
            Error::Duplicate(n) => write!(f, "service {n} is defined twice"),
        }
    }
}
impl std::error::Error for Error {}

impl ServiceDef {
    pub fn parse(text: &str, file: &str) -> Result<Self, Error> {
        let def: ServiceDef = toml::from_str(text).map_err(|e| Error::Parse {
            file: file.into(),
            msg: e.to_string(),
        })?;
        if def.exec.is_empty() {
            return Err(Error::Invalid {
                name: def.name,
                msg: "exec is empty".into(),
            });
        }
        if def.name.is_empty() || def.name.contains('/') {
            return Err(Error::Invalid {
                name: def.name,
                msg: "bad name".into(),
            });
        }
        Ok(def)
    }
}

/// Loads every `*.toml` file in `dir`. Bad files are returned as errors next
/// to the good definitions so one typo cannot stop the phone from booting.
pub fn load_dir(dir: &Path) -> (Vec<ServiceDef>, Vec<Error>) {
    let mut defs = Vec::new();
    let mut errs = Vec::new();
    let mut files: Vec<_> = match std::fs::read_dir(dir) {
        Ok(rd) => rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "toml"))
            .collect(),
        Err(e) => {
            errs.push(Error::Parse {
                file: dir.display().to_string(),
                msg: e.to_string(),
            });
            return (defs, errs);
        }
    };
    files.sort();
    for f in files {
        let name = f.display().to_string();
        match std::fs::read_to_string(&f) {
            Ok(t) => match ServiceDef::parse(&t, &name) {
                Ok(d) => defs.push(d),
                Err(e) => errs.push(e),
            },
            Err(e) => errs.push(Error::Parse {
                file: name,
                msg: e.to_string(),
            }),
        }
    }
    (defs, errs)
}

/// Orders enabled services so each starts after the ones in its `after` list.
/// Unknown names in `after` are ignored (returned as warnings). Ties keep
/// alphabetical order so boots are reproducible.
pub fn start_order(defs: &[ServiceDef]) -> Result<(Vec<ServiceDef>, Vec<String>), Error> {
    let mut by_name: BTreeMap<&str, &ServiceDef> = BTreeMap::new();
    for d in defs.iter().filter(|d| d.enabled) {
        if by_name.insert(&d.name, d).is_some() {
            return Err(Error::Duplicate(d.name.clone()));
        }
    }
    let mut warnings = Vec::new();
    let mut indegree: HashMap<&str, usize> = by_name.keys().map(|k| (*k, 0)).collect();
    let mut dependents: HashMap<&str, Vec<&str>> = HashMap::new();
    for d in by_name.values() {
        for dep in &d.after {
            if by_name.contains_key(dep.as_str()) {
                *indegree.get_mut(d.name.as_str()).unwrap() += 1;
                dependents.entry(dep.as_str()).or_default().push(&d.name);
            } else {
                warnings.push(format!("{} is ordered after unknown or disabled service {}", d.name, dep));
            }
        }
    }
    let mut ready: VecDeque<&str> = by_name.keys().filter(|k| indegree[*k] == 0).copied().collect();
    let mut out = Vec::new();
    while let Some(n) = ready.pop_front() {
        out.push(by_name[n].clone());
        let mut next: Vec<&str> = Vec::new();
        for dep in dependents.get(n).into_iter().flatten() {
            let e = indegree.get_mut(dep).unwrap();
            *e -= 1;
            if *e == 0 {
                next.push(dep);
            }
        }
        next.sort();
        ready.extend(next);
    }
    if out.len() != by_name.len() {
        let mut stuck: Vec<String> = indegree.iter().filter(|(_, v)| **v > 0).map(|(k, _)| k.to_string()).collect();
        stuck.sort();
        return Err(Error::Cycle(stuck));
    }
    Ok((out, warnings))
}

/// Exponential restart backoff: 1s, 2s, 4s ... capped at 60s. A service that
/// stayed up for `stable` is considered healthy and its backoff resets.
#[derive(Clone, Debug)]
pub struct Backoff {
    pub failures: u32,
    pub base: Duration,
    pub max: Duration,
    pub stable: Duration,
}

impl Default for Backoff {
    fn default() -> Self {
        Backoff {
            failures: 0,
            base: Duration::from_secs(1),
            max: Duration::from_secs(60),
            stable: Duration::from_secs(30),
        }
    }
}

impl Backoff {
    /// Records an exit after the service ran for `uptime`; returns the delay before restarting.
    pub fn on_exit(&mut self, uptime: Duration) -> Duration {
        if uptime >= self.stable {
            self.failures = 0;
        }
        let shift = self.failures.min(16);
        self.failures = self.failures.saturating_add(1);
        (self.base * (1u32 << shift)).min(self.max)
    }
}

/// Whether a service should be restarted given its policy and exit status.
pub fn should_restart(policy: Restart, success: bool) -> bool {
    match policy {
        Restart::Always => true,
        Restart::OnFailure => !success,
        Restart::Never => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svc(name: &str, after: &[&str]) -> ServiceDef {
        ServiceDef {
            name: name.into(),
            exec: vec!["/bin/true".into()],
            after: after.iter().map(|s| s.to_string()).collect(),
            restart: Restart::Always,
            tty: None,
            env: BTreeMap::new(),
            enabled: true,
        }
    }

    #[test]
    fn parses_full_definition() {
        let d = ServiceDef::parse(
            "name = \"shell\"\nexec = [\"/bin/sh\", \"-l\"]\nafter = [\"usb\"]\nrestart = \"on-failure\"\ntty = \"/dev/ttyGS0\"\n[env]\nHOME = \"/root\"\n",
            "shell.toml",
        )
        .unwrap();
        assert_eq!(d.restart, Restart::OnFailure);
        assert_eq!(d.tty.as_deref(), Some("/dev/ttyGS0"));
        assert_eq!(d.env["HOME"], "/root");
        assert!(d.enabled);
    }

    #[test]
    fn rejects_typos_and_empty_exec() {
        assert!(ServiceDef::parse("name = \"x\"\nexec = [\"a\"]\nretsart = \"never\"\n", "x").is_err());
        assert!(ServiceDef::parse("name = \"x\"\nexec = []\n", "x").is_err());
    }

    #[test]
    fn orders_dependencies() {
        let defs = vec![
            svc("display", &["radiod", "netd"]),
            svc("netd", &[]),
            svc("radiod", &["netd"]),
            svc("shell", &[]),
        ];
        let (order, warn) = start_order(&defs).unwrap();
        let names: Vec<_> = order.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["netd", "shell", "radiod", "display"]);
        assert!(warn.is_empty());
    }

    #[test]
    fn unknown_dep_is_a_warning() {
        let (order, warn) = start_order(&[svc("a", &["ghost"])]).unwrap();
        assert_eq!(order.len(), 1);
        assert_eq!(warn.len(), 1);
    }

    #[test]
    fn detects_cycles_and_duplicates() {
        assert!(matches!(start_order(&[svc("a", &["b"]), svc("b", &["a"]), svc("c", &[])]), Err(Error::Cycle(v)) if v == ["a", "b"]));
        assert!(matches!(start_order(&[svc("a", &[]), svc("a", &[])]), Err(Error::Duplicate(_))));
    }

    #[test]
    fn disabled_services_are_skipped() {
        let mut off = svc("off", &[]);
        off.enabled = false;
        let (order, warn) = start_order(&[off, svc("on", &["off"])]).unwrap();
        assert_eq!(order.len(), 1);
        assert_eq!(warn.len(), 1);
    }

    #[test]
    fn backoff_grows_and_resets() {
        let mut b = Backoff::default();
        let quick = Duration::from_millis(10);
        assert_eq!(b.on_exit(quick), Duration::from_secs(1));
        assert_eq!(b.on_exit(quick), Duration::from_secs(2));
        assert_eq!(b.on_exit(quick), Duration::from_secs(4));
        for _ in 0..10 {
            b.on_exit(quick);
        }
        assert_eq!(b.on_exit(quick), Duration::from_secs(60));
        assert_eq!(b.on_exit(Duration::from_secs(31)), Duration::from_secs(1));
    }

    #[test]
    fn restart_policy() {
        assert!(should_restart(Restart::Always, true));
        assert!(!should_restart(Restart::OnFailure, true));
        assert!(should_restart(Restart::OnFailure, false));
        assert!(!should_restart(Restart::Never, false));
    }
}
