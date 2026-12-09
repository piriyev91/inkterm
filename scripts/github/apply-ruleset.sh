#!/usr/bin/env bash
# Apply .github/rulesets/main.json to the repository's default branch.
#
# Safe to re-run: the ruleset is looked up by name and updated in place, never duplicated.
# Needs the `gh` CLI, jq, an authenticated session and a public repository (or GitHub Pro):
# on a private repository of a free plan GitHub answers 403 "Upgrade to GitHub Pro or make this
# repository public".
#
# The ruleset protects refs/heads/main only:
#   - pull request required, conversations resolved, squash merges only, linear history
#     (no approvals: one developer, a self-approval is impossible in GitHub);
#   - required checks (strict, branch must be up to date): gate, pr-title, lint, codeql,
#     dependency-review;
#   - no deletion, no force push, no bypass actors (admins included).
#
# Tag protection is NOT part of this ruleset: a tag ruleset is a separate object
# (`target: tag`, `tag_name_pattern` for `v*`) and is left to the owner. Until it exists, only
# the convention in docs/RELEASING.md keeps `v*` tags to the release workflow.
#
# Usage: scripts/github/apply-ruleset.sh [-n]   (-n: dry run, show the payload only)
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
payload="$root/.github/rulesets/main.json"
tag_payload="$root/.github/rulesets/tags.json"
dry_run=0
[ "${1:-}" = "-n" ] && dry_run=1

for tool in gh jq; do
    command -v "$tool" >/dev/null || { echo "apply-ruleset: $tool is not installed" >&2; exit 1; }
done
[ -f "$payload" ] || { echo "apply-ruleset: $payload is missing" >&2; exit 1; }

repo="${GH_REPO:-$(gh repo view --json nameWithOwner --jq .nameWithOwner)}"
name="$(jq -r .name "$payload")"

if [ "$dry_run" = 1 ]; then
    echo "apply-ruleset: dry run, would send this payload to $repo:"
    jq . "$payload"
    exit 0
fi

ruleset_id="$(gh api "repos/$repo/rulesets" --paginate \
    --jq "[.[] | select(.name == \"$name\")][0].id // empty")"

if [ -n "$ruleset_id" ]; then
    gh api --method PUT "repos/$repo/rulesets/$ruleset_id" --input "$payload" >/dev/null
    echo "apply-ruleset: updated ruleset '$name' (id $ruleset_id) on $repo"
else
    gh api --method POST "repos/$repo/rulesets" --input "$payload" >/dev/null
    echo "apply-ruleset: created ruleset '$name' on $repo"
fi

# Tag protection: v* tags are never moved or deleted.
if [ -f "$tag_payload" ]; then
    tag_id="$(gh api "repos/$repo/rulesets" --paginate --jq '[.[] | select(.name == "tags")][0].id // empty')"
    if [ -n "$tag_id" ]; then
        gh api --method PUT "repos/$repo/rulesets/$tag_id" --input "$tag_payload" >/dev/null
        echo "apply-ruleset: updated tag ruleset 'tags' (id $tag_id)"
    else
        gh api --method POST "repos/$repo/rulesets" --input "$tag_payload" >/dev/null
        echo "apply-ruleset: created tag ruleset 'tags'"
    fi
fi

echo "apply-ruleset: rulesets on $repo now:"
gh api "repos/$repo/rulesets" --paginate --jq '.[] | "  \(.id)  \(.name)  \(.enforcement)"'
echo "apply-ruleset: required checks: gate, pr-title, lint, codeql, dependency-review (strict)."
echo "apply-ruleset: also set squash-only merges and delete-branch-on-merge in the repo settings."
