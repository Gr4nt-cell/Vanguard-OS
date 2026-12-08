if [ -t 0 ] && [ -z "$VANGUARD_BANNER" ]; then
	export VANGUARD_BANNER=1
	echo "Vanguard OS (bring-up shell). Try: vgctl status, dmesg | tail, ls /run/log"
	echo "Back to fastboot: vgctl reboot bootloader"
fi
