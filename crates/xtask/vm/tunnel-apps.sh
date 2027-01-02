#!/usr/bin/bash
set -e

if [ $$ -ne 1 ]; then
    echo "this is the first process of a virtual machine, and nothing else" >&2
    exit 1
fi

export PATH=/usr/sbin:/usr/bin:/sbin:/bin

mount -t proc proc /proc
mount -t sysfs sys /sys

said() {
    tr ' ' '\n' < /proc/cmdline | sed -n "s/^vde\.$1=//p"
}

exec 8< "$(said helper)" 9< "$(said tests)"
mount -t devtmpfs dev /dev 2> /dev/null || true
exec > /dev/ttyS1 2>&1

echo "vm: kernel $(uname -r)"
modprobe -a overlay veth dummy wireguard || true

mount -t tmpfs tmpfs /tmp
mount -t tmpfs tmpfs /run
mount -t cgroup2 cgroup /sys/fs/cgroup
mount -t bpf bpffs /sys/fs/bpf

mkdir -p /run/{changed,work,netns,dbus,NetworkManager,kept,etc/system-connections,home}
cat <&8 > /run/vde-helper
cat <&9 > /run/tests
chmod +x /run/vde-helper /run/tests

mount -t overlay overlay -o lowerdir=/etc,upperdir=/run/changed,workdir=/run/work /etc
rm -rf /etc/vde
mount --bind /run/etc /etc/NetworkManager
mount --bind /run/kept /var/lib/NetworkManager

cat > /run/bus.conf <<'X'
<busconfig>
<type>system</type>
<listen>unix:path=/run/dbus/system_bus_socket</listen>
<auth>EXTERNAL</auth>
<policy context="default">
<allow user="*"/><allow own="*"/>
<allow send_type="method_call"/><allow send_type="signal"/>
<allow send_type="method_return"/><allow send_type="error"/>
<allow receive_type="method_call"/><allow receive_type="signal"/>
<allow receive_type="method_return"/><allow receive_type="error"/>
</policy>
</busconfig>
X

cat > /etc/NetworkManager/NetworkManager.conf <<'X'
[main]
auth-polkit=false
dns=default
rc-manager=unmanaged
plugins=keyfile
no-auto-default=*

[device]
match-device=interface-name:eth0
managed=1
X

if [ -x /usr/lib/systemd/systemd-udevd ]; then
    /usr/lib/systemd/systemd-udevd --daemon
fi

ip link set lo up
dbus-daemon --config-file=/run/bus.conf --fork
ip link add eth0 type veth peer name out0
ip netns add outside
ip link set out0 netns outside
ip netns exec outside sh -ec '
ip link set lo up
echo 1 > /proc/sys/net/ipv4/ip_forward
echo 1 > /proc/sys/net/ipv6/conf/all/forwarding
ip addr add 192.168.77.1/24 dev out0
ip addr add 2001:db8:77::1/64 dev out0 nodad
ip addr add 198.51.100.9/32 dev lo
ip addr add 2001:db8:9::9/128 dev lo
ip addr add 203.0.113.5/32 dev lo
ip link set out0 up'
if command -v udevadm >/dev/null 2>&1; then
    udevadm trigger --subsystem-match=net --action=add || true
    udevadm settle --timeout=5 || true
fi
touch /run/sealed

if VDE_HELPER=/run/vde-helper XDG_CONFIG_HOME=/run/home timeout 150 /run/tests --ignored --exact --nocapture leaks::per_app_ebpf_steering_and_zero_gap_in_vm 2>&1; then
    echo "vm: done"
else
    echo "vm: FAILED tunnel-apps"
fi

echo o > /proc/sysrq-trigger
sleep 5
