#!/bin/bash
# `just ci-selftest` (docs/specs/ci.md 11, T-CI, D260): the ci driver and the git hooks against
# fixtures. Never runs cargo. Output of the nested driver goes to target/ci-selftest.XXXXXX (removed
# when every check passes; older leftovers are pruned at the start); the scratch repository of the hook tests lives under $TMPDIR and is
# removed on exit. Prints one `T-CI: ok|FAIL <check>` line per check; exit 1 on any FAIL.

set -u

REPO="$(cd "$(dirname "$0")/../.." && pwd -P)"
cd "$REPO" || exit 2
RUN="$REPO/scripts/ci/run.sh"
mkdir -p "$REPO/target"
# Prune leftovers of failed runs: older than 24 h, always keeping the newest 3 (the age guard
# protects a concurrent run).
n=0
for d in $(ls -dt "$REPO"/target/ci-selftest.* 2>/dev/null); do
    n=$((n + 1))
    [ "$n" -le 3 ] && continue
    [ -d "$d" ] && [ ! -L "$d" ] && [ -n "$(find "$d" -maxdepth 0 -mmin +1440 2>/dev/null)" ] && rm -rf "$d"
done
OUT="$(mktemp -d "$REPO/target/ci-selftest.XXXXXX")" || exit 2
GOLDEN="$REPO/scripts/ci/fixtures/last.golden"

unset CI_SKIP CI_SKIP_REASON CI_STRICT CI_VISIBLE CI_FIXTURE_TIMEOUT CI_OUT INKTERM_CI_HOOK_PAUSE_DIR INKTERM_CI_FIXTURES

PASS_N=0
FAIL_N=0
SCRATCH=""
BG_PIDS=""

cleanup() {
    local p
    for p in $BG_PIDS; do kill "$p" 2>/dev/null; done
    [ -n "$SCRATCH" ] && rm -rf "$SCRATCH"
}
trap cleanup EXIT
trap 'cleanup; rm -rf "$OUT"; exit 130' INT TERM

ok() { PASS_N=$((PASS_N + 1)); echo "T-CI: ok   $1"; }
bad() { FAIL_N=$((FAIL_N + 1)); echo "T-CI: FAIL $1"; }
check() { # name command...: ok when the command succeeds
    local name="$1"
    shift
    if "$@" >/dev/null 2>&1; then ok "$name"; else bad "$name"; fi
}
eq() { # name actual expected
    if [ "$2" = "$3" ]; then ok "$1"; else bad "$1 (got '$2', want '$3')"; fi
}

# drv CI_OUT-dir [stage...]: the nested driver in the fixtures profile; sets RC.
drv() {
    local dir="$1"
    shift
    INKTERM_CI_FIXTURES=1 CI_OUT="$dir" "$RUN" fixtures "$@" >"$dir.stdout" 2>"$dir.stderr"
    RC=$?
}

start_of() { ps -o lstart= -p "$1" 2>/dev/null | sed 's/^ *//; s/ *$//'; }


# ---------------------------------------------------------------------------------------------
# T-CI-1: the whole fixture profile against the golden file
# ---------------------------------------------------------------------------------------------
D1="$OUT/t1"
mkdir -p "$D1"
CI_SKIP=fixture-declared INKTERM_CI_FIXTURES=1 CI_OUT="$D1" "$RUN" fixtures >"$D1.stdout" 2>"$D1.stderr"
RC=$?
eq "T-CI-1 exit code 1" "$RC" 1
normalise() {
    sed -E 's/ run=[^ ]*/ run=RUN/; s/ sha=[^ ]*/ sha=SHA/; s/ dirty=[01]/ dirty=D/; s/ t=[0-9]+s/ t=Ns/g; s#target/ci-selftest[^/]*/t1/[0-9]{8}T[0-9]{6}Z-[0-9]+#LOGS#g' "$1"
}
normalise "$D1/last.txt" >"$OUT/t1.last.norm"
if diff -u "$GOLDEN" "$OUT/t1.last.norm" >"$OUT/t1.diff" 2>&1; then
    ok "T-CI-1 last.txt equals last.golden"
else
    bad "T-CI-1 last.txt equals last.golden (see $OUT/t1.diff)"
    head -n 40 "$OUT/t1.diff"
fi
# Every <log>:<line> points at the evidence; every stage log exists.
evidence_ok=1
while read -r word stage kind subject loc; do
    [ "$word" = fail ] || continue
    case "$kind" in more) continue ;; esac
    [ "$stage" = all ] && continue
    file="${loc%:*}"
    n="${loc##*:}"
    text="$(sed -n "${n}p" "$REPO/$file" 2>/dev/null)"
    case "$kind" in
        test) pat='FAILED$' ;;
        skip) pat='skipped' ;;
        crash) pat='signal' ;;
        timeout) pat='^ci: timeout after' ;;
        leak) pat='^ci: leak ' ;;
        *) pat='.' ;;
    esac
    if ! printf '%s\n' "$text" | grep -Eq "$pat"; then
        evidence_ok=0
        echo "  evidence mismatch: $stage $kind $loc -> '$text'"
    fi
