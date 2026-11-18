#!/bin/sh
# M2 scene: a short shell session, then a command typed at the prompt one key at a time so the
# lamp follows the cursor (docs/m2/lamp-shell.png, daylight.png, plain.png).
p="ink@inkwell:~/src/inkterm \$ "
run() {
    printf '%s%s\n' "$p" "$*"
    sh -c "$*"
}
cd "$(dirname "$0")/../../.." || exit 1
run 'ls crates'
run 'git status --short | head -4'
run 'printf "\033[1mbold\033[0m \033[2mfaint\033[0m \033[3mitalic\033[0m \033[4munder\033[0m \033[7mreverse\033[0m \033[31mred\033[0m \033[32mgreen\033[0m \033[34mblue\033[0m\n"'
run 'cargo --version'
printf '%s' "$p"
for c in g i t ' ' c o m m i t ' ' - m ' ' '"' l a m p ' ' f o l l o w s '"'; do
    printf '%s' "$c"
    sleep 0.06
done
sleep 30
