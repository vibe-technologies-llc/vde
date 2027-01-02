#!/usr/bin/bash

if [ $$ -ne 1 ]; then
    echo "this is the first process of a virtual machine, and nothing else" >&2
    exit 1
fi

export PATH=/usr/bin:/usr/sbin

mount -t proc proc /proc
mount -t sysfs sys /sys

said() {
    tr ' ' '\n' < /proc/cmdline | sed -n "s/^vde\.$1=//p"
}

exec 8< "$(said helper)" 9< "$(said tests)"
mount -t devtmpfs dev /dev 2> /dev/null
exec > /dev/ttyS1 2>&1
modprobe -a overlay nfs nfsv3 nfsv4 nfsd

mount -t tmpfs tmpfs /tmp
mount -t tmpfs tmpfs /run
mkdir -p /run/{changed,work,export}
cat <&8 > /run/vde-helper
cat <&9 > /run/tests
chmod +x /run/vde-helper /run/tests
mount -t overlay overlay -o lowerdir=/etc,upperdir=/run/changed,workdir=/run/work /etc

ip link set lo up

echo "hello over nfs" > /run/export/hello.txt
chmod 755 /run/export
chmod 644 /run/export/hello.txt

if ! command -v rpc.nfsd > /dev/null || ! command -v exportfs > /dev/null; then
    echo "nfs-utils (rpc.nfsd and exportfs) is not installed in this image"
    echo "vm: FAILED nfs"
    echo o > /proc/sysrq-trigger
    sleep 5
fi

mount -t nfsd nfsd /proc/fs/nfsd
mount -t tmpfs tmpfs /var/lib/nfs
mkdir -p /var/lib/nfs/v4recovery
echo "/run/export 127.0.0.1(rw,sync,no_subtree_check,no_root_squash,fsid=0)" > /etc/exports

if command -v rpcbind > /dev/null; then
    rpcbind
fi

exportfs -ra
rpc.mountd -p 20048
rpc.nfsd --grace-time 10 --lease-time 10 2

if VDE_HELPER=/run/vde-helper timeout 50 /run/tests --test-threads 1 an_nfs_share_is_mounted_and_unmounted_in_a_vm 2>&1; then
    echo "vm: done"
else
    echo "vm: FAILED nfs"
fi

echo o > /proc/sysrq-trigger
sleep 5
