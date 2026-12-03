#!/usr/bin/env bash
# `just timings` (refactor step 0, docs/specs/refactor-step0.md 2.2, D-R0-3): build timings of the
# workspace in the dev profile, in a dedicated target dir (target/timings), so the owner's
# target/debug is never cleaned. Rows T1..T7, one `timings:` line each; hot rows are the median of
# 3 runs. Load rule D-R0-2 / D-R0-26: a run is valid only when the smaller of the 1-minute load
# before and after is below half the logical cores and no other cargo / rustc / fuzz process runs
# (the process list is matched, nothing is killed); the script waits up to 120 s before an
# attempt and retries a not-verified run at most 3 times. Exit 0 always (it is a measurement), 2
# when a cargo command fails, the time file cannot be created or a row has no wall time (status=fail, refactor step 1, D-R1-111). bash 3.2 compatible.
set -uo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
TD=target/timings
cores="$(/usr/sbin/sysctl -n hw.logicalcpu 2>/dev/null)"
loadavg1() { /usr/sbin/sysctl -n vm.loadavg 2>/dev/null | awk '{ for (i = 1; i <= NF; i++) if ($i ~ /^[0-9]+([.][0-9]+)?$/) { print $i; exit } }'; }
busy() { pgrep -x cargo >/dev/null 2>&1 || pgrep -x rustc >/dev/null 2>&1 || pgrep -f 'cargo-fuzz|libfuzzer' >/dev/null 2>&1; }
quiet_now() {
    local l
    l="$(loadavg1)"
    [[ -n "$l" && -n "$cores" ]] && awk -v l="$l" -v c="$cores" 'BEGIN { exit !(l + 0 < c / 2) }' && ! busy
}
# wait_quiet [SECONDS]: waits up to SECONDS (default 120, polling every 5 s) for a quiet machine;
# returns 0 when quiet.
wait_quiet() {
    local w=0 bound="${1:-120}"
    while [[ "$w" -lt "$bound" ]]; do
        quiet_now && return 0
        sleep 5
        w=$((w + 5))
    done
    quiet_now
}
median() { sort -n | awk '{a[NR]=$1} END { if (NR % 2) print a[(NR+1)/2]; else if (NR) printf "%.2f\n", (a[NR/2] + a[NR/2+1]) / 2 }'; }
CARGO_FLAGS=(--locked --offline --timings)
fail=0
tf="$(mktemp "${TMPDIR:-/tmp}/timings-time.XXXXXX" 2>/dev/null)" || tf=""
if [[ -z "$tf" ]]; then
    echo "timings: status=fail reason=tempfile dir=${TMPDIR:-/tmp}"
    exit 2
fi
trap 'rm -f "$tf"' EXIT

# attempt CMD...: one measured run. Sets A_S (wall seconds), A_LOAD ("b,a"), A_OK (1 valid).
attempt() {
    local b a ok=1
    wait_quiet "${WAIT_S:-120}" || ok=0
    b="$(loadavg1)"
    busy && ok=0
    : > "$tf"
    /usr/bin/time -p -o "$tf" "$@" >/dev/null 2>&1
    local rc=$?
    a="$(loadavg1)"
    busy && ok=0
    if [[ "$rc" -ne 0 ]]; then fail=1; fi
    A_S="$(awk '/^real/ { print $2 }' "$tf")"
    A_LOAD="${b:-na},${a:-na}"
    if ! awk -v b="${b:-}" -v a="${a:-}" -v c="${cores:-0}" 'BEGIN { l = (b + 0 < a + 0) ? b + 0 : a + 0; exit !(c > 0 && b != "" && a != "" && l < c / 2) }'; then ok=0; fi
    A_OK=$ok
}
html() { ls -t "$TD"/cargo-timings/cargo-timing-*.html 2>/dev/null | head -1; }

# one_run CMD...: up to 3 attempts for one run (touching $PREP_FILE before each); sets R_S, R_OK,
# R_LOADS (every attempt).
one_run() {
    local n=0
    R_LOADS=""
    R_OK=0
    while [[ "$n" -lt 3 ]]; do
        n=$((n + 1))
        touch "$PREP_FILE"
        attempt "$@"
        R_LOADS="${R_LOADS:+$R_LOADS/}$A_LOAD"
        R_S="$A_S"
        if [[ "$A_OK" == 1 ]]; then R_OK=1; break; fi
    done
}

