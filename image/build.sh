#!/usr/bin/env bash
# Builds a bootable Vanguard OS image for the Xiaomi 17 Pro Max.
#
#   image/build.sh --stock-boot ~/backup/boot.img
#   image/build.sh --stock-boot ~/backup/boot.img --boot-screen
#       (shows the step-2 boot screen instead of the shell)
#
# Output in out/:
#   vanguard-boot.img  the phone's own (stock) kernel + the Vanguard ramdisk,
#                      for `fastboot boot` (runs from RAM, flashes nothing)
#   ramdisk.cpio.gz    the Vanguard root filesystem (Alpine + Vanguard)
#   rootfs/            the same tree, unpacked
#
# Needs: Linux (or WSL2 on Windows), rustup/cargo, curl, tar, gzip,
# sha256sum, and sudo (Alpine's package tool must run as root).
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT=$ROOT/out
CACHE=$ROOT/cache
TARGET=aarch64-unknown-linux-musl
ALPINE_MIRROR=${ALPINE_MIRROR:-https://dl-cdn.alpinelinux.org/alpine}
ALPINE_BRANCH=${ALPINE_BRANCH:-latest-stable}
# Extra Alpine packages on top of the minimal root filesystem.
PACKAGES=${PACKAGES:-"wpa_supplicant iw iproute2 e2fsprogs"}
STOCK_BOOT=""
STOCK_INIT_BOOT=""
BOOT_SCREEN=0

usage() {
	sed -n '2,17p' "$0" | sed 's/^# \{0,1\}//'
	echo "Options: --stock-boot FILE (required for the boot image)  --stock-init-boot FILE (optional)"
	echo "         --boot-screen (step-2 boot screen instead of the shell)"
	exit 2
}

while [ $# -gt 0 ]; do
	case "$1" in
	--stock-boot) STOCK_BOOT=$2; shift 2 ;;
	--stock-init-boot) STOCK_INIT_BOOT=$2; shift 2 ;;
	--boot-screen) BOOT_SCREEN=1; shift ;;
	-h | --help) usage ;;
	*) echo "unknown option $1"; usage ;;
	esac
done

SUDO=""
[ "$(id -u)" -eq 0 ] || SUDO=sudo
step() { printf '\n==> %s\n' "$*"; }
for tool in cargo curl tar gzip sha256sum; do
	command -v "$tool" >/dev/null || { echo "missing tool: $tool"; exit 1; }
done
mkdir -p "$OUT" "$CACHE"

step "Building host tools"
cargo build --manifest-path "$ROOT/Cargo.toml" --release -p vg-bootimg
BOOTIMG=$ROOT/target/release/vg-bootimg

step "Building Vanguard for the phone ($TARGET)"
rustup target list --installed 2>/dev/null | grep -qx "$TARGET" || rustup target add "$TARGET"
cargo build --manifest-path "$ROOT/Cargo.toml" --release --target "$TARGET" \
	-p vg-init -p vg-display -p vg-shell -p vg-netd -p vg-radiod -p vgctl
BIN=$ROOT/target/$TARGET/release

