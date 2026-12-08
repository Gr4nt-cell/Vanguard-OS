# First boot on the Xiaomi 17 Pro Max

Vanguard boots from the phone's `init_boot` partition (see "Flashing
init_boot" below; `fastboot boot` turned out not to work on this phone).
Only `init_boot` is written. The vendor partitions are mounted read-only
(ext4 with journal replay off), user data is never mounted, and flashing
the backup `init_boot` restores HyperOS.

**Never relock the bootloader.** China models can't be unlocked again.

## 1. What you need

- A Linux computer, or WSL2 on Windows (the build uses Linux tools). On Windows, follow [WINDOWS-WSL.md](WINDOWS-WSL.md) instead of this page for steps 1 to 5.
- Rust (`rustup`), `curl`, `tar`, `gzip`, `zstd`, `lz4`, `sudo`.
- Android platform-tools (`adb`, `fastboot`) on the computer you plug the phone into.
- **The `boot.img` from your backup, for the HyperOS build that is installed now**
  (4.0.6.0.XPBCNXM.D01). Vanguard uses that kernel, and the vendor kernel
  modules only load into the exact kernel they were built for. If your backup
  has `boot_a.img` and `boot_b.img`, use the one for the active slot:

  ```
  adb reboot bootloader
  fastboot getvar current-slot
  ```

## 2. Optional: your Wi-Fi network

Create `local/etc/vanguard/wifi.toml` in the repo (git ignores `local/`):

```toml
interface = "wlan0"
[[network]]
ssid = "YourNetwork"
psk = "YourPassword"
```

## 3. Build

```
git clone https://github.com/Gr4nt-cell/Vanguard-OS && cd Vanguard-OS
image/build.sh --stock-boot /path/to/backup/boot.img
```

It prints the stock image's details (check it says header v4 and an
Android 16/17 patch level) and writes `out/vanguard-boot.img`.

## 4. Boot it (RAM only)

With the phone in fastboot mode (`adb reboot bootloader`, or hold
Power + Volume down):

```
fastboot boot out/vanguard-boot.img
```

What should happen, in order:

1. The Xiaomi unlocked-bootloader warning, as usual.
2. The screen may go black for 5 to 20 seconds while vendor modules load.
3. The Vanguard boot screen: logo, and four status rows (display, touch,
   Wi-Fi, modem). Touch the screen: a circle follows your finger and the
   touch row turns green.

To get back to HyperOS: `vgctl reboot` from the shell below, or hold Power
for about 10 seconds. To get back to fastboot: `vgctl reboot bootloader`.

## 5. Shell over USB

Leave the USB cable in. Vanguard offers two ways in:

- **Serial console** (works on any OS)
  - Linux: `sudo screen /dev/ttyACM0 115200` (or `picocom /dev/ttyACM0`)
  - macOS: `screen /dev/tty.usbmodem* 115200`
  - Windows: find "USB Serial Device (COMx)" in Device Manager, open it in PuTTY (Serial, 115200)
- **USB network**: the computer gets 172.16.42.2 by DHCP, then `telnet 172.16.42.1`

Then run and send back the output of:

```
vgctl status
dmesg | grep -i -E 'vanguard|error|fail' | tail -80
cat /run/log/*.log | tail -60
ls /sys/class/remoteproc/ /sys/class/net/ /dev/dri/ /dev/input/
```

## 6. If it doesn't work

| What you see | What it means | Next |
|---|---|---|
| `fastboot boot` errors out | The bootloader refused the image | Send the exact message |
| Phone boots straight into HyperOS | The bootloader ignored our ramdisk, or Vanguard crashed and the phone rebooted | Check `lsusb` (Linux) or Device Manager during boot for a "Vanguard OS" USB device; send what you see |
| Stays on the Xiaomi logo / black, but the USB shell works | Display driver didn't take our mode | Run the commands in step 5 |
| Black screen and no USB device | Init didn't get far enough | We add an earlier debug path; nothing to fix on the phone |

### Result on this phone: `fastboot boot` does not work