print_row() { # ROW SECONDS-LIST OKS LOADS RUNS
    local row="$1" list="$2" oks="$3" loads="$4" runs="$5" st=ok
    [[ "$oks" == *0* ]] && st=not-verified
    local nv
    nv="$(printf '%s\n' $list | grep -c .)"
    if [[ "$nv" -lt "$runs" ]]; then st=fail; fail=1; fi
    printf 'timings: %s wall_s=%s max_s=%s runs=%s load=%s status=%s html=%s\n' "$row" \
        "$(printf '%s\n' $list | median)" "$(printf '%s\n' $list | sort -n | tail -1)" "$runs" "$loads" "$st" "$(html)"
}

# hot ROW WARMUP-CMD TOUCH-FILE MEASURED-CMD: 3 runs, touch before each.
hot() {
    local row="$1" warm="$2" file="$3" cmd="$4" i list="" oks="" loads=""
    # shellcheck disable=SC2086
    cargo $warm "${CARGO_FLAGS[@]}" --target-dir "$TD" >/dev/null 2>&1 || fail=1
    for i in 1 2 3; do
        PREP_FILE="$file"
        # shellcheck disable=SC2086
        one_run cargo $cmd "${CARGO_FLAGS[@]}" --target-dir "$TD"
        list="$list $R_S"
        oks="$oks$R_OK"
        loads="${loads:+$loads;}$R_LOADS"
    done
    print_row "$row" "$list" "$oks" "$loads" 3
}

date_s="$(date '+%Y-%m-%d %H:%M')"
echo "timings: $date_s | $(/usr/sbin/sysctl -n machdep.cpu.brand_string) | macOS $(sw_vers -productVersion) | $(rustc -V) | $(git rev-parse --short HEAD) | cores=$cores"

# T1 + T2: cold build, then the test targets on top of it. One chain per attempt (a retry of T2
# alone would find T1's artefacts); the last valid attempt of each row is kept (the last attempt when none was valid).
t1s="" t1ok=0 t1l="" t2s="" t2ok=0 t2l=""
n=0
while [[ "$n" -lt 3 ]]; do
    n=$((n + 1))
    cargo clean --target-dir "$TD" >/dev/null 2>&1 || fail=1
    attempt cargo build --workspace "${CARGO_FLAGS[@]}" --target-dir "$TD"
    t1l="${t1l:+$t1l/}$A_LOAD"
    # Keep the last VALID attempt (the last one when none was valid).
    if [[ "$A_OK" == 1 || "$t1ok" != 1 ]]; then t1s="$A_S"; t1ok="$A_OK"; t1h="$(html)"; fi
    # T1 drives the load up; before T2 the quiet wait is up to 300 s (D-R0-31).
    WAIT_S=300 attempt cargo test --workspace --no-run "${CARGO_FLAGS[@]}" --target-dir "$TD"
    t2l="${t2l:+$t2l/}$A_LOAD"
    if [[ "$A_OK" == 1 || "$t2ok" != 1 ]]; then t2s="$A_S"; t2ok="$A_OK"; t2h="$(html)"; fi
    [[ "$t1ok" == 1 && "$t2ok" == 1 ]] && break
done
st_of() { if [[ -z "$1" ]]; then echo fail; elif [[ "$2" == 1 ]]; then echo ok; else echo not-verified; fi; }
[[ -z "$t1s" || -z "$t2s" ]] && fail=1
printf 'timings: T1 wall_s=%s max_s=%s runs=1 load=%s status=%s html=%s\n' "$t1s" "$t1s" "$t1l" "$(st_of "$t1s" "$t1ok")" "$t1h"
printf 'timings: T2 wall_s=%s max_s=%s runs=1 load=%s status=%s html=%s\n' "$t2s" "$t2s" "$t2l" "$(st_of "$t2s" "$t2ok")" "$t2h"

APP=crates/inkterm-app/src/main.rs
TERM=crates/inkterm-term/src/lib.rs
hot T3 "check -p inkterm-app" "$APP" "check -p inkterm-app"
hot T4 "build -p inkterm-app" "$APP" "build -p inkterm-app"
hot T5 "check --workspace" "$TERM" "check --workspace"
hot T6 "build --workspace" "$TERM" "build --workspace"
hot T7 "test --workspace --no-run" "$APP" "test --workspace --no-run"

[[ "$fail" -ne 0 ]] && exit 2
exit 0
