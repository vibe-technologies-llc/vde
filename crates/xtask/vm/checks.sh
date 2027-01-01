#!/usr/bin/bash

parts="vde-compositor vde-wallpaper vde-panel vde-launcher vde-notifications vde-consent vde-lock vde-portal vde-clipboard vde-x11"

soon() {
    for _ in $(seq 100); do
        "$@" && return 0
        sleep 0.1
    done

    return 1
}

check() {
    local name=$1

    shift

    if soon "$@"; then
        echo "vm: ok      $name"
    else
        echo "vm: FAILED  $name"
        exit 1
    fi
}

process() {
    pgrep -o -f "^/vde/programs/$1( |\$)"
}

is_shown_by() {
    grep -q "allocated by = $1" /sys/kernel/debug/dri/0/state
}

has_told_the_tip() {
    dmesg | grep -q "virtio_gpu_cursor_plane_update.*update, handle [1-9][0-9]*, .*hot 5,3"
}

logs_what_drivers_do() {
    echo "$1" > /sys/module/drm/parameters/debug
}

is_dark() {
    ! grep -q "active=1" "/sys/kernel/debug/dri/$1/state"
}

is_another() {
    local now

    now=$(process "$1") && [ "$now" != "$2" ]
}

is_on_console() {
    [ "$(fgconsole)" = "$1" ]
}

everyone_is_up() {
    for part in $parts; do
        process "$part" > /dev/null || return 1
    done
}

goes_first() {
    [ "$(ps -o ni= -p "$(process vde-compositor)" | tr -d ' ')" = -11 ]
}