done <"$D1/last.txt"
eq "T-CI-1 every fail line points at its evidence" "$evidence_ok" 1
logs_ok=1
run_dir="$(sed -n 's/^logs //p' "$D1/last.txt")"
while read -r word stage _; do
    [ "$word" = stage ] || continue
    [ -f "$REPO/$run_dir$stage.log" ] || { logs_ok=0; echo "  missing log of $stage"; }
done <"$D1/last.txt"
eq "T-CI-1 every stage log exists" "$logs_ok" 1
check "T-CI-1 declared stage never ran" test ! -e "$D1/declared-ran"
check "T-CI-1 fixture-env passed (isolation, D252)" grep -q '^stage fixture-env PASS ' "$D1/last.txt"

# fixture-skip with the tool present, fixture-timestamps with a failing test.
D1B="$OUT/t1b"
mkdir -p "$D1B"
: >"$D1B/fixture-tool"
: >"$D1B/timestamps-variant"
drv "$D1B" fixture-skip fixture-timestamps
eq "T-CI-1 skip with the tool present: exit 1" "$RC" 1
check "T-CI-1 skip with the tool present is unexpected-skip" grep -q '^stage fixture-skip FAIL t=[0-9]*s reason=unexpected-skip' "$D1B/last.txt"
check "T-CI-1 timestamps with a failing test is FAIL" grep -q '^stage fixture-timestamps FAIL ' "$D1B/last.txt"
check "T-CI-1 timestamps SKIP carries proxy=0.110" grep -q 'reason=timestamps .*proxy=0.110' "$D1/last.txt"
check "T-CI-1 bare timestamps line (no libtest prefix) is SKIP with its proxy" grep -q '^stage fixture-timestamps-bare SKIP .*reason=timestamps .*proxy=0.110' "$D1/last.txt"
# D261: high load -> PASS with provisional=max-frame-gap; low load -> FAIL.
check "T-CI-1 D261 high load: PASS, loadavg, cores, provisional=max-frame-gap" grep -q '^stage fixture-bench-high PASS t=[0-9]*s pass=2 fail=0 info=1 loadavg=6.12,7.40 cores=10 provisional=max-frame-gap$' "$D1/last.txt"
check "T-CI-1 D261 low load: FAIL with the gap row" grep -q '^stage fixture-bench-low FAIL t=[0-9]*s pass=2 fail=1 info=1 loadavg=0.80,1.10 cores=10$' "$D1/last.txt"
check "T-CI-1 B8 hidden key-latency keys on the bench stage line" grep -q '^stage fixture-bench-latency PASS t=[0-9]*s pass=2 fail=0 info=1 loadavg=0.80,1.10 cores=10 latency-p50=9.10ms latency-p99=17.20ms latency-p999=21.40ms latency-n=2000 latency-lost=0$' "$D1/last.txt"
check "T-CI-1 latency lost=na: keys latency-lost=na latency=not-verified, no stray tokens" grep -q '^stage fixture-bench-latency-na PASS t=[0-9]*s pass=2 fail=0 info=1 loadavg=0.80,1.10 cores=10 latency-p50=9.10ms latency-p99=17.20ms latency-p999=21.40ms latency-n=2000 latency-lost=na latency=not-verified$' "$D1/last.txt"
# B4 / review: latency-summary.py --e2e status rules (counts, 1 % lost, missing done line).
LSD="$OUT/lat-e2e"
mkdir -p "$LSD"
for k in 1 2 3 4 5 6 7 8 9 10; do
    printf 'key_e2e seq=%s post_recv_us=100 post_write_us=200 post_snap_us=600 post_submit_us=9000 post_gpu_us=12000\n' "$k"
