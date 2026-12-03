#!/usr/bin/env bash
# Runner of `just test-unit` (mode `unit`), refactor step 1
# (docs/specs/refactor-step1.md 6.3 and 17.4, D-R1-11, D-R1-26, D-R1-27, D-R1-34, D-R1-58).
# Unit selection is `--workspace --lib`: every crate has a library since refactor step 2 (D-R2-9).
#
# cargo-nextest 0.9.152 when `cargo nextest` works, else the cargo test lines of the old recipes.
# The first output line says which runner is in use (`test-runner: ...`); scripts/ci/run.sh copies
# it into the stage key `runner=`. A version other than the pin is never a silent fallback: nextest
# still runs and the line carries `runner=cargo-nextest-mismatch:<ver>`.
# Exit codes: 0 all passed, 1 a run or a count failed, 2 usage.
set -uo pipefail
rc=0
PIN=0.9.152
mode="${1:-}"
case "$mode" in
    unit) ;;
    *)
        echo "usage: scripts/test-run.sh unit" >&2
        exit 2
        ;;
esac
cd "$(dirname "$0")/.." || exit 1

# Number of `#[ignore]` tests of a selection (D-R1-27); on a failed `cargo nextest list` no
# `test-ignored:` line is printed (never `ignored=0`) and the script fails.
ignored_count() {
    local n
    n="$(cargo nextest list "$@" --locked --offline --run-ignored only --message-format oneline)" || {
        rc=1
        return
    }
    echo "test-ignored: $(printf '%s\n' "$n" | grep -c .)"
}

if ver="$(cargo nextest --version 2>/dev/null | head -1 | awk '{print $2}')" && [ -n "$ver" ]; then
    if [ "$ver" = "$PIN" ]; then
        echo "test-runner: nextest $ver runner=nextest"
    else
        echo "test-runner: nextest $ver runner=cargo-nextest-mismatch:$ver (pinned $PIN)"
    fi
    case "$mode" in
        unit)
            cargo nextest run --workspace --lib --locked --offline --profile ci --no-fail-fast || rc=1
            ignored_count --workspace --lib
            ;;
    esac
else
    echo "test-runner: cargo-test (cargo-nextest not found) runner=cargo-test"
    case "$mode" in
        unit)
            cargo test --workspace --locked --offline --lib --no-fail-fast -- --nocapture || rc=1
            ;;
    esac
fi
exit "$rc"
