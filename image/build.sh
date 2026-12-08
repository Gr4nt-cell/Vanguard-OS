#!/usr/bin/env bash
# Builds a bootable Vanguard OS image for the Xiaomi 17 Pro Max.
#
#   image/build.sh --stock-init-boot ~/backup/init_boot_a.img [--stage usb]
#
# Output in out/:
#   vanguard-init_boot[-STAGE].img  Vanguard's ramdisk in the phone's init_boot
#                      format (same compression as the stock init_boot,
#                      checked against the partition and the size the
#                      bootloader loads)
#   vanguard-boot.img  stock kernel + Vanguard ramdisk for `fastboot boot`
#                      (this phone's bootloader ignores it; kept for others)
#   ramdisk.cpio       the Vanguard root filesystem (Alpine + Vanguard)
#   rootfs/            the same tree, unpacked
#
# --stage usb         only vendor_boot modules + USB shell (first flash test)
# --stage partitions  also mount vendor partitions and firmware, read-only
# --stage full        everything (default)
# --tiny              USB shell only: init, vgctl and busybox (implies
#                     --stage usb); about 1 MB, fits any init_boot
# --probe POINT       reboot to fastboot on reaching POINT (start, mounts,
#                     first-stage, early-modules, partitions, second-stage,
#                     services): a phone that lands in fastboot proves Vanguard
#                     got that far, with no screen or logs needed
# --stock-vbmeta FILE the phone's vbmeta.img: refuse an init_boot larger than
#                     the size the bootloader reads from the partition
#
# RAMDISK_COMP=auto (default) uses the stock init_boot ramdisk's format. The
# bootloader puts our ramdisk right after the vendor_boot ramdisk, and the
# kernel cannot unpack a gzip or zstd ramdisk that follows an lz4-legacy one
# ("Initramfs unpacking failed: Decoding failed", then a panic).
#
# Needs: Linux (or WSL2 on Windows), rustup/cargo, curl, tar, gzip,
# sha256sum, zstd, lz4, and sudo (Alpine's package tool must run as root).
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT=$ROOT/out
CACHE=$ROOT/cache
TARGET=aarch64-unknown-linux-musl
ALPINE_MIRROR=${ALPINE_MIRROR:-https://dl-cdn.alpinelinux.org/alpine}
ALPINE_BRANCH=${ALPINE_BRANCH:-latest-stable}
# Extra Alpine packages on top of the minimal root filesystem.
# busybox-extras has telnetd and udhcpd for the USB network shell.
PACKAGES=${PACKAGES:-"busybox-extras wpa_supplicant iw iproute2 e2fsprogs"}
STOCK_BOOT=""
STOCK_INIT_BOOT=""
STOCK_VBMETA=""
TINY=0
STAGE=full
PROBE=""
# Size of the phone's init_boot partition (Xiaomi 17 Pro Max: 8 MiB).
INIT_BOOT_MAX=${INIT_BOOT_MAX:-8388608}

usage() {
	sed -n '2,34p' "$0" | sed 's/^# \{0,1\}//'
	echo "Options: --stock-init-boot FILE  --stock-boot FILE  --stock-vbmeta FILE  --stage usb|partitions|full  --tiny  --probe POINT"
	exit 2
}

while [ $# -gt 0 ]; do
	case "$1" in
	--stock-boot) STOCK_BOOT=$2; shift 2 ;;
	--stock-init-boot) STOCK_INIT_BOOT=$2; shift 2 ;;
	--stock-vbmeta) STOCK_VBMETA=$2; shift 2 ;;
	--stage) STAGE=$2; shift 2 ;;
	--tiny) TINY=1; STAGE=usb; shift ;;
	--probe) PROBE=$2; shift 2 ;;
	-h | --help) usage ;;
	*) echo "unknown option $1"; usage ;;
	esac
done

SUDO=""
[ "$(id -u)" -eq 0 ] || SUDO=sudo
step() { printf '\n==> %s\n' "$*"; }
case "$STAGE" in usb | partitions | full) ;; *) echo "--stage must be usb, partitions or full"; exit 2 ;; esac
case "$PROBE" in "" | start | mounts | early-modules | first-stage | partitions | second-stage | services) ;;
*) echo "--probe must be one of: start mounts early-modules first-stage partitions second-stage services"; exit 2 ;;
esac
for tool in cargo curl tar gzip sha256sum zstd lz4; do
	command -v "$tool" >/dev/null || { echo "missing tool: $tool"; exit 1; }
