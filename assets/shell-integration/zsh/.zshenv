# Inkterm shell integration for zsh (written for Inkterm, no third-party code).
#
# Inkterm starts zsh with ZDOTDIR set to this folder, INKTERM_ORIG_ZDOTDIR set to the user's
# own ZDOTDIR (empty when the user had none) and INKTERM_SHELL_INTEGRATION_DIR set to the
# folder with inkterm.zsh. This folder is read-only and holds only this file: nothing is ever
# written into it.
#
# The first action restores the user's ZDOTDIR, so every later file zsh reads or writes
# (HISTFILE, .zcompdump, the user's rc files, and the macOS /etc/zshrc that sets HISTFILE
# from ZDOTDIR) resolves in the user's own folder.

if [[ -n ${INKTERM_ORIG_ZDOTDIR-} ]]; then
  export ZDOTDIR=$INKTERM_ORIG_ZDOTDIR
else
  unset ZDOTDIR
fi
unset INKTERM_ORIG_ZDOTDIR

typeset -g _inkterm_si_dir=${INKTERM_SHELL_INTEGRATION_DIR-}
unset INKTERM_SHELL_INTEGRATION_DIR

# The user's own .zshenv, once: zsh has already chosen this file, so it does not read it again.
[[ -f ${ZDOTDIR:-$HOME}/.zshenv && -r ${ZDOTDIR:-$HOME}/.zshenv ]] && source "${ZDOTDIR:-$HOME}/.zshenv"

if [[ -o interactive && ${INKTERM_SHELL_INTEGRATION-} == 1 && ${_inkterm_si_dir} == /* \
      && -d ${_inkterm_si_dir} && -r ${_inkterm_si_dir}/inkterm.zsh ]]; then
  autoload -Uz add-zsh-hook

  # Runs before the first prompt, after the user's .zshrc and prompt theme have run. It removes
  # itself, then loads inkterm.zsh unless the user's .zshrc already did (a manual source line).
  _inkterm_load() {
    local last=$?
    add-zsh-hook -d precmd _inkterm_load
    unfunction _inkterm_load
    if [[ -z ${_inkterm_si-} ]]; then
      source "${_inkterm_si_dir}/inkterm.zsh"
      unset _inkterm_si_dir
      # inkterm.zsh's own precmd hook was appended after the hooks that are already running,
      # so the first prompt is marked here. A later prompt theme that rebuilds PS1 in this
      # first cycle can drop the input-start mark for that one prompt only.
      _inkterm_precmd
    fi
    unset _inkterm_si_dir
    return $last
  }
  add-zsh-hook precmd _inkterm_load
else
  # Not an interactive shell with the integration on: the private folder variable is dropped.
  unset _inkterm_si_dir
fi
