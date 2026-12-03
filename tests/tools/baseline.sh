#!/usr/bin/env bash
# `just baseline` (refactor step 0, docs/specs/refactor-step0.md 2.3, D-R0-4): idle CPU and
# per-pane memory of the release app, 5 runs per row. Rows I1..I4 (idle CPU) and M1..M3 (footprint
# with full scrollback). Every app run is isolated (`env -i`, own HOME and TMPDIR under target/,
# hidden, `--exit-after`), a background run is the app's own pid and is ended by `kill <pid>` (never
# by name). The baseline rows never use the App Nap guard of the latency harness: they measure the
# real behaviour, napping included (D-R0-28).
# Load rule D-R0-26a (refactor step 2, D-R2-84): no wait for the load and no load threshold; every
# successful attempt keeps its value, and the 1-minute load before and after it is recorded. An
# attempt is discarded only when it fails or a cargo / rustc / fuzz process runs (matched, not
# killed; wait up to 120 s for none before an attempt, at most 3 attempts per run); a run that
# never gets a kept attempt makes the row `not-verified`.
# Output: `baseline: <row> value=<median><unit> min=<x> max=<y> runs=<n> load1=<median load1 before the kept runs> load=<b>,<a>[;...] status=ok|not-verified`
set -uo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
# footprint_parse, settle_step and median come from bench.sh (library mode: functions only).
# shellcheck disable=SC1091
INKTERM_BENCH_LIB=1 source "$root/tests/tools/bench.sh"
set -uo pipefail

cores="$(/usr/sbin/sysctl -n hw.logicalcpu 2>/dev/null)"
loadavg1() { /usr/sbin/sysctl -n vm.loadavg 2>/dev/null | awk '{ for (i = 1; i <= NF; i++) if ($i ~ /^[0-9]+([.][0-9]+)?$/) { print $i; exit } }'; }
busy() { pgrep -x cargo >/dev/null 2>&1 || pgrep -x rustc >/dev/null 2>&1 || pgrep -f 'cargo-fuzz|libfuzzer' >/dev/null 2>&1; }
quiet_now() {
    ! busy
}
wait_quiet() {
    local w=0
    while [[ "$w" -lt 120 ]]; do
        quiet_now && return 0
        sleep 5
        w=$((w + 5))
    done
    quiet_now
}
med2() { sort -n | awk '{a[NR]=$1} END { if (NR % 2) printf "%.2f\n", a[(NR+1)/2]; else if (NR) printf "%.2f\n", (a[NR/2] + a[NR/2+1]) / 2 }'; }

work="$root/target/baseline/run-$$"
mkdir -p "$work"
pid=""
cleanup() {
    [[ -n "${pid:-}" ]] && kill "$pid" 2>/dev/null
    rm -rf "$work"
}
trap cleanup EXIT
trap 'cleanup; exit 130' INT TERM

echo "baseline: $(date '+%Y-%m-%d %H:%M') | $(/usr/sbin/sysctl -n machdep.cpu.brand_string) | macOS $(sw_vers -productVersion) | $(rustc -V) | $(git rev-parse --short HEAD) | cores=$cores"

cargo build --release --locked --offline -q -p inkterm-app -p inkterm-term --bin inkterm --bin echo-loop || exit 2
e2e_target="$root/target/bench-e2e"
cargo build --release --locked --offline -q -p inkterm-app --features e2e-hooks --bin inkterm --target-dir "$e2e_target" || exit 2
bin="$root/target/release/inkterm"
e2e_bin="$e2e_target/release/inkterm"
echo_loop="$root/target/release/echo-loop"
grid="--cols 200 --rows 60"
big="--cols 300 --rows 100"

