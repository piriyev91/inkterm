# Inkterm shell integration for fish (written for Inkterm, no third-party code).
#
# Add to ~/.config/fish/config.fish:   source "<path to>/inkterm.fish"
#
# Marks every prompt (OSC 133 A/B), command output (C) and command end with its exit status
# (D;status), and reports the working directory (OSC 7). Active only inside Inkterm and only
# once per shell; the prompt keeps its look and the value of $status.

status is-interactive; or return 0
test "$TERM_PROGRAM" = Inkterm; or return 0
set -q _inkterm_si; and return 0
set -g _inkterm_si 1

# OSC 7 with the host name and the percent-encoded working directory.
function __inkterm_osc7
    printf '\e]7;file://%s%s\a' $hostname (string escape --style=url -- $PWD)
end

function __inkterm_osc7_on_pwd --on-variable PWD
    __inkterm_osc7
end

function __inkterm_preexec --on-event fish_preexec
    printf '\e]133;C\a'
end

function __inkterm_postexec --on-event fish_postexec
    printf '\e]133;D;%d\a' $status
end

function __inkterm_status
    return $argv[1]
end

# Wrap the user's prompt: A before it, B after it, $status handed on untouched.
if not functions -q __inkterm_user_prompt
    functions -q fish_prompt; or function fish_prompt; end
    functions -c fish_prompt __inkterm_user_prompt
    function fish_prompt
        set -l last $status
        printf '\e]133;A\a'
        __inkterm_status $last
        __inkterm_user_prompt
        printf '\e]133;B\a'
    end
end

__inkterm_osc7
