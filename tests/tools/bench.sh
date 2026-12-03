#!/usr/bin/env bash
# `just bench` (SPEC 9, T-BENCH, D105, D113, D114): every automatable budget measurement, each
# printed next to its budget with PASS / FAIL. Key latency (D105) is not here: it needs the
# owner typing (`just latency-owner`). Per-additional-pane memory and the occluded 0-frame row
# have no automation hook and are manual (docs/TESTING.md "M6 budgets").
#
# GUI runs are automation runs (`--exit-after` / `--bench-cat`): a separate process that never
# forwards to a running instance, with HOME pointed at a scratch directory (own log, own
# session, no state shared with an Inkterm the owner may be running). They use
# `--bench-hidden --focus on` (D133: the window is never shown, so the owner's screen is not
# disturbed; works on a locked screen; the offscreen fallback waits for the GPU each frame, the
# wait blocks on a condvar and costs no CPU). A visible run for the owner:
# INKTERM_BENCH_GUI_FLAGS="--render-occluded --focus on" (or an empty string for a plain window).
# Hidden runs need `--exit-after`; the throughput run gets a 300 s safety timeout for that.
# While a fuzz run loads the machine (`cargo-fuzz` / libFuzzer processes) every row is marked
# PROVISIONAL (the driver shows provisional=fuzz-load). The max frame gap row is load-gated
# (D261): the 1-minute load average is sampled right before and right after the throughput
# runs (after a bounded wait of at most 60 s for it to drop below half the logical cores); over
# 100 ms the row is FAIL when the smaller sample is below half the cores, else PROVISIONAL
# (never PASS; the driver's CI_STRICT=1 turns it into a FAIL).
# The hidden key-latency row (key_to_gpu_done, INKTERM_LATENCY_E2E harness, docs/specs/refactor-step0.md)
# is informational until a budget is set: it never FAILs and never changes the exit status.
# Exit 1 when a row FAILs.
set -uo pipefail

# gap_status GAP-MS LOAD-BEFORE LOAD-AFTER CORES: PASS, FAIL or PROVISIONAL (D261), judged on
# L = the smaller sample. An empty (unreadable) sample counts as 0, i.e. low load.
gap_status() {
    awk -v g="$1" -v a="${2:-}" -v b="${3:-}" -v c="${4:-}" 'BEGIN {
        if (g + 0 <= 100) { print "PASS"; exit }
        l = (a + 0 < b + 0) ? a + 0 : b + 0
        if (c + 0 > 0 && l >= c / 2) print "PROVISIONAL"; else print "FAIL"
    }'
}
# settle_step ELAPSED-S PREV-MB CUR-MB: one step of a memory run, ELAPSED-S = wall-clock seconds
# (whole-second SECONDS) since the fill marker (D264). Prints "settled" when ELAPSED >= 21 (so at
# least 20 s truly passed) and CUR is within 1 MB of PREV,
# else "unsettled" when ELAPSED >= 30 (the bound; the 30 s value is taken), else "pending".
settle_step() {
    awk -v e="$1" -v p="${2:-}" -v c="$3" 'BEGIN {
        d = c - p; if (d < 0) d = -d
        if (p != "" && e >= 21 && d <= 1) print "settled"
        else if (e >= 30) print "unsettled"
        else print "pending"
    }'
}
# footprint_parse: `footprint -p` output on stdin -> "<footprint MB> <peak MB> <graphics MB> <malloc MB>"
# (graphics = the "Owned physical footprint (unmapped) (graphics)" category, `n/a` when that
# category is absent; malloc = the Malloc* categories; dirty + swapped columns); empty when the
# output has no phys_footprint or no phys_footprint_peak (the run is dropped).
footprint_parse() {
    python3 -I -c '
import re, sys
t = sys.stdin.read()
U = {"B": 1 / 1048576, "KB": 1 / 1024, "MB": 1.0, "GB": 1024.0}
def mb(x):
    m = re.match(r"([\d.]+)\s*([KMG]?B)", x)
    return float(m.group(1)) * U[m.group(2)]
fp = re.search(r"^\s*phys_footprint: (.+)$", t, re.M)
pk = re.search(r"^\s*phys_footprint_peak: (.+)$", t, re.M)
if not fp or not pk:
    sys.exit(0)
cols, gpu, mal, have_gpu = [], 0.0, 0.0, False
for line in t.splitlines():
    if re.search(r"\bRegions\s+Category\s*$", line):
        cols = line.split()[:-2]
        continue
    m = re.match(r"^((?:\s*[\d.]+ [KMG]?B)+)\s+(\d+)\s+(\S.*?)\s*$", line)
    if not m or not cols:
        continue
    vals = re.findall(r"[\d.]+ [KMG]?B", m.group(1))
    v = sum(mb(x) for x, c in zip(vals, cols) if c in ("Dirty", "Swapped"))
    name = m.group(3).lower()
    if name.startswith("owned") and "unmapped" in name and name.endswith("(graphics)"):
        gpu += v
        have_gpu = True
    elif name.startswith("malloc"):
        mal += v
print("%.1f %.1f %s %.1f" % (mb(fp.group(1)), mb(pk.group(1)), ("%.1f" % gpu) if have_gpu else "n/a", mal))'
}
# median of the numbers on stdin; the mean of the two middle values for an even count (D264).
median() { sort -n | awk '{a[NR]=$1} END { if (NR % 2) print a[(NR+1)/2]; else if (NR) printf "%.1f\n", (a[NR/2] + a[NR/2+1]) / 2 }'; }
# The self-test sources this file for the functions above only.
if [[ "${INKTERM_BENCH_LIB:-}" == 1 ]]; then return 0 2>/dev/null || exit 0; fi