done >"$LSD/samples.log"
{ cat "$LSD/samples.log"; echo "latency_e2e_done n=10 lost=0"; } >"$LSD/ok.log"
{ cat "$LSD/samples.log"; echo "latency_e2e_done n=12 lost=1"; } >"$LSD/mismatch.log"
head -9 "$LSD/samples.log" >"$LSD/lost1.log"; echo "latency_e2e_done n=10 lost=1" >>"$LSD/lost1.log"
check "T-CI-1 latency e2e: counts add up and load ok -> status=ok, lost=0" bash -c "python3 -I '$REPO/tests/tools/latency-summary.py' --e2e '$LSD/ok.log' --load 1.0,1.0 --cores 10 | grep -q ' lost=0 .* status=ok\$'"
check "T-CI-1 latency e2e: missing done line -> lost=na, not-verified" bash -c "python3 -I '$REPO/tests/tools/latency-summary.py' --e2e '$LSD/samples.log' --load 1.0,1.0 --cores 10 | grep -q ' lost=na .* status=not-verified\$'"
check "T-CI-1 latency e2e: done n - lost != samples -> not-verified" bash -c "python3 -I '$REPO/tests/tools/latency-summary.py' --e2e '$LSD/mismatch.log' --load 1.0,1.0 --cores 10 | grep -q ' status=not-verified\$'"
check "T-CI-1 latency e2e: lost above 1 % -> not-verified" bash -c "python3 -I '$REPO/tests/tools/latency-summary.py' --e2e '$LSD/lost1.log' --load 1.0,1.0 --cores 10 | grep -q ' status=not-verified\$'"
check "T-CI-1 latency e2e: load at half the cores -> still ok (D-R0-26a, refactor step 2 D-R2-86)" bash -c "python3 -I '$REPO/tests/tools/latency-summary.py' --e2e '$LSD/ok.log' --load 5.0,6.0 --cores 10 | grep -q ' status=ok\$'"
# CI_STRICT=1 turns the PROVISIONAL row into a FAIL.
D1S="$OUT/t1s"
mkdir -p "$D1S"
CI_STRICT=1 drv "$D1S" fixture-bench-high
eq "T-CI-1 D261 CI_STRICT=1: provisional row is a FAIL (exit 1)" "$RC" 1
check "T-CI-1 D261 CI_STRICT=1: stage FAIL reason=provisional" grep -q '^stage fixture-bench-high FAIL t=[0-9]*s reason=provisional ' "$D1S/last.txt"
# Refactor step 1 (D-R1-52, D-R1-74): nextest records, each counted once.
DNX="$OUT/tnx"
mkdir -p "$DNX"
drv "$DNX" fixture-nx-fail fixture-nx-crash fixture-nx-silent fixture-nx-notests
eq "T-CI-1 nextest fixtures: exit 1" "$RC" 1
check "T-CI-1 nextest FAIL record" grep -q '^fail fixture-nx-fail test fx-term::it@t_bad::forced_failure .*/fixture-nx-fail\.log:15$' "$DNX/last.txt"
check "T-CI-1 nextest FAIL record not repeated" test "$(grep -c '^fail fixture-nx-fail test ' "$DNX/last.txt")" = 1
check "T-CI-1 nextest SIGABRT test record" grep -q '^fail fixture-nx-crash test fx-term::it@t_bad::forced_abort .*/fixture-nx-crash\.log:5$' "$DNX/last.txt"
check "T-CI-1 nextest SIGABRT crash record" grep -q '^fail fixture-nx-crash crash signal=SIGABRT .*/fixture-nx-crash\.log:5$' "$DNX/last.txt"
check "T-CI-1 nextest silent skip (indented)" grep -q '^fail fixture-nx-silent skip skipped: .*/fixture-nx-silent\.log:59$' "$DNX/last.txt"
check "T-CI-1 nextest empty selection is no-tests" grep -q '^fail fixture-nx-notests exit no-tests .*/fixture-nx-notests\.log:9$' "$DNX/last.txt"
# D-R1-28, D-R1-76: CI_STRICT=1 fails a fallback or another nextest version, not the pinned one.
DNS="$OUT/tnxs"
mkdir -p "$DNS"
CI_STRICT=1 drv "$DNS" fixture-nx-pass fixture-nx-mismatch fixture-nx-fallback
eq "T-CI-1 CI_STRICT=1 runner rule: exit 1" "$RC" 1
check "T-CI-1 CI_STRICT=1 pinned nextest stays PASS" grep -q '^stage fixture-nx-pass PASS t=[0-9]*s passed=5 failed=0 ignored=2 runner=nextest$' "$DNS/last.txt"
check "T-CI-1 CI_STRICT=1 version mismatch is FAIL reason=runner" grep -q '^stage fixture-nx-mismatch FAIL t=[0-9]*s reason=runner passed=5 failed=0 ignored=2 runner=cargo-nextest-mismatch:0\.9\.999$' "$DNS/last.txt"
check "T-CI-1 CI_STRICT=1 fallback is FAIL reason=runner" grep -q '^stage fixture-nx-fallback FAIL t=[0-9]*s reason=runner passed=1 failed=0 ignored=0 runner=cargo-test$' "$DNS/last.txt"
check "T-CI-1 CI_STRICT=1 runner record" grep -q '^fail fixture-nx-mismatch runner cargo-nextest-mismatch:0\.9\.999 .*/fixture-nx-mismatch\.log:1$' "$DNS/last.txt"
check "T-CI-1 nextest Summary notes are not counts" grep -q '^stage fixture-nx-notes PASS t=[0-9]*s passed=5 failed=0 ignored=2 runner=nextest$' "$D1/last.txt"
# D264: the memory keys, a peak over 300 MB, and bench.sh's settle / footprint parsing.
check "T-CI-1 D264 mem= peak= gpu= on the bench stage line" grep -q '^stage fixture-bench-mem PASS t=[0-9]*s pass=3 fail=0 info=1 mem=125.4MB peak=255.0MB gpu=68.1MB runs=5 unsettled=0$' "$D1/last.txt"
check "T-CI-1 D264 peak over 300 MB is a FAIL stage" grep -q '^stage fixture-bench-peak FAIL t=[0-9]*s pass=2 fail=1 info=1 mem=126.0MB peak=312.5MB gpu=68.1MB runs=5 unsettled=2$' "$D1/last.txt"
st() { INKTERM_BENCH_LIB=1 bash -c 'source "$1"; shift; settle_step "$@"' _ "$REPO/tests/tools/bench.sh" "$@"; }
eq "T-CI-1 D264 settled: within 1 MB at 21 s" "$(st 21 125.0 125.8)" settled
eq "T-CI-1 D264 pending: within 1 MB but at 20 s (not yet 20 full seconds)" "$(st 20 125.0 125.0)" pending
eq "T-CI-1 D264 pending: past 21 s but still moving" "$(st 25 125.0 130.0)" pending
eq "T-CI-1 D264 unsettled: still moving at the 30 s bound" "$(st 30 125.0 140.0)" unsettled
eq "T-CI-1 D264 first sample at 30 s: unsettled" "$(st 30 '' 140.0)" unsettled
md() { INKTERM_BENCH_LIB=1 bash -c 'source "$1"; shift; printf "%s\n" "$@" | median' _ "$REPO/tests/tools/bench.sh" "$@"; }
eq "T-CI-1 D264 median of an odd count" "$(md 3 1 2)" 2
eq "T-CI-1 D264 median of an even count is the mean of the two middle values" "$(md 4 1 2 3)" 2.5
fpo="$(printf '%s\n' '  Dirty    Swapped      Clean  Reclaimable    Regions    Category' '  68 MB       0 B        0 B          0 B          3    Owned physical footprint (unmapped) (graphics)' '3568 KB       0 B        0 B          0 B        152    IOAccelerator (graphics)' '  40 MB     4096 KB      0 B          0 B          5    Malloc Small' '   3 MB       0 B        0 B          0 B          5    Malloc Tiny' 'Auxiliary data:' '    phys_footprint: 125 MB' '    phys_footprint_peak: 255 MB' | INKTERM_BENCH_LIB=1 bash -c 'source "$1"; footprint_parse' _ "$REPO/tests/tools/bench.sh")"
eq "T-CI-1 D264 footprint_parse: footprint, peak, graphics, malloc" "$fpo" "125.0 255.0 68.0 47.0"
fpp() { printf '%s\n' "$@" | INKTERM_BENCH_LIB=1 bash -c 'source "$1"; footprint_parse' _ "$REPO/tests/tools/bench.sh"; }
eq "T-CI-1 D264 footprint_parse: no phys_footprint_peak drops the run" "$(fpp '  Dirty    Regions    Category' '  10 MB   3  Malloc Small' '    phys_footprint: 125 MB')" ""
eq "T-CI-1 D264 footprint_parse: no phys_footprint drops the run" "$(fpp '    phys_footprint_peak: 255 MB')" ""
eq "T-CI-1 D264 footprint_parse: missing graphics category gives n/a" "$(fpp '  Dirty    Clean  Reclaimable    Regions    Category' '  40 MB   0 B  0 B   5    Malloc Small' '    phys_footprint: 125 MB' '    phys_footprint_peak: 255 MB')" "125.0 255.0 n/a 40.0"
check "T-CI-1 D264 gpu=n/a is accepted on the stage line" grep -q '^stage fixture-bench-nogpu PASS t=[0-9]*s pass=3 fail=0 info=1 mem=125.4MB peak=255.0MB gpu=n/a runs=5 unsettled=0$' "$D1/last.txt"
check "T-CI-1 D264 fewer than 3 valid runs: FAIL reason=insufficient-runs" grep -q '^stage fixture-bench-fewruns FAIL t=[0-9]*s reason=insufficient-runs .*runs=2$' "$D1/last.txt"
# D261 gating function of bench.sh.
gs() { INKTERM_BENCH_LIB=1 bash -c 'source "$1"; shift; gap_status "$@"' _ "$REPO/tests/tools/bench.sh" "$@"; }
eq "T-CI-1 D261 gap 105, L = min(6, 7) of 10 cores: PROVISIONAL" "$(gs 105 6 7 10)" PROVISIONAL
eq "T-CI-1 D261 gap 105, one sample low (9, 3): FAIL (L is the smaller)" "$(gs 105 9 3 10)" FAIL
eq "T-CI-1 D261 gap 105, one sample unreadable: FAIL" "$(gs 105 '' 9 10)" FAIL
eq "T-CI-1 D261 gap 105, L 4.9 of 10 cores: FAIL" "$(gs 105 4.9 4 10)" FAIL
eq "T-CI-1 D261 gap 100, any load: PASS" "$(gs 100 9 9 10)" PASS
eq "T-CI-1 D261 unreadable samples: FAIL" "$(gs 105 '' '' 10)" FAIL

