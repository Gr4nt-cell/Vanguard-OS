#!/usr/bin/env bash
# Builds every init_boot test image for the next flash session, in the order
# they should be tried:
#
#   image/build-probes.sh --stock-init-boot init_boot_a.img [--stock-vbmeta vbmeta_a.img]
#
#   1. vanguard-init_boot-tiny-probe-start-*.img        init runs at all
#   2. vanguard-init_boot-tiny-probe-first-stage-*.img  Android's module list loads
#   3. vanguard-init_boot-tiny-probe-early-modules-*.img  USB modules load
#   4. vanguard-init_boot-tiny-*.img                    USB shell (no probe)
#   5. vanguard-init_boot-usb-*.img                     full Alpine, USB shell
#
# A probe image lands in fastboot when Vanguard reaches that point. The
# compression follows the stock init_boot (RAMDISK_COMP overrides it).
# Images that do not fit are skipped with a message, not flashed.
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
ARGS=("$@")
built=()
run() {
	echo
	echo "######## build.sh $*"
	if "$ROOT/image/build.sh" "${ARGS[@]}" "$@"; then
		built+=("$*")
	else
		echo "######## skipped: $* (see the error above)"
	fi
}
run --tiny --probe start
run --tiny --probe first-stage
run --tiny --probe early-modules
run --tiny
run --stage usb
echo
echo "Built (${#built[@]}):"
ls -l "$ROOT"/out/vanguard-init_boot-*.img