# 1-minute load average (first value of `sysctl -n vm.loadavg`, "{ 1.23 4.56 7.89 }"); empty when unreadable.
loadavg1() { /usr/sbin/sysctl -n vm.loadavg 2>/dev/null | awk '{ for (i = 1; i <= NF; i++) if ($i ~ /^[0-9]+([.][0-9]+)?$/) { print $i; exit } }'; }
cores="$(/usr/sbin/sysctl -n hw.logicalcpu 2>/dev/null)"

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
gui_flags="${INKTERM_BENCH_GUI_FLAGS---bench-hidden --focus on}"
grid="--cols 200 --rows 60"
work="$root/target/bench/run-$$"
mkdir -p "$work"
trap 'rm -rf "$work"' EXIT
fail=0
note=""
if pgrep -f 'cargo-fuzz|libfuzzer|just fuzz' >/dev/null 2>&1; then
    note=" PROVISIONAL (fuzz load)"
fi

# row NAME VALUE BUDGET STATUS: STATUS is PASS, FAIL or INFO.
row() {
    printf '%-46s %-30s budget %-24s %s%s\n' "$1" "$2" "$3" "$4" "$note"
    [[ "$4" == FAIL ]] && fail=1
    return 0
}
# le VALUE LIMIT: exit 0 when VALUE <= LIMIT.
le() { awk -v v="$1" -v l="$2" 'BEGIN { exit !(v <= l) }'; }
ge() { awk -v v="$1" -v l="$2" 'BEGIN { exit !(v >= l) }'; }
# judge_le NAME VALUE LIMIT UNIT BUDGET-TEXT
judge_le() { if le "$2" "$3"; then s=PASS; else s=FAIL; fi; row "$1" "$2 $4" "$5" "$s"; }
judge_ge() { if ge "$2" "$3"; then s=PASS; else s=FAIL; fi; row "$1" "$2 $4" "$5" "$s"; }
# lt VALUE LIMIT: exit 0 when VALUE < LIMIT.
lt() { awk -v v="$1" -v l="$2" 'BEGIN { exit !(v + 0 < l + 0) }'; }

# lat_report LOG LOAD-BEFORE LOAD-AFTER [BUSY]: summarises one hidden key-latency log (D-R0-14):
# prints the bench-latency line (when there is one) and one INFO row; BUSY=1 (a cargo / rustc
# process ran during the attempt) makes the result NOT VERIFIED. Sets LAT_LINE.
lat_report() {
    local log="$1" lb="$2" la="$3" busy="${4:-0}" name="key latency, hidden (key_to_gpu_done)"
    local p50 p99 p999 n lost
    LAT_LINE="$(python3 -I "$root/tests/tools/latency-summary.py" --e2e "$log" --load "$lb,$la" --cores "${cores:-1}" 2>/dev/null)" || LAT_LINE=""
    if [[ "$busy" == 1 ]]; then LAT_LINE="${LAT_LINE/status=ok/status=not-verified}"; fi
    if [[ -z "$LAT_LINE" ]]; then
        row "$name" "no result" "none yet (info)" INFO
    elif [[ "$LAT_LINE" == *"status=not-verified" ]]; then
        row "$name" "NOT VERIFIED (load $lb,$la)" "none yet (info)" INFO
    else
        p50="$(sed -nE 's/.* p50_ms=([0-9.]+) .*/\1/p' <<<"$LAT_LINE")"
        p99="$(sed -nE 's/.* p99_ms=([0-9.]+) .*/\1/p' <<<"$LAT_LINE")"
        p999="$(sed -nE 's/.* p999_ms=([0-9.]+) .*/\1/p' <<<"$LAT_LINE")"
        n="$(sed -nE 's/^bench-latency: n=([0-9]+) .*/\1/p' <<<"$LAT_LINE")"
        lost="$(sed -nE 's/.* lost=([0-9]+) .*/\1/p' <<<"$LAT_LINE")"
        row "$name" "p50 $p50 / p99 $p99 / p99.9 $p999 ms ($n, $lost lost)" "none yet (info)" INFO
    fi
    [[ -n "$LAT_LINE" ]] && echo "$LAT_LINE"
    return 0
}
# Scripted check hook (B-5): only the summary and row step, on a given log, no build, no app run.
if [[ "${INKTERM_BENCH_ONLY:-}" == latency ]]; then
    lat_report "${INKTERM_BENCH_LAT_LOG:?INKTERM_BENCH_LAT_LOG is required}" 0.00 0.00
    printf 'bench-load: loadavg=%s,%s cores=%s\n' "${load_before:-na}" "${load_after:-na}" "${cores:-na}"
    exit "$fail"
fi

echo "== bench: $(date '+%Y-%m-%d %H:%M') | $(sysctl -n machdep.cpu.brand_string) | macOS $(sw_vers -productVersion) | $(rustc -V) | load $(uptime | sed 's/.*load averages*: //') =="
[[ -n "$note" ]] && echo "!! a fuzz run is loading the machine: all rows are PROVISIONAL"

cargo build --release --locked --offline -q -p inkterm-app -p inkterm-term --bin inkterm --bin echo-loop || exit 2
bin="$root/target/release/inkterm"
echo_loop="$root/target/release/echo-loop"

# Starts the release app in the background on a scratch HOME; sets $pid and $log.
start_app() { # SECONDS-TO-LIVE LOG-LEVEL EXTRA-ARGS... -- COMMAND...
    local live="$1" level="$2"
    shift 2
    local home="$work/home-$RANDOM"
    mkdir -p "$home"
    log="$home/Library/Logs/Inkterm/inkterm.log"
    # shellcheck disable=SC2086
    HOME="$home" INKTERM_LOG="$level" "$bin" $gui_flags $grid --exit-after "$((live * 1000))" "$@" >/dev/null 2>&1 &
    pid=$!
}
cpu_seconds() { ps -o cputime= -p "$1" 2>/dev/null | awk -F'[:]' '{ s = 0; for (i = 1; i <= NF; i++) s = s * 60 + $i; print s }'; }
frames_in_log() { grep -c ' frame=' "$log" 2>/dev/null || true; }

