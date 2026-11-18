#!/usr/bin/env bash
# Rewrite the author and committer identity of every commit on a fresh mirror clone
# (docs/DEVIATIONS.md D100, D101; SPEC section 11, M6 pre-publication audit item 3).
#
# The source repository is never modified: the script clones it with
# `git clone --mirror --no-local`, disables pushing from the mirror, rewrites the mirror
# with the built-in `git filter-branch --env-filter` (git-filter-repo is not an approved
# install, D102) and verifies the result. Author and committer dates keep their UTC
# instant with the offset set to +0000; trees, messages and the commit graph are kept.
# Annotated tags are refused (their tagger is not rewritten). Nothing is pushed.
#
# Usage:
#   scripts/rewrite-history.sh --source <repo-path> --mirror <new-mirror-path> \
#       --name "<AUTHOR_NAME>" --email "<AUTHOR_EMAIL>"
#
# Exit status: 0 when every check passes, 1 on a failed check, 2 on a usage or guard error.
# The old identity is never printed; the report gives counts only.

set -euo pipefail

usage() {
    sed -n '2,18p' "$0" | sed 's/^# \{0,1\}//'
    exit 2
}

die() {
    printf 'error: %s\n' "$1" >&2
    exit 2
}

fail_check() {
    printf 'CHECK FAILED: %s\n' "$1" >&2
    exit 1
}

source_path=""
mirror_path=""
new_name=""
new_email=""

while [ $# -gt 0 ]; do
    case "$1" in
        --source) source_path="${2-}"; shift 2 || usage ;;
        --mirror) mirror_path="${2-}"; shift 2 || usage ;;
        --name) new_name="${2-}"; shift 2 || usage ;;
        --email) new_email="${2-}"; shift 2 || usage ;;
        -h|--help) usage ;;
        *) die "unknown argument: $1" ;;
    esac
done

[ -n "$source_path" ] || die "--source is required"
[ -n "$mirror_path" ] || die "--mirror is required"
[ -n "$new_name" ] || die "--name is required"
[ -n "$new_email" ] || die "--email is required"

# Identity values: no angle brackets or control characters (they would corrupt commit
# headers), and no unfilled placeholder such as <AUTHOR_NAME>.
case "$new_name$new_email" in
    *'<'*|*'>'*) die "--name / --email contain '<' or '>' (unfilled placeholder?)" ;;
    *AUTHOR_NAME*|*AUTHOR_EMAIL*) die "--name / --email still contain a placeholder (AUTHOR_NAME / AUTHOR_EMAIL)" ;;
esac
if printf '%s%s' "$new_name" "$new_email" | LC_ALL=C grep -q '[[:cntrl:]]'; then
    die "--name / --email contain control characters"
fi
printf '%s' "$new_email" | grep -Eq '^[^@[:space:]]+@[^@[:space:]]+\.[^@[:space:]]+$' \
    || die "--email is not an e-mail address"

command -v git >/dev/null || die "git not found"

# --- Guards -------------------------------------------------------------------------------

[ -d "$source_path" ] || die "source path does not exist: $source_path"
source_abs="$(cd "$source_path" && pwd -P)"
source_git_dir="$(git -C "$source_abs" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)" \
    || die "source is not a git repository: $source_abs"
source_git_dir="$(cd "$source_git_dir" && pwd -P)"
source_top="$(git -C "$source_abs" rev-parse --show-toplevel 2>/dev/null || true)"
# The main working tree of the source (parent of a non-bare common git dir).
source_main_tree=""
if [ "$(git --git-dir="$source_git_dir" rev-parse --is-bare-repository)" = "false" ]; then
    source_main_tree="$(dirname "$source_git_dir")"
fi

[ ! -e "$mirror_path" ] || die "mirror path already exists (a fresh mirror is required): $mirror_path"
mirror_parent="$(dirname "$mirror_path")"
[ -d "$mirror_parent" ] || die "parent directory of --mirror does not exist: $mirror_parent"
mirror_abs="$(cd "$mirror_parent" && pwd -P)/$(basename "$mirror_path")"

