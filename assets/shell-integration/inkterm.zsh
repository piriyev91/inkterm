# Inkterm shell integration for zsh (written for Inkterm, no third-party code).
#
# Inkterm loads this file itself before the first prompt (shell_integration.inject: the one-shot
# precmd hook in zsh/.zshenv). To load it by hand instead, add to ~/.zshrc:
#   source "<path to>/inkterm.zsh"
# (a second load is a no-op).
#
# Marks every prompt (OSC 133 A/B), command output (C) and command end with its exit status
# (D;status), and reports the working directory (OSC 7). Active only inside Inkterm and only
# once per shell; it never changes what the prompt looks like.

[[ -o interactive ]] || return 0
[[ ${TERM_PROGRAM-} == Inkterm ]] || return 0
[[ -z ${_inkterm_si-} ]] || return 0
typeset -g _inkterm_si=1
typeset -gi _inkterm_ran=0

autoload -Uz add-zsh-hook

# OSC 7 with the host name and the percent-encoded working directory.
_inkterm_osc7() {
  emulate -L zsh
  setopt extendedglob
  local LC_ALL=C
  local path_enc=${PWD//(#m)[^a-zA-Z0-9\/._~-]/%${(l:2::0:)$(([##16]#MATCH))}}
  printf '\e]7;file://%s%s\a' "$HOST" "$path_enc"
}

# Runs before each prompt: close the previous command, report the directory, start a prompt.
_inkterm_precmd() {
  local last=$?
  if (( _inkterm_ran )); then
    printf '\e]133;D;%d\a' "$last"
    _inkterm_ran=0
  fi
  _inkterm_osc7
  printf '\e]133;A\a'
  # B marks where the user's input starts. It lives in PS1 as a zero-width sequence and is
  # re-added whenever a prompt theme rebuilt PS1 without it.
  if [[ ${PS1-} != *$'\e]133;B\a'* ]]; then
    PS1+=$'%{\e]133;B\a%}'
  fi
  return $last
}

# Runs after the command line was accepted, before it executes.
_inkterm_preexec() {
  printf '\e]133;C\a'
  _inkterm_ran=1
}

add-zsh-hook precmd _inkterm_precmd
add-zsh-hook preexec _inkterm_preexec