# ---- Throughput: cat of a 100 MB mixed ASCII/UTF-8 file through the real PTY (3 runs, worst) ----
min_mbs=""
max_gap=""
# D261: wait (at most 60 s, polling every 5 s) for the load to drop below half the cores, then
# take the "before" sample.
load_before="$(loadavg1)"
waited=0
while [[ "$waited" -lt 60 && -n "$load_before" && -n "$cores" ]] && awk -v l="$load_before" -v c="$cores" 'BEGIN { exit !(l >= c / 2) }'; do
    sleep 5
    waited=$((waited + 5))
    load_before="$(loadavg1)"
done
echo "bench-wait: waited ${waited}s for the load to drop (loadavg ${load_before:-na}, cores ${cores:-na})"
for i in 1 2 3; do
    # shellcheck disable=SC2086
    out="$(tests/tools/throughput.sh $gui_flags $grid --exit-after 300000 2>&1 | grep '^bench-cat:' || true)"
    mbs="$(sed -n 's/.*= \([0-9.]*\) MB\/s.*/\1/p' <<<"$out")"
    gap="$(sed -n 's/.*max frame gap \([0-9.]*\) ms.*/\1/p' <<<"$out")"
    [[ -z "$mbs" ]] && { echo "throughput run $i: no result ($out)"; continue; }
    if [[ -z "$min_mbs" ]] || le "$mbs" "$min_mbs"; then min_mbs="$mbs"; fi
    if [[ -z "$max_gap" ]] || ge "$gap" "$max_gap"; then max_gap="$gap"; fi
done
load_after="$(loadavg1)"
if [[ -n "$min_mbs" ]]; then
    judge_ge "throughput (cat 100 MB, worst of 3)" "$min_mbs" 40 "MB/s" ">= 40 MB/s"
    gs="$(gap_status "$max_gap" "$load_before" "$load_after" "$cores")"
    row "throughput: max frame gap (worst of 3)" "$max_gap ms" "<= 100 ms" "$gs"
else
    row "throughput" "no result" ">= 40 MB/s" FAIL
fi

# ---- Cold start: process launch -> first frame containing echo-loop's first output (5 runs) ----
: >"$work/cold.txt"
for i in 1 2 3 4 5; do
    start_app 4 info --no-flicker --cursor-blink off -e "$echo_loop"
    wait "$pid" 2>/dev/null
    sed -n 's/.*first output frame after process start ms=\([0-9]*\).*/\1/p' "$log" >>"$work/cold.txt"
done
if [[ -s "$work/cold.txt" ]]; then
    cm="$(median <"$work/cold.txt")"
    cmax="$(sort -n "$work/cold.txt" | tail -1)"
    judge_le "cold start (median of 5; max $cmax ms)" "$cm" 400 "ms" "<= 400 ms"
else
    row "cold start" "no result" "<= 400 ms" FAIL
fi

# ---- Idle CPU: 6 s warm-up, then 18 s window; process CPU from ps, frames from the debug log ----
idle() { # NAME BUDGET-CPU FRAMES-MUST-BE-ZERO(0/1) FLAGS...
    local name="$1" limit="$2" zero="$3"
    shift 3
    start_app 26 debug "$@" -e "$echo_loop"
    sleep 6
    local c1 f1 c2 f2 r1 r2
    r1="$(python3 -I tests/tools/rusage.py "$pid" 2>/dev/null)"
    c1="$(cpu_seconds "$pid")"
    f1="$(frames_in_log)"
    sleep 18
    c2="$(cpu_seconds "$pid")"
    f2="$(frames_in_log)"
    r2="$(python3 -I tests/tools/rusage.py "$pid" 2>/dev/null)"
    kill "$pid" 2>/dev/null
    wait "$pid" 2>/dev/null
    local pct frames
    pct="$(awk -v a="${c1:-0}" -v b="${c2:-0}" 'BEGIN { printf "%.2f", (b - a) / 18 * 100 }')"
    frames=$((f2 - f1))
    # Instructions and cycles per frame (proc_pid_rusage); empty when unavailable.
    perframe="$(python3 -I -c '
import json, sys
a, b, n = json.loads(sys.argv[1]), json.loads(sys.argv[2]), max(int(sys.argv[3]), 1)
print("%.2f Minstr, %.2f Mcycles per frame" % ((b["instructions"] - a["instructions"]) / n / 1e6, (b["cycles"] - a["cycles"]) / n / 1e6))' "$r1" "$r2" "$frames" 2>/dev/null)"
    [[ -n "$perframe" ]] && echo "   ($name: $perframe, offscreen)"
    if [[ "$zero" == 1 ]]; then
        if le "$pct" "$limit" && [[ "$frames" -eq 0 ]]; then s=PASS; else s=FAIL; fi
        row "$name" "$pct% of a core, $frames frames" "<= $limit%, 0 frames" "$s"
    else
        judge_le "$name" "$pct" "$limit" "% of a core ($frames frames)" "<= $limit%"
    fi
}
idle "idle CPU, flicker off, blink off" 0.3 1 --no-flicker --cursor-blink off
idle "idle CPU, blink on, flicker off" 0.5 0 --no-flicker
idle "idle CPU, flicker on (30 fps)" 3 0