# launch TAG ENV... BINARY ARGS...: the app in the background, own pid in $pid; sets $home and $err.
launch() {
    local tag="$1"
    shift
    home="$work/home-$tag"
    local tmp="$work/tmp-$tag"
    err="$work/err-$tag.txt"
    mkdir -p "$home/.config/inkterm" "$tmp"
    printf '[sound]\nenabled = false\n[sidebar]\nmode = "always"\n' >"$home/.config/inkterm/inkterm.toml"
    (cd "$work" && exec env -i PATH=/usr/bin:/bin HOME="$home" TMPDIR="$tmp/" "$@" 2>"$err" >/dev/null) &
    pid=$!
}
stop_app() {
    kill "$pid" 2>/dev/null
    wait "$pid" 2>/dev/null
    pid=""
}
cpu_seconds() { ps -o cputime= -p "$1" 2>/dev/null | awk -F'[:]' '{ s = 0; for (i = 1; i <= NF; i++) s = s * 60 + $i; print s }'; }
# wait_line FILE PATTERN SECONDS: 0 when the pattern shows up while the app is alive.
wait_line() {
    local i
    for ((i = 0; i < $3; i++)); do
        grep -q "$2" "$1" 2>/dev/null && return 0
        kill -0 "$pid" 2>/dev/null || return 1
        sleep 1
    done
    return 1
}
# settled_footprint: sets V (MB, D264 sampling: one per second, settled within 1 MB after >= 21 s,
# 30 s bound); returns 1 without a sample.
settled_footprint() {
    local t0=$SECONDS el prev="" cur="" step
    V=""
    while :; do
        sleep 1
        el=$((SECONDS - t0))
        cur="$(footprint -p "$pid" 2>/dev/null | footprint_parse | cut -d' ' -f1)"
        if [[ -z "$cur" ]]; then
            [[ "$el" -ge 30 ]] && break
            continue
        fi
        V="$cur"
        step="$(settle_step "$el" "$prev" "$cur")"
        prev="$cur"
        [[ "$step" != pending ]] && break
    done
    [[ -n "$V" ]]
}

# Helper scripts of the app's panes (absolute paths, #!/bin/sh).
cat >"$work/fill.sh" <<'SH'
#!/bin/sh
/usr/bin/awk 'BEGIN { for (i = 1; i <= 20000; i++) print i " 0123456789 the quick brown fox jumps over the lazy dog 0123456789 0123456789" }'
exec /bin/sleep 600
SH
chmod +x "$work/fill.sh"
# pane.sh: the first pane to create the ticker directory prints the time once per second.
make_pane_sh() { # DIR
    cat >"$work/pane.sh" <<SH
#!/bin/sh
if /bin/mkdir "$1/ticker" 2>/dev/null; then
    while :; do /bin/date; /bin/sleep 1; done
fi
exec /bin/sleep 600
SH
    chmod +x "$work/pane.sh"
}

# ---- row runners: each sets V (the run's value) and returns 0 on a sample ----
# idle_run FLAGS...: release app, 6 s warm-up, CPU % of one core over 18 s.
idle_run() {
    launch "$ROW-$RUN" INKTERM_LOG=debug "$bin" --bench-hidden --focus on $grid --exit-after 26000 "$@" -e "$echo_loop"
    local log="$home/Library/Logs/Inkterm/inkterm.log" c1 c2 f1 f2
    sleep 6
    c1="$(cpu_seconds "$pid")"
    f1="$(grep -c ' frame=' "$log" 2>/dev/null || true)"
    sleep 18
    c2="$(cpu_seconds "$pid")"
    f2="$(grep -c ' frame=' "$log" 2>/dev/null || true)"
    stop_app
    [[ -n "$c1" && -n "$c2" ]] || return 1
    V="$(awk -v a="$c1" -v b="$c2" 'BEGIN { printf "%.2f", (b - a) / 18 * 100 }')"
    FRAMES="$((f2 - f1))"
}
idle64_run() { # I4
    make_pane_sh "$work/tmp-$ROW-$RUN"
    mkdir -p "$work/tmp-$ROW-$RUN"
    launch "$ROW-$RUN" INKTERM_LOG=info INKTERM_SIDEBAR_E2E=script:bench64 INKTERM_TEST_SHELL="$work/pane.sh" \
        "$e2e_bin" --bench-hidden --focus on --no-flicker --cursor-blink off $big --exit-after 100000
    local c1 c2
    if ! wait_line "$err" 'sidebar e2e: armed bench64' 60; then stop_app; return 1; fi
    c1="$(cpu_seconds "$pid")"
    sleep 30
    c2="$(cpu_seconds "$pid")"
    stop_app
    [[ -n "$c1" && -n "$c2" ]] || return 1
    V="$(awk -v a="$c1" -v b="$c2" 'BEGIN { printf "%.2f", (b - a) / 30 * 100 }')"
}
mem_run() { # SCENARIO LABEL: sets V (settled footprint MB)
    launch "$ROW-$RUN" INKTERM_LOG=info INKTERM_SIDEBAR_E2E="script:$1" INKTERM_TEST_SHELL="$work/fill.sh" \
        "$e2e_bin" --bench-hidden --focus on --no-flicker --cursor-blink off $big --exit-after 100000
    if ! wait_line "$err" "sidebar e2e: span $2 " 90; then stop_app; return 1; fi
    settled_footprint
    local rc=$?
    stop_app
    return "$rc"
}