Tested on HyperOS 4.0.6.0.XPBCNXM.D01: `fastboot boot` is accepted, but the
bootloader ignores both the ramdisk and the command line of the image it is
given (`/proc/cmdline` showed only Android's), and HyperOS starts. The image
sets `rdinit=/sbin/vanguard-init` in case another bootloader loads both
ramdisks, but on this phone the path is flashing `init_boot` instead.

### Flashing `init_boot` (ask in the project thread first)

`init_boot` holds only Android's first-stage ramdisk. Replacing it with
Vanguard's on the active slot boots Vanguard; flashing the backup back from
fastboot undoes it. Fastboot itself lives in the bootloader, so it keeps
working whatever Vanguard does.

Why the first flashes stayed silent: the bootloader loads the
`vendor_boot` ramdisk (lz4, legacy format) and puts ours right after it.
The kernel cannot unpack a gzip or zstd ramdisk that follows an lz4-legacy
one: it logs "Initramfs unpacking failed: Decoding failed" and panics before
any of our code runs (reproduced in QEMU). The build now uses the stock
`init_boot` ramdisk's own format (lz4 legacy) unless `RAMDISK_COMP` says
otherwise.

Build every test image at once, then flash them in this order and stop at
the first one that does not behave as described:

```
image/build-probes.sh --stock-init-boot /path/to/backup/init_boot_a.img \
    --stock-vbmeta /path/to/backup/vbmeta_a.img
```

| Image (in `out/`) | Expected if it works |
|---|---|
| `vanguard-init_boot-tiny-probe-start-lz4.img` | Phone lands in fastboot (or reboots over and over: before vendor drivers load, "reboot to fastboot" can become a plain reboot) |
| `vanguard-init_boot-tiny-probe-first-stage-lz4.img` | Lands in fastboot after Android's own first-stage module list loaded |
| `vanguard-init_boot-tiny-probe-early-modules-lz4.img` | Lands in fastboot after the USB controller modules loaded |
| `vanguard-init_boot-tiny-lz4.img` | USB serial port and USB network appear (step 5) |
| `vanguard-init_boot-usb-lz4.img` | Same, with all of Alpine (skipped if too big) |

Each one:

```
fastboot flash init_boot_a out/<image>
fastboot reboot
```

`--stock-vbmeta` makes the build refuse an image larger than the size the
bootloader reads from `init_boot` (vbmeta records it; anything past it
would be cut off). `vg-bootimg avb-info vbmeta_a.img` shows that size.
The `usb` stage images set the kernel to hang rather than reboot on a
panic, so "stuck on the logo" (a kernel panic) and "boot loop" (a reset)
look different.

To undo, from fastboot (Power + Volume down):

```
fastboot flash init_boot_a /path/to/backup/init_boot_a.img
fastboot reboot
```

Then `--stage partitions`, then the full image.

## What is expected to need work

This is the first contact with real hardware, so plan on a few rounds:

- **Display:** Qualcomm's display driver may want atomic modesetting or a
  panel power-on that Android's display service normally does.
- **Wi-Fi:** the Wi-Fi driver may be loaded by Android init scripts rather
  than `modules.load`, and may want Qualcomm's `cnss-daemon`. `wifi.toml`
  has a `modules` list for the first case.
- **Modem:** the modem may boot and then stop because Qualcomm's
  `rmt_storage`/`tftp_server` helpers (Android programs) aren't running.
  Those and calls/SMS (radio HAL over binder) are the next PR.
- **First-stage modules:** these come from the `vendor_boot` ramdisk, which
  the bootloader loads next to ours. If storage isn't found, we'll copy them
  from your `vendor_boot` backup into our ramdisk.

## How the boot works

```
bootloader ─▶ stock GKI kernel ─▶ vendor_boot ramdisk + Vanguard ramdisk
                                   │
                                   ▼
                     /init = vanguard-init (Rust, PID 1)
   mount /proc /sys /dev ─▶ load first-stage modules ─▶ USB console
   ─▶ read super metadata ─▶ dm-linear vendor_a, vendor_dlkm_a, odm_a (read-only)
   ─▶ mount modem/dsp/bluetooth firmware (read-only) ─▶ link /lib/firmware
   ─▶ load vendor_dlkm modules (display, touch, Wi-Fi, modem drivers)
   ─▶ start services: display, netd, radiod, console, usbnet
```

The root filesystem is the RAM disk itself (Alpine + Vanguard), so nothing
on the phone's storage is needed or changed.
