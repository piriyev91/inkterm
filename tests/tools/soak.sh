#!/usr/bin/env bash
# `just soak MINUTES` / `just soak-smoke` (SPEC 10 T-SOAK, D112, D114): runs the in-app soak
# driver (cargo feature `soak`, release build) as a separate automation instance on a scratch
# HOME (own log, own config, never forwards to a running Inkterm) and prints the CSV summary.
#
#   soak.sh MINUTES [WARMUP_SECONDS] [--visible]
#
# Up to 9 minutes the run is hidden (`--bench-hidden`, D133: no window is ever shown, frames go
# to the offscreen target; `--exit-after` is capped at 600 s there, so 9 min + 30 s margin).
# Longer runs need a visible window (the cap does not apply) and are refused without --visible
# (or INKTERM_SOAK_VISIBLE=1) and an interactive stdin: the owner starts them, see docs/TESTING.md. WARMUP_SECONDS defaults to 3600 (SPEC: growth judged after the
# first hour); the smoke run passes 60 so a 5-minute run still judges something.
# Exit 0 = every criterion PASS, 1 = a FAIL or no summary (crash), 2 = usage / build error.
set -uo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
minutes=""
warmup=3600
visible="${INKTERM_SOAK_VISIBLE:-0}"
pos=0
for a in "$@"; do
    case "$a" in
        --visible) visible=1 ;;
        *)
            pos=$((pos + 1))
            if [[ "$pos" -eq 1 ]]; then minutes="$a"; elif [[ "$pos" -eq 2 ]]; then warmup="$a"; else minutes=""; fi
            ;;
    esac
done
if ! [[ "$minutes" =~ ^[0-9]+$ ]] || ! [[ "$warmup" =~ ^[0-9]+$ ]] || [[ "$minutes" -lt 1 ]]; then
    echo "usage: soak.sh MINUTES [WARMUP_SECONDS] [--visible]   (MINUTES: whole number >= 1)"
    exit 2
fi
secs=$((minutes * 60))
if [[ "$minutes" -le 9 ]]; then
    mode=hidden
    gui_flags="--bench-hidden --focus on"
    exit_after=$(((secs + 30) * 1000))
else
    # A visible window must never appear by accident (an agent, a script, a typo).
    if [[ "$visible" != 1 ]]; then
        echo "soak: refused: $minutes minutes needs a VISIBLE window (a hidden run is capped at 9 minutes, D133)."
        echo "soak: re-run with the explicit flag, from a terminal:  just soak $minutes --visible   (or INKTERM_SOAK_VISIBLE=1)"
        exit 2
    fi
    if [[ ! -t 0 ]]; then
        echo "soak: refused: a visible run must be started from an interactive terminal (stdin is not a TTY)."
        exit 2
    fi
    mode=visible
    gui_flags="--render-occluded --focus on"
    exit_after=$(((secs + 120) * 1000))
    cat <<MSG
soak: $minutes minutes is over the 9-minute limit of a hidden run (D133 caps --exit-after at 600 s),
soak: so this run opens a VISIBLE Inkterm window (4 panes, continuous output) for $minutes minutes.
soak: The window stays on screen, the Mac must not sleep (use 'caffeinate -dimsu just soak $minutes --visible'
soak: for an overnight run), and the run ends by itself.
MSG
fi

# Own target dir: the soak build never overwrites target/release/inkterm.
cargo build --release --locked --offline -q -p inkterm-app --features soak --target-dir target/soak-build || exit 2
mkdir -p target/soak
cp target/soak-build/release/inkterm target/soak/inkterm
stamp="$(date +%Y%m%d-%H%M%S)"
csv="$root/target/soak/soak-$stamp.csv"
home="$root/target/soak/home-$stamp"
mkdir -p "$home"
# The run's log is kept next to the CSV; the scratch HOME goes.
cleanup() {
    kill "$pid" 2>/dev/null
    cp "$home/Library/Logs/Inkterm/inkterm.log" "${csv%.csv}.log" 2>/dev/null
    rm -rf "$home"
}
trap cleanup EXIT
echo "soak: mode=$mode duration=${minutes} min warm-up=${warmup} s csv=$csv"
# shellcheck disable=SC2086
HOME="$home" INKTERM_LOG=info INKTERM_SOAK_SECS="$secs" INKTERM_SOAK_CSV="$csv" \
    INKTERM_SOAK_WARMUP_SECS="$warmup" \
    target/soak/inkterm $gui_flags --cols 200 --rows 60 --exit-after "$exit_after" \
    -e /bin/sh "$root/tests/tools/soak-output.sh" >"$home/stdout.txt" 2>&1 &
pid=$!
wait "$pid"
code=$?
if ! grep -q '^# verdict:' "$csv" 2>/dev/null; then
    echo "soak: FAIL - the app ended (exit $code) without a verdict (crash or early exit); last output:"
    tail -n 15 "$home/stdout.txt"
    tail -n 5 "$home/Library/Logs/Inkterm/inkterm.log" 2>/dev/null
    exit 1
fi
grep '^# ' "$csv" | sed 's/^# /soak: /'
echo "soak: csv $csv ($(($(wc -l <"$csv") - 1)) rows)"
[[ "$code" -eq 0 ]]
