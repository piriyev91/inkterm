# Releasing Inkterm

Status: 2026-12-09. The ruleset, CodeQL and the dependency review need a **public repository**
(or GitHub Pro, for the ruleset only). Until the repository is public the workflows still run,
but GitHub refuses to enforce the settings and CodeQL/dependency-review stop at the upload step.

## The flow

1. A branch and a pull request whose title is a Conventional Commit (`feat:`, `fix:`, `docs:`,
   `chore:`, `refactor:`, `perf:`, `test:`, `build:`, `ci:`, `revert:`).
2. Every required check is green: `gate`, `pr-title`, `lint`, `codeql`, `dependency-review`.
3. Squash merge. The release workflow starts on `main`.
4. `release-plz` opens or updates the release PR: version bump, `CHANGELOG.md`, title
   `chore(release): v<version>`. Only `inkterm-app` is released (`.release-plz.toml`): the other
   crates ship inside the same binary, and its changelog pulls their commits in.
5. Squash merge the release PR. The workflow tags `v<version>` and creates the GitHub Release
   whose body is the changelog release-plz wrote.
6. The `dist` job builds the universal ad-hoc signed DMG (`just dist`, profile `dist`, no
   secrets) and attaches `Inkterm-<version>.dmg` and `Inkterm-<version>.dmg.sha256`. A push that
   released nothing skips the job: release-plz lists every workspace crate, and the app's entry
   is the only one that means a real release.

## The password helper

`inkterm-askpass` owns the saved passwords of hosts and gateways, and macOS ties them to its exact bytes
(`docs/specs/hosts.md`, FR-HOST-8). So it is not built with each release: one published file is used by
all of them (D457). It is the asset of a release of its own, `askpass-<version>`, and `justfile` pins its
SHA-256; `just askpass-fetch` downloads and checks it, and `just dist` stops when the file is not the pinned one.

A new helper is needed only when `crates/inkterm-askpass` has to change. Everybody must then enter the saved
passwords again, so say it in the release notes.

1. Raise the version in `crates/inkterm-askpass/Cargo.toml`, run `just askpass-test`, then `just askpass-build`.
2. Try that very file (`target/askpass-pkg/inkterm-askpass`) in a test build with a real login.
3. Put its version, its SHA-256 and `just _askpass-source` into `justfile` and merge.
4. Publish the file, **before** the release PR is merged:
   `gh release create askpass-<version> target/askpass-pkg/inkterm-askpass --target <commit> --latest=false`

`--latest=false` matters: Sparkle reads `releases/latest`, and the helper's release has no `appcast.xml`. The
tag has no `v`, so release-plz does not take it for a version of the app. `.release-plz.toml` names it for the
crate: release-plz looks for every crate in its last tag and stops when a new one is not there, so another new crate needs
an entry as well.

## The ruleset

```
scripts/github/apply-ruleset.sh      # create or update the ruleset, safe to re-run
scripts/github/apply-ruleset.sh -n   # dry run: print the payload
```

The payload is `.github/rulesets/main.json`: a pull request is required, conversations must be
resolved, the branch must be up to date with `main`, squash merge only, linear history, no
deletion, no force push, no bypass actors. Also set squash-only merges and delete-branch-on-merge
in the repository settings.

The script also applies the separate `tags` ruleset (`.github/rulesets/tags.json`): `v*` tags are
never deleted or moved. The `main` ruleset has no bypass actors, admins included: the release PR
is opened by `release-plz` with the `RELEASE_PLZ_TOKEN` secret, so its checks run like any other
PR and it merges through the same gate.

## Approvals

Approvals are **not** required (0). GitHub cannot accept a self-approval, and this repository has
one developer: a required approval would block every PR including the release PR. The merge is
still restricted to the owner because he holds the only write access; nobody else can merge.
`.github/CODEOWNERS` is `* @piriyev91` so any future collaborator's change lands in his review.

Required checks, by name: `gate`, `test`, `security`, `pr-title`, `lint`, `codeql`,
`dependency-review`. The names are the job ids in `.github/workflows/ci.yml` and `pr.yml`;
renaming a job means updating `.github/rulesets/main.json` and this list in the same change.
`gate` runs fmt and clippy (for the macOS target, on a Linux runner), `test` the deterministic
unit suites on macOS (the `*_pty_real` tests drive real shells and are wall-clock bound, so they
stay in the local heavy block), and `security` runs `cargo deny` and `cargo audit` on a Linux
runner. The three run at the same time. `test` is skipped on the release PR, and a skipped job
counts as passed; so are `security`, `lint`, `codeql` and `dependency-review` (D459): it changes only the version and the
changelog. `gate` stays, it finds a wrong `Cargo.lock` before there is a tag; on `main` the workflow runs only when the dependencies change (D409).

## The token

`GITHUB_TOKEN` is created by Actions for every run and expires with it. `release.yml` asks for
`contents: write` and `pull-requests: write` on the `release-plz` job only.

A pull request opened with `GITHUB_TOKEN` does not start `pull_request` workflows, so the release
PR would have no checks and could not merge under the ruleset. The fine-grained personal access
token (repository `inkterm`, `Contents: read and write`, `Pull requests: read and write`) is
stored as the Actions secret `RELEASE_PLZ_TOKEN`; `release.yml` uses it for release-plz and falls
back to `GITHUB_TOKEN` when it is absent (the release PR then has no checks and only the owner can
merge it with the ruleset bypass, which no longer exists). Rotate it at least once a year — the
current one expires 2027-03-09.

## Failure handling

- A red `gate` on `main`: the merge is already done; open a `fix:` PR at once, `main` is not
  releasable until it is green.
- A failed `dist` after a release: re-run the failed job from the Actions tab; it builds the same
  tag and re-attaches the files.
- A wrong version: delete the tag and the release in GitHub, revert the release commit, let
  release-plz compute the next version.
