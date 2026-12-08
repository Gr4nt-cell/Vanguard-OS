//! What the shell needs from the device, behind a trait so the desktop
//! runner and tests can stand in for the phone.

use crate::apps::AppEntry;
use chrono::{DateTime, FixedOffset, Local, TimeZone};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Link {
    #[default]
    Off,
    Searching,
    Connected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RowState {
    #[default]
    Pending,
    Working,
    Up,
    Failed,
}

/// One line of hardware status, as on the step-2 boot screen.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct StatusRow {
    pub label: String,
    pub state: RowState,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct SystemStatus {
    /// Battery level in percent, if the phone reports one.
    pub battery: Option<u8>,
    pub charging: bool,
    pub wifi: Link,
    /// Network name or what Wi-Fi is doing.
    pub wifi_detail: String,
    pub cell: Link,
    pub cell_detail: String,
    pub rows: Vec<StatusRow>,
}

/// Result of starting an app that is a separate program.
#[derive(Clone, Debug, PartialEq)]
pub enum Launch {
    /// The program is running; the text says how (e.g. its process id).
    Started(String),
    /// The program is not installed yet.
    Missing(String),
    Failed(String),
}

pub trait Platform {
    /// Local time now.
    fn now(&self) -> DateTime<FixedOffset>;
    /// Current hardware status. Called about once a second.
    fn status(&mut self) -> SystemStatus;
    /// "About this phone" lines for Settings: (label, value).
    fn device_info(&mut self) -> Vec<(String, String)>;
    /// Starts an app's program (`AppEntry::exec`).
    fn launch(&mut self, app: &AppEntry) -> Launch;
}

/// Stand-in hardware for the desktop runner, snapshots and tests.
pub struct DemoPlatform {
    /// Fixed clock for repeatable snapshots; `None` uses the real time.
    pub fixed_time: Option<DateTime<FixedOffset>>,
    pub status: SystemStatus,
    pub screen: String,
}

impl DemoPlatform {
    pub fn new(screen: &str) -> Self {
        let row = |l: &str, s, d: &str| StatusRow {
            label: l.into(),
            state: s,
            detail: d.into(),
        };
        DemoPlatform {
            fixed_time: None,
            screen: screen.into(),
            status: SystemStatus {
                battery: Some(82),
                charging: false,
                wifi: Link::Connected,
                wifi_detail: "Home Wi-Fi".into(),
                cell: Link::Searching,
                cell_detail: "Modem starting".into(),
                rows: vec![
                    row("Display", RowState::Up, screen),
                    row("Touch", RowState::Up, "desktop mouse"),
                    row("Wi-Fi", RowState::Up, "Home Wi-Fi, 192.168.1.42"),
                    row("Modem", RowState::Working, "booting the modem processor"),
                ],
            },
        }
    }

    /// Demo platform with the clock stopped at 9:41 on 8 December 2026.
    pub fn frozen(screen: &str) -> Self {
        let mut p = Self::new(screen);
        p.fixed_time = FixedOffset::east_opt(0).unwrap().with_ymd_and_hms(2026, 12, 8, 9, 41, 0).single();
        p
    }
}

impl Platform for DemoPlatform {
    fn now(&self) -> DateTime<FixedOffset> {
        self.fixed_time.unwrap_or_else(|| Local::now().fixed_offset())
    }

    fn status(&mut self) -> SystemStatus {
        self.status.clone()
    }

    fn device_info(&mut self) -> Vec<(String, String)> {
        vec![
            ("Device".into(), "Desktop preview".into()),
            ("Screen".into(), self.screen.clone()),
            ("System".into(), format!("Vanguard OS {}", env!("CARGO_PKG_VERSION"))),
        ]
    }

    fn launch(&mut self, app: &AppEntry) -> Launch {
        match app.exec.first() {
            Some(p) => Launch::Missing(format!("{p} runs on the phone build")),
            None => Launch::Missing("no program set".into()),
        }
    }
}
