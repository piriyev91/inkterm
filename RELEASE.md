# Releasing Inkterm

Owner steps for a release (SPEC 11 M6; D107, D116, D117). Nothing is published without these
steps: the release workflow only creates a draft. The workflows and the cask have not been run
yet. Placeholders: `<GITHUB_USER>`, `<REPO>`, `<TAP>`, `<AUTHOR_NAME>`.

## Before the first run

1. Resolve every placeholder `uses:` SHA in `.github/workflows/ci.yml` and `release.yml`
   (`<SHA_ACTIONS_CHECKOUT>`, `<SHA_ACTIONS_CACHE>`, `<SHA_DTOLNAY_RUST_TOOLCHAIN>`, `<SHA_ACTIONS_UPLOAD_ARTIFACT>`,
   `<SHA_ACTIONS_DOWNLOAD_ARTIFACT>`) to the full 40-character commit of the tag named in its
   comment: `git ls-remote https://github.com/<owner>/<action> refs/tags/<tag>`.
2. Replace the identity placeholders in the repository and the tap (D101).
3. Push to a private repository first and check that `ci.yml` is green (all three jobs).

## Release

1. Set the version in `Cargo.toml` (`[workspace.package]`), update `CHANGELOG.md`, run
   `just check` and `just fuzz-gate` locally, and commit.
2. Tag and push: `git tag v<version>` and `git push origin v<version>`. The tag must equal
   `v` plus the manifest version, or the workflow stops.
   (Alternative: Actions > release > Run workflow, choosing the tag in "Use workflow from".
   The workflow builds only from a tag: a run on a branch fails at once. There is no tag input.)
3. The `release` workflow runs `just dist` and creates a **draft** release `Inkterm <version>`
   holding `Inkterm-<version>.dmg` and `Inkterm-<version>.dmg.sha256`.
4. Review the draft: download the DMG, check `shasum -a 256 -c Inkterm-<version>.dmg.sha256`,
   `lipo -archs` (arm64 and x86_64) of both `Contents/MacOS/inkterm` and
   `Contents/MacOS/inkterm-mux` (the session server; signed first, identifier
   `dev.inkterm.Inkterm.mux`), `codesign --verify --deep --strict`, mount it and start the
   app (Gatekeeper steps in `README.md`), edit the notes. An update replaces the bundle with
   `ditto` or an `mv` swap, never `cp` over the binary (D-SS-71): a running server survives
   either way, but `cp` makes every new launch of the path die with SIGKILL.
5. Publish the draft in the GitHub UI (or `gh release edit v<version> --draft=false`).
6. Update the tap `<GITHUB_USER>/<TAP>`: copy `packaging/homebrew/inkterm.rb` to
   `Casks/inkterm.rb`, set `version`, replace `<GITHUB_USER>` and `<REPO>`, put the DMG's
   SHA-256 into `sha256`, then `brew audit --cask --strict <GITHUB_USER>/<TAP>/inkterm`,
   `brew install --cask <GITHUB_USER>/<TAP>/inkterm`, commit and push the tap.
