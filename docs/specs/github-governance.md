# GitHub governance and release pipeline - plan

Status: proposal, 2026-12-09. Nothing here is applied yet. The repository is PRIVATE on a free
plan, so GitHub refuses rulesets and branch protection today
(`gh api repos/.../rulesets` -> 403 "Upgrade to GitHub Pro or make this repository public").

## The blocker first

| Option | Cost | What it unlocks |
|---|---|---|
| Make the repository public (the M6 plan already intends publication) | 0 | rulesets, required checks, free standard runners (macOS builds included for public repos), secret scanning + push protection |
| GitHub Pro, keep it private | about 4 USD/month | rulesets on a private repo; Actions minutes still metered (macOS x10) |

Recommendation: public, after the M6 pre-publication security audit (history rewrite, no
personal paths, licences). Until then the settings below cannot be enforced by GitHub; only the
workflows would run.

## Phase 1 - protect `main`

Applied with `gh api` (ruleset JSON kept in `.github/rulesets/main.json`, so it is reviewable):

- Require a pull request before merging; no direct pushes, admins included.
- Required approvals: 1, from a code owner; dismiss stale approvals on new commits; require
  approval of the most recent reviewable push. Only the owner has write access, so the
  approval is his.
- Require review from Code Owners (`.github/CODEOWNERS`: `* @piriyev91`).
- Required status checks (strict, branch must be up to date): `fmt`, `clippy`, `test`,
  `deny`, `audit`, `pr-title`, `actionlint`, `codeql`.
- Require conversation resolution; block force pushes and deletions; allow squash merges only
  (linear history); require the PR title to be a Conventional Commit.
- Tag protection: `v*` tags created only by the release workflow.
- Client-side guard: `scripts/git/pre-push` refuses a push to `main`; `just setup-hooks`
  installs it. (A local hook is convenience, the server rule is the gate.)

## Phase 2 - workflows

1. `ci.yml` (every push, every PR): quick gate on `macos-14`, `RUSTUP_TOOLCHAIN=1.98.1`,
   cargo cache, concurrency cancel: `cargo fmt --check`, `clippy --workspace --all-targets
   -D warnings`, `cargo test --workspace` (GUI, pixel goldens and audio stages skipped),
   `cargo deny check`, `cargo audit`. Target: under 15 minutes warm.
2. `pr.yml` (PR only): the extra required checks - `pr-title` (Conventional Commit via
   conventional-commits action), `typos`, `shellcheck` on `scripts/`, `actionlint` and
   `zizmor` (workflow security: unpinned actions, `pull_request_target`, excessive
   permissions), `dependency-review` (public repos), CodeQL (`actions` always; Rust when the
   CodeQL Rust pack is enabled for the repo), `cargo-deny` advisories (already), secret scan
   (GitHub push protection).
3. `release.yml` (push to `main`): `release-plz` opens or updates a "chore(release)" PR with
   the version bump and `CHANGELOG.md`; when that PR is merged the same workflow tags
   `v<version>` and creates the GitHub Release with the changelog as its notes. One workflow
   chain, so no PAT is needed for tag-triggered builds.
4. `dist.yml` (called by `release.yml` after the tag): universal build via `just dist`
   (arm64 + x86_64, ad-hoc signed DMG, SHA-256), uploads `Inkterm-<version>.dmg` and
   `sha256` to the release, publishes it (not a draft). Runs on `macos-14`; the release job
   is not in the PR path.

Optional: `nightly.yml` weekly runs the heavy block (`just ci full` without bench stages) and
the soak tests, so a slow regression is caught without a human.

## Phase 3 - repository settings

- Actions: default token read-only; workflows declare their own minimal `permissions`.
- Every `uses:` pinned to a full commit SHA (the current workflows carry placeholders; they
  must be resolved from `git ls-remote` before the first run).
- Dependabot for `cargo` and `github-actions` (weekly, grouped); alerts on.
- Merge settings: squash only, delete branch on merge, auto-merge allowed (so the release PR
  can merge itself once green).
- Environment `release` with a required reviewer (the owner) for the publish job.
- CODEOWNERS and `SECURITY.md` (how to report).

## Phase 4 - verify, in this order

1. Activate the workflows on a scratch branch; open a PR and confirm every required check
   blocks the merge until green, and that a direct `git push origin main` is rejected.
2. Merge a `feat:` PR: the release PR appears with the next version and the changelog entry;
   merge it; the tag, the DMG and the release with notes appear; the DMG starts and shows its
   version.
3. Try a `fix:` PR from a stale branch: the strict "up to date" rule requires a rebase.
4. Record timings and the macOS minutes used; adjust timeouts and caches.

## Risks

- Publication exposes history; the security audit must pass first (no personal paths, no
  third-party assets, licences complete).
- macOS runner minutes are the main cost; the caching and the "quick gate" keep the PR path
  short, the heavy block stays nightly.
- release-plz needs `contents: write`; the token is scoped to that workflow only.
- An ad-hoc signed DMG keeps the Gatekeeper note in the README.
- A ruleset that requires a check name that never runs blocks every merge; the check names are
  fixed in one place (`docs/RELEASING.md` and the ruleset JSON) and both are reviewed together.

## Decisions needed from the owner

1. Repository visibility: public now (recommended) or GitHub Pro?
2. Release trigger: release-plz PR that auto-merges when green (recommended), or a version
   bump made by the release workflow directly on `main`?
3. Nightly heavy block: yes or no?
