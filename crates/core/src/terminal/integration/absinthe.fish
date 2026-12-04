# AbsintheIDE : intégration du shell (marques OSC 633, conception phase 3 §7). Lu par `fish --init-command`, après la
# configuration de l'utilisateur, qui n'est pas modifiée : sa fonction fish_prompt est enveloppée.

# The terminal's secret (B and E marks carry it), kept from the commands this shell runs.
set -g __absinthe_nonce $ABSINTHE_NONCE
set -e ABSINTHE_NONCE

# \, ; and control characters as \xHH: the IDE decodes them, it never runs them.
function __absinthe_esc
    string replace -a -- '\\' '\\x5c' $argv[1] | string replace -a -- ';' '\\x3b' | string replace -a -- \r '\\x0d' | string replace -a -- \e '\\x1b' | string replace -a -- \a '\\x07' | string join '\\x0a'
end

function __absinthe_preexec --on-event fish_preexec
    printf '\e]633;E;%s;%s\a\e]633;C\a' (__absinthe_esc "$argv") $__absinthe_nonce
    set -g __absinthe_ran 1
end

function __absinthe_status
    return $argv[1]
end

functions -q fish_prompt; and functions -c fish_prompt __absinthe_user_prompt
functions -q __absinthe_user_prompt; or function __absinthe_user_prompt; end
function fish_prompt
    set -l code $status
    if set -q __absinthe_ran
        printf '\e]633;D;%s\a' $code
        set -e __absinthe_ran
    end
    printf '\e]633;P;Cwd=%s\a' (__absinthe_esc $PWD)
    printf '\e]633;A\a'
    # The user's prompt sees the last command's status as before.
    __absinthe_status $code
    __absinthe_user_prompt
    printf '\e]633;B;%s\a' $__absinthe_nonce
end