# ---------------------------------------------------------------------------------------------
# T-CI-2: refusals
# ---------------------------------------------------------------------------------------------
D2="$OUT/t2"
mkdir -p "$D2"
CI_OUT="$D2" "$RUN" fixtures >"$D2.stdout" 2>"$D2.stderr"
eq "T-CI-2 fixtures without INKTERM_CI_FIXTURES=1: exit 2" "$?" 2
check "T-CI-2 ... and no last.txt" test ! -e "$D2/last.txt"
CI_OUT="$D2" "$RUN" nosuchprofile >"$D2.stdout" 2>"$D2.stderr"
eq "T-CI-2 unknown profile: exit 2" "$?" 2
check "T-CI-2 unknown profile: ERROR reason=usage" grep -q '^ci nosuchprofile ERROR .* reason=usage' "$D2/last.txt"
rm -f "$D2/last.txt"
drv "$D2" fixture-nosuchstage
eq "T-CI-2 unknown stage: exit 2" "$RC" 2
check "T-CI-2 unknown stage: ERROR reason=usage" grep -q '^ci fixtures ERROR .* reason=usage' "$D2/last.txt"
# Run from outside the repository root: exit 2 and no last.txt.
rm -rf "$D2/root"; mkdir -p "$D2/root"
(cd "$D2/root" && INKTERM_CI_FIXTURES=1 CI_OUT="$D2/root" "$RUN" fixtures fixture-pass >"$D2.root.stdout" 2>"$D2.root.stderr")
eq "T-CI-2 run outside the repository root: exit 2" "$?" 2
check "T-CI-2 ... and no last.txt" test ! -e "$D2/root/last.txt"

