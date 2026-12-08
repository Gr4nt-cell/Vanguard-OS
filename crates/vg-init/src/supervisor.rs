//! Starts services in dependency order, reaps every child (PID 1 inherits
//! all orphans), restarts services with backoff, and handles shutdown
//! requests from signals or the `/run/vanguard/initctl` FIFO.

use std::ffi::CString;
use std::fs::File;
use std::io::Read;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use vg_service::{should_restart, Backoff, ServiceDef};
use vg_sys::power::PowerAction;
use vg_sys::{error, info, warn};

pub struct Paths {
    pub services: PathBuf,
    pub run: PathBuf,
    pub logs: PathBuf,
}

enum Phase {
    Running { pid: i32, since: Instant },
    Waiting { until: Instant },
    Stopped { reason: String },
}

struct Service {
    def: ServiceDef,
    phase: Phase,
    backoff: Backoff,
    restarts: u32,
}

pub struct Supervisor {
    paths: Paths,
    services: Vec<Service>,
    sigfd: OwnedFd,
    ctl: Option<File>,
    /// Set by `--exit-when-idle` (tests): return once nothing is left to run.
    exit_when_idle: bool,
}

fn signal_set() -> libc::sigset_t {
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for s in [
            libc::SIGCHLD,
            libc::SIGTERM,
            libc::SIGINT,
            libc::SIGHUP,
            libc::SIGUSR1,
            libc::SIGUSR2,
            libc::SIGPWR,
        ] {
            libc::sigaddset(&mut set, s);
        }
        set
    }
}

impl Supervisor {
    pub fn new(paths: Paths, exit_when_idle: bool) -> std::io::Result<Self> {
        let set = signal_set();
        unsafe { libc::sigprocmask(libc::SIG_BLOCK, &set, std::ptr::null_mut()) };
        let fd = vg_sys::check(unsafe { libc::signalfd(-1, &set, libc::SFD_CLOEXEC | libc::SFD_NONBLOCK) })?;
        let sigfd = unsafe { OwnedFd::from_raw_fd(fd) };

        std::fs::create_dir_all(&paths.run)?;
        std::fs::create_dir_all(&paths.logs)?;
        let ctl_path = paths.run.join("initctl");
        let _ = std::fs::remove_file(&ctl_path);
        let c = vg_sys::cstr(&ctl_path.to_string_lossy())?;
        let ctl = if unsafe { libc::mkfifo(c.as_ptr(), 0o600) } == 0 {
            // O_RDWR keeps the FIFO open, so poll() never sees a hangup.
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags_nonblock()
                .open(&ctl_path)
                .ok()
        } else {
            warn!("could not create {}", ctl_path.display());
            None
        };

        let (defs, errs) = vg_service::load_dir(&paths.services);
        for e in errs {
            error!("service config: {e}");
        }
        let defs = match vg_service::start_order(&defs) {
            Ok((order, warnings)) => {
                for w in warnings {
                    warn!("{w}");
                }
                order
            }
            Err(e) => {
                error!("service ordering: {e}; starting services alphabetically");
                defs.into_iter().filter(|d| d.enabled).collect()
            }
        };
        let services = defs
            .into_iter()
            .map(|def| Service {
                def,
                phase: Phase::Waiting { until: Instant::now() },
                backoff: Backoff::default(),
                restarts: 0,
            })
            .collect();
        Ok(Supervisor {
            paths,
            services,
            sigfd,
            ctl,
            exit_when_idle,
        })
    }

