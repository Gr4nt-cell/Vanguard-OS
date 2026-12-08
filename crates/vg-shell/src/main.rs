//! vanguard-shell: the shell on the phone (or in QEMU), drawing straight to
//! the panel with DRM/KMS and reading the touchscreen and power button.

#[cfg(target_os = "linux")]
mod device;

#[cfg(target_os = "linux")]
fn main() {
    device::main();
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("vanguard-shell runs on the phone. On this computer use: cargo run -p vg-shell-desktop");
    std::process::exit(1);
}
