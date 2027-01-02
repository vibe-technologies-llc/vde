#!/usr/bin/bash

if [ $$ -ne 1 ]; then
    echo "this is the first process of a virtual machine, and nothing else" >&2
    exit 1
fi

export PATH=/usr/bin
root=/run

mount -t proc proc /proc
mount -t sysfs sys /sys

said() {
    tr ' ' '\n' < /proc/cmdline | sed -n "s/^vde\.$1=//p"
}

scripts=$(dirname "$0")
programs=$(said programs)
packaging=$scripts/../../../packaging

modprobe -a overlay uhid virtio_gpu

exec 8< "$scripts" 9< "$programs"
mount -t tmpfs tmpfs $root
mkdir -p $root/{usr,etc,var,run,proc,sys,dev,tmp,root,home,upper,work,vde/scripts,vde/programs}
chmod 1777 $root/tmp

for link in bin lib lib64 sbin; do
    ln -s "$(readlink /$link)" $root/$link
done

mount --bind /usr $root/usr
mount -t overlay overlay -o lowerdir=/etc,upperdir=$root/upper,workdir=$root/work $root/etc
mount --bind /proc/self/fd/8 $root/vde/scripts
mount --bind /proc/self/fd/9 $root/vde/programs

rm -rf $root/etc/systemd/system $root/etc/vde
rm -f $root/etc/{fstab,crypttab,machine-id,shadow} $root/etc/pam.d/{polkit-1,vde-login,vde-greeter}
mkdir -p $root/etc/systemd/{system,journald.conf.d} $root/etc/vde
chmod 755 $root/etc/vde
touch $root/etc/fstab
: > $root/etc/environment
echo 0123456789abcdef0123456789abcdef > $root/etc/machine-id

cat > $root/etc/passwd << END
root:x:0:0::/root:/usr/bin/bash
$(grep -v ":/home/\|^root:" /etc/passwd | grep -v "^vde-\|^second:\|^third:")
second:x:1999:1999:Second Person:/home/second:/usr/bin/bash
third:x:1998:1998:Third Person:/home/third:/usr/bin/bash
vde-greeter:x:899:899::/var/lib/vde-greeter:/usr/bin/nologin
vde-seats:x:898:898::/:/usr/bin/nologin
END
{
    grep -v "^wheel:\|^vde-" /etc/group
    printf '%s\n' wheel:x:998:second second:x:1999: third:x:1998: vde-greeter:x:899: vde-seats:x:898:
} > $root/etc/group
{
    echo 'root:!:1::::::'
    printf 'second:%s:1::::::\n' "$(openssl passwd -6 vde)"
    printf 'third:%s:1::::::\n' "$(openssl passwd -6 vde)"
    printf '%s\n' 'vde-greeter:!:1::::::' 'vde-seats:!:1::::::'
} > $root/etc/shadow
chmod 600 $root/etc/shadow

for person in second third; do
    mkdir -p $root/home/$person
    chown $person: $root/home/$person 2> /dev/null
done

chown 1999:1999 $root/home/second
chown 1998:1998 $root/home/third
mkdir -p $root/var/lib/vde-greeter $root/var/lib/vde-looks $root/etc/dbus-1/system.d
chown 899:899 $root/var/lib/vde-greeter

for rules in vde-login vde-greeter; do
    cp "$packaging/$rules.pam" $root/etc/pam.d/$rules
done

cp "$packaging/vde-seats.conf" $root/etc/dbus-1/system.d/vde-seats.conf

for service in vde-dm vde-seats; do
    sed 's|/usr/lib/vde/|/vde/programs/|' "$packaging/$service.service" > $root/etc/systemd/system/$service.service
done

cp "$scripts/keys-session.sh" $root/vde/vde-session
chmod 755 $root/vde/vde-session
mount --bind $root/vde/vde-session $root/vde/programs/vde-session
mount -t tmpfs tmpfs $root/usr/share/wayland-sessions
sed 's|/usr/bin/|/vde/programs/|' "$packaging/vde.desktop" > $root/usr/share/wayland-sessions/vde.desktop

cat > $root/etc/systemd/journald.conf.d/vde.conf << END
[Journal]
ForwardToConsole=yes
TTYPath=/dev/ttyS0
END

cat > $root/etc/systemd/system/vde-key.service << END
[Service]
ExecStart=/vde/programs/vm-keys --ignored --exact a_key_of_software_lies_in_the_machine --nocapture
END

cat > $root/etc/systemd/system/vde-checks.service << END
[Unit]
After=dbus.service systemd-logind.service vde-key.service
Wants=vde-key.service

[Service]
StandardOutput=file:/dev/ttyS1
StandardError=file:/dev/ttyS1
ExecStart=/vde/scripts/keys-checks.sh
ExecStopPost=+/usr/bin/systemctl poweroff --force --force
END

cat > $root/etc/systemd/system/vde.target << END
[Unit]
Wants=dbus.service systemd-logind.service systemd-user-sessions.service polkit-agent-helper.socket systemd-udevd.service systemd-udev-trigger.service vde-checks.service
END

for folder in proc sys dev; do
    mount --move /$folder $root/$folder
done

cd $root || exit 1
exec chroot . /usr/lib/systemd/systemd --unit=vde.target --log-target=console --log-level=warning --show-status=no
