# Inkterm shell integration for bash (written for Inkterm, no third-party code).
#
# Inkterm loads this file itself into an interactive bash that it starts (shell_integration.inject,
# see bash/bashrc). To load it by hand instead, add to ~/.bashrc:   source "<path to>/inkterm.bash"
# (a second load is a no-op).
#
# Marks every prompt (OSC 133 A/B), command output (C) and command end with its exit status
# (D;status), and reports the working directory (OSC 7). Active only inside Inkterm and only
# once per shell; it keeps an existing PROMPT_COMMAND and DEBUG trap and the value of $?.

[[ $- == *i* ]] || return 0
[[ ${TERM_PROGRAM-} == Inkterm ]] || return 0
[[ -z ${_inkterm_si-} ]] || return 0
_inkterm_si=1
_inkterm_ran=
_inkterm_prompting=
_inkterm_last=0
_inkterm_armed=

# Vim colours when the user has no vimrc (shell_integration.editor_defaults, once per shell):
# VIMINIT sources the vimrc bundled in vim/ next to this file. Nothing is written, and nothing
# is set when INKTERM_EDITOR_DEFAULTS is 0, VIMINIT is already set, or a vimrc of the user or a
# neovim config (init.lua, init.vim) exists: vim and neovim would read those instead.
if [[ ${INKTERM_EDITOR_DEFAULTS-1} != 0 && -z ${VIMINIT-} ]] \
  && [[ ! -e $HOME/.vimrc && ! -e $HOME/.vim/vimrc && ! -e ${XDG_CONFIG_HOME:-$HOME/.config}/vim/vimrc ]] \
  && [[ ! -e ${XDG_CONFIG_HOME:-$HOME/.config}/nvim/init.lua && ! -e ${XDG_CONFIG_HOME:-$HOME/.config}/nvim/init.vim ]]; then
  # This file's folder: the path may be relative (sourced by name), so it is made absolute.
  case ${BASH_SOURCE[0]} in
    */*) _inkterm_vimdir=${BASH_SOURCE[0]%/*} ;;
    *) _inkterm_vimdir=. ;;
  esac
  _inkterm_vimdir=$(CDPATH= cd -P -- "$_inkterm_vimdir" >/dev/null && pwd)/vim
  if [[ -r $_inkterm_vimdir/vimrc ]]; then
    # The path goes in a vim string literal: each ' is doubled, and fnameescape() makes it a safe
    # file name for :source, whatever characters the folder has.
    _inkterm_quote="''"
    _inkterm_vimdir=${_inkterm_vimdir//\'/$_inkterm_quote}
    export VIMINIT="execute 'source ' . fnameescape('$_inkterm_vimdir/vimrc')"
    unset _inkterm_quote
  fi
fi
unset _inkterm_vimdir

# Percent-encodes $1 into _inkterm_url (byte-wise).
_inkterm_urlenc() {
  local LC_ALL=C s=$1 out= c i
  if [[ $s =~ ^[a-zA-Z0-9/._~-]*$ ]]; then
    _inkterm_url=$s
    return
  fi
  for ((i = 0; i < ${#s}; i++)); do
    c=${s:i:1}
    case $c in
      [a-zA-Z0-9/._~-]) out+=$c ;;
      *)
        # bash 3.2 sign-extends bytes above 0x7F: keep the low byte only.
        printf -v c '%d' "'$c"
        printf -v c '%%%02X' $((c & 255))
        out+=$c
        ;;
    esac
  done
  _inkterm_url=$out
}

# First in PROMPT_COMMAND: $? is still the status of the user's command here.
_inkterm_precmd() {
  local last=$?
  _inkterm_last=$last
  _inkterm_prompting=1
  if [[ -n $_inkterm_ran ]]; then
    printf '\e]133;D;%d\a' "$last"
    _inkterm_ran=
  fi
  _inkterm_urlenc "$PWD"
  printf '\e]7;file://%s%s\a' "${HOSTNAME-localhost}" "$_inkterm_url"
  printf '\e]133;A\a'
  return "$last"
}

# Last in PROMPT_COMMAND: after the user's own hooks (which may rebuild PS1) add the
# zero-width input-start mark B and release the DEBUG guard.
_inkterm_ps1() {
  if [[ ${PS1-} != *'133;B'* ]]; then
    PS1+='\[\e]133;B\a\]'
  fi
  _inkterm_prompting=
  _inkterm_armed=1
  # Hand the user's own status on, whatever their PROMPT_COMMAND hooks returned.
  return "$_inkterm_last"
}

# bash < 4.4 has no PS0: a DEBUG trap announces the command output (C) instead.
_inkterm_debug() {
  [[ $BASH_COMMAND == _inkterm_precmd* ]] && return 0
  if [[ -n $_inkterm_armed && -z $_inkterm_prompting && -z $_inkterm_ran ]]; then
    _inkterm_ran=1
    printf '\e]133;C\a'
  fi
}

if ((BASH_VERSINFO[0] > 4 || (BASH_VERSINFO[0] == 4 && BASH_VERSINFO[1] >= 4))); then
  # PS0 is expanded in this shell right before the command runs; the array subscript
  # assignment sets the flag without printing anything.
  _inkterm_nul=('' '')
  PS0+='${_inkterm_nul[_inkterm_ran=1]}\e]133;C\a'
else
  _inkterm_old_debug=
  _inkterm_trap=$(trap -p DEBUG)
  if [[ -n $_inkterm_trap ]]; then
    eval "set -- ${_inkterm_trap% DEBUG}"
    _inkterm_old_debug=$3
  fi
  unset _inkterm_trap
  trap '_inkterm_debug; eval "$_inkterm_old_debug"' DEBUG
fi

if [[ $(declare -p PROMPT_COMMAND 2>/dev/null) == 'declare -a'* ]]; then
  PROMPT_COMMAND=(_inkterm_precmd "${PROMPT_COMMAND[@]}" _inkterm_ps1)
else
  PROMPT_COMMAND=$'_inkterm_precmd\n'${PROMPT_COMMAND:+$PROMPT_COMMAND$'\n'}$'_inkterm_ps1'
fi