    fn spawn(&self, def: &ServiceDef) -> std::io::Result<i32> {
        let mut cmd = Command::new(&def.exec[0]);
        cmd.args(&def.exec[1..]);
        cmd.env_clear();
        cmd.env("PATH", "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin");
        cmd.env("HOME", "/root");
        cmd.env("TERM", "linux");
        cmd.env("VANGUARD_SERVICE", &def.name);
        for (k, v) in &def.env {
            cmd.env(k, v);
        }
        let tty = def
            .tty
            .as_ref()
            .map(|t| CString::new(t.as_str()))
            .transpose()
            .map_err(|_| std::io::ErrorKind::InvalidInput)?;
        if tty.is_none() {
            let log = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.paths.logs.join(format!("{}.log", def.name)))?;
            cmd.stdin(Stdio::null()).stdout(log.try_clone()?).stderr(log);
        }
        unsafe {
            cmd.pre_exec(move || {
                let empty: libc::sigset_t = std::mem::zeroed();
                libc::sigprocmask(libc::SIG_SETMASK, &empty, std::ptr::null_mut());
                libc::setsid();
                if let Some(t) = &tty {
                    let fd = libc::open(t.as_ptr(), libc::O_RDWR | libc::O_NOCTTY);
                    if fd < 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    libc::ioctl(fd, libc::TIOCSCTTY, 1);
                    for target in 0..3 {
                        libc::dup2(fd, target);
                    }
                    if fd > 2 {
                        libc::close(fd);
                    }
                }
                Ok(())
            });
        }
        let child = cmd.spawn()?;
        Ok(child.id() as i32)
    }

    fn start_due(&mut self) {
        let now = Instant::now();
        for i in 0..self.services.len() {
            let due = matches!(self.services[i].phase, Phase::Waiting { until } if until <= now);
            if !due {
                continue;
            }
            let def = self.services[i].def.clone();
            match self.spawn(&def) {
                Ok(pid) => {
                    info!("started {} (pid {pid})", def.name);
                    self.services[i].phase = Phase::Running { pid, since: now };
                }
                Err(e) => {
                    let s = &mut self.services[i];
                    let delay = s.backoff.on_exit(Duration::ZERO);
                    warn!("could not start {}: {e}; retrying in {}s", def.name, delay.as_secs());
                    s.phase = Phase::Waiting { until: now + delay };
                }
            }
        }
    }

    fn reap(&mut self) {
        loop {
            let mut status = 0;
            let pid = unsafe { libc::waitpid(-1, &mut status, libc::WNOHANG) };
            if pid <= 0 {
                return;
            }
            let Some(s) = self
                .services
                .iter_mut()
                .find(|s| matches!(s.phase, Phase::Running { pid: p, .. } if p == pid))
            else {
                continue; // an orphan we adopted
            };
            let Phase::Running { since, .. } = s.phase else { unreachable!() };
            let success = libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0;
            let how = if libc::WIFEXITED(status) {
                format!("exited with status {}", libc::WEXITSTATUS(status))
            } else {
                format!("killed by signal {}", libc::WTERMSIG(status))
            };
            if should_restart(s.def.restart, success) {
                let delay = s.backoff.on_exit(since.elapsed());
                s.restarts += 1;
                warn!("{} {how}; restarting in {}s", s.def.name, delay.as_secs());
                s.phase = Phase::Waiting {
                    until: Instant::now() + delay,
                };
            } else {
                info!("{} {how}", s.def.name);
                s.phase = Phase::Stopped { reason: how };
            }
        }
    }

    fn write_table(&self) {
        let mut out = String::new();
        for s in &self.services {
            let state = match &s.phase {
                Phase::Running { pid, since } => format!("running pid={pid} up={}s", since.elapsed().as_secs()),
                Phase::Waiting { until } => format!("waiting start-in={}s", until.saturating_duration_since(Instant::now()).as_secs()),
                Phase::Stopped { reason } => format!("stopped ({reason})"),
            };
            out.push_str(&format!("{} {} restarts={}\n", s.def.name, state, s.restarts));
        }
        let tmp = self.paths.run.join(".services.tmp");
        if std::fs::write(&tmp, out).is_ok() {
            let _ = std::fs::rename(tmp, self.paths.run.join("services"));
        }
    }

    fn read_ctl(&mut self) -> Option<PowerAction> {
        let f = self.ctl.as_mut()?;
        let mut buf = [0u8; 256];
        let n = f.read(&mut buf).ok()?;
        let text = String::from_utf8_lossy(&buf[..n]);
        for line in text.lines() {
            let words: Vec<&str> = line.split_whitespace().collect();
            if let Some(a) = PowerAction::parse(&words) {
                return Some(a);
            }
            if !words.is_empty() {
                warn!("initctl: unknown command {line:?}");
            }
        }
        None
    }

    fn read_signals(&mut self) -> Option<PowerAction> {
        let mut action = None;
        loop {
            let mut info: libc::signalfd_siginfo = unsafe { std::mem::zeroed() };
            let size = std::mem::size_of::<libc::signalfd_siginfo>();
            let n = unsafe { libc::read(self.sigfd.as_raw_fd(), &mut info as *mut _ as *mut libc::c_void, size) };
            if n != size as isize {
                return action;
            }
            match info.ssi_signo as i32 {
                libc::SIGCHLD => {}
                libc::SIGTERM | libc::SIGUSR2 | libc::SIGPWR => action = Some(PowerAction::PowerOff),
                // SIGINT is what the kernel sends for ctrl-alt-del.
                libc::SIGINT => action = Some(PowerAction::Reboot),
                libc::SIGUSR1 => action = Some(PowerAction::RebootTo("bootloader".into())),
                _ => {}
            }
        }
    }

    fn next_timeout(&self) -> i32 {
        let now = Instant::now();
        let mut t = Duration::from_secs(5);
        for s in &self.services {
            if let Phase::Waiting { until } = s.phase {
                t = t.min(until.saturating_duration_since(now));
            }
        }
        t.as_millis() as i32
    }

    fn idle(&self) -> bool {
        self.services.iter().all(|s| matches!(s.phase, Phase::Stopped { .. }))
    }

    /// Main loop. Returns the shutdown action that was requested.
    pub fn run(&mut self) -> Option<PowerAction> {
        info!("supervising {} services", self.services.len());
        loop {
            self.start_due();
            self.write_table();
            if self.exit_when_idle && self.idle() {
                return None;
            }
            let mut fds = vec![libc::pollfd {
                fd: self.sigfd.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            }];
            if let Some(c) = &self.ctl {
                fds.push(libc::pollfd {
                    fd: c.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                });
            }
            unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, self.next_timeout()) };
            let mut action = self.read_signals();
            if fds.get(1).is_some_and(|f| f.revents & libc::POLLIN != 0) {
                action = self.read_ctl().or(action);
            }
            self.reap();
            if let Some(a) = action {
                return Some(a);
            }
        }
    }

    /// Asks every service to stop (SIGTERM), waits up to `grace`, then kills
    /// what is left.
    pub fn stop_all(&mut self, grace: Duration) {
        for s in &self.services {
            if let Phase::Running { pid, .. } = s.phase {
                unsafe { libc::kill(-pid, libc::SIGTERM) };
                unsafe { libc::kill(pid, libc::SIGTERM) };
            }
        }
        for s in &mut self.services {
            if matches!(s.phase, Phase::Running { .. }) {
                s.def.restart = vg_service::Restart::Never;
            }
        }
        let deadline = Instant::now() + grace;
        while Instant::now() < deadline && self.services.iter().any(|s| matches!(s.phase, Phase::Running { .. })) {
            std::thread::sleep(Duration::from_millis(100));
            self.reap();
        }
        for s in &self.services {
            if let Phase::Running { pid, .. } = s.phase {
                warn!("{} did not stop; killing", s.def.name);
                unsafe { libc::kill(-pid, libc::SIGKILL) };
                unsafe { libc::kill(pid, libc::SIGKILL) };
            }
        }
        self.reap();
    }
}

trait NonBlock {
    fn custom_flags_nonblock(&mut self) -> &mut Self;
}
impl NonBlock for std::fs::OpenOptions {
    fn custom_flags_nonblock(&mut self) -> &mut Self {
        use std::os::unix::fs::OpenOptionsExt;
        self.custom_flags(libc::O_NONBLOCK)
    }
}
