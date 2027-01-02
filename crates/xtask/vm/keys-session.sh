#!/usr/bin/bash

does() {
    /vde/programs/vm-keys --ignored --exact "$1" --nocapture
}

if [ "$1" = --greeter ]; then
    does the_key_signs_in_at_the_login_screen >> /tmp/login-screen 2>&1 || sleep 2
    exit
fi

echo begun >> /tmp/session
does a_question_of_polkit_is_answered_by_the_key > /tmp/polkit 2>&1
echo "ended with $?" >> /tmp/polkit
exec sleep infinity
