# Vanguard OS

A new phone OS for the Xiaomi 17 Pro Max (2509FPN0BC, Snapdragon 8 Elite Gen 5),
with an iOS-inspired but original look.

- **Kernel:** the phone's own Linux kernel (Android GKI 6.12) and Xiaomi's vendor
  drivers, unchanged.
- **Base:** Alpine Linux (musl, busybox, apk packages).
- **Vanguard itself:** written in Rust. Init, services, the boot screen today;
  the compositor, shell and apps next.

<img src="docs/boot-screen-qemu.png" width="240" alt="Vanguard boot screen in QEMU, with a finger touching the screen">

*The boot screen running in QEMU, with a touch at 40%/60%.*

## What is here (step 2: first boot)

| Crate | Binary | Does |
|---|---|---|
| `vg-init` | `vanguard-init` | PID 1. Mounts kernel filesystems, loads vendor kernel modules, maps the vendor partitions out of Android's `super` partition (read-only), links firmware, starts a USB serial console, then supervises services with restart backoff. |
| `vg-display` | `vanguard-display` | Boot screen. Drives the panel with DRM/KMS (fbdev fallback), shows live status for display, touch, Wi-Fi and modem, and draws a circle under every finger. |
| `vg-netd` | `vanguard-netd` | Wi-Fi: powers the chip, waits for `wlan0`, runs `wpa_supplicant` + DHCP, shows the IP address. |
| `vg-radiod` | `vanguard-radiod` | Modem, first half: mounts binderfs and boots the modem processor from the phone's own firmware. Calls and SMS come next. |
| `vgctl` | `vgctl` | `vgctl status`, `vgctl reboot bootloader`, `vgctl poweroff`. |
| `vg-lp` | (library) | Reads Android dynamic-partition metadata and creates device-mapper mappings. |
| `vg-service` | (library) | Service files, start ordering, restart backoff. |
| `vg-bootimg` | `vg-bootimg` | Reads and writes Android boot images (v3/v4) and initramfs archives. |
| `vg-sys` | (library) | Shared syscalls: logging to the kernel log, mounts, module loading, status files. |

Services are TOML files in [`config/etc/vanguard/services`](config/etc/vanguard/services).

## Build and try it

- Phone: **[docs/BRINGUP.md](docs/BRINGUP.md)** has the exact commands. The first
  test uses `fastboot boot`, which runs Vanguard from RAM and flashes nothing.
- Computer only: `cargo test`, and `image/qemu-test.sh` boots the same root
  filesystem in QEMU.

## Layout

```
crates/     Rust workspace (one crate per component)
config/     files copied into the root filesystem (/etc/vanguard ...)
image/      build.sh (Alpine rootfs + boot.img), qemu-test.sh
docs/       bring-up guide
```
