#!/bin/bash
# `just check-release` guard (docs/specs/lottie.md FR-LOT-2, D232): the pre-release gate for the
# asset credits. One `release-guard: FAIL <kind> <subject>` line per finding; exit 1 when any.
#   scripts/release-guard.sh [ROOT]     ROOT defaults to the repository root (tests use fixtures)
#
# - a `TODO(owner)` placeholder in assets/ASSETS.md or NOTICE;
# - a shipped asset assets/lottie/<name>.json without a credit line "(shipped as
#   assets/lottie/<name>.json)" in NOTICE (a bare mention does not count);
# - any tracked file under assets/lottie-src/ (the owner's downloads are never committed);
# - ROOT is not a git work tree, or git is missing (the tracked-file check cannot run: fail closed).

set -u

ROOT="${1:-$(cd "$(dirname "$0")/.." && pwd -P)}"
fails=0

finding() { # kind subject
    echo "release-guard: FAIL $1 $2"
    fails=$((fails + 1))
}

for f in assets/ASSETS.md NOTICE; do
    if [ ! -f "$ROOT/$f" ]; then
        finding missing "$f"
    elif grep -q 'TODO(owner)' "$ROOT/$f"; then
        finding placeholder "$f"
    fi
done

if [ -d "$ROOT/assets/lottie" ]; then
    for a in "$ROOT"/assets/lottie/*.json; do
        [ -f "$a" ] || continue
        name="assets/lottie/$(basename "$a")"
        grep -qF "(shipped as $name)" "$ROOT/NOTICE" 2>/dev/null || finding notice "$name"
    done
fi

if ! git -C "$ROOT" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    finding git "$ROOT is not a git work tree or git is missing"
elif [ -n "$(git -C "$ROOT" ls-files -- assets/lottie-src 2>/dev/null)" ]; then
    finding tracked "assets/lottie-src"
fi

if [ "$fails" -ne 0 ]; then
    exit 1
fi
echo "release-guard: ok"
