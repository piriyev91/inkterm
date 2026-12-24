#!/bin/bash
# Inkterm CI driver (docs/specs/ci.md, D250..D260): `just ci [profile] [stage...]`.
#
# Runs every stage of a profile in order, each isolated (env -i, own HOME / TMPDIR, stdin from
# /dev/null, own process group, hard timeout), writes one log per stage and the summary
# target/ci/last.txt, and exits 0 (all PASS or SKIP), 1 (a FAIL), 2 (driver error) or 130
# (interrupted). bash 3.2 compatible (/bin/bash on macOS); macOS base tools only.
#
#   run.sh <profile> [stage...]   profile: full (default through the recipe), fast, fixtures (T-CI)
#   run.sh --list <profile>       print the stage names of a profile
#   run.sh --excluded             print the e2e-* / bench* recipes that are not stages, with reasons
#
# Environment (all optional): CI_PATH, CI_SKIP, CI_SKIP_REASON, CI_VISIBLE, CI_STRICT, CI_OUT.
# Test hooks, accepted only with INKTERM_CI_FIXTURES=1: CI_FIXTURE_TIMEOUT, INKTERM_CI_HOOK_PAUSE_DIR.

set -u

REPO="$(cd "$(dirname "$0")/../.." && pwd -P)"

# ---------------------------------------------------------------------------------------------
# Profiles and stages (the single list; ci-meta reads it through --list / --excluded).
# ---------------------------------------------------------------------------------------------

FULL_STAGES="ci-meta ci-selftest fmt-check clippy test esc deny single-pane-guard net-guard fuzz-check wanderer-hook-guard e2e-fall e2e-lamp e2e-wanderer e2e-mark e2e-actor e2e-sidebar e2e-reopen e2e-wake e2e-window e2e-si e2e-settings e2e-sound e2e-audit e2e-hotkey bench bench-wanderer bench-mark bench-actor bench-sidebar bench-stroke-gpu bench-session-prov mux-guard e2e-session bench-session"
FAST_STAGES="fmt-check clippy-fast test-unit"
FIXTURE_STAGES="fixture-pass fixture-fail fixture-skip fixture-skip-unlisted fixture-silent fixture-silent-tsq fixture-timestamps fixture-crash fixture-declared fixture-timeout fixture-leak fixture-env fixture-many fixture-many-b fixture-many-c fixture-notests fixture-silent-bare fixture-timestamps-bare fixture-bench-high fixture-bench-low fixture-bench-mem fixture-bench-peak fixture-bench-nogpu fixture-bench-fewruns fixture-bench-latency fixture-bench-latency-na fixture-silent-zdotdir fixture-silent-login fixture-nx-pass fixture-nx-fail fixture-nx-crash fixture-nx-silent fixture-nx-notests fixture-nx-mismatch fixture-nx-fallback fixture-nx-notes"

# e2e-* / bench* recipes that are deliberately not stages (D251); ci-meta checks the rest.
EXCLUDED_RECIPES="bench-cat:part of bench (throughput run, builds and measures the release binary)
bench-proto:prints numbers, no gate
bench-ss-resize:standalone A/B bench of the server resize path; the gate is bench-session
bench-visitors:by hand after a change to a visitor; visitor_cost also runs in test (FR-VIS-8)"

profile_stages() {
    case "$1" in
        full) echo "$FULL_STAGES" ;;
        fast) echo "$FAST_STAGES" ;;
        fixtures) echo "$FIXTURE_STAGES" ;;
        *) return 1 ;;
    esac
}

# Hard timeout in seconds (cold target/ included).
stage_timeout() {
    case "$1" in
        ci-meta) echo 120 ;;
        ci-selftest) echo 300 ;;
        fmt-check) echo 120 ;;
        clippy) echo 1800 ;;
        clippy-fast | test-unit) echo 900 ;;
        test) echo 1800 ;;
        esc) echo 900 ;;
        deny | net-guard) echo 300 ;;
        single-pane-guard | fuzz-check) echo 900 ;;
        wanderer-hook-guard) echo 1800 ;;
        e2e-fall | e2e-lamp | e2e-wanderer | e2e-mark | e2e-actor | e2e-sidebar | e2e-reopen | e2e-wake | e2e-window | e2e-si | e2e-settings | e2e-hotkey) echo 600 ;;
        e2e-sound) echo 300 ;;
        e2e-audit) echo 900 ;;
        bench) echo 1800 ;;
        bench-wanderer | bench-mark | bench-actor) echo 1200 ;;
        bench-sidebar) echo 1500 ;;
        bench-stroke-gpu) echo 900 ;;
        bench-session-prov) echo 900 ;;
        mux-guard | e2e-session) echo 900 ;;
        bench-session) echo 1800 ;;
        fixture-timeout) echo "${CI_FIXTURE_TIMEOUT:-2}" ;;
        fixture-*) echo 60 ;;
        *) echo 900 ;;
    esac
}

# Stages that need a window-server (Aqua) session.
stage_needs_gui() {
    case "$1" in
        e2e-fall | e2e-lamp | e2e-wanderer | e2e-mark | e2e-actor | e2e-sidebar | e2e-reopen | e2e-wake | e2e-window | e2e-si | e2e-settings | e2e-audit | e2e-hotkey | e2e-session | bench | bench-wanderer | bench-mark | bench-actor | bench-sidebar) return 0 ;;
        *) return 1 ;;
    esac
}

# Recipe-skip list (D254): stage, anchored SKIP pattern, "tool present" glob (empty = never).
recipe_skip_pattern() {
    case "$1" in
        fuzz-check) echo '^fuzz-check: SKIPPED - ' ;;
        fixture-skip) echo '^fixture-skip: SKIPPED - ' ;;
    esac
}
recipe_skip_tool_glob() {
    case "$1" in
        fuzz-check) echo "$REAL_RUSTUP_HOME/toolchains/nightly-2026-11-15-*" ;;
        fixture-skip) echo "$CI_OUT/fixture-tool" ;;
    esac
}

# Silent early-return skips (D254): anchored patterns, one per line. With --nocapture libtest
# prints `test NAME ... ` without a newline, so the test's own line may start with that prefix.
LIBTEST_PREFIX='^(test [^ ]+ \.\.\. )?'