# ---------------------------------------------------------------------------------------------
# T-CI-3: retention
# ---------------------------------------------------------------------------------------------
D3="$OUT/t3"
mkdir -p "$D3/not-a-run"
echo keep >"$D3/keep.me"
runs=""
i=0
while [ "$i" -lt 6 ]; do
    drv "$D3" fixture-pass
    runs="$runs $(sed -n '1s/.* run=\([^ ]*\) .*/\1/p' "$D3/last.txt")"
    i=$((i + 1))
    sleep 1.1
done
count="$(ls -1 "$D3" | grep -cE '^[0-9]{8}T[0-9]{6}Z-[0-9]+$')"
eq "T-CI-3 six runs keep five run directories" "$count" 5
first="${runs# }"
first="${first%% *}"
check "T-CI-3 the oldest run directory is gone" test ! -e "$D3/$first"
check "T-CI-3 sentinel file survives" test -f "$D3/keep.me"
check "T-CI-3 a directory outside the run pattern survives" test -d "$D3/not-a-run"

# ---------------------------------------------------------------------------------------------
# T-CI-4: the lock
# ---------------------------------------------------------------------------------------------
D4="$OUT/t4"
mkdir -p "$D4"
sleep 300 &
LIVE=$!
BG_PIDS="$BG_PIDS $LIVE"
LIVE_START="$(start_of "$LIVE")"
dead_pid() { sh -c 'exit 0' & local p=$!; wait "$p"; echo "$p"; }

drv "$D4" fixture-pass
echo "SENTINEL" >"$D4/last.txt"
mkdir "$D4/.lock"
echo "$LIVE $LIVE_START" >"$D4/.lock/pid"
drv "$D4" fixture-pass
eq "T-CI-4 live lock: exit 2" "$RC" 2
eq "T-CI-4 live lock: the other run's last.txt is untouched" "$(cat "$D4/last.txt")" SENTINEL
check "T-CI-4 live lock: message on stderr" grep -q 'another ci run' "$D4.stderr"
check "T-CI-4 live lock: the lock is still there" test -d "$D4/.lock"
rm -rf "$D4/.lock"

mkdir "$D4/.lock"
echo "$(dead_pid) Thu Jan  1 00:00:00 1970" >"$D4/.lock/pid"
drv "$D4" fixture-pass
eq "T-CI-4 dead pid: taken over, exit 0" "$RC" 0
check "T-CI-4 dead pid: lock released afterwards" test ! -e "$D4/.lock"

