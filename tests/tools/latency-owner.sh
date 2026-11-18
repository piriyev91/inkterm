#!/usr/bin/env bash
# `just latency-owner` (SPEC 9, D105, D113): key latency measured with the owner typing.
# Opens a separate Inkterm (automation run: it never forwards to a running instance) with
# `echo-loop` as the pane command for 60 s. Type normally in that window. The application's
# own key-received -> frame-submitted timestamps go to target/bench/latency.log
# (`INKTERM_LATENCY_LOG`), and tests/tools/latency-summary.py prints p50 / p95 / p99.
# No Accessibility permission, no synthetic events. The window must be visible and focused;
# GUI flags are not added on purpose (a presented frame is what is measured).
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
cargo build --release --locked --offline -q -p inkterm-app -p inkterm-term --bin inkterm --bin echo-loop
log="$root/target/bench/latency.log"
mkdir -p "$(dirname "$log")"
rm -f "$log"
if pgrep -f 'cargo-fuzz|libfuzzer|just fuzz' >/dev/null 2>&1; then
    echo "note: a fuzz run is loading the machine; the numbers are PROVISIONAL"
fi
echo "An Inkterm window opens for 60 s with echo-loop. Click it, then type at your normal speed"
echo "(letters, spaces, Return; no pasting). It closes by itself."
home="$(mktemp -d)"
trap 'rm -rf "$home"' EXIT
HOME="$home" INKTERM_LATENCY_LOG="$log" "$root/target/release/inkterm" \
    --cols 200 --rows 60 --exit-after 60000 -e "$root/target/release/echo-loop" || true
python3 -I "$root/tests/tools/latency-summary.py" "$log"