inside() { # $1 path, $2 root: true when $1 equals or is below $2
    [ -n "$2" ] || return 1
    case "$1/" in "$2"/*) return 0 ;; esac
    return 1
}
for root in "$source_abs" "$source_git_dir" "$source_top" "$source_main_tree"; do
    if inside "$mirror_abs" "$root"; then
        die "refusing: the mirror path lies inside the source repository ($root)"
    fi
done

# --- Fresh mirror -------------------------------------------------------------------------

echo "== cloning a fresh mirror"
git clone --quiet --mirror --no-local "$source_git_dir" "$mirror_abs"
m() { git --git-dir="$mirror_abs" "$@"; }

[ "$(m rev-parse --is-bare-repository)" = "true" ] || die "refusing: target is not a bare repository"
[ "$(m config --bool remote.origin.mirror || true)" = "true" ] || die "refusing: target is not a mirror clone"
mirror_git_dir="$(cd "$(m rev-parse --absolute-git-dir)" && pwd -P)"
[ "$mirror_git_dir" != "$source_git_dir" ] || die "refusing: target is the original repository"

# A mirror pushes every ref back with a plain `git push`; point the push URL nowhere so the
# rewritten history can never reach the source by accident.
m remote set-url --push origin "disabled://push-disabled-by-rewrite-history"

# Annotated tags carry a tagger identity that --env-filter does not rewrite: refuse them.
tag_objects="$(m for-each-ref --format='%(objecttype)' refs/tags | grep -c '^tag$' || true)"
[ "$tag_objects" -eq 0 ] || die "refusing: $tag_objects annotated tag(s) present (tagger identity is not rewritten)"

# --- Baseline -----------------------------------------------------------------------------

snapshot() { # $1 output prefix; every ref except the refs/original backup
    m for-each-ref --format='%(refname)' | { grep -v '^refs/original/' || true; } | sort > "$1.refs"
    m rev-list --count --exclude='refs/original/*' --all > "$1.count"
    : > "$1.trees"; : > "$1.meta"; : > "$1.tz"
    while read -r ref; do
        printf '## %s\n' "$ref" >> "$1.trees"
        m log --topo-order --format='%T' "$ref" >> "$1.trees"
        printf '## %s\n' "$ref" >> "$1.meta"
        # Author and committer instants (epoch seconds) and the parent count per commit.
        m log --topo-order --format='%at %ct|%P' "$ref" \
            | awk -F'|' '{ n = split($2, p, " "); print $1, n }' >> "$1.meta"
        # A hash of every full message.
        m log --topo-order --format='%B%x00' "$ref" | git hash-object --stdin >> "$1.meta"
        # Author and committer time-zone offsets.
        m log --topo-order --format='%ad %cd' --date=format:%z "$ref" >> "$1.tz"
    done < "$1.refs"
    m log --exclude='refs/original/*' --all --format='%an%n%ae%n%cn%n%ce' | sort -u > "$1.idents"
}

work="$(mktemp -d "${TMPDIR:-/tmp}/rewrite-history.XXXXXX")"
trap 'rm -rf "$work"' EXIT
snapshot "$work/before"
old_count="$(cat "$work/before.count")"
[ "$old_count" -gt 0 ] || fail_check "the source has no commits"
echo "== before: $old_count commits, $(wc -l < "$work/before.refs" | tr -d ' ') refs, $(wc -l < "$work/before.idents" | tr -d ' ') distinct identity values"

# --- Rewrite ------------------------------------------------------------------------------

echo "== rewriting identity and date offsets (git filter-branch --env-filter)"
export REWRITE_NEW_NAME="$new_name" REWRITE_NEW_EMAIL="$new_email"
# The four identity variables are replaced. filter-branch exports each original date as
# "@<epoch> <offset>"; keeping the epoch and setting the offset to +0000 keeps the same UTC
# instant (D100, owner decision 2026-11-18). Trees and messages are never touched.
FILTER_BRANCH_SQUELCH_WARNING=1 m filter-branch --force \
    --env-filter '
        GIT_AUTHOR_NAME="$REWRITE_NEW_NAME"
        GIT_AUTHOR_EMAIL="$REWRITE_NEW_EMAIL"
        GIT_COMMITTER_NAME="$REWRITE_NEW_NAME"
        GIT_COMMITTER_EMAIL="$REWRITE_NEW_EMAIL"
        GIT_AUTHOR_DATE="${GIT_AUTHOR_DATE% *} +0000"
        GIT_COMMITTER_DATE="${GIT_COMMITTER_DATE% *} +0000"
        export GIT_AUTHOR_NAME GIT_AUTHOR_EMAIL GIT_COMMITTER_NAME GIT_COMMITTER_EMAIL
        export GIT_AUTHOR_DATE GIT_COMMITTER_DATE
    ' \
    --tag-name-filter cat -- --all > "$work/filter-branch.log" 2>&1 \
    || { cat "$work/filter-branch.log" >&2; fail_check "git filter-branch failed"; }

# Drop the refs/original backup and every unreachable old object from the mirror, so the
# old identity is not left in the mirror's object store.
m for-each-ref --format='%(refname)' refs/original | while read -r ref; do m update-ref -d "$ref"; done
m reflog expire --expire=now --all
m gc --quiet --prune=now

# --- Verify -------------------------------------------------------------------------------

snapshot "$work/after"
new_count="$(cat "$work/after.count")"
echo "== verification"

printf 'commit count:        before %s, after %s\n' "$old_count" "$new_count"
[ "$old_count" = "$new_count" ] || fail_check "commit count changed"

cmp -s "$work/before.refs" "$work/after.refs" || fail_check "branch / tag set changed"

tree_lines="$(grep -vc '^## ' "$work/after.trees" || true)"
[ "$tree_lines" -gt 0 ] || fail_check "no tree hashes collected"
if cmp -s "$work/before.trees" "$work/after.trees"; then
    printf 'tree hashes:         %s per-ref entries, all identical\n' "$tree_lines"
else
    fail_check "tree hashes differ (git log --format=%T per ref)"
fi
printf 'epochs, parents, messages: '
cmp -s "$work/before.meta" "$work/after.meta" || fail_check "author / committer epoch, parent count or message changed"
echo "identical ($(grep -c '^[0-9]* [0-9]* [0-9]*$' "$work/after.meta") per-ref commit entries)"
tz_total="$(wc -w < "$work/after.tz" | tr -d ' ')"
tz_other="$(tr ' ' '\n' < "$work/after.tz" | grep -cvx -- '+0000' || true)"
printf 'date offsets:        %s author/committer offsets, %s not +0000\n' "$tz_total" "$tz_other"
[ "$tz_total" -gt 0 ] && [ "$tz_other" -eq 0 ] || fail_check "a date offset is not +0000"

old_hits=0
while IFS= read -r value; do
    [ -n "$value" ] || continue
    [ "$value" = "$new_name" ] && continue
    [ "$value" = "$new_email" ] && continue
    hits="$(m log --exclude='refs/original/*' --all --format='%an %ae %cn %ce' | grep -cF -- "$value" || true)"
    old_hits=$((old_hits + hits))
done < "$work/before.idents"
printf 'old identity hits:   %s (git log --all --format=%%an %%ae %%cn %%ce)\n' "$old_hits"
[ "$old_hits" -eq 0 ] || fail_check "old identity still present"

other="$(m log --exclude='refs/original/*' --all --format='%an|%ae|%cn|%ce' | grep -vcxF -- "$new_name|$new_email|$new_name|$new_email" || true)"
printf 'commits not fully on the new identity: %s\n' "$other"
[ "$other" -eq 0 ] || fail_check "some commits do not carry the new identity"

left="$(m for-each-ref refs/original | wc -l | tr -d ' ')"
[ "$left" -eq 0 ] || fail_check "refs/original backup still present"

echo "== all checks passed"
cat <<EOF

Next steps (nothing has been pushed; the source repository is unchanged):
  1. Inspect the mirror:   git --git-dir="$mirror_abs" log --all --format='%h %an <%ae> %ad %s'
  2. Run the repository hygiene scan (docs/SECURITY-AUDIT.md, "Repository hygiene") on it.
  3. Only with the owner's explicit approval: add the NEW public remote and push from the
     mirror, for example
       git --git-dir="$mirror_abs" remote add public <public-remote-url>
       git --git-dir="$mirror_abs" push public --mirror
     Never push the rewritten history back to the source repository.
  4. Delete the mirror when it is no longer needed:  rm -rf "$mirror_abs"
EOF
