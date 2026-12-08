# Vanguard OS

A new phone OS for the Xiaomi 17 Pro Max (2509FPN0BC, Snapdragon 8 Elite Gen 5),
with an iOS-inspired but original look.

- **Kernel:** the phone's own Linux kernel (Android GKI 6.12) and Xiaomi's vendor
  drivers, unchanged.
- **Base:** Alpine Linux (musl, busybox, apk packages).
- **Vanguard itself:** written in Rust. Init, services, and the shell (lock
  screen, home screen, app switcher) today; the ported dialer and browser next.

| Lock | Home | Recents |
|---|---|---|
| <img src="docs/shell/lock.png" width="200" alt="Vanguard lock screen"> | <img src="docs/shell/home.png" width="200" alt="Vanguard home screen"> | <img src="docs/shell/recents.png" width="200" alt="Vanguard app switcher"> |

*The shell, rendered by `cargo run -p vg-shell-desktop -- --snapshot`. The
design language, gestures and how to try it are in
[docs/SHELL.md](docs/SHELL.md).*

## Step 3: the shell

| Crate | Binary | Does |
|---|---|---|
| `vg-shell` | `vanguard-shell` | Lock screen, home screen, Recents app switcher, status bar, and built-in Settings, Clock, Calculator and System apps. Draws straight to the panel. Started by init in place of the boot screen. |
| `vg-gfx` | (library) | Software renderer: anti-aliased shapes, gradients, frosted glass, scaled images, Inter text. |
| `vg-panel` | (library) | DRM/KMS and fbdev output, touch and power-button input (moved out of `vg-display`). |
| `vg-shell-desktop` | `vanguard-shell-desktop` | The shell in a desktop window (mouse as finger), plus `--snapshot` and `--bench`. |

Apps on the home screen are TOML files in
[`config/etc/vanguard/apps`](config/etc/vanguard/apps).

## Step 2: first boot

| Crate | Binary | Does |
|---|---|---|
| `vg-init` | `vanguard-init` | PID 1. Mounts kernel filesystems, loads vendor kernel modules, maps the vendor partitions out of Android's `super` partition (read-only), links firmware, starts a USB serial console, then supervises services with restart backoff. |
| `vg-display` | `vanguard-display` | Boot screen. Drives the panel with DRM/KMS (fbdev fallback), shows live status for display, touch, Wi-Fi and modem, and draws a circle under every finger. Off by default since step 3; `image/build.sh --boot-screen` brings it back. |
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
- Computer only: `cargo run -p vg-shell-desktop --release` opens the shell in
  a window; `cargo test` runs the tests; `image/qemu-test.sh` boots the same
  root filesystem in QEMU.

## Layout

```
crates/     Rust workspace (one crate per component)
config/     files copied into the root filesystem (/etc/vanguard ...)
image/      build.sh (Alpine rootfs + boot.img), qemu-test.sh
docs/       bring-up guide
```
