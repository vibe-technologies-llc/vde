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

exec 8< "$(said keeping)" 9< "$(said tests)"
mount -t devtmpfs dev /dev 2> /dev/null
exec > /dev/ttyS1 2>&1
modprobe -a overlay loop usb_storage nvme dm_crypt vfat nls_cp437 nls_iso8859_1 nls_utf8 udf isofs

mkdir -p /dev/shm
mount -t tmpfs tmpfs /dev/shm
mount -t tmpfs -o mode=1777 tmpfs /tmp
mount -t tmpfs tmpfs /run
mkdir -p /run/{changed,work,dbus,udisks2,lock}
cat <&8 > /run/keeping
cat <&9 > /run/tests
chmod +x /run/{keeping,tests}

mount -t overlay overlay -o lowerdir=/etc,upperdir=/run/changed,workdir=/run/work /etc
rm -f /etc/fstab /etc/crypttab
touch /etc/fstab /etc/crypttab
echo 0123456789abcdef0123456789abcdef > /etc/machine-id

for folder in /var /mnt /media; do
    mount -t tmpfs tmpfs $folder
done

ln -s /run /var/run
mkdir -p /var/lib/udisks2 /var/lib/dbus /var/tmp

dbus-daemon --system --fork
/usr/lib/systemd/systemd-udevd --daemon
udevadm trigger --action=add
udevadm settle
/usr/lib/udisks2/udisksd > /run/udisks.log 2>&1 &

for _ in {1..50}; do
    busctl --system status org.freedesktop.UDisks2 > /dev/null 2>&1 && break
    sleep 0.1
done

keeps_on_drives() {
    mkdir -p /mnt/kept

    for kind in btrfs ext4; do
        truncate -s 400M /run/$kind
        mkfs.$kind -q /run/$kind
        mkdir /mnt/kept/$kind
        options=loop
        [ $kind = btrfs ] && options=loop,user_subvol_rm_allowed
        mount -o $options /run/$kind /mnt/kept/$kind
        chown 1000:1000 /mnt/kept/$kind
    done

    for person in 1000 0; do
        VDE_KEEPING_DRIVES=/mnt/kept timeout 60 setpriv --reuid $person --regid $person --clear-groups \
            /run/keeping --ignored --test-threads 1 --nocapture || return 1
    done
}

failed=

keeps_on_drives 2>&1 || failed="backups on drives"

if ! timeout 80 /run/tests --test-threads 8 2>&1; then
    grep -v "inhibit\|^$" /run/udisks.log | tail -20
    failed="${failed:+$failed, }drives"
fi

if [ -n "$failed" ]; then
    echo "vm: FAILED $failed"
else
    echo "vm: done"
fi

echo o > /proc/sysrq-trigger
sleep 5