# ---- Memory: phys_footprint after 20 000 lines into one pane with 10 000 lines of scrollback (D264) ----
# D136: the budget is measured at the default grid (no --cols/--rows, 100x30); the 200x60 run is
# information only. The shell touches a marker when the output is written; after it one
# phys_footprint sample (`footprint -p`) per second until two consecutive samples are within 1 MB
# at least 20 s after the marker (settle_pick), at most 30 s, then the value is taken and the run
# is `unsettled`. Median of 5 runs at 100x30 against 150 MB; the largest transient peak of the 5
# against 300 MB (2x). RSS is info (compressor-dependent), as is the graphics / malloc split.
# mem_run GRID-FLAGS: sets MEM_OK (1 when the run counts), MEM_MB, MEM_PEAK, MEM_GPU, MEM_MALLOC,
# MEM_RSS, MEM_STATE (settled / unsettled). Wall clock: the marker wait is at most 40 s, then
# samples every second, settled at >= 21 s (SECONDS granularity), bound 30 s. A run whose app died after >= 21 s of
# samples is kept as unsettled; an earlier death (or no readable sample) drops the run.
mem_cleanup() {
    [[ -n "${pid:-}" ]] && kill "$pid" 2>/dev/null
    rm -rf "$work"
}
mem_run() {
    local grid_flags="$1"
    MEM_OK=0
    trap 'mem_cleanup' EXIT
    trap 'mem_cleanup; exit 130' INT TERM
    rm -f "$work/loaded"
    local home="$work/home-$RANDOM"
    mkdir -p "$home"
    log="$home/Library/Logs/Inkterm/inkterm.log"
    # --exit-after: the marker wait (40 s) + the 30 s bound + 15 s of margin.
    # shellcheck disable=SC2086
    HOME="$home" INKTERM_LOG=info "$bin" $gui_flags $grid_flags --exit-after 85000 --no-flicker --cursor-blink off \
        -e /bin/sh -c "yes '0123456789 the quick brown fox jumps over the lazy dog 0123456789 0123456789' | head -n 20000; touch '$work/loaded'; sleep 100" >/dev/null 2>&1 &
    pid=$!
    for _ in $(seq 1 40); do
        [[ -e "$work/loaded" ]] && break
        sleep 1
    done
    if [[ ! -e "$work/loaded" ]]; then
        kill "$pid" 2>/dev/null
        wait "$pid" 2>/dev/null
        pid=""
        return 0
    fi
    local t0=$SECONDS el prev="" cur="" parsed="" last="" step state=""
    while :; do
        sleep 1
        el=$((SECONDS - t0))
        parsed="$(footprint -p "$pid" 2>/dev/null | footprint_parse)"
        if [[ -z "$parsed" ]]; then
            # The app died or footprint is unreadable: keep the last good sample after 20 s.
            if [[ "$el" -ge 21 && -n "$last" ]]; then state=unsettled; fi
            if [[ "$el" -ge 30 || -z "$(ps -o pid= -p "$pid" 2>/dev/null)" ]]; then break; fi
            continue
        fi
        last="$parsed"
        cur="${parsed%% *}"
        step="$(settle_step "$el" "$prev" "$cur")"
        prev="$cur"
        if [[ "$step" != pending ]]; then state="$step"; break; fi
    done
    MEM_RSS="$(ps -o rss= -p "$pid" 2>/dev/null | tr -d ' ')"
    kill "$pid" 2>/dev/null
    wait "$pid" 2>/dev/null
    pid=""
    [[ -z "$last" || -z "$state" ]] && return 0
    read -r MEM_MB MEM_PEAK MEM_GPU MEM_MALLOC <<<"$last"
    MEM_STATE="$state"
    MEM_RSS="$(awk -v a="${MEM_RSS:-0}" 'BEGIN { printf "%.1f", a / 1024 }')"
    MEM_OK=1
}
mem_split() { echo "graphics ${MEM_GPU}$([[ "$MEM_GPU" == n/a ]] || echo ' MB'), malloc ${MEM_MALLOC} MB, RSS ${MEM_RSS} MB (compressor-dependent), peak ${MEM_PEAK} MB"; }
mems=(); peaks=(); gpus=(); states=(); mallocs=(); rsss=()
for r in 1 2 3 4 5; do
    mem_run ""
    if [[ "$MEM_OK" == 1 ]]; then
        mems+=("$MEM_MB"); peaks+=("$MEM_PEAK"); gpus+=("$MEM_GPU"); states+=("$MEM_STATE"); mallocs+=("$MEM_MALLOC"); rsss+=("$MEM_RSS")
    fi
done
if [[ "${#mems[@]}" -ge 3 ]]; then
    mem_med="$(printf '%s\n' "${mems[@]}" | median)"
    mal_med="$(printf '%s\n' "${mallocs[@]}" | median)"
    rss_med="$(printf '%s\n' "${rsss[@]}" | median)"
    peak_max="$(printf '%s\n' "${peaks[@]}" | sort -n | tail -1)"
    gpu_med="$(printf '%s\n' "${gpus[@]}" | grep -v 'n/a' | median)"
    if printf '%s\n' "${gpus[@]}" | grep -q 'n/a' || [[ -z "$gpu_med" ]]; then gpu_med="n/a"; fi
    unsettled=0
    for st in "${states[@]}"; do [[ "$st" == unsettled ]] && unsettled=$((unsettled + 1)); done
    st_text="${#mems[@]} runs, $unsettled unsettled"
    judge_le "memory, one pane, 10 000 lines, 100x30 (footprint)" "$mem_med" 150 "MB (median, $st_text)" "<= 150 MB"
    judge_le "memory peak, 100x30 (footprint, max of ${#mems[@]})" "$peak_max" 300 "MB (phys_footprint_peak)" "<= 300 MB"
    if [[ "$gpu_med" == n/a ]]; then
        row "memory split, 100x30 (info)" "graphics n/a (category missing), malloc $mal_med MB" "none (D264)" INFO
    else
        row "memory split, 100x30 (info)" "graphics $gpu_med MB, malloc $mal_med MB" "none (D264)" INFO
    fi
    row "memory RSS, 100x30 (info)" "$rss_med MB (compressor-dependent)" "none (D264)" INFO
    printf 'bench-mem: mem=%sMB peak=%sMB gpu=%s runs=%s unsettled=%s\n' "$mem_med" "$peak_max" "$([[ "$gpu_med" == n/a ]] && echo n/a || echo "${gpu_med}MB")" "${#mems[@]}" "$unsettled"
