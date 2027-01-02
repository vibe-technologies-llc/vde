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
task=$(said task)
settings=$(said settings)
measures=
[ "$task" = try ] && measures=/tmp/measures
owner=$(stat -c %u "$programs")
home=$(getent passwd "$owner" | cut -d: -f6)
layout=$(. /etc/vconsole.conf 2> /dev/null; echo "${XKBLAYOUT:-${KEYMAP%%-*}}")

modprobe -a overlay virtio_gpu

if [ "$task" = test ]; then
    modprobe vkms enable_overlay=1 enable_plane_pipeline=1 enable_writeback=1

    name="a card's planes show pictures in the colours of the screen"

    if "$programs/vm-planes" --ignored --test-threads=1 --nocapture a_picture_ > /dev/ttyS0 2>&1; then
        echo "vm: ok      $name" > /dev/ttyS1
    else
        echo "vm: FAILED  $name" > /dev/ttyS1
        sleep 10
    fi
fi

packaging=$scripts/../../../packaging

exec 8< "$scripts" 9< "$programs"
mount -t tmpfs tmpfs $root
mkdir -p $root/{usr,etc,var,run,proc,sys,dev,tmp,root,home,upper,work,vde/scripts,vde/programs}
chmod 1777 $root/tmp
mkdir -p "$root$home"
chown "$owner" "$root$home"

if [ "$task" = test ] || [ "$task" = try ]; then
    mkdir -p "$root$home/.local/state/vde"
    touch "$root$home/.local/state/vde/first-start"
    chown -R "$owner" "$root$home/.local"
fi

if [ -n "$settings" ]; then
    mkdir -p $root/vde/settings/vde
    cp "$settings" $root/vde/settings/vde/settings.toml
    chown -R "$owner" $root/vde/settings
fi

for link in bin lib lib64 sbin; do
    ln -s "$(readlink /$link)" $root/$link
done

mount --bind /usr $root/usr
mount -t overlay overlay -o lowerdir=/etc,upperdir=$root/upper,workdir=$root/work $root/etc
mount --bind /proc/self/fd/8 $root/vde/scripts
mount --bind /proc/self/fd/9 $root/vde/programs

if [ "$task" = test ]; then
    strip -o $root/vde/vde-compositor $root/vde/programs/vde-compositor
    setcap 'all=i cap_sys_nice+p' $root/vde/vde-compositor
    mount --bind $root/vde/vde-compositor $root/vde/programs/vde-compositor
fi

rm -rf $root/etc/systemd/system
rm -f $root/etc/{fstab,crypttab,machine-id,shadow}
mkdir -p $root/etc/systemd/{system,journald.conf.d}
touch $root/etc/fstab
echo 0123456789abcdef0123456789abcdef > $root/etc/machine-id
printf '%s::1::::::\n' root "$(getent passwd "$owner" | cut -d: -f1)" > $root/etc/shadow

if [ "$task" = program ] || [ "$task" = login ]; then
    sed -i '2s|::|:'"$(openssl passwd -6 vde)"':|' $root/etc/shadow
fi