# measure ROW UNIT FUNC ARGS...: 5 runs, up to 3 attempts each; sets M_VALUES (per-run values),
# M_LOADS, M_OK (0 when a run had no valid attempt).
measure() {
    local row="$1" unit="$2" fn="$3" n r ok b a rc
    shift 3
    ROW="$row"
    M_VALUES=""
    M_IDX=""
    M_FRAMES=""
    M_L1=""
    M_OK=1
    ALL_LOADS=""
    for RUN in 1 2 3 4 5; do
        n=0
        ok=0
        M_LOADS=""
        while [[ "$n" -lt 3 && "$ok" == 0 ]]; do
            n=$((n + 1))
            wait_quiet
            b="$(loadavg1)"
            busy && { M_LOADS="${M_LOADS:+$M_LOADS/}${b:-na},busy"; continue; }
            "$fn" "$@"
            rc=$?
            a="$(loadavg1)"
            M_LOADS="${M_LOADS:+$M_LOADS/}${b:-na},${a:-na}"
            [[ "$rc" -eq 0 ]] || continue
            busy && continue
            ok=1
            M_VALUES="$M_VALUES $V"
            M_FRAMES="$M_FRAMES ${FRAMES:-0}"
            M_L1="$M_L1 ${b:-na}"
        done
        [[ "$ok" == 1 ]] || M_OK=0
        # Per-run index (a run without a valid attempt keeps its slot as na): M3 pairs by run.
        if [[ "$ok" == 1 ]]; then M_IDX="$M_IDX $V"; else M_IDX="$M_IDX na"; fi
        ALL_LOADS="$ALL_LOADS${ALL_LOADS:+;}$M_LOADS"
    done
    M_LOADS="$ALL_LOADS"
}
print_row() { # ROW UNIT [VALUES-OVERRIDE]
    local vals="${3:-$M_VALUES}" st=ok l1
    [[ "$M_OK" == 1 ]] || st=not-verified
    # shellcheck disable=SC2086
    l1="$(printf '%s\n' $M_L1 | grep -E '^[0-9]+([.][0-9]+)?$' | med2)"
    if [[ -z "${vals// /}" ]]; then
        printf 'baseline: %s value=na min=na max=na runs=0 load1=%s load=%s status=not-verified\n' "$1" "${l1:-na}" "$M_LOADS"
        return
    fi
    # shellcheck disable=SC2086
    printf 'baseline: %s value=%s%s min=%s%s max=%s%s runs=%s load1=%s load=%s status=%s\n' "$1" \
        "$(printf '%s\n' $vals | med2)" "$2" "$(printf '%s\n' $vals | sort -n | head -1)" "$2" \
        "$(printf '%s\n' $vals | sort -n | tail -1)" "$2" "$(printf '%s\n' $vals | wc -l | tr -d ' ')" "${l1:-na}" "$M_LOADS" "$st"
}

FRAMES=0
# Frames drawn in the 18 s window of each valid run, from the debug log (not part of the baseline line).
print_frames() { echo "   ($1: frames per 18 s window, per valid run:${M_FRAMES:- none})"; }
measure I1 % idle_run --no-flicker --cursor-blink off
print_row I1 %
print_frames I1
measure I2 % idle_run --no-flicker
print_row I2 %
print_frames I2
measure I3 % idle_run
print_row I3 %
print_frames I3
measure I4 % idle64_run
print_row I4 %

# M1 and M2 per run; M3 = (M2 - M1) / 63 per run, median of the 5 per-run values.
measure M1 MB mem_run idle idle
m1_vals="$M_IDX"; m1_ok="$M_OK"; m1_loads="$M_LOADS"; m1_l1="$M_L1"
print_row M1 MB
measure M2 MB mem_run bench64 bench64
m2_vals="$M_IDX"; m2_ok="$M_OK"
print_row M2 MB
# Per-run pairs by run index; a run that is na in M1 or M2 gives no M3 value.
m3_vals="$(paste -d' ' <(printf '%s\n' $m1_vals) <(printf '%s\n' $m2_vals) | awk '$1 != "na" && $2 != "na" { printf "%.2f\n", ($2 - $1) / 63 }' | tr '\n' ' ')"
M_LOADS="$M_LOADS"
[[ "$m1_ok" == 1 && "$m2_ok" == 1 ]] && M_OK=1 || M_OK=0
M_LOADS="$m1_loads | $M_LOADS"
M_L1="$m1_l1 $M_L1"
print_row M3 MB "$m3_vals"
exit 0