else
    row "memory, one pane, 10 000 lines, 100x30 (footprint)" "${#mems[@]} valid runs of 5 (need 3)" "<= 150 MB" FAIL
    printf 'bench-mem: insufficient-runs runs=%s\n' "${#mems[@]}"
fi
mem_run "$grid"
if [[ "$MEM_OK" == 1 ]]; then
    row "memory, one pane, 10 000 lines, 200x60 (footprint)" "$MEM_MB MB ($MEM_STATE; $(mem_split))" "none (D136)" INFO
else
    row "memory, one pane, 10 000 lines, 200x60 (footprint)" "no result" "none (D136)" INFO
fi
row "memory per additional pane" "see the 64-pane row below" "<= 40 MB" INFO

# ---- Sound latency: enqueue -> first output callback on the real device (gain 0, silent) ----
sl="$(cargo test --release --locked --offline -p inkterm-audio --test it -- --ignored engine::latency --nocapture 2>&1 | sed -n 's/^worst enqueue -> callback latency: //p')"
if [[ -n "$sl" ]]; then
    # The test prints one "worst ..." line per run (several lines): take the worst of them.
    ms="$(printf '%s\n' "$sl" | LC_ALL=C awk '{
        s = $0
        if (s ~ /ms$/) { sub(/ms$/, "", s); v = s }
        else if (s ~ /\302\265s$/) { sub(/\302\265s$/, "", s); v = s / 1000 }
        else if (s ~ /ns$/) { sub(/ns$/, "", s); v = s / 1e6 }
        else { sub(/s$/, "", s); v = s * 1000 }
        if (v + 0 > m + 0) m = v }
        END { printf "%.2f", m }')"
    judge_le "sound latency (worst of 20)" "$ms" 20 "ms" "<= 20 ms"
else
    row "sound latency" "no result (no audio device?)" "<= 20 ms" FAIL
fi

# ---- Hotkey slide: the debug hook INKTERM_HOTKEY_LIFECYCLE shows and hides the panel ----
# SPEC 9 has no numeric budget for it (D86: 200 ms ease-out); the values are informational.
if [[ "$gui_flags" == *--bench-hidden* ]]; then
    # D133: the panel is a real window; the owner's visible run measures it.
    row "hotkey slide" "SKIPPED (needs visible window; owner run)" "none in SPEC 9" INFO
else
    cargo build --locked --offline -q -p inkterm-app 2>/dev/null
    hkhome="$work/home-hotkey"
    mkdir -p "$hkhome"
    printf '[hotkey_window]\nenabled = true\nkey = "ctrl+alt+shift+f12"\n' >"$hkhome/c.toml"
    HOME="$hkhome" INKTERM_LOG=info INKTERM_HOTKEY_LIFECYCLE=quit-hidden target/debug/inkterm --config "$hkhome/c.toml" \
        --exit-after 12000 -e /bin/sh -c 'sleep 30' >"$work/hotkey.txt" 2>&1
    hk="$(sed -n 's/^hotkey self-test: SUMMARY //p' "$work/hotkey.txt")"
    if [[ -n "$hk" ]]; then
        row "hotkey slide (debug build)" "$hk" "none in SPEC 9 (D86: 200 ms)" INFO
    else
        row "hotkey slide" "no result (needs a GUI session)" "none in SPEC 9" INFO
    fi
fi

# ---- Renderer in a tight loop (frame CPU, GPU time) and the criterion benches ----
proto="$(cargo run --release --locked --offline -q -p inkterm-render --example proto -- --bench 2>/dev/null | grep '^| 200x60')"
if [[ -n "$proto" ]]; then
    f() { awk -F'|' -v n="$1" '{ print $n }' <<<"$proto" | sed 's/^ *//; s/ *$//'; }
    lamp_cpu_p95="$(f 3 | awk -F'/' '{ gsub(/ /, "", $2); print $2 }')"
    full_cpu_p95="$(f 7 | awk -F'/' '{ gsub(/ /, "", $2); print $2 }')"
    lamp_wall="$(f 6 | tr -d ' ')"
    full_wall="$(f 9 | tr -d ' ')"
    gpu="$(awk -v a="$lamp_wall" -v b="$full_wall" 'BEGIN { print (a > b) ? a : b }')"
    judge_le "frame CPU, lamp-only (p95, 200x60)" "$lamp_cpu_p95" 1 "ms" "<= 1 ms"
    judge_le "frame CPU, full damage (p95, 200x60)" "$full_cpu_p95" 4 "ms" "<= 4 ms"
    judge_le "GPU time/frame at 2x (wall upper bound)" "$gpu" 4 "ms" "<= 4 ms"
else
    row "frame CPU / GPU (proto --bench)" "no result (no GPU adapter?)" "<= 1 / 4 / 4 ms" FAIL
fi
crit="$(cargo bench --locked --offline -q -p inkterm-term --bench snapshot -- --warm-up-time 1 --measurement-time 3 2>/dev/null)"
snap="$(grep -A2 '^snapshot_into 200x60' <<<"$crit" | grep 'time:' | head -1)"
# Criterion prints "time:   [lo mid hi]" (units ns, µs or ms); the mid value in ms.
snap_ms="$(LC_ALL=C sed -n 's/.*time: *\[[^ ]* [^ ]* *\([0-9.]*\) *\([^ ]*\) .*/\1 \2/p' <<<"$snap" | LC_ALL=C awk '{ u = $2; v = $1; if (u == "ns") v /= 1e6; else if (u ~ /s$/ && u != "ms") { if (u == "s") v *= 1000; else v /= 1000 } printf "%.3f", v }')"
if [[ -n "$snap_ms" ]]; then
    judge_le "criterion snapshot_into 200x60" "$snap_ms" 0.3 "ms" "<= 0.3 ms (SPEC 5.5)"
else
    row "criterion snapshot_into 200x60" "no result" "<= 0.3 ms" FAIL
