#!/bin/sh
# Waits for the USB network interface, gives it 172.16.42.1, hands the
# computer 172.16.42.2 by DHCP, and serves a root telnet shell on it only.
for i in $(seq 1 30); do
	[ -e /sys/class/net/usb0 ] && break
	sleep 1
done
[ -e /sys/class/net/usb0 ] || { echo "usb0 not present"; sleep 3600; exit 1; }
ip addr add 172.16.42.1/24 dev usb0 2>/dev/null
ip link set usb0 up
cat > /run/udhcpd-usb0.conf <<CONF
start 172.16.42.2
end 172.16.42.2
interface usb0
option subnet 255.255.255.0
lease_file /run/udhcpd-usb0.leases
CONF
touch /run/udhcpd-usb0.leases
udhcpd /run/udhcpd-usb0.conf
exec telnetd -F -b 172.16.42.1 -l /bin/sh