done
mkdir -p "$OUT" "$CACHE"

step "Building host tools"
cargo build --manifest-path "$ROOT/Cargo.toml" --release -p vg-bootimg
BOOTIMG=$ROOT/target/release/vg-bootimg

step "Building Vanguard for the phone ($TARGET)"
rustup target list --installed 2>/dev/null | grep -qx "$TARGET" || rustup target add "$TARGET"
cargo build --manifest-path "$ROOT/Cargo.toml" --release --target "$TARGET" \
	-p vg-init -p vg-display -p vg-netd -p vg-radiod -p vgctl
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
for b in vanguard-display vanguard-netd vanguard-radiod; do
	$SUDO install -D -m 755 "$BIN/$b" "$RFS/usr/libexec/vanguard/$b"
done
$SUDO install -D -m 755 "$BIN/vgctl" "$RFS/usr/bin/vgctl"
$SUDO cp -R "$ROOT/config/." "$RFS/"
# Private settings such as local/etc/vanguard/wifi.toml (git ignores local/).
[ -d "$ROOT/local" ] && $SUDO cp -R "$ROOT/local/." "$RFS/"
echo vanguard | $SUDO tee "$RFS/etc/hostname" >/dev/null
# The vendor ramdisk supplies /lib/modules; never ship our own there.
$SUDO rm -rf "$RFS/lib/modules"
if [ -n "$PROBE" ]; then
	echo "$PROBE" | $SUDO tee "$RFS/etc/vanguard/probe" >/dev/null