fi
parse="$(grep -A3 '^parse/' <<<"$crit" | grep -o 'thrpt: *\[[^]]*\]' | head -1)"
[[ -n "$parse" ]] && row "criterion parse throughput (core only)" "$parse" ">= 40 MB/s (end to end above)" INFO

# ---- Live settings (P-5): a slider drag through the Settings window, one burst per key ----
# A separate release binary with the `e2e-hooks` feature (the hooks compile only there): 60 preview
# values over 1.0 s at 16.7 ms intervals through the window's own drag path, then one release
# commit (INKTERM_PERF_SETTINGS_BURST, src/settings/burst.rs). Hidden (--bench-hidden: the Settings
# window is built, never shown), isolated HOME and TMPDIR, env -i. The build goes to
# INKTERM_BENCH_E2E_TARGET (default target/bench-e2e), so the release binary above is not replaced.
sb_target="${INKTERM_BENCH_E2E_TARGET:-$root/target/bench-e2e}"
cargo build --release --locked --offline -q -p inkterm-app --features e2e-hooks --bin inkterm \
    --target-dir "$sb_target" || exit 2
sb_bin="$sb_target/release/inkterm"
# sb_burst KEY COLS ROWS: runs one burst; SB_LINE is its bench-settings line (empty when the run
# had none). A frame is a rendered frame: the offscreen render of a hidden window and the GPU wait
# (device poll) are inside it, so the frame times are the cost of the whole frame.
sb_burst() {
    local key="$1" cols="$2" rows="$3" home tmp
    home="$work/sb-home-$key"
    tmp="$work/sb-tmp-$key"
    mkdir -p "$home" "$tmp"
    # SB_SEED: the config file text the run starts from (sidebar.width needs the sidebar shown,
    # or the width change has no pixel to move). Rewritten every run, so a run never inherits the
    # value the previous burst wrote.
    if [[ -n "${SB_SEED:-}" ]]; then
        mkdir -p "$home/.config/inkterm"
        printf '%s' "$SB_SEED" >"$home/.config/inkterm/inkterm.toml"
    fi
    (cd "$work" && env -i PATH=/usr/bin:/bin HOME="$home" TMPDIR="$tmp" INKTERM_PERF_E2E=1 \
        INKTERM_PERF_SETTINGS_BURST="$key" INKTERM_LOG=info "$sb_bin" --bench-hidden --focus on \
        --cols "$cols" --rows "$rows" --exit-after 30000 -e /bin/sh -c 'sleep 40' >/dev/null 2>"$tmp/err.txt")
    SB_LINE="$(grep -E "^bench-settings-$key " "$tmp/err.txt" | tail -1)"
    [[ -n "$SB_LINE" ]] && echo "$SB_LINE"
}
# sb_field NAME: the value of NAME=<value> in SB_LINE (empty when the line has no such field).
sb_field() { sed -nE "s/.* $1=([^ ]+).*/\1/p" <<<"$SB_LINE"; }
# sb_num VALUE: exit 0 when VALUE is a plain non-negative number (empty or malformed: no).
sb_num() { [[ "$1" =~ ^[0-9]+(\.[0-9]+)?$ ]]; }
# sb_check KEY: one row per budget of a drag key (judge_le), one row for the counters. Every field
# is required: a missing or malformed field is a FAIL ("malformed line"), never a pass.
sb_check() {
    local key="$1" name f v bad=""
    local fields="p50_tick_ms p95_tick_ms p50_frame_ms p95_frame_ms second_frame_ms max_frame_ms drain_ms update_all_per_commit fit_document_calls apply_look_per_preview scale_changed atlas_or_pipeline_creations file_writes own_write_reapply frames"
    sb_burst "$key" 200 55
    if [[ -z "$SB_LINE" ]]; then
        row "settings drag: $key" "no result (no bench-settings line)" "see docs/PERF.md" FAIL
        return 0
    fi
    for f in $fields; do
        v="$(sb_field "$f")"
        sb_num "$v" || bad="$bad $f"
    done
    if [[ -n "$bad" ]]; then
        row "settings $key: malformed line" "missing or malformed:$bad" "all fields" FAIL
        return 0
    fi
    judge_le "settings $key: p95 tick" "$(sb_field p95_tick_ms)" 8 "ms" "<= 8 ms"
    row "settings $key: frame p50 (info)" "$(sb_field p50_frame_ms) ms" "info" INFO
    judge_le "settings $key: p95 frame" "$(sb_field p95_frame_ms)" 16 "ms" "<= 16 ms"
    # Drag keys (coordinator-approved form): the second-highest frame <= 16 ms and the max <= 24 ms;
    # a lone spike above 16 ms is OS scheduling jitter in the hidden offscreen run (docs/PERF.md).
    judge_le "settings $key: second-highest frame" "$(sb_field second_frame_ms)" 16 "ms" "<= 16 ms"
    judge_le "settings $key: max frame (1st excl.)" "$(sb_field max_frame_ms)" 24 "ms" "<= 24 ms"
    row "settings $key: max frame at" "index $(sb_field max_frame_index) step $(sb_field max_frame_step) $(sb_field max_frame_phase); top3 $(sb_field top3_frames)" "info" INFO
    judge_le "settings $key: drain" "$(sb_field drain_ms)" 1200 "ms" "<= 1200 ms"
    # update_all_per_commit: 0 is fine (a slider release takes the redraw_written fast path; see
    # docs/PERF.md), 1 is the budget; the other counters are exact.
    local ua fd look sc gpu fw ow cs=PASS
    ua="$(sb_field update_all_per_commit)"; fd="$(sb_field fit_document_calls)"
    look="$(sb_field apply_look_per_preview)"; sc="$(sb_field scale_changed)"
    gpu="$(sb_field atlas_or_pipeline_creations)"; fw="$(sb_field file_writes)"; ow="$(sb_field own_write_reapply)"
    if ! { le "$ua" 1 && le "$fd" 1 && le "$look" 1 && [[ "$sc" -eq 0 && "$gpu" -eq 0 && "$fw" -eq 1 && "$ow" -eq 0 ]]; }; then cs=FAIL; fi
    row "settings $key: counters" "update_all=$ua fit=$fd look/preview=$look scale=$sc gpu=$gpu writes=$fw reapply=$ow" "<=1,<=1,<=1,0,0,1,0" "$cs"
    # relayouts: sidebar.width must move the pane origin (the sidebar is shown, each preview is a
    # real pixel change), so a run with no relayout measured nothing and FAILS; at most one
    # relayout per applied preview plus the release (FR-SB-16 R5). Other keys: information only.
    if sb_num "$(sb_field relayouts)"; then
        local rl pv rs=INFO exp="info"
        rl="$(sb_field relayouts)"; pv="$(sb_field previews_applied)"
        if [[ "$key" == sidebar.width ]]; then
            exp=">= 1, <= previews+1"; rs=PASS
            if [[ "$rl" -lt 1 || "$rl" -gt $((pv + 1)) ]]; then rs=FAIL; fi
        fi
        row "settings $key: relayouts" "$rl over $pv previews" "$exp" "$rs"
    elif [[ "$key" == sidebar.width ]]; then
        row "settings $key: relayouts" "missing" ">= 1" FAIL
    fi
}
for key in lamp.brightness ink.darkness paper.color paper.texture; do
    sb_check "$key"
