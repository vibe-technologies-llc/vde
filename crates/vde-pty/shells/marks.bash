if [[ -r ~/.bashrc ]]; then
    . ~/.bashrc
fi

for __vde_terminal_keymap in emacs vi-insert; do
    bind -m "$__vde_terminal_keymap" '"\e[127;5u": backward-kill-word'
    bind -m "$__vde_terminal_keymap" '"\e[3;5u": kill-word'
done 2>/dev/null
unset __vde_terminal_keymap

__vde_terminal_number() {
    local HISTTIMEFORMAT= number line

    read -r number line < <(builtin history 1)
    builtin printf '%s' "${number-}"
}

__vde_terminal_line() {
    local HISTTIMEFORMAT= number line

    line=$(builtin history 1)
    line=${line#"${line%%[![:space:]]*}"}
    number=${line%%[[:space:]]*}
    number=${number%\*}
    line=${line#*[[:space:]]}
    line=${line#"${line%%[![:space:]]*}"}

    if [[ -n $line && $number != "${__vde_terminal_known-}" ]]; then
        line=${line//%/%25}
        line=${line//;/%3B}
        line=${line//$'\n'/%0A}
        line=${line//[[:cntrl:]]/ }
        builtin printf ';cmdline_url=%s' "$line"
    fi
}

__vde_terminal_ended() {
    local code=$? folder

    builtin printf '\e]133;D;%s\a' "$code"

    if [[ $PWD != *[[:cntrl:]]* ]]; then
        folder=${PWD//%/%25}
        folder=${folder//\#/%23}
        folder=${folder//\?/%3F}
        builtin printf '\e]7;file://%s%s\a' "${HOSTNAME-}" "$folder"
    fi

    __vde_terminal_known=$(__vde_terminal_number)
    __vde_terminal_known=${__vde_terminal_known%\*}
    return "$code"
}

__vde_terminal_begins() {
    local code=$?

    if [[ ${PS1-} != *'133;A'* ]]; then
        PS1='\[\e]133;A\a\]'${PS1-}
    fi

    return "$code"
}

if [[ "${PS1-}${PS0-}${PROMPT_COMMAND[*]-}" != *'133;'* ]]; then
    PS0=${PS0-}'\e]133;C$(__vde_terminal_line)\a'

    if ((BASH_VERSINFO[0] * 100 + BASH_VERSINFO[1] >= 501)); then
        PROMPT_COMMAND=(__vde_terminal_ended "${PROMPT_COMMAND[@]}" __vde_terminal_begins)
    else
        __vde_terminal_prompt=${PROMPT_COMMAND-}

        while [[ $__vde_terminal_prompt == *[[:space:]\;] ]]; do
            __vde_terminal_prompt=${__vde_terminal_prompt%?}
        done

        if [[ -z $__vde_terminal_prompt ]]; then
            PROMPT_COMMAND="__vde_terminal_ended; __vde_terminal_begins"
        elif [[ $__vde_terminal_prompt == *\& ]]; then
            PROMPT_COMMAND="__vde_terminal_ended; $__vde_terminal_prompt __vde_terminal_begins"
        else
            PROMPT_COMMAND="__vde_terminal_ended; $__vde_terminal_prompt; __vde_terminal_begins"
        fi

        unset __vde_terminal_prompt
    fi
fi
