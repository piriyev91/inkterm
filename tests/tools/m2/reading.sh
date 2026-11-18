#!/bin/sh
# M2 scene: a full-screen program with the cursor hidden (DECTCEM reset) - after 500 ms the
# lamp switches to reading mode (docs/m2/reading-mode.png).
cd "$(dirname "$0")/../../.." || exit 1
printf '\033[?1049h\033[H\033[?25l'
printf '\033[7m %-78s\033[0m\n' "SPEC.md - section 3.3 (reading mode: cursor hidden)"
sed -n '110,130p' SPEC.md | cut -c1-80
sleep 30