if [ "$task" = try ]; then
    rm -f $root/etc/xdg/autostart/*
fi

cat > $root/etc/pam.d/vde-vm << END
account required pam_permit.so
session required pam_systemd.so
END

cat > $root/etc/systemd/journald.conf.d/vde.conf << END
[Journal]
ForwardToConsole=yes
TTYPath=/dev/ttyS0
END

cat > $root/etc/systemd/system/vde-session.service << END
[Unit]
After=systemd-logind.service dbus.service
Wants=systemd-logind.service dbus.service polkit-agent-helper.socket systemd-udevd.service systemd-udev-trigger.service

[Service]
User=$owner
PAMName=vde-vm
Environment=MESA_LOADER_DRIVER_OVERRIDE=zink
TTYPath=/dev/tty1
TTYReset=yes
StandardInput=tty-force
StandardOutput=file:/dev/ttyS1
StandardError=file:/dev/ttyS1
WorkingDirectory=/
Environment=XDG_SEAT=seat0 XDG_VTNR=1 XDG_SESSION_TYPE=wayland XDG_SESSION_CLASS=user-light XKB_DEFAULT_LAYOUT=${layout:-us}
Environment=DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$owner/bus
${settings:+Environment=XDG_CONFIG_HOME=/vde/settings}
${measures:+Environment=VDE_MEASURES=$measures}
ExecStart=/bin/sh -c 'dbus-daemon --session --fork --address=\$\$DBUS_SESSION_BUS_ADDRESS && exec /vde/programs/vde-session'
END

cat > $root/etc/systemd/system/vde-checks.service << END
[Unit]
After=vde-session.service

[Service]
StandardOutput=file:/dev/ttyS1
StandardError=file:/dev/ttyS1
ExecStart=/vde/scripts/checks.sh
END

cat > $root/etc/systemd/system/vde-program.service << END
[Unit]
After=vde-session.service

[Service]
User=$owner
StandardOutput=file:/dev/ttyS1
StandardError=file:/dev/ttyS1
Environment=WAYLAND_DISPLAY=wayland-0 XDG_RUNTIME_DIR=/run/user/$owner XDG_SESSION_TYPE=wayland
Environment=DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$owner/bus
Environment=MESA_LOADER_DRIVER_OVERRIDE=zink
${settings:+Environment=XDG_CONFIG_HOME=/vde/settings}
ExecStart=/vde/scripts/program.sh
END

cat > $root/etc/systemd/system/vde-tries.service << END
[Unit]
After=vde-session.service

[Service]
User=$owner
SupplementaryGroups=uucp
StandardOutput=file:/dev/ttyS1
StandardError=file:/dev/ttyS1
Environment=WAYLAND_DISPLAY=wayland-0 XDG_RUNTIME_DIR=/run/user/$owner XDG_SESSION_TYPE=wayland
Environment=DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$owner/bus
Environment=MESA_LOADER_DRIVER_OVERRIDE=zink
ExecStart=/vde/scripts/tries.sh
END

if [ "$task" = login ]; then
    screen=899

    echo "vde-greeter:x:$screen:$screen::/var/lib/vde-greeter:/usr/bin/nologin" >> $root/etc/passwd
    echo "vde-greeter:x:$screen:" >> $root/etc/group
    echo "vde-greeter:!:1::::::" >> $root/etc/shadow
    mkdir -p $root/etc/environment.d
    printf '%s\n' LIBGL_ALWAYS_SOFTWARE=1 | tee -a $root/etc/environment > $root/etc/environment.d/vde.conf
    mkdir -p $root/var/lib/vde-greeter/{.cache,.config/vde} $root/var/lib/vde-looks
    chown $screen:$screen $root/var/lib/vde-greeter/{.cache,.config/vde}

    second=1999

    echo "second:x:$second:$second:Second Person:/home/second:/usr/bin/bash" >> $root/etc/passwd
    echo "second:x:$second:" >> $root/etc/group
    printf 'second:%s:1::::::\n' "$(openssl passwd -6 vde)" >> $root/etc/shadow
    mkdir -p $root/home/second
    chown $second:$second $root/home/second

    for rules in vde-login vde-greeter; do
        cp "$packaging/$rules.pam" $root/etc/pam.d/$rules
    done

    sed 's|/usr/lib/vde/|/vde/programs/|' "$packaging/vde-dm.service" > $root/etc/systemd/system/vde-dm.service

    cp /usr/share/wayland-sessions/*.desktop $root/vde
    mount -t tmpfs tmpfs $root/usr/share/wayland-sessions
    mv $root/vde/*.desktop $root/usr/share/wayland-sessions
    sed 's|/usr/bin/|/vde/programs/|' "$packaging/vde.desktop" > $root/usr/share/wayland-sessions/vde.desktop
fi

case $task in
    test) last=vde-checks ;;
    try) last=vde-tries ;;
    login) last=vde-dm ;;
    *) last=vde-session ;;
esac

begins=vde-session.service
program=

if [ "$task" = login ]; then
    begins="dbus.service systemd-logind.service systemd-user-sessions.service polkit-agent-helper.socket systemd-udevd.service systemd-udev-trigger.service"
fi

if [ "$task" = program ]; then
    program=vde-program.service
fi

mkdir -p $root/etc/systemd/system/$last.service.d
cat > $root/etc/systemd/system/$last.service.d/last.conf << END
[Service]
ExecStopPost=+/usr/bin/systemctl poweroff --force --force
END

cat > $root/etc/systemd/system/vde.target << END
[Unit]
Wants=$begins $last.service $program
END

for folder in proc sys dev; do
    mount --move /$folder $root/$folder
done

cd $root || exit 1
exec chroot . /usr/lib/systemd/systemd --unit=vde.target --log-target=console --log-level=warning --show-status=no