# nextest 0.9.152 Summary lines (refactor step 1, D-R1-51): passed, failed (= every count but
# passed and skipped), test-ignored: lines, number of Summary lines, number with 0 tests run.
NX_COUNTS='
/^ +Summary \[ *[0-9.]+s\] [0-9]+ tests? run: / {
    runs++
    s = $0
    sub(/^ +Summary \[ *[0-9.]+s\] /, "", s)
    if (s ~ /^0 tests run: /) zero++
    sub(/^[0-9]+ tests? run: /, "", s)
    gsub(/ \([^)]*\)/, "", s)
    n = split(s, item, ", ")
    for (i = 1; i <= n; i++) {
        x = item[i]
        sub(/ \([^)]*\)$/, "", x)
        if (match(x, /^[0-9]+ /) == 0) continue
        c = substr(x, 1, RLENGTH - 1) + 0
        w = substr(x, RLENGTH + 1)
        if (w == "passed") p += c
        else if (w != "skipped") f += c
    }
}
/^test-ignored: [0-9]+$/ { ig += $2 }
END { printf "%d %d %d %d %d\n", p, f, ig, runs, zero }'
# Status lines inside a run segment only (D-R1-52): the copies after a Summary are not read.
NX_FAILS='
/^ +Starting [0-9]+ tests? across / { inrun = 1; next }
/^ +Summary \[/ { inrun = 0; next }
inrun && /^ *(FAIL|TIMEOUT|SIG[A-Z0-9]+) \[/ {
    s = $0; sub(/^ *[A-Z0-9]+ \[[^)]*\) /, "", s); sp = index(s, " ")
    printf "%d\t%s@%s\n", NR, substr(s, 1, sp - 1), substr(s, sp + 1)
}'
NX_CRASH='
/^ +Starting [0-9]+ tests? across / { inrun = 1; next }
/^ +Summary \[/ { inrun = 0; next }
inrun && /^ *SIG[A-Z0-9]+ \[/ { printf "%d\t%s\n", NR, $1; exit }'
NX_HANGS='
/^ +Starting [0-9]+ tests? across / { inrun = 1; next }
/^ +Summary \[/ { inrun = 0; next }
inrun && /^ *SLOW \[/ { s = $0; sub(/^ *SLOW \[[^)]*\) /, "", s); if (!(s in first)) { first[s] = NR; order[++k] = s }; next }
inrun && /^ *(PASS|FAIL|TIMEOUT|LEAK|SKIP|SIG[A-Z0-9]+) \[/ { s = $0; sub(/^ *[A-Z0-9]+ \[[^)]*\) /, "", s); done[s] = 1 }
END { for (i = 1; i <= k; i++) if (!(order[i] in done)) { s = order[i]; sp = index(s, " "); printf "%d\t%s@%s\n", first[s], substr(s, 1, sp - 1), substr(s, sp + 1) } }'
silent_skip_patterns() {
    case "$1" in
        bench-stroke-gpu)
            echo "${LIBTEST_PREFIX}skipped: no Metal adapter"
            echo "${LIBTEST_PREFIX}stroke_gpu: skipped, the adapter has no TIMESTAMP_QUERY"
            ;;
        fixture-silent) echo "${LIBTEST_PREFIX}skipped: no Metal adapter" ;;
        fixture-silent-bare) echo "${LIBTEST_PREFIX}skipped: no Metal adapter" ;;
        fixture-silent-tsq) echo "${LIBTEST_PREFIX}stroke_gpu: skipped, the adapter has no TIMESTAMP_QUERY" ;;
        # The zsh injection tests (shell_inject_pty.rs) return early when the test environment is
        # not `env -i`; ci runs every stage under `env -i`, so either skip there is a FAIL.
        test | test-unit)
            echo "${LIBTEST_PREFIX}skipped: ZDOTDIR is set in the test environment"
            echo "${LIBTEST_PREFIX}skipped: the login shell is [^ ]+, not zsh"
            ;;
        fixture-silent-zdotdir) echo "${LIBTEST_PREFIX}skipped: ZDOTDIR is set in the test environment" ;;
        fixture-silent-login) echo "${LIBTEST_PREFIX}skipped: the login shell is [^ ]+, not zsh" ;;
        fixture-nx-silent) echo "${LIBTEST_PREFIX}skipped: ZDOTDIR is set in the test environment" ;;
    esac
}

# Stages that may end SKIP reason=timestamps.
timestamps_stage() {
    case "$1" in
        bench-stroke-gpu | fixture-timestamps | fixture-timestamps-bare) return 0 ;;
        *) return 1 ;;
    esac
}

# Which counts a stage line carries.
stage_kind() {
    case "$1" in
        test | test-unit | wanderer-hook-guard | e2e-* | bench-wanderer | bench-mark | bench-actor | bench-sidebar | bench-stroke-gpu) echo libtest ;;
        fixture-notests) echo libtest ;;
        fixture-nx-*) echo libtest ;;
        fixture-bench-*) echo bench ;;
        fixture-*) echo fixture ;;
        fmt-check) echo fmt ;;
        clippy | clippy-fast) echo clippy ;;
        esc) echo esc ;;
        bench) echo bench ;;
        bench-session-prov) echo provbench ;;
        ci-meta) echo meta ;;
        *) echo plain ;;
    esac
}

# The command of a stage: exactly one `just <recipe>`; T-CI fixtures are shell scripts.
stage_command() {
    case "$1" in
        fixture-*) STAGE_CMD=(/bin/bash "$REPO/scripts/ci/fixtures/${1}.sh") ;;
        *) STAGE_CMD=(just "$1") ;;
    esac
}

# ---------------------------------------------------------------------------------------------
# Small helpers
# ---------------------------------------------------------------------------------------------

now_s() { date +%s; }

start_of() { # pid -> the process start time (empty when the process is gone)
    ps -o lstart= -p "$1" 2>/dev/null | sed 's/^ *//; s/ *$//'
}

# One-line subject: whitespace to `_`.
squash() { sed 's/[[:space:]][[:space:]]*/_/g'; }

cut200() { LC_ALL=en_US.UTF-8 cut -c1-200; }

# ---------------------------------------------------------------------------------------------
# Argument handling that needs no run
# ---------------------------------------------------------------------------------------------

if [ "${1:-}" = "--list" ]; then
    profile_stages "${2:-}" | tr ' ' '\n'
    exit 0
fi
if [ "${1:-}" = "--excluded" ]; then
    echo "$EXCLUDED_RECIPES"
    exit 0
fi

PROFILE="${1:-full}"
[ "$#" -gt 0 ] && shift
REQUESTED=("$@")

FIXTURES_OK=0
[ "${INKTERM_CI_FIXTURES:-}" = "1" ] && FIXTURES_OK=1

if [ "$PROFILE" = "fixtures" ] && [ "$FIXTURES_OK" != 1 ]; then
    echo "ci: the fixtures profile needs INKTERM_CI_FIXTURES=1 (tests of the ci tooling only)" >&2
    exit 2
fi

# ---------------------------------------------------------------------------------------------
# State
# ---------------------------------------------------------------------------------------------

