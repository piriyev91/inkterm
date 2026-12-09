#!/usr/bin/env bash
# usage: target/r2-list.sh <outdir> <bin|lib>   (docs/specs/refactor-step2.md 7.1; scratch)
# Writes list-<name>.txt / ign-<name>.txt for the builds default, e2e and soak: one line
# "<package> <test>" per test of every test executable, sorted. <bin|lib>: the target that holds
# the app's unit tests in the soak build (bin at BASE, lib in the tree).
set -uo pipefail
cd "$(dirname "$0")/.." || exit 2
out="${1:-}"; sel="${2:-}"
case "$sel" in
    bin) soak_sel="--bin inkterm" ;;
    lib) soak_sel="--lib" ;;
    *) echo "usage: target/r2-list.sh <outdir> <bin|lib>"; exit 2 ;;
esac
[ -n "$out" ] || { echo "usage: target/r2-list.sh <outdir> <bin|lib>"; exit 2; }
if ls "$out"/list-*.txt "$out"/ign-*.txt >/dev/null 2>&1; then echo "r2-list: STOP listings exist in $out"; exit 3; fi
mkdir -p "$out"
rc=0
run() { # NAME CARGO-SELECTION...
    local name="$1"; shift
    local json
    json="$(cargo test "$@" --no-run --locked --offline --message-format=json 2>/dev/null)" || { echo "r2-list: build failed $name"; return 1; }
    : > "$out/list-$name.txt"; : > "$out/ign-$name.txt"
    printf '%s\n' "$json" | python3 -I -c '
import sys, json
for l in sys.stdin:
    try: m = json.loads(l)
    except Exception: continue
    if m.get("reason") == "compiler-artifact" and m.get("profile", {}).get("test") and m.get("executable"):
        pid = m["package_id"]
        base, _, frag = pid.partition("#")
        pkg = frag.split("@")[0] if frag and not frag[0].isdigit() else base.rstrip("/").split("/")[-1]
        print(m["executable"] + "\t" + pkg)
' | while IFS=$'\t' read -r exe pkg; do
        "$exe" --list --format terse 2>/dev/null | grep ': test$' | sed 's/: test$//' | sed "s|^|$pkg |" >> "$out/list-$name.txt"
        "$exe" --list --format terse --ignored 2>/dev/null | grep ': test$' | sed 's/: test$//' | sed "s|^|$pkg |" >> "$out/ign-$name.txt"
    done
    sort -o "$out/list-$name.txt" "$out/list-$name.txt"; sort -o "$out/ign-$name.txt" "$out/ign-$name.txt"
    echo "$name tests=$(wc -l < "$out/list-$name.txt" | tr -d ' ') ignored=$(wc -l < "$out/ign-$name.txt" | tr -d ' ')"
}
run default --workspace || rc=1
run e2e -p inkterm-app --features e2e-hooks || rc=1
# shellcheck disable=SC2086
run soak -p inkterm-app --features soak $soak_sel || rc=1
exit "$rc"
