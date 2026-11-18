#!/bin/sh
# M1 smoke scene: a shell session with a neutral prompt (docs/m1/shell.png). Commands are
# echoed after the prompt and run for real.
p="ink@inkwell:~/src/inkterm \$ "
run() {
    printf '%s%s\n' "$p" "$*"
    sh -c "$*"
}
cd /usr/share || exit 1
run 'echo "TERM=$TERM COLORTERM=$COLORTERM TERM_PROGRAM=$TERM_PROGRAM"'
run 'stty size'
run 'ls -l /usr/bin | head -6'
run 'uname -sm'
run 'printf "\033[1;32mok\033[0m %s\n" "$(date -u +%Y)"; tput cols; tput lines'
printf '%s' "$p"
sleep 30
