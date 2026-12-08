//! vanguard-init: the first program the kernel runs (PID 1) on Vanguard OS.
//!
//! As PID 1 it brings up the hardware (see `hardware.rs`), then supervises the
//! services defined in /etc/vanguard/services. With `--supervise <root>` it
//! skips hardware bring-up and supervises `<root>/etc/vanguard/services`, which
//! is how it is tested on a normal computer.

mod config;
mod hardware;
mod probe;
mod supervisor;
mod usb;

use std::path::PathBuf;
use std::time::Duration;
use supervisor::{Paths, Supervisor};
use vg_sys::{error, info};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let pid1 = std::process::id() == 1;

    if !pid1 {
        let mut root = None;
        let mut exit_when_idle = false;
        let mut it = args.iter().skip(1);
        while let Some(a) = it.next() {
            match a.as_str() {
                "--supervise" => root = it.next().map(PathBuf::from),
                "--exit-when-idle" => exit_when_idle = true,
                "--version" => {
                    println!("vanguard-init {}", env!("CARGO_PKG_VERSION"));
                    return;
                }
                _ => {}
            }
        }
        let Some(root) = root else {
            eprintln!("vanguard-init runs as PID 1. To test the supervisor: vanguard-init --supervise <root> [--exit-when-idle]");
            std::process::exit(2);
        };
        vg_sys::log::init("vanguard-init");
        std::env::set_var("VANGUARD_STATUS_DIR", root.join("run/vanguard/status"));
        let paths = Paths {
            services: root.join("etc/vanguard/services"),
            run: root.join("run/vanguard"),
            logs: root.join("run/log"),
        };
        let mut sup = Supervisor::new(paths, exit_when_idle).expect("supervisor setup");
        let action = sup.run();
        sup.stop_all(Duration::from_secs(3));
        info!("supervisor exiting ({action:?})");
        return;
    }

    // PID 1 must never exit: if it does, the kernel panics. Panics abort
    // (see Cargo.toml), which also panics the kernel and reboots the phone,
    // returning it to HyperOS when Vanguard was started with `fastboot boot`.
    probe::check("start");
    // If PID 1 dies the kernel panics and the phone reboots before anyone can
    // see why. Log the panic, then park this thread forever; the USB console
    // thread and the services keep running.
    std::panic::set_hook(Box::new(|info| {
        error!("PANIC in vanguard-init: {info}");
        loop {
            std::thread::sleep(Duration::from_secs(3600));
        }
    }));
    hardware::mount_kernel_filesystems();
    probe::check("mounts");
    hardware::attach_console();
    vg_sys::log::init("vanguard-init");
    vg_sys::warn!("=== vanguard-init {} is PID 1 ===", env!("CARGO_PKG_VERSION"));
    std::env::set_var("PATH", "/usr/sbin:/usr/bin:/sbin:/bin");

    let cfg = match config::InitConfig::load("/etc/vanguard/init.toml") {
        Ok(c) => c,
        Err(e) => {
            error!("{e}; using defaults");
            config::InitConfig::load("/nonexistent").unwrap()
        }
    };
    if let Some(secs) = cfg.bringup.kernel_panic_reboot_secs {
        let _ = std::fs::write("/proc/sys/kernel/panic", format!("{secs}\n"));
    }
    hardware::bring_up(&cfg);
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(15));
        probe::check("services");
    });

    let paths = Paths {
        services: "/etc/vanguard/services".into(),
        run: "/run/vanguard".into(),
        logs: "/run/log".into(),
    };
    let action = loop {
        match Supervisor::new(paths_clone(&paths), false) {
            Ok(mut sup) => {
                if let Some(a) = sup.run() {
                    info!("shutting down: {a:?}");
                    sup.stop_all(Duration::from_secs(5));
                    break a;
                }
            }
            Err(e) => {
                error!("supervisor failed to start: {e}; retrying");
                std::thread::sleep(Duration::from_secs(5));
            }
        }
    };
    unsafe { libc::kill(-1, libc::SIGKILL) };
    let err = vg_sys::power::execute(&action);
    error!("{action:?} failed: {err}");
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}

fn paths_clone(p: &Paths) -> Paths {
    Paths {
        services: p.services.clone(),
        run: p.run.clone(),
        logs: p.logs.clone(),
    }
}