mkdir "$D4/.lock"
echo "$LIVE Thu Jan  1 00:00:00 1970" >"$D4/.lock/pid"
drv "$D4" fixture-pass
eq "T-CI-4 reused pid (alive, other start time): taken over" "$RC" 0

mkdir "$D4/.lock"
touch -t 202001010000 "$D4/.lock"
drv "$D4" fixture-pass
eq "T-CI-4 old lock without a pid file: taken over" "$RC" 0

mkdir "$D4/.lock"
drv "$D4" fixture-pass
eq "T-CI-4 young lock without a pid file: held, exit 2" "$RC" 2
rm -rf "$D4/.lock"

# Race: a second driver takes the lock between the first one's judgement and its move.
PAUSE="$OUT/t4-pause"
mkdir -p "$PAUSE"
mkdir "$D4/.lock"
echo "$(dead_pid) Thu Jan  1 00:00:00 1970" >"$D4/.lock/pid"
set -m
INKTERM_CI_FIXTURES=1 INKTERM_CI_HOOK_PAUSE_DIR="$PAUSE" CI_OUT="$D4" "$RUN" fixtures fixture-pass >"$D4.race.stdout" 2>"$D4.race.stderr" &
RACER=$!
set +m
BG_PIDS="$BG_PIDS $RACER"
n=0
while [ ! -e "$PAUSE/reached" ] && [ "$n" -lt 200 ]; do
    sleep 0.1
    n=$((n + 1))
done
check "T-CI-4 race: the first driver reached its judgement" test -e "$PAUSE/reached"
echo "$LIVE $LIVE_START" >"$D4/.lock/pid"
: >"$PAUSE/go"
wait "$RACER"
eq "T-CI-4 race: the first driver exits 2" "$?" 2
eq "T-CI-4 race: the second driver keeps its lock" "$(cat "$D4/.lock/pid" 2>/dev/null)" "$LIVE $LIVE_START"
check "T-CI-4 race: no stale directory is left behind" test -z "$(ls -d "$D4"/.lock.stale.* 2>/dev/null)"
rm -rf "$D4/.lock"
{ kill "$LIVE"; wait "$LIVE"; } 2>/dev/null

# ---------------------------------------------------------------------------------------------
# T-CI-5: interrupt
# ---------------------------------------------------------------------------------------------
D5="$OUT/t5"
mkdir -p "$D5"
set -m
CI_FIXTURE_TIMEOUT=120 INKTERM_CI_FIXTURES=1 CI_OUT="$D5" "$RUN" fixtures fixture-timeout >"$D5.stdout" 2>"$D5.stderr" &
DRIVER=$!
set +m
BG_PIDS="$BG_PIDS $DRIVER"
pgid=""
n=0
while [ -z "$pgid" ] && [ "$n" -lt 200 ]; do
    sleep 0.1
    pgid="$(cat "$D5"/*/fixture-timeout.log 2>/dev/null | sed -n 's/^pgid=//p' | head -1)"
    n=$((n + 1))
done
check "T-CI-5 the stage started" test -n "$pgid"
kill -INT "$DRIVER"
wait "$DRIVER"
eq "T-CI-5 SIGINT: exit 130" "$?" 130
check "T-CI-5 ABORTED in line 1" grep -q '^ci fixtures ABORTED ' "$D5/last.txt"
sleep 0.3
check "T-CI-5 no process of the stage group survives" test -z "$(pgrep -g "${pgid:-0}" 2>/dev/null)"

# ---------------------------------------------------------------------------------------------
# T-CI-6: size limits (on the golden run: more failures than the block can hold)
# ---------------------------------------------------------------------------------------------
stages_n="$(grep -c '^stage ' "$D1/last.txt")"
lines_n="$(wc -l <"$D1/last.txt" | tr -d ' ')"
fails_n="$(grep -c '^fail ' "$D1/last.txt")"
check "T-CI-6 at most stages + 19 lines ($lines_n of $((stages_n + 19)))" test "$lines_n" -le $((stages_n + 19))
check "T-CI-6 fail block at most 17 lines ($fails_n)" test "$fails_n" -le 17
check "T-CI-6 'fail all more <n>' when over 15" grep -Eq '^fail all more [0-9]+$' "$D1/last.txt"
check "T-CI-6 per stage 5 lines then 'more'" grep -q '^fail fixture-many more 25 ' "$D1/last.txt"
check "T-CI-6 no line over 200 characters" test "$(awk 'length > 200' "$D1/last.txt" | wc -l | tr -d ' ')" = 0

# ---------------------------------------------------------------------------------------------
# T-CI-7: exit 0
# ---------------------------------------------------------------------------------------------
D7="$OUT/t7"
mkdir -p "$D7"
drv "$D7" fixture-pass fixture-skip
eq "T-CI-7 exit 0" "$RC" 0
check "T-CI-7 PASS and subset=1" grep -Eq '^ci fixtures PASS .* subset=1$' "$D7/last.txt"

