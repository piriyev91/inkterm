#!/bin/bash
# `just ci-meta` (docs/specs/ci.md 2.3): static checks of the ci tooling itself. One
# `ci-meta: FAIL <kind> <subject>` line per finding; exit 1 when there is one.
#
# CI_META_ROOT (T-CI-14) points the justfile, workflow and source checks at fixture copies;
# the stage list, the exclusion list, the hooks and the temp-dir allow file are always the real ones.

set -u

REPO="$(cd "$(dirname "$0")/../.." && pwd -P)"
ROOT="${CI_META_ROOT:-$REPO}"
fails=0
placeholders=0

finding() { # kind subject
    echo "ci-meta: FAIL $1 $2"
    fails=$((fails + 1))
}

# 1. Recipe coverage: every e2e-* / bench* recipe is a `full` stage or on the exclusion list.
stages=" $("$REPO/scripts/ci/run.sh" --list full | tr '\n' ' ') "
excluded=" $("$REPO/scripts/ci/run.sh" --excluded | cut -d: -f1 | tr '\n' ' ') "
recipes="$(just --justfile "$ROOT/justfile" --working-directory "$ROOT" --summary 2>/dev/null)" || {
    finding justfile "just --summary failed for $ROOT/justfile"
    recipes=""
}
for r in $recipes; do
    case "$r" in
        e2e-* | bench*)
            case "$stages$excluded" in
                *" $r "*) ;;
                *) finding recipe "$r" ;;
            esac
            ;;
    esac
done

# 2. Workflow pins: `uses:` is <owner>/<repo>@<40 hex> or a <SHA_...> placeholder.
if [ -d "$ROOT/.github/workflows" ]; then
    for wf in "$ROOT"/.github/workflows/*.yml; do
        [ -f "$wf" ] || continue
        while IFS= read -r use; do
            ref="${use#*@}"
            case "$use" in
                ./*) continue ;;
            esac
            if printf '%s' "$use" | grep -Eq '^[A-Za-z0-9_.-]+/[A-Za-z0-9_./-]+@[0-9a-f]{40}$'; then
                continue
            elif printf '%s' "$ref" | grep -Eq '^<SHA_[A-Z0-9_]+>$'; then
                placeholders=$((placeholders + 1))
            else
                finding uses "$use"
            fi
        done < <(sed -nE 's/^[[:space:]-]*uses:[[:space:]]*"?([^"[:space:]#]+)"?.*/\1/p' "$wf")
    done
fi

# 3. Hooks: present and executable (index mode 100755 once tracked).
for h in pre-commit pre-push; do
    f="scripts/hooks/$h"
    if git -C "$REPO" ls-files --error-unmatch "$f" >/dev/null 2>&1; then
        mode="$(git -C "$REPO" ls-files -s "$f" | awk '{ print $1 }')"
        [ "$mode" = 100755 ] || finding hook "$f(mode=$mode)"
    elif [ -f "$REPO/$f" ]; then
        # Not committed yet: the working-tree mode must already be right.
        [ -x "$REPO/$f" ] || finding hook "$f(not-executable)"
    else
        finding hook "$f(missing)"
    fi
done

# 4. Temp dirs: a temp_dir() call in crates/ must be on the allow list.
allow="$REPO/scripts/ci/temp-dir-allow.txt"
while IFS=: read -r file _; do
    [ -z "$file" ] && continue
    rel="${file#"$ROOT"/}"
    if ! grep -q "^$rel:" "$allow" 2>/dev/null; then
        finding temp_dir "$rel"
    fi
done < <(grep -rnwE 'temp_dir\(\)' "$ROOT/crates" --include='*.rs' 2>/dev/null | awk -F: '!seen[$1]++')

echo "ci-meta: placeholders=$placeholders"
if [ "$fails" -gt 0 ]; then
    echo "ci-meta: $fails finding(s)"
    exit 1
fi
echo "ci-meta: ok"
