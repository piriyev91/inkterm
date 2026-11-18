#!/usr/bin/env bash
# Throughput check of SPEC 9: `cat` of a 100 MB mixed ASCII/UTF-8 file inside Inkterm.
#
# Generates target/bench/mixed-100mb.txt once (deterministic), then runs the release binary
# with `--bench-cat`, which spawns `cat FILE` as the pane command, renders normally and prints
# MB/s and the longest frame gap when the child exits. Extra arguments are passed to inkterm
# (e.g. --render-occluded when the screen is locked, --cols/--rows for the grid size).
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
out="$root/target/bench/mixed-100mb.txt"
size=$((100 * 1000 * 1000))

if [[ ! -f "$out" ]] || [[ "$(wc -c <"$out" | tr -d ' ')" -ne "$size" ]]; then
    mkdir -p "$(dirname "$out")"
    # About 1 MB of mixed lines: ASCII code and logs, Latin accents, Cyrillic, Greek, CJK,
    # box drawing, emoji, SGR colours; then repeated and cut to exactly 100 MB.
    perl -CS -e '
        my @w = ("alpha", "beta", "gamma", "delta", "release", "build", "ok", "error",
                 "caf\x{e9}", "na\x{ef}ve", "\x{fc}ber", "\x{43f}\x{440}\x{438}\x{432}\x{435}\x{442}",
                 "\x{3b1}\x{3b2}\x{3b3}", "\x{4e2d}\x{6587}", "\x{65e5}\x{672c}\x{8a9e}",
                 "\x{2500}\x{2500}\x{253c}\x{2500}\x{2500}", "\x{1F600}", "\x{2713}");
        my $n = 0;
        my $s = 1;
        while ($n < 1_000_000) {
            my $line = sprintf("%06d ", $n % 999_999);
            for my $i (0 .. 11) {
                $s = ($s * 1103515245 + 12345) % 2147483648;
                my $word = $w[$s % @w];
                $line .= ($s % 7 == 0) ? "\e[3" . ($s % 8) . "m$word\e[0m " : "$word ";
            }
            $line .= "\n";
            print $line;
            $n += length($line);
        }' >"$out.block"
    : >"$out.tmp"
    while [[ "$(wc -c <"$out.tmp" | tr -d ' ')" -lt "$size" ]]; do
        cat "$out.block" >>"$out.tmp"
    done
    head -c "$size" "$out.tmp" >"$out"
    rm -f "$out.block" "$out.tmp"
fi

bin="$root/target/release/inkterm"
if [[ ! -x "$bin" ]]; then
    cargo build --release --locked -p inkterm-app --manifest-path "$root/Cargo.toml"
fi
"$bin" --bench-cat "$out" "$@"