# ---------------------------------------------------------------------------------------------
# T-CI-8: hooks in a scratch repository
# ---------------------------------------------------------------------------------------------
SCRATCH="$(mktemp -d "${TMPDIR:-/tmp}/cist.XXXXXX")"
W="$SCRATCH/work"
R="$SCRATCH/remote.git"
STUB="$SCRATCH/stub"
export STUB_LOG="$SCRATCH/just.log"
mkdir -p "$STUB" "$W"
cat >"$STUB/just" <<'STUBEOF'
#!/bin/bash
echo "$*" >>"$STUB_LOG"
mkdir -p target/ci
echo "ci stub STUB-LAST-TXT" >target/ci/last.txt
exit "${STUB_EXIT:-0}"
STUBEOF
chmod 755 "$STUB/just"
: >"$STUB_LOG"
git init -q --bare "$R"
git init -q -b main "$W"
mkdir -p "$W/scripts/hooks"
cp "$REPO/scripts/hooks/pre-commit" "$REPO/scripts/hooks/pre-push" "$W/scripts/hooks/"
chmod 755 "$W/scripts/hooks/pre-commit" "$W/scripts/hooks/pre-push"
g() { (cd "$W" && INKTERM_HOOK_PATH="$STUB:/usr/bin:/bin" git -c user.name=ci -c user.email=ci@invalid "$@"); }
g config core.hooksPath scripts/hooks
g remote add origin "$R"
calls() { grep -cxF "$1" "$STUB_LOG"; }
put() { mkdir -p "$(dirname "$W/$1")"; echo "$2" >"$W/$1"; g add "$1"; }
# commit_expect LABEL EXPECTED-RC EXPECTED-CI-FAST-CALLS-DELTA [git commit args]
commit_expect() {
    local label="$1" want_rc="$2" want_calls="$3" before after rc
    shift 3
    before="$(calls "ci fast")"
    g commit -q -m "$label" "$@" >"$SCRATCH/out" 2>&1
    rc=$?
    after="$(calls "ci fast")"
    if [ "$want_rc" = 0 ]; then [ "$rc" = 0 ] && ok "T-CI-8 $label: commit accepted" || bad "T-CI-8 $label: commit accepted (rc=$rc)"; else [ "$rc" != 0 ] && ok "T-CI-8 $label: commit refused" || bad "T-CI-8 $label: commit refused"; fi
    eq "T-CI-8 $label: just ci fast calls" "$((after - before))" "$want_calls"
}
# push_expect LABEL EXPECTED-RC EXPECTED-CI-CALLS-DELTA [git push args]
push_expect() {
    local label="$1" want_rc="$2" want_calls="$3" before after rc
    shift 3
    before="$(calls "ci")"
    g push -q "$@" >"$SCRATCH/out" 2>&1
    rc=$?
    after="$(calls "ci")"
    if [ "$want_rc" = 0 ]; then [ "$rc" = 0 ] && ok "T-CI-8 $label: push accepted" || bad "T-CI-8 $label: push accepted (rc=$rc)"; else [ "$rc" != 0 ] && ok "T-CI-8 $label: push refused" || bad "T-CI-8 $label: push refused"; fi
    eq "T-CI-8 $label: just ci calls" "$((after - before))" "$want_calls"
}

export STUB_EXIT=0
g add scripts/hooks
put crates/a.rs "fn a() {}"
commit_expect "code commit" 0 1
put docs/a.md "docs"
commit_expect "docs-only commit" 0 0
check "T-CI-8 docs-only commit says so" grep -q 'docs only, ci skipped' "$SCRATCH/out"
put README.md "readme"
commit_expect "top-level .md commit" 0 0
put assets/ASSETS.md "assets note"
commit_expect "a .md under assets/ is not docs-only" 0 1
g mv docs/a.md crates/moved.md
commit_expect "rename from docs/ into crates/ is not docs-only" 0 1
put notes.txt "notes"
commit_expect "top-level non-md file is not docs-only" 0 1
export STUB_EXIT=1
put crates/b.rs "fn b() {}"
commit_expect "failing ci" 1 1
check "T-CI-8 the failing commit printed last.txt" grep -q 'STUB-LAST-TXT' "$SCRATCH/out"
commit_expect "--no-verify bypasses pre-commit" 0 0 --no-verify
export STUB_EXIT=0