CI_OUT="${CI_OUT:-target/ci}"
case "$CI_OUT" in /*) ;; *) CI_OUT="$REPO/$CI_OUT" ;; esac
REL_OUT="${CI_OUT#"$REPO"/}"

REAL_CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
REAL_RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
CI_PATH="${CI_PATH:-/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin}"

RUN="$(date -u +%Y%m%dT%H%M%SZ)-$$"
RUN_DIR="$CI_OUT/$RUN"
LOCK_DIR="$CI_OUT/.lock"
LOCK_OWNED=0
ROOT=""
CHILD=""
INTERRUPTED=0
RUN_DIR_MADE=0

T0="$(now_s)"
N_PASS=0
N_FAIL=0
N_SKIP=0
STAGE_LINES=()
FAIL_FILE=""
GUI_OK=""
MY_START="$(start_of $$)"
[ -n "$MY_START" ] || { echo "ci: cannot read own start time" >&2; exit 2; }

cleanup() {
    [ -n "$ROOT" ] && rm -rf "$ROOT"
    if [ "$LOCK_OWNED" = 1 ]; then rm -rf "$LOCK_DIR"; fi
}
trap cleanup EXIT

on_signal() { INTERRUPTED=1; }
trap on_signal INT TERM

# ---------------------------------------------------------------------------------------------
# The run lock (D250)
# ---------------------------------------------------------------------------------------------

# Returns 0 with the lock taken, 2 when it is held (message on stderr).
take_lock() {
    local attempt=0 content lpid lstart cur age judged stale
    mkdir -p "$CI_OUT" || return 2
    while [ "$attempt" -lt 2 ]; do
        attempt=$((attempt + 1))
        if mkdir "$LOCK_DIR" 2>/dev/null; then
            if ! printf '%s %s\n' "$$" "$MY_START" >"$LOCK_DIR/pid" ||
                [ "$(cat "$LOCK_DIR/pid" 2>/dev/null)" != "$$ $MY_START" ]; then
                echo "ci: could not write the run lock (pid file missing or changed)" >&2
                # Release only a lock whose pid file is missing or empty; never one holding another pid.
                [ -s "$LOCK_DIR/pid" ] || rmdir "$LOCK_DIR" 2>/dev/null
                return 2
            fi
            LOCK_OWNED=1
            return 0
        fi
        content=""
        [ -f "$LOCK_DIR/pid" ] && content="$(cat "$LOCK_DIR/pid" 2>/dev/null)"
        if [ -n "$content" ]; then
            lpid="${content%% *}"
            lstart="${content#* }"
            cur="$(start_of "$lpid")"
            if [ -n "$cur" ] && [ "$cur" = "$lstart" ]; then
                echo "ci: another ci run (pid $lpid) is active" >&2
                return 2
            fi
        else
            age=$(($(now_s) - $(stat -f %m "$LOCK_DIR" 2>/dev/null || echo 0)))
            if [ "$age" -lt 10 ]; then
                echo "ci: another ci run is starting (lock without a pid file, ${age}s old)" >&2
                return 2
            fi
        fi
        # Stale: dead pid, reused pid with another start time, or an old directory without a pid.
        judged="$content"
        if [ "$FIXTURES_OK" = 1 ] && [ -n "${INKTERM_CI_HOOK_PAUSE_DIR:-}" ]; then
            : >"$INKTERM_CI_HOOK_PAUSE_DIR/reached"
            while [ ! -e "$INKTERM_CI_HOOK_PAUSE_DIR/go" ]; do sleep 0.1; done
        fi
        stale="$LOCK_DIR.stale.$$"
        if ! mv "$LOCK_DIR" "$stale" 2>/dev/null; then
            echo "ci: another driver took over the lock" >&2
            return 2
        fi
        content="$(cat "$stale/pid" 2>/dev/null)"
        if [ "$content" != "$judged" ]; then
            # Another driver took the lock between the judgement and the move: give it back.
            if [ ! -e "$LOCK_DIR" ]; then mv "$stale" "$LOCK_DIR" 2>/dev/null; fi
            echo "ci: another driver took the lock while it was judged stale" >&2
            return 2
        fi
        rm -rf "$stale"
    done
    echo "ci: could not take the run lock" >&2
    return 2
}

# ---------------------------------------------------------------------------------------------
# last.txt
# ---------------------------------------------------------------------------------------------

sha_short() { git -C "$REPO" rev-parse --short HEAD 2>/dev/null || echo unknown; }
dirty_flag() { if git -C "$REPO" diff --quiet HEAD 2>/dev/null; then echo 0; else echo 1; fi; }

# write_last RESULT [reason=...]: composes the summary and publishes it atomically.
write_last() {
    local result="$1" extra="${2:-}" body header i=0
    local total=$(($(now_s) - T0))
    mkdir -p "$CI_OUT" 2>/dev/null || return 0
    body="$CI_OUT/.last.body.$$"
    header="ci $PROFILE $result run=$RUN sha=$(sha_short) dirty=$(dirty_flag) t=${total}s"
    if [ "$result" = ERROR ]; then
        header="$header $extra"
    else
        header="$header pass=$N_PASS fail=$N_FAIL skip=$N_SKIP"
        [ ${#REQUESTED[@]} -gt 0 ] && header="$header subset=1"
    fi
    {
        echo "$header"
        while [ "$i" -lt ${#STAGE_LINES[@]} ]; do
            echo "${STAGE_LINES[$i]}"
            i=$((i + 1))
        done
        emit_fail_block
        [ "$RUN_DIR_MADE" = 1 ] && echo "logs $REL_OUT/$RUN/"
    } | cut200 >"$body"
    [ "$RUN_DIR_MADE" = 1 ] && cp "$body" "$RUN_DIR/last.txt"
    mv -f "$body" "$CI_OUT/last.txt.tmp.$$" && mv -f "$CI_OUT/last.txt.tmp.$$" "$CI_OUT/last.txt"
}

# The fail block (4.2): at most 5 lines per stage, 15 in all, at most one stage `more` line
# (the first stage that overflows) and one `fail all more` line: 17 lines at most.
emit_fail_block() {
    [ -n "$FAIL_FILE" ] && [ -s "$FAIL_FILE" ] || return 0
    local emitted=0 folded=0 more_done=0 stage kind subj ln stages s n take rest log
    stages="$(cut -f1 "$FAIL_FILE" | awk '!seen[$0]++')"
    for s in $stages; do
        log="$REL_OUT/$RUN/$s.log"
        n="$(awk -F'\t' -v s="$s" '$1==s' "$FAIL_FILE" | wc -l | tr -d ' ')"
        take=$((15 - emitted))
        [ "$take" -gt 5 ] && take=5
        [ "$take" -gt "$n" ] && take="$n"
        awk -F'\t' -v s="$s" -v t="$take" -v lg="$log" '$1==s && c < t { c++; print "fail " $1 " " $2 " " $3 " " lg ":" $4 }' "$FAIL_FILE"
        emitted=$((emitted + take))
        rest=$((n - take))
        if [ "$rest" -gt 0 ]; then
            if [ "$more_done" = 0 ]; then
                echo "fail $s more $rest $log"
                more_done=1
            else
                folded=$((folded + rest))
            fi
        fi
    done
    [ "$folded" -gt 0 ] && echo "fail all more $folded"
    return 0
}

# ---------------------------------------------------------------------------------------------
# Probes and skip rules (D254)
# ---------------------------------------------------------------------------------------------

gui_probe() {
    if [ -z "$GUI_OK" ]; then
        GUI_NAME="$(launchctl managername 2>/dev/null)"
        if [ "$GUI_NAME" = "Aqua" ]; then GUI_OK=1; else GUI_OK=0; fi
    fi
}

declared_skip() { # stage -> 0 when CI_SKIP names it
    local pats="${CI_SKIP:-}" p
    [ -z "$pats" ] && return 1
    local IFS=','
    for p in $pats; do
        # shellcheck disable=SC2254
        case "$1" in $p) return 0 ;; esac
    done
    return 1
}

# ---------------------------------------------------------------------------------------------
# Running one stage
# ---------------------------------------------------------------------------------------------

kill_group() { # pgid: TERM, up to 10 s grace, then KILL
    local pgid="$1" i=0
    kill -TERM -- "-$pgid" 2>/dev/null || return 0
    while [ "$i" -lt 50 ]; do
        kill -0 -- "-$pgid" 2>/dev/null || return 0
        sleep 0.2
        i=$((i + 1))
    done
    kill -KILL -- "-$pgid" 2>/dev/null
    return 0
}

add_fail() { # stage kind subject line
    printf '%s\t%s\t%s\t%s\n' "$1" "$2" "$(printf '%s' "$3" | squash)" "$4" >>"$FAIL_FILE"
}

line_count() { wc -l <"$1" | tr -d ' '; }

# Runs the stage command isolated; sets STAGE_RC, STAGE_TIMEOUT. $1 name, $2 stage dir, $3 log.
execute() {
    local name="$1" S="$2" log="$3" limit pid i
    stage_command "$name"
    mkdir -m 700 -p "$S/tmp" "$S/home" "$S/home/.config" "$S/home/.local/share" "$S/home/.local/state" "$S/home/.cache"
    local envv=(
        "PATH=$CI_PATH" "HOME=$S/home" "XDG_CONFIG_HOME=$S/home/.config"
        "XDG_DATA_HOME=$S/home/.local/share" "XDG_STATE_HOME=$S/home/.local/state"
        "XDG_CACHE_HOME=$S/home/.cache" "TMPDIR=$S/tmp/" "CARGO_HOME=$REAL_CARGO_HOME"
        "RUSTUP_HOME=$REAL_RUSTUP_HOME" "CARGO_NET_OFFLINE=true" "CARGO_TERM_COLOR=never"
        "http_proxy=http://127.0.0.1:9" "https_proxy=http://127.0.0.1:9"
        "HTTP_PROXY=http://127.0.0.1:9" "HTTPS_PROXY=http://127.0.0.1:9"
        "ALL_PROXY=http://127.0.0.1:9" "USER=${USER:-}" "LOGNAME=${LOGNAME:-}"
        "LANG=en_US.UTF-8" "RUST_BACKTRACE=1"
    )
    [ -n "${INKTERM_SKIP_PIXEL_GOLDENS+x}" ] && envv+=("INKTERM_SKIP_PIXEL_GOLDENS=$INKTERM_SKIP_PIXEL_GOLDENS")
    [ -n "${RUSTUP_TOOLCHAIN+x}" ] && envv+=("RUSTUP_TOOLCHAIN=$RUSTUP_TOOLCHAIN")
    # e2e-window runs its on-screen tests only when the caller asked for visible windows (D252).
    [ "$name" = e2e-window ] && [ "${CI_VISIBLE:-}" = 1 ] && envv+=("CI_VISIBLE=1")
    if [ "$FIXTURES_OK" = 1 ] && [ "${PROFILE}" = fixtures ]; then
        # The self-test reads these back in fixture-env / fixture-skip; nothing else is added.
        envv+=("CI_FIXTURE_PATH=$CI_PATH" "CI_FIXTURE_OUT=$CI_OUT")
    fi
    limit="$(stage_timeout "$name")"
    STAGE_TIMEOUT=0
    STAGE_RC=0
    set -m
    ( cd "$REPO" && exec env -i "${envv[@]}" "${STAGE_CMD[@]}" ) </dev/null >"$log" 2>&1 &
    pid=$!
    CHILD="$pid"
    set +m
    local deadline=$(($(now_s) + limit))
    {
        while kill -0 "$pid" 2>/dev/null; do
            if [ "$INTERRUPTED" = 1 ]; then break; fi
            if [ "$(now_s)" -ge "$deadline" ]; then
                STAGE_TIMEOUT=1
                break
            fi
            sleep 0.2
        done
        if [ "$INTERRUPTED" = 1 ] || [ "$STAGE_TIMEOUT" = 1 ]; then
            kill_group "$pid"
        fi
        wait "$pid"
        STAGE_RC=$?
        # Whatever the stage left behind in its own process group goes with it.
        if kill -0 -- "-$pid" 2>/dev/null; then
            echo "ci: stage left processes in its group; stopping the group" >>"$log"
            kill_group "$pid"
        fi
    } 2>/dev/null
    CHILD=""
    if [ "$STAGE_TIMEOUT" = 1 ]; then
        echo "ci: timeout after ${limit}s; the stage's process group was stopped" >>"$log"
    elif [ "$INTERRUPTED" = 1 ]; then
        echo "ci: interrupted; the stage's process group was stopped" >>"$log"
    elif [ "$STAGE_RC" -gt 128 ] && [ "$STAGE_RC" -lt 160 ]; then
        local sig=$((STAGE_RC - 128))
        echo "ci: stage ended on signal $sig (SIG$(kill -l "$sig" 2>/dev/null))" >>"$log"
    fi
}

# Leak check (8.3): entries of the stage's own TMPDIR. Sets LEAKS; appends notes to the log.
leak_check() { # S log
    local S="$1" log="$2" e uid
    uid="$(id -u)"
    LEAKS=0
    LEAK_NAMES=()
    # D-FIX-22: the stage runs with its own HOME (`$S/home`, set in the env -i block of the stage
    # runner), never the user's. The run directory must name none of the user's real Inkterm
    # config, data or log folders; a hit there means the app read or wrote under the real HOME.
    # Only this stage's own log and its sandbox ($S): a hit in another stage is that stage's leak.
    if [ -n "${HOME:-}" ] && [ "$S/home" != "$HOME" ] && [ -d "$S/home" ]; then
        local hit
        hit="$(grep -rlF -e "$HOME/.config/inkterm" -e "$HOME/Library/Application Support/Inkterm" \
            -e "$HOME/Library/Logs/Inkterm" "$log" "$S" 2>/dev/null | head -1)"
        if [ -n "$hit" ]; then
            LEAKS=$((LEAKS + 1))
            LEAK_NAMES+=("home")
            echo "ci: leak home" >>"$log"
        fi
    fi
    [ -d "$S/tmp" ] || return 0
    local entries
    entries="$(ls -A "$S/tmp" 2>/dev/null)"
    local IFS='
'
    for e in $entries; do
        case "$e" in
            "inkterm-$uid") ;;
            inkterm-* | ik-*)
                LEAKS=$((LEAKS + 1))
                LEAK_NAMES+=("$e")
                echo "ci: leak $e" >>"$log"
                ;;
            *) echo "ci: left in TMPDIR: $e" >>"$log" ;;
        esac
    done
}

# Reads the log of a finished stage and sets STATUS, REASON, KEYS, PROXY and the fail records.
judge() { # name log rc
    local name="$1" log="$2" rc="$3" kind pat n line first
    kind="$(stage_kind "$name")"
    STATUS=PASS
    REASON=""
    KEYS=""
    local p=0 f=0 ig=0
    # Runner of the stage (D-R1-69): the first `test-runner:` line of the log, written by
    # scripts/test-run.sh. `nextest ...` selects the nextest parser; no line keeps the libtest one.
    local nx=0 runner="" runln="" runs=0 zero=0 rline rtext
    rline="$(grep -nE -m1 '^test-runner: ' "$log" 2>/dev/null)"
    if [ -n "$rline" ]; then
        runln="${rline%%:*}"
        rtext="${rline#*:}"
        case "$rtext" in "test-runner: nextest "*) nx=1 ;; esac
        runner="$(sed -nE 's/^test-runner: .* runner=([^ ]+)( .*)?$/\1/p' <<<"$rtext")"
    fi
    if [ "$kind" = libtest ] || [ "$kind" = fixture ]; then
        if [ "$nx" = 1 ]; then
            read -r p f ig runs zero < <(awk "$NX_COUNTS" "$log")
        else
            read -r p f ig < <(awk '/^test result: /{ for (i = 1; i <= NF; i++) { if ($i == "passed;") p += $(i-1); if ($i == "failed;") f += $(i-1); if ($i == "ignored;") ig += $(i-1) } } END { printf "%d %d %d\n", p, f, ig }' "$log")
        fi
    fi
    local have_result
    if [ "$nx" = 1 ]; then
        have_result="$runs"
    else
        have_result="$(grep -c '^test result: ' "$log" 2>/dev/null)"
    fi
    [ -z "$have_result" ] && have_result=0

    # --- exit status ---
    if [ "$STAGE_TIMEOUT" = 1 ]; then
        STATUS=FAIL
        REASON=timeout
    elif [ "$INTERRUPTED" = 1 ]; then
        STATUS=FAIL
        REASON=interrupted
    elif [ "$rc" -ne 0 ]; then
        STATUS=FAIL
        if [ "$rc" -gt 128 ] && [ "$rc" -lt 160 ]; then REASON=crash; fi
    fi
    if [ "$STATUS" = FAIL ] && [ "$REASON" != crash ] && [ "$STAGE_TIMEOUT" != 1 ]; then
        if grep -q "process didn't exit successfully.*(signal: " "$log" 2>/dev/null; then REASON=crash; fi
    fi

    # nextest: a signal line inside a run segment is a crash (D-R1-74 a).
    if [ "$nx" = 1 ] && [ "$STATUS" = FAIL ] && [ -z "$REASON" ] && [ -n "$(awk "$NX_CRASH" "$log")" ]; then
        REASON=crash
    fi

    # --- a libtest stage must have run at least one test ---
    if [ "$kind" = libtest ] && [ "$nx" = 0 ] && [ "$STATUS" = PASS ] && { [ "$have_result" -eq 0 ] || [ $((p + f)) -eq 0 ]; }; then
        STATUS=FAIL
        REASON=no-tests
        n="$(awk 'NF { l = NR } END { print l + 0 }' "$log")"
        add_fail "$name" exit "no-tests" "$n"
    fi
    # nextest (D-R1-73): no Summary line, or an empty run (even when another run had tests).
    if [ "$kind" = libtest ] && [ "$nx" = 1 ] && [ "$STAGE_TIMEOUT" != 1 ] && [ "$INTERRUPTED" != 1 ] && [ "$REASON" != crash ] &&
        { { [ "$STATUS" = PASS ] && [ "$runs" -eq 0 ]; } || { [ "$runs" -gt 0 ] && { [ "$zero" -gt 0 ] || [ $((p + f)) -eq 0 ]; }; }; }; then
        STATUS=FAIL
        REASON=no-tests
        n="$(awk 'NF { l = NR } END { print l + 0 }' "$log")"
        add_fail "$name" exit "no-tests" "$n"
    fi

    # --- recipe skip (stage on the recipe-skip list, exit 0, its SKIP line) ---
    pat="$(recipe_skip_pattern "$name")"
    if [ -n "$pat" ] && [ "$STATUS" = PASS ]; then
        n="$(grep -nE "$pat" "$log" | head -1 | cut -d: -f1)"
        if [ -n "$n" ]; then
            local glob present
            glob="$(recipe_skip_tool_glob "$name")"
            present=""
            if [ -n "$glob" ]; then
                local g
                # shellcheck disable=SC2086
                for g in $glob; do
                    if [ -e "$g" ]; then present="$g"; break; fi
                done
            fi
            if [ -n "$present" ]; then
                STATUS=FAIL
                REASON=unexpected-skip
                first="$(sed -n "${n}p" "$log" | awk '{ print $1 }')"
                add_fail "$name" skip "$first" "$n"
            else
                STATUS=SKIP
                REASON=recipe
            fi
        fi
    fi

    # --- silent early-return skips and the timestamps SKIP (libtest reports ok) ---
    if [ "$STATUS" = PASS ] && [ "$f" -eq 0 ]; then
        while IFS= read -r pat; do
            [ -z "$pat" ] && continue
            # nextest prints captured output in its own, possibly indented, block (D-R1-75).
            if [ "$nx" = 1 ]; then pat="^[[:space:]]*${pat#"$LIBTEST_PREFIX"}"; fi
            n="$(grep -nE "$pat" "$log" | head -1 | cut -d: -f1)"
            if [ -n "$n" ]; then
                STATUS=FAIL
                REASON=unexpected-skip
                if [ "$nx" = 1 ]; then
                    first="$(sed -n "${n}p" "$log" | sed -E 's/^test [^ ]+ \.\.\. //; s/^[[:space:]]+//' | awk '{ print $1 }')"
                else
                    first="$(sed -n "${n}p" "$log" | sed -E 's/^test [^ ]+ \.\.\. //' | awk '{ print $1 }')"
                fi
                add_fail "$name" skip "$first" "$n"
            fi
        done < <(silent_skip_patterns "$name")
        if [ "$STATUS" = PASS ] && timestamps_stage "$name"; then
            n="$(grep -nE "${LIBTEST_PREFIX}stroke_gpu: skipped, unusable timestamps" "$log" | head -1 | cut -d: -f1)"
            if [ -n "$n" ]; then
                STATUS=SKIP
                REASON=timestamps
                PROXY="$(sed -n "${n}p" "$log" | sed -n 's/.*, +\([0-9.]*\) ms.*/\1/p')"
            fi
        fi
    fi

    # --- keys by kind ---
    case "$kind" in
        libtest)
            KEYS="passed=$p failed=$f ignored=$ig"
            [ -n "$runner" ] && KEYS="$KEYS runner=$runner"
            ;;
        fixture) [ "$have_result" -gt 0 ] && KEYS="passed=$p failed=$f ignored=$ig" ;;
        fmt)
            n="$(grep -E '^Diff in ' "$log" | sed -E 's/^Diff in //; s/ at line [0-9]+:$//; s/:[0-9]+:$//' | sort -u | wc -l | tr -d ' ')"
            KEYS="files=$n"
            ;;
        clippy)
            n="$(grep -E '^error(\[[A-Za-z0-9_]+\])?: ' "$log" | grep -vE 'could not compile|aborting due to' | wc -l | tr -d ' ')"
            KEYS="errors=$n"
            ;;
        esc)
            line="$(grep -E '^T-ESC: [0-9]+ tests: ' "$log" | tail -1)"
            if [ -n "$line" ]; then
                KEYS="$(sed -nE 's/^T-ESC: [0-9]+ tests: ([0-9]+) passed, ([0-9]+) failed, ([0-9]+) not run.*/passed=\1 failed=\2 notrun=\3/p' <<<"$line")"
            fi
            ;;
        provbench)
            # PROVISIONAL (D-SS-73): never a FAIL; the bench's own summary line becomes the keys.
            line="$(grep -E '^bench-session-prov: PROVISIONAL warn=[0-9]+ discarded=[0-9]+ loadavg=[^ ]+$' "$log" | tail -1)"
            KEYS="provisional=session-prov"
            if [ -n "$line" ]; then KEYS="$KEYS ${line#bench-session-prov: PROVISIONAL }"; fi
            ;;
        bench)
            local bp bf bi prov provlist bl
            bp="$(grep -cE ' budget .* PASS( PROVISIONAL.*)?$' "$log")"
            bf="$(grep -cE ' budget .* FAIL( PROVISIONAL.*)?$' "$log")"
            bi="$(grep -cE ' budget .* INFO( PROVISIONAL.*)?$' "$log")"
            KEYS="pass=$bp fail=$bf info=$bi"
            # loadavg=<start>,<end> and cores=<n> from bench.sh's `bench-load:` line (D261).
            bl="$(grep -E '^bench-load: loadavg=[^ ]+ cores=[^ ]+$' "$log" | tail -1)"
            if [ -n "$bl" ]; then KEYS="$KEYS ${bl#bench-load: }"; fi
            # bench-settings-<key> lines (P-5 live settings bursts, echoed by bench.sh) count as settings-bursts=<n>.
            bl="$(grep -cE '^bench-settings-[^ ]+ p95_tick_ms=' "$log")"
            if [ "$bl" -gt 0 ]; then KEYS="$KEYS settings-bursts=$bl"; fi
            # mem=<median>MB peak=<max>MB gpu=<MB> from bench.sh's `bench-mem:` line (D264).
            bl="$(grep -E '^bench-mem: mem=[0-9.]+MB peak=[0-9.]+MB gpu=([0-9.]+MB|n/a) runs=[0-9]+ unsettled=[0-9]+$' "$log" | tail -1)"
            if [ -n "$bl" ]; then KEYS="$KEYS ${bl#bench-mem: }"; fi
            # latency-* keys from the hidden key-latency line (refactor step 0, D-R0-15): informational,
            # never a change of STATUS or REASON, also not under CI_STRICT=1.
            bl="$(grep -E '^bench-latency: n=[0-9]+ lost=([0-9]+|na) metric=[a-z_]+ p50_ms=[0-9.]+ p99_ms=[0-9.]+ p999_ms=[0-9.]+ max_ms=[0-9.]+ .* load=[^ ]+ cores=[0-9]+ status=(ok|not-verified)$' "$log" | tail -1)"
            if [ -n "$bl" ]; then
                KEYS="$KEYS latency-p50=$(sed -E 's/.* p50_ms=([0-9.]+) .*/\1/' <<<"$bl")ms"
                KEYS="$KEYS latency-p99=$(sed -E 's/.* p99_ms=([0-9.]+) .*/\1/' <<<"$bl")ms"
                KEYS="$KEYS latency-p999=$(sed -E 's/.* p999_ms=([0-9.]+) .*/\1/' <<<"$bl")ms"
                KEYS="$KEYS latency-n=$(sed -E 's/^bench-latency: n=([0-9]+) .*/\1/' <<<"$bl")"
                KEYS="$KEYS latency-lost=$(sed -E 's/.* lost=([0-9]+|na) .*/\1/' <<<"$bl")"
                case "$bl" in *"status=not-verified") KEYS="$KEYS latency=not-verified" ;; esac
            fi
            # Fewer than 3 valid memory runs: FAIL reason=insufficient-runs (the row is a FAIL too).
            bl="$(grep -E '^bench-mem: insufficient-runs runs=[0-9]+$' "$log" | tail -1)"
            if [ -n "$bl" ]; then
                KEYS="$KEYS runs=${bl##*runs=}"
                if [ "$STATUS" = PASS ] || [ "$REASON" = "" ]; then STATUS=FAIL; REASON=insufficient-runs; fi
            fi
            provlist=""
            prov="$(grep -c 'PROVISIONAL (fuzz load)$' "$log")"
            [ "$prov" -gt 0 ] && provlist="fuzz-load"
            if grep -qE '^throughput: max frame gap .* budget .* PROVISIONAL( PROVISIONAL \(fuzz load\))?$' "$log"; then
                provlist="${provlist:+$provlist,}max-frame-gap"
            fi
            [ -n "$provlist" ] && KEYS="$KEYS provisional=$provlist"
            # CI_STRICT=1: a PROVISIONAL row is a FAIL (D261).
            if [ "${CI_STRICT:-}" = 1 ] && [ "$STATUS" = PASS ]; then
                n="$(grep -nE '^throughput: max frame gap .* budget .* PROVISIONAL( PROVISIONAL \(fuzz load\))?$' "$log" | head -1 | cut -d: -f1)"
                if [ -n "$n" ]; then
                    STATUS=FAIL
                    REASON=provisional
                    add_fail "$name" bench "throughput:_max_frame_gap_(PROVISIONAL)" "$n"
                fi
            fi
            ;;
        meta)
            n="$(sed -n 's/^ci-meta: placeholders=\([0-9][0-9]*\).*/\1/p' "$log" | tail -1)"
            [ -n "$n" ] && KEYS="placeholders=$n"
            ;;
    esac

    # CI_STRICT=1 (D-R1-28): a cargo test fallback or another nextest version is a FAIL.
    if [ "${CI_STRICT:-}" = 1 ] && { [ "$runner" = cargo-test ] || [ "${runner#cargo-nextest-mismatch:}" != "$runner" ]; }; then
        if [ "$STATUS" != FAIL ]; then STATUS=FAIL; REASON=runner; fi
        add_fail "$name" runner "$runner" "$runln"
    fi

    # --- fail records ---
    if [ "$STATUS" = FAIL ]; then
        local found=0 nxcrash
        # test failures
        while IFS="$(printf '\t')" read -r ln subj; do
            [ -z "$ln" ] && continue
            add_fail "$name" test "$subj" "$ln"
            found=1
        done < <(if [ "$nx" = 1 ]; then awk "$NX_FAILS" "$log"; else awk '
            /^ *Running .*\(/ { s = $0; sub(/.*\(/, "", s); sub(/\)$/, "", s); n = split(s, a, "/"); b = a[n]; sub(/-[0-9a-f]+$/, "", b); bin = b }
            /^ *Doc-tests / { bin = "doc-" $2 }
            /^test .* \.\.\. FAILED$/ { printf "%d\t%s::%s\n", NR, bin, $2 }
        ' "$log"; fi)
        if [ "$STAGE_TIMEOUT" = 1 ]; then
            while IFS="$(printf '\t')" read -r ln subj; do
                [ -z "$ln" ] && continue
                add_fail "$name" hang "$subj" "$ln"
            done < <(if [ "$nx" = 1 ]; then awk "$NX_HANGS" "$log"; else awk '
                /^ *Running .*\(/ { s = $0; sub(/.*\(/, "", s); sub(/\)$/, "", s); n = split(s, a, "/"); b = a[n]; sub(/-[0-9a-f]+$/, "", b); bin = b }
                /^test .* has been running for over [0-9]+ seconds$/ { printf "%d\t%s::%s\n", NR, bin, $2 }
            ' "$log"; fi)
            n="$(grep -n '^ci: timeout after ' "$log" | tail -1 | cut -d: -f1)"
            add_fail "$name" timeout "$(stage_timeout "$name")s" "$n"
            found=1
        fi
        case "$kind" in
            clippy)
                while IFS="$(printf '\t')" read -r ln subj; do
                    [ -z "$ln" ] && continue
                    add_fail "$name" clippy "$subj" "$ln"
                    found=1
                done < <(awk '
                    /^error(\[[A-Za-z0-9_]+\])?: / { pend = ($0 !~ /could not compile|aborting due to/); next }
                    /^warning/ { pend = 0; next }
                    pend && /^ *--> / { s = $2; sub(/:[0-9]+$/, "", s); printf "%d\t%s\n", NR, s; pend = 0 }
                ' "$log")
                ;;
            fmt)
                while IFS="$(printf '\t')" read -r ln subj; do
                    [ -z "$ln" ] && continue
                    add_fail "$name" fmt "${subj#"$REPO"/}" "$ln"
                    found=1
                done < <(awk '/^Diff in / { s = $0; sub(/^Diff in /, "", s); sub(/ at line [0-9]+:$/, "", s); sub(/:[0-9]+:$/, "", s); if (!seen[s]++) printf "%d\t%s\n", NR, s }' "$log")
                ;;
            esc)
                while IFS="$(printf '\t')" read -r ln subj; do
                    [ -z "$ln" ] && continue
                    add_fail "$name" esc "$subj" "$ln"
                    found=1
                done < <(awk '
                    /^T-ESC REGRESSION: / { s = $0; sub(/^T-ESC REGRESSION: /, "", s); sub(/ is in .*/, "", s); printf "%d\t%s\n", NR, s }
                    /^T-ESC: .* is in neither list/ { s = $0; sub(/^T-ESC: /, "", s); sub(/ is in neither list.*/, "", s); printf "%d\t%s\n", NR, s }
                ' "$log")
                ;;
            bench)
                while IFS="$(printf '\t')" read -r ln subj; do
                    [ -z "$ln" ] && continue
                    add_fail "$name" bench "$subj" "$ln"
                    found=1
                done < <(awk '/ budget .* FAIL( PROVISIONAL.*)?$/ { s = substr($0, 1, 46); sub(/ +$/, "", s); printf "%d\t%s\n", NR, s }' "$log")
                ;;
            meta)
                while IFS="$(printf '\t')" read -r ln subj; do
                    [ -z "$ln" ] && continue
                    add_fail "$name" meta "$subj" "$ln"
                    found=1
                done < <(awk '/^ci-meta: FAIL / { printf "%d\t%s\n", NR, $4 }' "$log")
                ;;
        esac
        if [ "$name" = deny ]; then
            # Unverified against a real failure: the bracketed code and the first crate named after it.
            while IFS="$(printf '\t')" read -r ln subj; do
                [ -z "$ln" ] && continue
                add_fail "$name" deny "$subj" "$ln"
                found=1
            done < <(awk '
                /^error\[[a-z-]+\]: / { code = $0; sub(/^error\[/, "", code); sub(/\].*/, "", code); hdr = NR; want = 1; next }
                want && NR - hdr < 16 && match($0, /[a-z0-9_-]+ [0-9]+\.[0-9]+\.[0-9]+/) { c = substr($0, RSTART, RLENGTH); sub(/ /, "@", c); printf "%d\t%s:%s\n", hdr, code, c; want = 0 }
            ' "$log")
        fi
        # crash
        nxcrash=""
        if [ "$nx" = 1 ]; then nxcrash="$(awk "$NX_CRASH" "$log")"; fi
        if [ "$REASON" = crash ] && [ -n "$nxcrash" ]; then
            add_fail "$name" crash "signal=${nxcrash#*"$(printf '\t')"}" "${nxcrash%%"$(printf '\t')"*}"
            found=1
        elif [ "$REASON" = crash ]; then
            line="$(grep -nE "process didn't exit successfully.*\(signal: [0-9]+, SIG[A-Z]+" "$log" | head -1)"
            if [ -n "$line" ]; then
                n="${line%%:*}"
                first="$(sed -nE 's/.*\(signal: [0-9]+, (SIG[A-Z]+).*/\1/p' <<<"$line")"
            else
                n="$(grep -n '^ci: stage ended on signal ' "$log" | tail -1 | cut -d: -f1)"
                first="$(sed -nE 's/^ci: stage ended on signal [0-9]+ \((SIG[A-Z0-9]+)\).*/\1/p' <<<"$(sed -n "${n}p" "$log")")"
            fi
            add_fail "$name" crash "signal=$first" "$n"
            found=1
        fi
        if [ "$found" = 0 ] && [ "$REASON" != unexpected-skip ] && [ "$REASON" != no-tests ] && [ "$REASON" != provisional ] && [ "$REASON" != runner ]; then
            n="$(awk 'NF { l = NR } END { print l + 0 }' "$log")"
            add_fail "$name" exit "code=$rc" "$n"
        fi
    fi
}

run_stage() { # name index
    local name="$1" idx="$2" S log t_start t_end secs
    local line status reason keys
    S="$ROOT/$(printf '%02d' "$idx")"
    log="$RUN_DIR/$name.log"
    PROXY=""
    LEAKS=0
    t_start="$(now_s)"

    if declared_skip "$name"; then
        echo "ci: skipped (declared): ${CI_SKIP_REASON:-no reason given}" >"$log"
        STATUS=SKIP
        REASON=declared
        KEYS=""
    elif stage_needs_gui "$name" && { gui_probe; [ "$GUI_OK" != 1 ]; }; then
        echo "ci: skipped: no window-server session (launchctl managername=${GUI_NAME:-none}, need Aqua)" >"$log"
        STATUS=SKIP
        REASON=gui
        KEYS=""
    elif [ "$name" = e2e-hotkey ] && [ "${CI_VISIBLE:-}" != 1 ]; then
        echo "ci: skipped: e2e-hotkey shows a real panel for about 2 s; set CI_VISIBLE=1 to run it" >"$log"
        STATUS=SKIP
        REASON=visible
        KEYS=""
    else
        execute "$name" "$S" "$log"
        leak_check "$S" "$log"
        judge "$name" "$log" "$STAGE_RC"
        if [ "$LEAKS" -gt 0 ]; then
            [ "$STATUS" = PASS ] && { STATUS=FAIL; REASON=leak; }
            local e ln
            for e in "${LEAK_NAMES[@]}"; do
                ln="$(grep -n "^ci: leak $e\$" "$log" | head -1 | cut -d: -f1)"
                add_fail "$name" leak "$e" "$ln"
            done
        fi
        rm -rf "$S"
    fi

    # CI_STRICT: a SKIP is a FAIL (reason kept).
    if [ "$STATUS" = SKIP ] && [ "${CI_STRICT:-}" = 1 ]; then
        STATUS=FAIL
        add_fail "$name" skip "$REASON" 1
    fi

    t_end="$(now_s)"
    secs=$((t_end - t_start))
    line="stage $name $STATUS t=${secs}s"
    [ -n "$REASON" ] && line="$line reason=$REASON"
    [ -n "$KEYS" ] && line="$line $KEYS"
    [ -n "$PROXY" ] && line="$line proxy=$PROXY"
    [ "$LEAKS" -gt 0 ] && line="$line leaks=$LEAKS"
    STAGE_LINES+=("$line")
    case "$STATUS" in
        PASS) N_PASS=$((N_PASS + 1)) ;;
        FAIL) N_FAIL=$((N_FAIL + 1)) ;;
        SKIP) N_SKIP=$((N_SKIP + 1)) ;;
    esac
}

