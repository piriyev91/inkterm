#!/bin/sh
# Endless output for T-SOAK (D112): about 800 lines per second with colours and UTF-8, so the
# pane scrolls continuously and its scrollback churns. Dies with its pane (SIGHUP).
exec /usr/bin/perl -e '$| = 1; my $i = 0;
while (1) {
    for (1 .. 40) {
        printf("\e[3%dm%07d soak line \xc3\xa9\xe2\x82\xac the quick brown fox jumps over the lazy dog\e[0m\n", $i % 8, $i);
        $i++;
    }
    select(undef, undef, undef, 0.05);
}'
