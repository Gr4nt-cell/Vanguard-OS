# First boot on the Xiaomi 17 Pro Max

This runs Vanguard **from RAM** with `fastboot boot`. Nothing is written to
the phone: the vendor partitions are mounted read-only (ext4 with journal
replay off), user data is never mounted, and a normal reboot returns to
HyperOS.

**Never relock the bootloader.** China models can't be unlocked again.

## 1. What you need

- A Linux computer, or WSL2 on Windows (the build uses Linux tools). On Windows, follow [WINDOWS-WSL.md](WINDOWS-WSL.md) instead of this page for steps 1 to 5.
- Rust (`rustup`), `curl`, `tar`, `gzip`, `sudo`.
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
3. The Vanguard lock screen: date, a big clock, and a status card for
   Wi-Fi and the modem. Swipe up to unlock. The **System** app on the home
   screen shows the same four hardware rows as the step-2 boot screen
   (display, touch, Wi-Fi, modem). The power button turns the screen off
   and on. (The clock may read 1970 until network time is added.)

   If the shell misbehaves, build with `image/build.sh --stock-boot ...
   --boot-screen` to get the plain step-2 boot screen instead: it draws a
   circle under your finger, which is the simplest touch test.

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
| Picture appears but touches do nothing or land in the wrong place | Touch panel is rotated or scaled differently from the screen | Send `cat /run/log/*.log` and a photo; it is a one-line fix |
| Black screen and no USB device | Init didn't get far enough | We add an earlier debug path; nothing to fix on the phone |

### Why the boot image sets `rdinit=`

Some bootloaders load Android's own ramdisk from `init_boot` even during
`fastboot boot`, on top of ours, so Android's `/init` replaces Vanguard's.
`vanguard-boot.img` therefore adds `rdinit=/sbin/vanguard-init` to the kernel
command line: if our files are in memory at all, the kernel starts Vanguard
instead of Android. If the phone still boots HyperOS with this image, the
bootloader is dropping our ramdisk entirely, and the fallback below is next.

### Fallback: flashing `init_boot` (do not do this without checking first)

Phones that launched with Android 13 or later keep the first-stage ramdisk
in a separate `init_boot` partition, and some bootloaders take the ramdisk
from there even during `fastboot boot`. If that happens, the next try is to
flash Vanguard's ramdisk to `init_boot` of the active slot. That is
reversible (flash the backup `init_boot.img` back from fastboot), but it
does write to the phone, so we will agree on it in the project thread first.
`image/build.sh --stock-init-boot /path/to/backup/init_boot.img` already
builds `out/vanguard-init_boot.img` for it.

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
   ─▶ start services: shell, netd, radiod, console, usbnet
```

The root filesystem is the RAM disk itself (Alpine + Vanguard), so nothing
on the phone's storage is needed or changed.