fi
# Trim what a phone RAM disk doesn't need (init_boot is only 8 MiB).
$SUDO rm -rf "$RFS/usr/sbin/eapol_test" "$RFS/usr/share/man" "$RFS/usr/share/doc" "$RFS/usr/share/info" "$RFS/var/cache/apk"/*
if [ "$STAGE" != full ]; then
	# Early test image: stop bring-up at $STAGE, hang instead of rebooting on
	# a kernel panic (so a hang and a reset look different), and run only
	# the USB shell services.
	printf '\n[bringup]\nstage = "%s"\nkernel_panic_reboot_secs = 0\n' "$STAGE" | $SUDO tee -a "$RFS/etc/vanguard/init.toml" >/dev/null
	$SUDO rm -f "$RFS/etc/vanguard/services/display.toml" "$RFS/etc/vanguard/services/netd.toml" "$RFS/etc/vanguard/services/radiod.toml"
fi

step "Packing the ramdisk"
PACK=$RFS
if [ "$PROBE" = start ]; then
	# The "start" probe needs nothing but init itself: a tiny ramdisk takes
	# size and Alpine out of the question.
	PACK=$OUT/probe-rootfs
	rm -rf "$PACK" && mkdir -p "$PACK/etc/vanguard"
	cp "$BIN/vanguard-init" "$PACK/init"
	echo start > "$PACK/etc/vanguard/probe"
elif [ "$TINY" = 1 ]; then
	# USB shell only: init, vgctl, busybox (+ extras) and the musl loader.
	PACK=$OUT/tiny-rootfs
	$SUDO rm -rf "$PACK" && mkdir -p "$PACK"
	(
		cd "$RFS"
		{
			echo init; echo sbin/vanguard-init; echo usr/bin/vgctl
			ls -d bin/busybox bin/busybox-extras lib/ld-musl-* lib/libc.musl-* 2>/dev/null || true
			find bin sbin usr/bin usr/sbin -type l
			ls -d etc/passwd etc/group etc/shadow etc/profile etc/hostname 2>/dev/null || true
			find etc/profile.d etc/vanguard usr/libexec/vanguard/usbnet.sh -type f
		} | while read -r f; do $SUDO cp -a --parents "$f" "$PACK/"; done
	)
	$SUDO mkdir -p "$PACK/dev" "$PACK/proc" "$PACK/sys" "$PACK/run" "$PACK/tmp" "$PACK/root"
fi
$SUDO "$BOOTIMG" cpio "$PACK" "$OUT/ramdisk.cpio"
$SUDO chown "$(id -u):$(id -g)" "$OUT/ramdisk.cpio"
STOCK_FORMAT=""
[ -z "$STOCK_INIT_BOOT" ] || STOCK_FORMAT=$("$BOOTIMG" ramdisk-format "$STOCK_INIT_BOOT")
RAMDISK_COMP=${RAMDISK_COMP:-auto}
if [ "$RAMDISK_COMP" = auto ]; then
	case "$STOCK_FORMAT" in
	gzip) RAMDISK_COMP=gzip ;;
	zstd) RAMDISK_COMP=zstd ;;
	*) RAMDISK_COMP=lz4 ;; # lz4-legacy, or no stock image given
	esac
fi
case "$RAMDISK_COMP" in
zstd)
	zstd -q -19 -f "$OUT/ramdisk.cpio" -o "$OUT/ramdisk.cpio.zst"
	INIT_RAMDISK=$OUT/ramdisk.cpio.zst
	;;
gzip)
	gzip -n -9 -c "$OUT/ramdisk.cpio" > "$OUT/ramdisk.cpio.gz"
	INIT_RAMDISK=$OUT/ramdisk.cpio.gz
	;;
lz4)
	# -l: the legacy lz4 format, the only lz4 the kernel unpacks.
	lz4 -l -12 -f -q "$OUT/ramdisk.cpio" "$OUT/ramdisk.cpio.lz4"
	INIT_RAMDISK=$OUT/ramdisk.cpio.lz4
	;;
*) echo "RAMDISK_COMP must be auto, lz4, gzip or zstd"; exit 2 ;;
esac
if [ -n "$STOCK_FORMAT" ]; then
	echo "stock init_boot ramdisk: $STOCK_FORMAT; ours: $RAMDISK_COMP"
	case "$STOCK_FORMAT:$RAMDISK_COMP" in
	lz4-legacy:lz4 | gzip:gzip | zstd:zstd) ;;
	*) echo "WARNING: this format differs from the stock ramdisk; the kernel will probably fail to unpack it. Test only." ;;
	esac
fi
ls -lh "$OUT/ramdisk.cpio" "$INIT_RAMDISK"
SUFFIX=""
[ "$STAGE" = full ] || SUFFIX="-$STAGE"
[ "$TINY" = 0 ] || SUFFIX="-tiny"
[ -z "$PROBE" ] || SUFFIX="$SUFFIX-probe-$PROBE"
SUFFIX="$SUFFIX-$RAMDISK_COMP"

if [ -n "$STOCK_BOOT" ]; then
	step "Building out/vanguard-boot.img from $STOCK_BOOT"
	"$BOOTIMG" info "$STOCK_BOOT"
	# rdinit= makes the kernel start Vanguard even if the bootloader also
	# loads Android's own ramdisk (from init_boot) on top of ours.
	gzip -n -9 -c "$OUT/ramdisk.cpio" > "$OUT/ramdisk.cpio.gz"
	"$BOOTIMG" pack --base "$STOCK_BOOT" --ramdisk "$OUT/ramdisk.cpio.gz" \
		--append-cmdline "rdinit=/sbin/vanguard-init" -o "$OUT/vanguard-boot.img"
fi
if [ -n "$STOCK_INIT_BOOT" ]; then
	step "Building the init_boot image from $STOCK_INIT_BOOT"
	"$BOOTIMG" info "$STOCK_INIT_BOOT"
	IB=$OUT/vanguard-init_boot$SUFFIX.img
	"$BOOTIMG" pack --base "$STOCK_INIT_BOOT" --ramdisk "$INIT_RAMDISK" -o "$IB"
	SIZE=$(stat -c %s "$IB")
	LIMIT=$INIT_BOOT_MAX
	WHY="the init_boot partition"
	if [ -n "$STOCK_VBMETA" ]; then
		# The bootloader reads only the size vbmeta records for init_boot;
		# anything past it would be cut off.
		LOADED=$("$BOOTIMG" avb-size "$STOCK_VBMETA" init_boot 2>/dev/null) || LOADED=""
		if [ -n "$LOADED" ] && [ "$LOADED" -lt "$LIMIT" ]; then
			LIMIT=$LOADED
			WHY="the $LOADED bytes vbmeta says the bootloader loads"
		fi
	fi
	if [ "$SIZE" -gt "$LIMIT" ]; then
		echo "ERROR: $IB is $SIZE bytes, larger than $WHY ($LIMIT). Do not flash it."
		rm -f "$IB"
		exit 1
	fi
	echo "$IB is $SIZE bytes (limit $LIMIT: $WHY)"
fi
if [ -z "$STOCK_BOOT" ] && [ -z "$STOCK_INIT_BOOT" ]; then
	echo
	echo "No --stock-init-boot given, so only the ramdisk was built."
fi
step "Done. Next: docs/BRINGUP.md"
