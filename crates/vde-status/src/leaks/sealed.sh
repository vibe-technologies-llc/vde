set -e
mount --make-rprivate /
mount -t tmpfs sealed /run
mkdir -p /run/dbus /run/NetworkManager /run/kept /run/etc/system-connections /run/netns /run/home
mount --bind /run/etc /etc/NetworkManager
mount --bind /run/kept /var/lib/NetworkManager
mount -t sysfs -o ro sealed /sys
test ! -e /run/dbus/system_bus_socket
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
X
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
touch /run/sealed
