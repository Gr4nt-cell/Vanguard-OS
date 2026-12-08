//! Runs the real supervisor (not as PID 1) against a temporary root.

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

fn service(root: &Path, name: &str, body: &str) {
    let dir = root.join("etc/vanguard/services");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{name}.toml")), body).unwrap();
}

fn tempdir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("vg-init-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn runs_services_in_order_and_restarts_failures() {
    let root = tempdir("order");
    let out = root.join("order.txt");
    let o = out.display();
    service(
        &root,
        "b",
        &format!("name = \"b\"\nexec = [\"/bin/sh\", \"-c\", \"echo b >> {o}\"]\nafter = [\"a\"]\nrestart = \"never\"\n"),
    );
    service(
        &root,
        "a",
        &format!("name = \"a\"\nexec = [\"/bin/sh\", \"-c\", \"echo a >> {o}\"]\nrestart = \"never\"\n"),
    );
    // Fails twice, then succeeds: on-failure must restart it exactly twice.
    let count = root.join("count");
    let c = count.display();
    service(
        &root,
        "flaky",
        &format!(
            "name = \"flaky\"\nexec = [\"/bin/sh\", \"-c\", \"echo x >> {c}; [ $(wc -l < {c}) -ge 3 ]\"]\nrestart = \"on-failure\"\n[env]\nFOO = \"bar\"\n"
        ),
    );
    service(&root, "broken", "name = \"broken\"\nexec = []\n");

    let start = Instant::now();
    let status = Command::new(env!("CARGO_BIN_EXE_vanguard-init"))
        .args(["--supervise", root.to_str().unwrap(), "--exit-when-idle"])
        .status()
        .unwrap();
    assert!(status.success());
    assert!(start.elapsed() < Duration::from_secs(20));

    // "after" orders starts, not completion, so check both ran and that the
    // service table (kept in start order) lists a before b.
    let mut ran: Vec<String> = std::fs::read_to_string(&out).unwrap().lines().map(String::from).collect();
    ran.sort();
    assert_eq!(ran, vec!["a", "b"]);
    assert_eq!(std::fs::read_to_string(&count).unwrap().lines().count(), 3);
    let table = std::fs::read_to_string(root.join("run/vanguard/services")).unwrap();
    assert!(table.contains("flaky stopped (exited with status 0) restarts=2"), "{table}");
    assert!(!table.contains("broken"), "{table}");
    let names: Vec<&str> = table.lines().filter_map(|l| l.split(' ').next()).collect();
    assert!(
        names.iter().position(|n| *n == "a") < names.iter().position(|n| *n == "b"),
        "{table}"
    );
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn initctl_requests_shutdown() {
    let root = tempdir("ctl");
    service(&root, "sleeper", "name = \"sleeper\"\nexec = [\"/bin/sleep\", \"60\"]\n");
    let mut child = Command::new(env!("CARGO_BIN_EXE_vanguard-init"))
        .args(["--supervise", root.to_str().unwrap()])
        .spawn()
        .unwrap();
    let ctl = root.join("run/vanguard/initctl");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ctl.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(300));
    std::fs::write(&ctl, "poweroff\n").unwrap();
    let start = Instant::now();
    loop {
        if let Some(st) = child.try_wait().unwrap() {
            assert!(st.success());
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "supervisor did not stop");
        std::thread::sleep(Duration::from_millis(50));
    }
    std::fs::remove_dir_all(&root).unwrap();
}