step "Fetching Alpine Linux ($ALPINE_BRANCH, aarch64)"
REL=$ALPINE_MIRROR/$ALPINE_BRANCH/releases/aarch64
curl -fsSL "$REL/latest-releases.yaml" -o "$CACHE/latest-releases.yaml"
read -r MINI_FILE MINI_SHA < <(awk '
	/flavor:/ { flavor = $2 }
	flavor == "alpine-minirootfs" && /^ *file:/ { file = $2 }
	flavor == "alpine-minirootfs" && /^ *sha256:/ { print file, $2; exit }
' "$CACHE/latest-releases.yaml") || true
[ -n "${MINI_FILE:-}" ] || { echo "could not find the minirootfs in latest-releases.yaml"; exit 1; }
[ -f "$CACHE/$MINI_FILE" ] || curl -fSL "$REL/$MINI_FILE" -o "$CACHE/$MINI_FILE"
echo "$MINI_SHA  $CACHE/$MINI_FILE" | sha256sum -c -

HOST_ARCH=$(uname -m)
APK=$CACHE/apk.static-$HOST_ARCH
if [ ! -x "$APK" ]; then
	IDX=$ALPINE_MIRROR/$ALPINE_BRANCH/main/$HOST_ARCH
	curl -fsSL "$IDX/APKINDEX.tar.gz" -o "$CACHE/APKINDEX-$HOST_ARCH.tar.gz"
	# Extract to a file first: piping tar into an awk that exits early kills
	# tar with SIGPIPE, which `set -o pipefail` turns into a failed build.
	tar -xzf "$CACHE/APKINDEX-$HOST_ARCH.tar.gz" -C "$CACHE" APKINDEX
	VER=$(awk '/^P:/ { p = substr($0, 3) } /^V:/ && p == "apk-tools-static" { print substr($0, 3); exit }' "$CACHE/APKINDEX")
	[ -n "$VER" ] || { echo "apk-tools-static not found for $HOST_ARCH"; exit 1; }
	curl -fSL "$IDX/apk-tools-static-$VER.apk" -o "$CACHE/apk-tools-static.apk"
	rm -rf "$CACHE/apk-x" && mkdir -p "$CACHE/apk-x"
	tar --ignore-zeros -xzf "$CACHE/apk-tools-static.apk" -C "$CACHE/apk-x" 2>/dev/null || true
	install -m 755 "$CACHE/apk-x/sbin/apk.static" "$APK"
fi

step "Assembling the root filesystem"
RFS=$OUT/rootfs
$SUDO rm -rf "$RFS"
mkdir -p "$RFS"
$SUDO tar -xzf "$CACHE/$MINI_FILE" -C "$RFS"
# Package scripts are skipped: they are aarch64 programs and this machine
# may not run them. Nothing in this list needs them to work.
# apk-tools 3 will not create its cache directory itself.
mkdir -p "$CACHE/apk-cache"
$SUDO "$APK" --root "$RFS" --arch aarch64 --no-scripts --update-cache \
	--cache-dir "$CACHE/apk-cache" add $PACKAGES

$SUDO install -D -m 755 "$BIN/vanguard-init" "$RFS/init"
$SUDO install -D -m 755 "$BIN/vanguard-init" "$RFS/sbin/vanguard-init"
for b in vanguard-display vanguard-shell vanguard-netd vanguard-radiod; do
	$SUDO install -D -m 755 "$BIN/$b" "$RFS/usr/libexec/vanguard/$b"
done
$SUDO install -D -m 755 "$BIN/vgctl" "$RFS/usr/bin/vgctl"
$SUDO cp -R "$ROOT/config/." "$RFS/"
if [ "$BOOT_SCREEN" = 1 ]; then
	# Only one UI can own the screen: the boot screen instead of the shell.
	$SUDO sed -i 's/^enabled = false/enabled = true/' "$RFS/etc/vanguard/services/display.toml"
	echo 'enabled = false' | $SUDO tee -a "$RFS/etc/vanguard/services/shell.toml" >/dev/null
fi
# Private settings such as local/etc/vanguard/wifi.toml (git ignores local/).
[ -d "$ROOT/local" ] && $SUDO cp -R "$ROOT/local/." "$RFS/"
echo vanguard | $SUDO tee "$RFS/etc/hostname" >/dev/null
# The vendor ramdisk supplies /lib/modules; never ship our own there.
$SUDO rm -rf "$RFS/lib/modules"

step "Packing the ramdisk"
$SUDO "$BOOTIMG" cpio "$RFS" "$OUT/ramdisk.cpio"
$SUDO chown "$(id -u):$(id -g)" "$OUT/ramdisk.cpio"
gzip -n -9 -f "$OUT/ramdisk.cpio"
ls -lh "$OUT/ramdisk.cpio.gz"

if [ -n "$STOCK_BOOT" ]; then
	step "Building out/vanguard-boot.img from $STOCK_BOOT"
	"$BOOTIMG" info "$STOCK_BOOT"
	# rdinit= makes the kernel start Vanguard even if the bootloader also
	# loads Android's own ramdisk (from init_boot) on top of ours.
	"$BOOTIMG" pack --base "$STOCK_BOOT" --ramdisk "$OUT/ramdisk.cpio.gz" \
		--append-cmdline "rdinit=/sbin/vanguard-init" -o "$OUT/vanguard-boot.img"
fi
if [ -n "$STOCK_INIT_BOOT" ]; then
	step "Building out/vanguard-init_boot.img from $STOCK_INIT_BOOT (fallback, see docs/BRINGUP.md)"
	"$BOOTIMG" pack --base "$STOCK_INIT_BOOT" --ramdisk "$OUT/ramdisk.cpio.gz" -o "$OUT/vanguard-init_boot.img"
fi
if [ -z "$STOCK_BOOT" ]; then
	echo
	echo "No --stock-boot given, so only the ramdisk was built."
	echo "Pass the boot.img from your backup to get out/vanguard-boot.img."
fi
step "Done. Next: docs/BRINGUP.md"
