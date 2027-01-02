#!/usr/bin/bash

soon() {
    for _ in $(seq 300); do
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
        tail -n 40 /tmp/login-screen /tmp/session /tmp/polkit /tmp/asked 2> /dev/null
        sleep 1
        exit 1
    fi
}

for_second() {
    PKEXEC_UID=1999 /vde/programs/vde-helper "$@"
}

as() {
    setpriv --reuid "$1" --regid "$1" --clear-groups "${@:2}"
}

asks() {
    local person=$1

    shift
    as "$person" busctl call org.freedesktop.DisplayManager "$@" >> /tmp/asked 2>&1
}

asks_for_the_login_screen() {
    asks "$1" /org/freedesktop/DisplayManager/Seat0 org.freedesktop.DisplayManager.Seat SwitchToGreeter
}

is_refused() {
    ! asks_for_the_login_screen "$1" && tail -n 1 /tmp/asked | grep -q "$2"
}

session_of() {
    loginctl list-sessions --no-legend | awk -v name="$1" '$3 == name { print $1; exit }'
}

is_in_front() {
    local session

    session=$(session_of "$1")
    [ -n "$session" ] && [ "$(loginctl show-session "$session" -p Active --value)" = yes ]
}

says_it_is_locked() {
    as 1999 busctl call org.freedesktop.login1 \
        "$(busctl call org.freedesktop.login1 /org/freedesktop/login1 org.freedesktop.login1.Manager GetSession s "$(session_of second)" | cut -d'"' -f2)" \
        org.freedesktop.login1.Session SetLockedHint b true
}

has_the_name() {
    [ "$(busctl status org.freedesktop.DisplayManager | sed -n "s/^Comm=//p")" = vde-seats ]
}

has_begun_once() {
    [ "$(wc -l < /tmp/session)" = 1 ]
}

touch /tmp/{login-screen,session,polkit,asked}
chmod 666 /tmp/{login-screen,session,polkit,asked}

check "a key of software is seen by udev as a security key" test -e /dev/hidraw0
check "the key is added with its PIN by the helper" /vde/programs/vm-keys --ignored --exact the_key_is_added_by_the_helper --nocapture
check "the key is let sign in" for_second sign-in security-key on
check "the key is let answer polkit" for_second polkit-key on

systemctl start vde-dm.service

check "the key signs in where vde-dm runs as it is shipped" is_in_front second
check "the session begins" test -s /tmp/session
check "a question of polkit is answered by the key, and one signed for somebody else is not" grep -q "ended with 0" /tmp/polkit
check "what answers on the bus has the name" has_the_name
check "the bus tells who is signed in" grep -q Session7 <(busctl get-property org.freedesktop.DisplayManager /org/freedesktop/DisplayManager org.freedesktop.DisplayManager Sessions)
check "somebody else gets no login screen" is_refused 1998 "Access denied"
check "a session that does not lock is not left" is_refused 1999 "did not lock"
check "the session is still in front" is_in_front second

sleep 3
check "the session says that it is locked" says_it_is_locked
check "the login screen comes where the session is locked" asks_for_the_login_screen 1999
check "the key at the login screen leads back to the same session" is_in_front second
check "no second session was begun" has_begun_once
check "the key is let answer polkit no longer" for_second polkit-key off
check "the file of polkit is gone" test ! -e /etc/pam.d/polkit-1

echo "vm: done"
sleep 1
