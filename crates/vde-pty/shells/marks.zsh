if [[ -n ${VDE_TERMINAL_ZDOTDIR+said} ]]; then
    export ZDOTDIR=$VDE_TERMINAL_ZDOTDIR
    unset VDE_TERMINAL_ZDOTDIR
else
    unset ZDOTDIR
fi

if [[ -o interactive ]]; then
    _vde_terminal_ended() {
        print -rn -- $'\e]133;D;'$?$'\a'
    }

    _vde_terminal_begins() {
        emulate -L zsh

        local folder

        print -rn -- $'\e]133;A\a'

        if [[ $PWD != *[[:cntrl:]]* ]]; then
            folder=${PWD//\%/%25}
            folder=${folder//\#/%23}
            folder=${folder//\?/%3F}
            print -rn -- $'\e]7;file://'${HOST-}${folder}$'\a'
        fi
    }

    _vde_terminal_runs() {
        emulate -L zsh

        local line=$1

        line=${line//\%/%25}
        line=${line//;/%3B}
        line=${line//$'\n'/%0A}
        line=${line//[[:cntrl:]]/ }
        print -rn -- $'\e]133;C;cmdline_url='$line$'\a'
    }

    _vde_terminal_deletes_back() {
        local WORDCHARS=

        zle .backward-kill-word
    }

    _vde_terminal_deletes_on() {
        local WORDCHARS=

        zle .kill-word
    }

    _vde_terminal_sets_up() {
        emulate -L zsh

        local keymap

        zle -N _vde_terminal_deletes_back
        zle -N _vde_terminal_deletes_on

        for keymap in emacs viins; do
            bindkey -M $keymap '^[[127;5u' _vde_terminal_deletes_back
            bindkey -M $keymap '^[[3;5u' _vde_terminal_deletes_on
        done

        typeset -ga precmd_functions preexec_functions

        precmd_functions=(${precmd_functions:#_vde_terminal_sets_up})

        if [[ $PS1 != *"133;"* ]]; then
            precmd_functions=(_vde_terminal_ended $precmd_functions _vde_terminal_begins)
            preexec_functions+=(_vde_terminal_runs)
            _vde_terminal_begins
        fi

        unfunction _vde_terminal_sets_up
    }

    typeset -ga precmd_functions
    precmd_functions+=(_vde_terminal_sets_up)
fi

if [[ -r ${ZDOTDIR-$HOME}/.zshenv ]]; then
    source ${ZDOTDIR-$HOME}/.zshenv
fi