# Keeps the newest 5 run directories (4.3); never follows symlinks, never touches anything else.
retention() {
    local d base keep=5 n=0 names
    names="$(ls -1 "$CI_OUT" 2>/dev/null | grep -E '^[0-9]{8}T[0-9]{6}Z-[0-9]+$' | sort -r)"
    for base in $names; do
        d="$CI_OUT/$base"
        [ -d "$d" ] && [ ! -L "$d" ] || continue
        n=$((n + 1))
        if [ "$n" -gt "$keep" ]; then rm -rf "$d"; fi
    done
}

# ---------------------------------------------------------------------------------------------
# Main
# ---------------------------------------------------------------------------------------------

finish() { # result exitcode
    write_last "$1"
    retention
    exit "$2"
}

# Repository root check.
if [ "$(pwd -P)" != "$REPO" ] || [ ! -f "$REPO/justfile" ]; then
    echo "ci: run from the repository root ($REPO)" >&2
    exit 2
fi

take_lock || exit 2

# Validate the profile and the stage names (driver error: exit 2, ERROR line).
PROFILE_STAGES="$(profile_stages "$PROFILE")" || {
    echo "ci: unknown profile '$PROFILE' (full, fast)" >&2
    write_last ERROR "reason=usage"
    exit 2
}
SELECTED=""
if [ ${#REQUESTED[@]} -gt 0 ]; then
    for s in "${REQUESTED[@]}"; do
        case " $PROFILE_STAGES " in
            *" $s "*) ;;
            *)
                echo "ci: unknown stage '$s' for profile $PROFILE (one of: $PROFILE_STAGES)" >&2
                write_last ERROR "reason=usage"
                exit 2
                ;;
        esac
    done
    for s in $PROFILE_STAGES; do
        for r in "${REQUESTED[@]}"; do
            [ "$s" = "$r" ] && SELECTED="$SELECTED $s"
        done
    done
else
    SELECTED="$PROFILE_STAGES"
fi

mkdir -p "$RUN_DIR" || {
    echo "ci: cannot create the run directory $RUN_DIR" >&2
    write_last ERROR "reason=rundir"
    exit 2
}
RUN_DIR_MADE=1
FAIL_FILE="$RUN_DIR/.fails"
: >"$FAIL_FILE"
ROOT="$(mktemp -d /tmp/ikci.XXXXXX)" || { echo "ci: mktemp failed" >&2; write_last ERROR "reason=mktemp"; exit 2; }
chmod 700 "$ROOT"

idx=0
for s in $SELECTED; do
    idx=$((idx + 1))
    if [ "$INTERRUPTED" = 1 ]; then break; fi
    run_stage "$s" "$idx"
done

if [ "$INTERRUPTED" = 1 ]; then
    finish ABORTED 130
fi
if [ "$N_FAIL" -gt 0 ]; then
    finish FAIL 1
fi
finish PASS 0
