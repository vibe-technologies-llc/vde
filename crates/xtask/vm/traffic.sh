#!/usr/bin/bash

if [ $$ -ne 1 ]; then
    echo "this is the first process of a virtual machine, and nothing else" >&2
    exit 1
fi

export PATH=/usr/bin

mount -t proc proc /proc
mount -t sysfs sys /sys

said() {
    tr ' ' '\n' < /proc/cmdline | sed -n "s/^vde\.$1=//p"
}

exec 8< "$(said helper)" 9< "$(said tests)"
mount -t devtmpfs dev /dev 2> /dev/null
exec > /dev/ttyS1 2>&1
modprobe -a overlay veth

mount -t tmpfs tmpfs /tmp
mount -t tmpfs tmpfs /run
mount -t cgroup2 cgroup /sys/fs/cgroup
mkdir -p /run/{changed,work,netns}
cat <&8 > /run/vde-helper
cat <&9 > /run/tests
chmod +x /run/vde-helper /run/tests
mount -t overlay overlay -o lowerdir=/etc,upperdir=/run/changed,workdir=/run/work /etc
rm -rf /etc/vde

ip link set lo up
ip netns add far
ip link add near type veth peer name far netns far
ip address add 10.9.0.1/24 dev near
ip address add fd09::1/64 dev near nodad
ip link set near up
ip -n far address add 10.9.0.2/24 dev far
ip -n far address add fd09::2/64 dev far nodad
ip -n far link set far up

if VDE_HELPER=/run/vde-helper timeout 50 /run/tests --test-threads 1 2>&1; then
    echo "vm: done"
else
    echo "vm: FAILED traffic"
fi

echo o > /proc/sysrq-trigger
sleep 5