# Pre-push.
push_expect "first push runs just ci" 0 1 origin main
put docs/b.md "more docs"
commit_expect "docs commit" 0 0
push_expect "docs-only push is skipped" 0 0 origin main
check "T-CI-8 docs-only push says so" grep -q 'docs only, ci skipped' "$SCRATCH/out"
put crates/c.rs "fn c() {}"
commit_expect "code commit 2" 0 1
echo "dirty" >>"$W/crates/c.rs"
push_expect "dirty tracked file under the build inputs" 1 0 origin main
g checkout -q -- crates/c.rs
echo "untracked" >"$W/crates/untracked.rs"
push_expect "untracked file under the build inputs" 1 0 origin main
rm -f "$W/crates/untracked.rs"
put crates/d.rs "fn d() {}"
commit_expect "code commit 3" 0 1
push_expect "a pushed ref that is not HEAD" 1 0 origin HEAD~1:refs/heads/other
echo "edited outside the build inputs" >>"$W/notes.txt"
push_expect "an edited file outside the build inputs is accepted" 0 1 origin main
g checkout -q -- notes.txt
g tag -a v1 -m "tag"
push_expect "an annotated tag on HEAD is accepted" 0 0 origin v1
put assets/more.md "assets"
commit_expect "assets md commit" 0 1
push_expect "an .md under assets/ is not docs-only" 0 1 origin main
g mv docs/b.md crates/b-moved.md
commit_expect "rename commit" 0 1
push_expect "a rename from docs/ into crates/ is not docs-only" 0 1 origin main
# An existing remote ref that has no tracking ref: only the commits after it count.
g checkout -q -b side
put crates/side.rs "fn side() {}"
commit_expect "side code commit" 0 1
push_expect "side branch first push" 0 1 origin side
g update-ref -d refs/remotes/origin/side
put docs/side.md "side docs"
commit_expect "side docs commit" 0 0
push_expect "a docs-only push onto a remote ref without a tracking ref is skipped" 0 0 origin side
check "T-CI-8 ... and says so" grep -q 'docs only, ci skipped' "$SCRATCH/out"
g checkout -q main
export STUB_EXIT=1
put crates/e.rs "fn e() {}"
commit_expect "code commit 4 (failing ci, bypassed)" 0 0 --no-verify
push_expect "failing ci blocks the push" 1 1 origin main
check "T-CI-8 the failing push printed last.txt" grep -q 'STUB-LAST-TXT' "$SCRATCH/out"
push_expect "--no-verify bypasses pre-push" 0 0 --no-verify origin main
export STUB_EXIT=0

# ---------------------------------------------------------------------------------------------
# T-CI-14: ci-meta against fixture copies
# ---------------------------------------------------------------------------------------------
M="$SCRATCH/meta"
mkdir -p "$M/.github/workflows" "$M/crates/a/src" "$M/crates/b/src"
cat >"$M/justfile" <<'MEOF'
e2e-fall:
    true
e2e-new:
    true
MEOF
cat >"$M/.github/workflows/x.yml" <<'MEOF'
jobs:
  j:
    steps:
      - uses: actions/checkout@v4
      - uses: actions/cache@<SHA_PLACEHOLDER> # v4 (placeholder)
      - uses: actions/setup@0123456789abcdef0123456789abcdef01234567 # v1
MEOF
echo 'fn a() { let _ = std::env::temp_dir(); }' >"$M/crates/a/src/lib.rs"
echo 'fn b() { let _ = env::temp_dir(); }' >"$M/crates/b/src/lib.rs"
CI_META_ROOT="$M" "$REPO/scripts/ci/meta.sh" >"$SCRATCH/meta.out" 2>&1
eq "T-CI-14 ci-meta exits 1 on the fixtures" "$?" 1
eq "T-CI-14 one finding for the extra e2e recipe" "$(grep -c '^ci-meta: FAIL recipe e2e-new$' "$SCRATCH/meta.out")" 1
eq "T-CI-14 one finding for the tag ref" "$(grep -c '^ci-meta: FAIL uses actions/checkout@v4$' "$SCRATCH/meta.out")" 1
eq "T-CI-14 one finding for std::env::temp_dir()" "$(grep -c '^ci-meta: FAIL temp_dir crates/a/src/lib.rs$' "$SCRATCH/meta.out")" 1
eq "T-CI-14 one finding for env::temp_dir()" "$(grep -c '^ci-meta: FAIL temp_dir crates/b/src/lib.rs$' "$SCRATCH/meta.out")" 1
eq "T-CI-14 no other finding" "$(grep -c '^ci-meta: FAIL ' "$SCRATCH/meta.out")" 4
check "T-CI-14 placeholders are counted, not failed" grep -q '^ci-meta: placeholders=1$' "$SCRATCH/meta.out"

# ---------------------------------------------------------------------------------------------
echo "T-CI: $PASS_N passed, $FAIL_N failed"
if [ "$FAIL_N" -gt 0 ]; then
    echo "T-CI: output kept in ${OUT#"$REPO"/}"
    exit 1
fi
rm -rf "$OUT"
exit 0
