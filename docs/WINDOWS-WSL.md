# Building and booting from Windows with WSL

The build runs inside WSL (Linux). The phone is driven from normal Windows
with Google's `fastboot.exe`, which avoids passing USB through to WSL.
Everything you type in **WSL** goes in the Ubuntu window; everything in
**PowerShell** goes in a normal Windows PowerShell window.

## 1. One-time setup in WSL

```bash
sudo apt update
sudo apt install -y build-essential curl git zstd lz4
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
source ~/.cargo/env
```

`sudo` asks for your WSL (Linux) password, not your Windows one.

## 2. Get the code (in WSL)

Keep the repo in your WSL home folder, not under `/mnt/c`: building there is
much slower and file permissions break.

```bash
cd ~
git clone https://github.com/Gr4nt-cell/Vanguard-OS.git
cd Vanguard-OS
git checkout step2-rust-boot
```

(Once the pull request is merged, skip the `git checkout` line.)

## 3. One-time setup in Windows

1. Download **SDK Platform-Tools for Windows** from
   https://developer.android.com/tools/releases/platform-tools and unzip it
   so you have `C:\platform-tools\fastboot.exe`.
2. Plug the phone in, put it in fastboot mode (hold Power + Volume down, or
   `C:\platform-tools\adb reboot bootloader`), then in PowerShell:

   ```powershell
   cd C:\platform-tools
   .\fastboot devices
   ```

   You should see one line with a serial number. If the list is empty, open
   Device Manager, find the phone (often under "Other devices" with a yellow
   mark), and install the **Google USB Driver** from
   https://developer.android.com/studio/run/win-usb (Update driver → Browse →
   the unzipped `usb_driver` folder → "Android Bootloader Interface").

## 4. Find the right boot.img

Vanguard runs on your phone's own kernel, and the vendor drivers only load
into the exact kernel they were built for. So the `boot.img` must come from
the HyperOS build on the phone now (4.0.6.0.XPBCNXM.D01).

In PowerShell, with the phone in fastboot mode:

```powershell
.\fastboot getvar current-slot
```

It answers `a` or `b`. From your backup, take `boot_a.img` or `boot_b.img`
to match (or `boot.img` if the backup has only one). If your backup has no
boot image, the official fastboot ROM for 4.0.6.0.XPBCNXM.D01 has it at
`images/boot.img`.

Windows drives appear in WSL under `/mnt/c`. For example
`C:\Users\Grant\Backup\boot_a.img` is `/mnt/c/Users/Grant/Backup/boot_a.img`.

## 5. Build (in WSL)

```bash
cd ~/Vanguard-OS
image/build.sh --stock-boot /mnt/c/Users/Grant/Backup/boot_a.img
```

Change the path to wherever your file is. The first build downloads Rust
packages and Alpine Linux and takes several minutes. It should end with
`wrote .../out/vanguard-boot.img` and `Done`. Check that the stock image
details it printed say `header version : v4`.

Copy the result to your Windows desktop:

```bash
cp out/vanguard-boot.img "/mnt/c/Users/$(cmd.exe /c 'echo %USERNAME%' 2>/dev/null | tr -d '\r')/Desktop/"
```

## 6. Boot it (PowerShell)

This runs Vanguard from RAM only. Nothing is written to the phone.

```powershell
cd C:\platform-tools
.\fastboot boot $env:USERPROFILE\Desktop\vanguard-boot.img
```

Then follow [BRINGUP.md](BRINGUP.md) from step 4 ("What should happen").
To get back to HyperOS, hold Power for about 10 seconds.

## 7. Shell on the phone (Windows)

While Vanguard runs, the phone appears to Windows as a USB serial port:

1. Device Manager → **Ports (COM & LPT)** → "USB Serial Device (COM5)" (the
   number varies).
2. Install PuTTY (https://www.putty.org), choose **Serial**, enter `COM5`,
   speed `115200`, and Open. Press Enter to get a `#` prompt.

Or use the USB network: Windows gets 172.16.42.2 by itself, then in PowerShell
run `telnet 172.16.42.1` (turn on "Telnet Client" under Windows Features first).
