#!/usr/bin/env bash
# Boots a Vanguard root filesystem in QEMU (arm64 "virt" board with a
# virtio GPU and tablet), to test init, services and the boot screen
# without the phone.
#
#   image/qemu-test.sh --kernel Image [--modules DIR] [--rootfs out/rootfs]
#                      [--seconds 25] [--screenshot shot.ppm] [--disk disk.img]
#
# --kernel   any arm64 Linux kernel image with virtio support
# --modules  a directory with .ko files and a modules.load list (e.g. for
#            virtio_gpu when the kernel has it as a module)
# --disk     a raw disk image attached as virtio-blk; if it has a GPT
#            partition named "super" (Android dynamic partitions), init maps
#            and mounts vendor_a and vendor_dlkm_a from it as on the phone
# Without --seconds QEMU runs until you quit (Ctrl-A X).
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
KERNEL="" MODULES="" RFS=$ROOT/out/rootfs SECONDS_TO_RUN="" SHOT="" DISK=""
while [ $# -gt 0 ]; do
	case "$1" in
	--kernel) KERNEL=$2; shift 2 ;;
	--modules) MODULES=$2; shift 2 ;;
	--rootfs) RFS=$2; shift 2 ;;
	--seconds) SECONDS_TO_RUN=$2; shift 2 ;;
	--screenshot) SHOT=$2; shift 2 ;;
	--disk) DISK=$2; shift 2 ;;
	*) sed -n '2,14p' "$0"; exit 2 ;;
	esac
done
[ -n "$KERNEL" ] && [ -d "$RFS" ] || { sed -n '2,14p' "$0"; exit 2; }

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
cp -a "$RFS" "$WORK/rootfs"
if [ -n "$MODULES" ]; then
	mkdir -p "$WORK/rootfs/lib/modules"
	cp -a "$MODULES/." "$WORK/rootfs/lib/modules/"
fi
# QEMU has no USB device controller or firmware partitions, and only has
# a super partition when --disk provides one.
LOGICAL='logical = []'
[ -n "$DISK" ] && LOGICAL='logical = ["vendor:/vendor", "vendor_dlkm:/vendor_dlkm", "odm:/odm"]'
BRINGUP=$(sed -n '/^\[bringup\]/,$p' "$RFS/etc/vanguard/init.toml" 2>/dev/null || true)
cat > "$WORK/rootfs/etc/vanguard/init.toml" <<TOML
hostname = "vanguard-qemu"
[usb]
serial_console = false
[partitions]
$LOGICAL
physical = []
$BRINGUP
TOML
# Serial shell on QEMU's console instead of USB.
sed -i 's#/dev/ttyGS0#/dev/ttyAMA0#' "$WORK/rootfs/etc/vanguard/services/console.toml"
rm -f "$WORK/rootfs/etc/vanguard/services/usbnet.toml"

cargo build --manifest-path "$ROOT/Cargo.toml" --release -p vg-bootimg -q
"$ROOT/target/release/vg-bootimg" cpio "$WORK/rootfs" "$WORK/ramdisk.cpio"

MON=$WORK/monitor.sock
ARGS=(
	-M virt -cpu cortex-a76 -smp 2 -m 1024
	-kernel "$KERNEL" -initrd "$WORK/ramdisk.cpio"
	-append "console=ttyAMA0 panic=-1 loglevel=6 androidboot.slot_suffix=_a ${QEMU_APPEND:-}"
	-device virtio-gpu-pci,xres=600,yres=1304
	-device virtio-tablet-pci
	-monitor "unix:$MON,server,nowait"
	-qmp "unix:$WORK/qmp.sock,server,nowait"
	-no-reboot
)
if [ -n "$DISK" ]; then
	ARGS+=(-drive "file=$DISK,if=none,id=disk0,format=raw,readonly=on" -device virtio-blk-pci,drive=disk0)
fi
if [ -z "$SECONDS_TO_RUN" ]; then
	exec qemu-system-aarch64 "${ARGS[@]}" -serial mon:stdio -display "${QEMU_DISPLAY:-gtk}"
fi

qemu-system-aarch64 "${ARGS[@]}" -serial "file:$WORK/serial.log" -display none &
QEMU=$!
mon() { printf '%s\n' "$1" | python3 -c '
import socket, sys
s = socket.socket(socket.AF_UNIX); s.connect(sys.argv[1]); s.sendall(sys.stdin.buffer.read()); s.recv(4096)
' "$MON"; }
# Absolute pointer events (the tablet ignores HMP's relative mouse_move).
touch() { python3 -c '
import json, socket, sys
s = socket.socket(socket.AF_UNIX); s.connect(sys.argv[1]); f = s.makefile("rw")
f.readline(); f.write(json.dumps({"execute": "qmp_capabilities"}) + "\n"); f.flush(); f.readline()
x, y, down = int(sys.argv[2]), int(sys.argv[3]), sys.argv[4] == "1"
ev = [{"type": "abs", "data": {"axis": "x", "value": x}}, {"type": "abs", "data": {"axis": "y", "value": y}},
      {"type": "btn", "data": {"button": "left", "down": down}}]
f.write(json.dumps({"execute": "input-send-event", "arguments": {"events": ev}}) + "\n"); f.flush(); f.readline()
' "$WORK/qmp.sock" "$@"; }
sleep "$SECONDS_TO_RUN"
if [ -n "$SHOT" ]; then
	# Touch the screen at about (40%, 60%), then capture it.
	touch 13107 19660 1; sleep 1
	mon "screendump $WORK/shot.ppm"; sleep 1
	cp "$WORK/shot.ppm" "$SHOT"
	touch 13107 19660 0
fi
mon "quit" 2>/dev/null || kill "$QEMU" 2>/dev/null || true
wait "$QEMU" || true
cat "$WORK/serial.log"
