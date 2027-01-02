#!/usr/bin/bash

stty -F /dev/ttyS1 raw -echo

for _ in $(seq 300); do
    [ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ] && [ -e "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY.windows" ] && break
    sleep 0.1
done

export PATH=/vde/programs:/vde/programs/examples:/usr/bin
cd || exit 1
echo "vm: ready"

while IFS=' ' read -r way command; do
    case $way in
        open)
            setsid bash -c "$command" &
            ;;
        ask)
            bash -c "$command" 2>&1
            echo "vm: answered"
            ;;
        end) exit ;;
    esac
done < /dev/ttyS1
