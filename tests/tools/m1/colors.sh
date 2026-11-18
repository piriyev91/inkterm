#!/bin/sh
# M1 smoke scene: SGR colours and attributes (docs/m1/colors.png).
e=$(printf '\033')
printf '16 colours, foreground (normal / bright):\n'
for i in 0 1 2 3 4 5 6 7; do printf '%s[3%sm fg%s %s[0m' "$e" "$i" "$i" "$e"; done; printf '\n'
for i in 0 1 2 3 4 5 6 7; do printf '%s[9%sm fg%s %s[0m' "$e" "$i" "$((i + 8))" "$e"; done; printf '\n'
printf '16 colours, background:\n'
for i in 0 1 2 3 4 5 6 7; do printf '%s[4%sm bg%s %s[0m' "$e" "$i" "$i" "$e"; done; printf '\n'
for i in 0 1 2 3 4 5 6 7; do printf '%s[10%sm bg%s %s[0m' "$e" "$i" "$((i + 8))" "$e"; done; printf '\n'
printf '256-colour cube and grey ramp (background):\n'
i=16
while [ $i -lt 232 ]; do
    printf '%s[48;5;%sm  %s[0m' "$e" "$i" "$e"
    if [ $(((i - 15) % 36)) -eq 0 ]; then printf '\n'; fi
    i=$((i + 1))
done
while [ $i -lt 256 ]; do printf '%s[48;5;%sm  %s[0m' "$e" "$i" "$e"; i=$((i + 1)); done; printf '\n'
printf 'truecolor foreground ramp:\n'
i=0
while [ $i -lt 72 ]; do
    r=$((255 - i * 255 / 71)); g=$((i * 255 / 71)); b=$((128 + i))
    printf '%s[38;2;%s;%s;%sm#%s[0m' "$e" "$r" "$g" "$b" "$e"
    i=$((i + 1))
done; printf '\n'
printf 'attributes:\n'
printf '%s[1mbold%s[0m %s[2mfaint%s[0m %s[3mitalic%s[0m %s[1;3mbold-italic%s[0m %s[7mreverse%s[0m %s[9mstrike%s[0m %s[8mhidden%s[0m\n' \
    "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e"
printf '%s[4msingle%s[0m %s[4:2mdouble%s[0m %s[4:3mcurly%s[0m %s[4:4mdotted%s[0m %s[4:5mdashed%s[0m %s[4:3;58;5;1mred curly%s[0m %s[31;7mred reverse%s[0m\n' \
    "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e" "$e"
printf 'unicode: caf\303\251 e\314\201 na\303\257ve \320\277\321\200\320\270\320\262\320\265\321\202 \316\261\316\262\316\263 \344\270\255\346\226\207 \346\227\245\346\234\254\350\252\236 \360\237\230\200 \360\237\221\215 \342\234\223\n'
printf '%s[5 qbar cursor (DECSCUSR 5) after this line:\n' "$e"
sleep 30
