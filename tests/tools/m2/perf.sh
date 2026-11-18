#!/bin/sh
# M2 frame-time scene for docs/PERF.md (run at 200x60 with INKTERM_LOG=debug, see TESTING.md):
# 1) 40 full-screen redraws of the same text (full damage, glyphs cached after the first),
# 2) a command typed one key every 80 ms (lamp-only frames while the lamp eases),
# 3) idle at the prompt (flicker frames only).
line='The quick brown fox jumps over the lazy dog 0123456789 {}[]()<>=+-*/ ~!@#$%^&| abcdefghijklmnopqrstuvwxyz ABCDEFGHIJKLMNOPQRSTUVWXYZ the end of the line .....'
i=0
while [ $i -lt 40 ]; do
    printf '\033[H'
    j=0
    while [ $j -lt 59 ]; do
        printf '%s\n' "$line"
        j=$((j + 1))
    done
    sleep 0.05
    i=$((i + 1))
done
printf '\033[2J\033[H$ '
for c in e c h o ' ' l a m p ' ' f o l l o w s ' ' t h e ' ' c u r s o r ' ' w h i l e ' ' t y p i n g; do
    printf '%s' "$c"
    sleep 0.08
done
sleep 60
