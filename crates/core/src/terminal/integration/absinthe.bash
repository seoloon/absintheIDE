# AbsintheIDE : intégration du shell (marques OSC 633, conception phase 3 §7). Lu par `bash --init-file` à la place
# de ~/.bashrc, qu'il lit d'abord ; aucun fichier de l'utilisateur n'est modifié.
if [ -r ~/.bashrc ]; then . ~/.bashrc; fi

# \, ; and control characters as \xHH: the IDE decodes them, it never runs them.
__absinthe_esc() {
  local s=${1//\\/\\x5c}
  s=${s//;/\\x3b}; s=${s//$'\n'/\\x0a}; s=${s//$'\r'/\\x0d}; s=${s//$'\e'/\\x1b}; s=${s//$'\a'/\\x07}
  __absinthe_out=$s
}

# First in PROMPT_COMMAND: keeps the command's status for D, and gives it back to the user's PROMPT_COMMAND.
__absinthe_status() { __absinthe_code=$?; return $__absinthe_code; }

# Last in PROMPT_COMMAND: after the user's, which may rebuild PS1.
__absinthe_precmd() {
  if [ -n "$__absinthe_ran" ]; then printf '\e]633;D;%s\a' "$__absinthe_code"; __absinthe_ran=; fi
  if [[ $PWD != "$__absinthe_dir" ]]; then
    __absinthe_dir=$PWD
    # Git Bash: the Windows folder (its /c/…, /tmp mean nothing to the IDE), asked again only when it changes.
    if [[ $OSTYPE == msys ]]; then __absinthe_esc "$(builtin pwd -W)"; else __absinthe_esc "$PWD"; fi
    __absinthe_cwd=$__absinthe_out
  fi
  printf '\e]633;P;Cwd=%s\a' "$__absinthe_cwd"
  # A prompt that marks itself (starship) is not marked twice.
  case $PS1 in
    *']133;B'* | *']633;B'*) ;;
    *) PS1='\[\e]633;A\a\]'"$PS1"'\[\e]633;B\a\]' ;;
  esac
  __absinthe_waiting=1
}

# DEBUG trap: the first command after a prompt is the line the user ran.
__absinthe_preexec() {
  [ -n "$__absinthe_waiting" ] || return
  __absinthe_waiting=
  # Enter on an empty line: only PROMPT_COMMAND runs.
  [[ $BASH_COMMAND == __absinthe_status* ]] && return
  local line
  line=$(HISTTIMEFORMAT= builtin history 1)
  [[ $line =~ ^[[:space:]]*[0-9]+[*]?[[:space:]]+(.*)$ ]] && line=${BASH_REMATCH[1]}
  __absinthe_esc "$line"; printf '\e]633;E;%s\a\e]633;C\a' "$__absinthe_out"
  __absinthe_ran=1
}

# The user's PROMPT_COMMAND runs between the two, as it is (it may end with a `;`).
__absinthe_user_prompt_command=$PROMPT_COMMAND
PROMPT_COMMAND='__absinthe_status; eval "$__absinthe_user_prompt_command"; __absinthe_precmd'
# A DEBUG trap of the user's (starship, bash-preexec) runs first, as before.
eval "__absinthe_trap=($(trap -p DEBUG))"
trap "${__absinthe_trap[2]:+${__absinthe_trap[2]};}__absinthe_preexec" DEBUG
unset __absinthe_trap