done
# sidebar.width (FR-SB-16 R5, WP-SB9): the same budgets and counters as the drag keys, on a window
# whose sidebar is shown (mode = "always"), so each preview really moves the pane origin.
SB_SEED=$'[sidebar]\nmode = "always"\n'
sb_check sidebar.width
unset SB_SEED
# font.size: the re-raster keys may cost one frame per 125 ms (at most 10 in the burst).
sb_burst font.size 200 55
if [[ -n "$SB_LINE" && -n "$(sb_field max_frame_ms)" && -n "$(sb_field scale_changed_frames)" ]] \
    && sb_num "$(sb_field max_frame_ms)" && sb_num "$(sb_field scale_changed_frames)"; then
    judge_le "settings font.size: max frame (1st excl.)" "$(sb_field max_frame_ms)" 33 "ms" "<= 33 ms"
    judge_le "settings font.size: re-raster frames" "$(sb_field scale_changed_frames)" 10 "frames" "<= 10 frames"
else
    row "settings font.size" "no result or malformed line" "<= 33 ms, <= 10 frames" FAIL
fi
# The same bursts on a small window (80x24), information only: the frame cost scales with the grid.
for key in lamp.brightness ink.darkness paper.color paper.texture font.size sidebar.width; do
    SB_SEED=""
    if [[ "$key" == sidebar.width ]]; then SB_SEED=$'[sidebar]\nmode = "always"\n'; fi
    sb_burst "$key" 80 24
    if [[ -n "$SB_LINE" ]]; then
        row "settings $key @80x24 (info)" "p50 $(sb_field p50_frame_ms) / p95 $(sb_field p95_frame_ms) / max $(sb_field max_frame_ms) ms" "info" INFO
    else
        row "settings $key @80x24 (info)" "no result" "info" INFO
    fi
done
unset SB_SEED

# ---- 64 panes in one window (FR-SB-16 R6, R7; D-SB-y): memory per additional pane, idle frames ----
# The e2e-hooks release binary above, hook INKTERM_SIDEBAR_E2E=script:bench64 (4 tabs x 16 panes through
# the real action dispatch, sidebar shown) against script:idle (one pane, same window and grid). The
# budget is SPEC 9 "per additional pane <= 40 MB" (the worst case D-SB-y sizes the 64-pane limit by):
# (footprint at 64 panes - footprint at 1 pane) / 63. The idle span at 64 panes (30 s) must draw 0 frames,
# 0 applies and 0 deadline recomputes. footprint: D264 sampling (one per second, settled within 1 MB, 30 s bound).
# sb_panes SCENARIO LABEL: sets SBP_MB (settled phys_footprint MB) and SBP_SPAN (the hook's span line).
sb_panes() {
    local scenario="$1" label="$2" home tmp err p prev="" cur="" n=0
    home="$work/sbp-home-$scenario"
    tmp="$work/sbp-tmp-$scenario"
    err="$tmp/err.txt"
    mkdir -p "$home/.config/inkterm" "$tmp"
    printf '[sidebar]\nmode = "always"\n' >"$home/.config/inkterm/inkterm.toml"
    SBP_MB=""
    SBP_SPAN=""
    (cd "$work" && exec env -i PATH=/usr/bin:/bin HOME="$home" TMPDIR="$tmp" INKTERM_TEST_SHELL=/bin/sh \
        INKTERM_SIDEBAR_E2E="script:$scenario" INKTERM_LOG=info "$sb_bin" --bench-hidden --no-flicker \
        --cursor-blink off --cols 300 --rows 100 --exit-after 100000 >/dev/null 2>"$err") &
    p=$!
    # The span is armed at 20 s (64 panes) or 1 s (one pane); it ends 30 s / 5 s later.
    for _ in $(seq 1 120); do
        grep -q "sidebar e2e: span $label " "$err" 2>/dev/null && break
        kill -0 "$p" 2>/dev/null || break
        sleep 1
    done
    SBP_SPAN="$(grep "sidebar e2e: span $label " "$err" 2>/dev/null | tail -1)"
    while [[ "$n" -lt 30 ]]; do
        sleep 1
        n=$((n + 1))
        cur="$(footprint -p "$p" 2>/dev/null | footprint_parse | cut -d' ' -f1)"
        [[ -z "$cur" ]] && continue
        if [[ -n "$prev" ]] && le "$(awk -v a="$cur" -v b="$prev" 'BEGIN { d = a - b; if (d < 0) d = -d; print d }')" 1; then break; fi
        prev="$cur"
    done
    SBP_MB="$cur"
    kill "$p" 2>/dev/null
    wait "$p" 2>/dev/null
}
sb_panes idle idle
one_mb="$SBP_MB"
sb_panes bench64 bench64
many_mb="$SBP_MB"
many_span="$SBP_SPAN"
many_panes="$(grep -o 'bench64 tabs=[0-9]* panes=[0-9]*' "$work/sbp-tmp-bench64/err.txt" 2>/dev/null | head -1)"
if [[ -n "$one_mb" && -n "$many_mb" && "$many_panes" == *"panes=64" ]]; then
    per_pane="$(awk -v a="$many_mb" -v b="$one_mb" 'BEGIN { printf "%.2f", (a - b) / 63 }')"
    judge_le "memory per additional pane, 64 panes in one window (footprint)" "$per_pane" 40 "MB (1 pane $one_mb MB, 64 panes $many_mb MB)" "<= 40 MB (SPEC 9)"