has_given_its_permission_back() {
    local now to_go_first permitted

    now=/proc/$(process vde-compositor)
    to_go_first=$((1 << 23))
    permitted=$((16#$(awk '/^CapPrm:/ { print $2 }' "$now/status")))

    [ $((permitted & to_go_first)) = 0 ] && [ "$(stat -c %u "$now")" != 0 ]
}

everyone_is_another() {
    for part in $parts; do
        case $part in vde-consent | vde-portal | vde-clipboard) continue ;; esac
        is_another "$part" "$(echo "$1" | sed -n "s/^$part //p")" || return 1
    done
}

nobody_is_left() {
    ! pgrep -f "^/vde/programs/" > /dev/null
}

others_than() {
    for part in $parts; do
        [ "$part" = "$1" ] || echo "$part $(process "$part")"
    done
}

are_unharmed() {
    [ "$(others_than "$1")" = "$2" ]
}

open_a_window() {
    local socket

    socket=$(echo /run/user/*/wayland-0)
    WAYLAND_DISPLAY=$socket /vde/programs/examples/window "$@" > /tmp/window &
    window=$!
}

captures() {
    WAYLAND_DISPLAY=$(echo /run/user/*/wayland-0) timeout 10 /vde/programs/examples/capture "$@" | grep -q captured
}

is_asked_about() {
    local waiting answer

    WAYLAND_DISPLAY=$(echo /run/user/*/wayland-0) timeout 3 /vde/programs/examples/capture > /tmp/unasked &
    waiting=$!
    sleep 1.5
    pgrep -f "^/vde/programs/vde-consent --see-the-screen" > /dev/null
    answer=$?
    wait "$waiting" 2> /dev/null
    [ "$answer" = 0 ] && ! grep -q captured /tmp/unasked
}

is_asked_about_no_more() {
    local owner home

    owner=$(stat -c %u /run/user/*/wayland-0)
    home=$(getent passwd "$owner" | cut -d: -f6)
    mkdir -p "$home/.config/vde"
    printf '[captures]\nasks = false\n' > "$home/.config/vde/settings.toml"
    chown -R "$owner" "$home/.config"
    sleep 0.5
    ! pgrep -f "^/vde/programs/vde-consent --see-the-screen" > /dev/null
}

takes_a_picture() {
    local picture

    picture=$(HOME=/tmp WAYLAND_DISPLAY=$(echo /run/user/*/wayland-0) timeout 10 /vde/programs/vde-shot screen --tell)
    picture=${picture#file://}
    [ "$(head -c 4 "${picture//%20/ }" | tail -c 3)" = PNG ]
}

has_shown_its_window() {
    grep -q shown /tmp/window
}

notify() {
    local bus

    bus=$(echo /run/user/*/bus)
    setpriv --reuid "$(stat -c %u "$bus")" --clear-groups \
        busctl --address="unix:path=$bus" call org.freedesktop.Notifications \
        /org/freedesktop/Notifications org.freedesktop.Notifications Notify \
        'susssasa{sv}i' VM 0 '' 'A notice' 'and its body' 0 0 0 > /dev/null
}

stays_open() {
    sleep 1
    kill -0 "$files" 2> /dev/null
}

stands() {
    grep -q "^$1	.*vde-files" /run/user/*/wayland-0.windows
}

has_heard() {
    grep -q "$1" /tmp/window
}

is_locked() {
    [ -S "$(echo /run/user/*/wayland-0)" ] && [ ! -e "$(echo /run/user/*/wayland-0.open)" ]
}

is_unlocked() {
    ! is_locked
}

mountpoint -q /sys/kernel/debug || mount -t debugfs debugfs /sys/kernel/debug

check "the screen is lit" is_shown_by vde-compositor
check "a screen that refuses its picture is dark alone" is_dark 1
check "every part is up" everyone_is_up
check "the compositor goes before other programs" goes_first
check "it has given back what let it" has_given_its_permission_back

chvt 2
check "another console is given the screen" is_shown_by '\[fbcon\]'
chvt 1
check "the screen is taken back" is_shown_by vde-compositor

for part in vde-wallpaper vde-panel vde-launcher vde-notifications vde-consent vde-lock vde-portal vde-clipboard vde-x11; do
    before=$(process "$part")
    others=$(others_than "$part")

    kill -KILL "$before"
    check "$part comes back after it is killed" is_another "$part" "$before"
    check "the others never notice" are_unharmed "$part" "$others"
done

HOME=/root WAYLAND_DISPLAY=$(echo /run/user/*/wayland-0) /vde/programs/vde-files /etc &
files=$!
check "a window of VDE's own stands" stands "$files"

session=$(process vde-session)
before=$(process vde-compositor)
everyone=$(others_than nobody)
kill -KILL "$before"
check "the compositor comes back after it is killed" is_another vde-compositor "$before"
check "every part that is shown is started again" everyone_is_another "$everyone"
check "the screen is lit by the next compositor" is_shown_by vde-compositor
sleep 1
check "the window lives on in it" stays_open
check "it stands where it stood" stands "$files"
kill -KILL "$files"
wait "$files" 2> /dev/null

before=$(others_than nobody)
open_a_window
check "a program's window is shown" has_shown_its_window
kill -KILL "$window"
wait "$window" 2> /dev/null
open_a_window
check "another is shown after that program is killed" has_shown_its_window
echo "vm: press letter"
check "the program hears a key" has_heard "key 30"
logs_what_drivers_do 1
echo "vm: press mouse"
check "the program hears a click" has_heard "button 272"
check "the pointer is on its plane, its tip told to the host" has_told_the_tip
logs_what_drivers_do 0
kill -KILL "$window"
wait "$window" 2> /dev/null
open_a_window gpu
check "a window drawn by the GPU is shown" has_shown_its_window
check "nobody sees the screen before the person said yes" is_asked_about
check "the question goes with who asked, and can be turned off" is_asked_about_no_more
check "the screen is captured into memory" captures
check "the screen is captured by the GPU" captures gpu
check "a picture of the screen is kept" takes_a_picture
HOME=/root WAYLAND_DISPLAY=$(echo /run/user/*/wayland-0) /vde/programs/vde-files / &
files=$!
check "a program of VDE's own opens" stays_open
kill -KILL "$files"
wait "$files" 2> /dev/null
check "a notice is taken" notify
check "nobody notices" are_unharmed nobody "$before"

echo "vm: press lock"
check "Super+L locks the session" is_locked
before=$(process vde-lock)
kill -KILL "$before"
check "the lock comes back after it is killed" is_another vde-lock "$before"
before=$(process vde-compositor)
kill -KILL "$before"
check "the compositor comes back once more" is_another vde-compositor "$before"
check "the screen is lit by it" is_shown_by vde-compositor
sleep 1
echo "vm: press leave"
sleep 0.5
check "a locked session is not left" [ "$(process vde-session)" = "$session" ]
check "the next compositor is locked too" is_locked
echo "vm: press enter"
check "the password unlocks it" is_unlocked

sleep 0.5
echo "vm: press console"
check "Ctrl+Alt+F2 goes to the second console" is_on_console 2
chvt 1
check "the screen is taken back again" is_shown_by vde-compositor

sleep 0.5
check "the session was the same all along" [ "$(process vde-session)" = "$session" ]
echo "vm: press leave"
check "Ctrl+Alt+Backspace ends the session" nobody_is_left

echo "vm: done"