else
    row "memory per additional pane, 64 panes" "no result (1 pane '${one_mb:-}', 64 panes '${many_mb:-}', $many_panes)" "<= 40 MB" FAIL
fi
sbp_frames="$(sed -nE 's/.* frames=([0-9]+) .*/\1/p' <<<"$many_span")"
sbp_applies="$(sed -nE 's/.* applies=([0-9]+) .*/\1/p' <<<"$many_span")"
sbp_recomputes="$(sed -nE 's/.* recomputes=([0-9]+) .*/\1/p' <<<"$many_span")"
if sb_num "$sbp_frames" && sb_num "$sbp_applies" && sb_num "$sbp_recomputes"; then
    if [[ "$sbp_frames" -eq 0 && "$sbp_applies" -eq 0 && "$sbp_recomputes" -eq 0 ]]; then s=PASS; else s=FAIL; fi
    row "idle at 64 panes, sidebar shown (30 s)" "$sbp_frames frames, $sbp_applies applies, $sbp_recomputes deadline recomputes" "0, 0, 0" "$s"
else
    row "idle at 64 panes, sidebar shown" "no result ($many_span)" "0 frames" FAIL
fi

# ---- Key latency, hidden harness (refactor step 0, B5): informational ----
# The e2e-hooks binary above types 50 + 2000 letters into itself (INKTERM_LATENCY_E2E, hidden,
# isolated: env -i, own HOME and TMPDIR, sound off) and the probe stamps key_to_gpu_done (the end of
# the GPU work of the echo frame; not present, not photon). Load rule D261 / D-R0-26: wait up to
# 120 s for load < cores / 2 and for no cargo / rustc process, sample the load before and after,
# at most 2 attempts. Always INFO: the row never changes the exit status. The app is ended by its
# own pid.
lat_busy() { pgrep -x cargo >/dev/null 2>&1 || pgrep -x rustc >/dev/null 2>&1; }
lat_attempt() { # K: sets LAT_LOG LAT_LB LAT_LA LAT_BUSY
    local k="$1" home tmp err p waited=0 l
    home="$work/lat-home-$k"
    tmp="$work/lat-tmp-$k"
    err="$work/lat-err-$k.txt"
    LAT_LOG="$work/lat-$k.log"
    LAT_BUSY=0
    mkdir -p "$home/.config/inkterm" "$tmp"
    printf '[sound]\nenabled = false\n' >"$home/.config/inkterm/inkterm.toml"
    while [[ "$waited" -lt 120 ]]; do
        l="$(loadavg1)"
        if [[ -n "$l" && -n "$cores" ]] && awk -v l="$l" -v c="$cores" 'BEGIN { exit !(l + 0 < c / 2) }' && ! lat_busy; then break; fi
        sleep 5
        waited=$((waited + 5))
    done
    LAT_LB="$(loadavg1)"
    lat_busy && LAT_BUSY=1
    (cd "$work" && exec env -i PATH=/usr/bin:/bin HOME="$home" TMPDIR="$tmp/" INKTERM_LATENCY_LOG="$LAT_LOG" \
        INKTERM_LATENCY_E2E=2000 INKTERM_LOG=info "$sb_bin" --bench-hidden --focus on --no-flicker \
        --cursor-blink off --exit-after 300000 -e "$echo_loop" 2>"$err") &
    p=$!
    for _ in $(seq 1 300); do
        grep -q '^latency_e2e_done' "$LAT_LOG" 2>/dev/null && break
        kill -0 "$p" 2>/dev/null || break
        sleep 1
    done
    LAT_LA="$(loadavg1)"
    lat_busy && LAT_BUSY=1
    kill "$p" 2>/dev/null
    wait "$p" 2>/dev/null
    return 0
}
for lat_k in 1 2; do
    lat_attempt "$lat_k"
    lat_line_now="$(python3 -I "$root/tests/tools/latency-summary.py" --e2e "$LAT_LOG" --load "${LAT_LB:-na},${LAT_LA:-na}" --cores "${cores:-1}" 2>/dev/null)"
    # Retry once only when the attempt was NOT VERIFIED (load, concurrent build or a bad sample).
    if [[ "$LAT_BUSY" != 1 && "$lat_line_now" == *"status=ok" ]]; then break; fi
    [[ -z "$lat_line_now" ]] && break
    [[ "$lat_k" == 2 ]] || echo "bench: key latency attempt $lat_k not verified (load ${LAT_LB:-na},${LAT_LA:-na}); retrying"
done
lat_report "$LAT_LOG" "${LAT_LB:-na}" "${LAT_LA:-na}" "$LAT_BUSY"

printf 'bench-load: loadavg=%s,%s cores=%s\n' "${load_before:-na}" "${load_after:-na}" "${cores:-na}"

row "key latency (p99)" "owner run: just latency-owner" "<= 8 ms" INFO
exit "$fail"
