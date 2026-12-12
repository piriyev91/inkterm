# Releasing Inkterm

The release flow lives in `docs/RELEASING.md`: the push to `main`, the release PR that
release-plz opens (version bump and `CHANGELOG.md`), the `v<version>` tag it creates on merge,
and the `dist` job that builds the universal ad-hoc signed DMG and attaches it with its SHA-256.

The Homebrew cask template is `packaging/homebrew/inkterm.rb`: copy it into the tap's
`Casks/inkterm.rb` and fill in `<GITHUB_USER>`, `<REPO>`, `<VERSION>` and the SHA-256 printed by
the release's `Inkterm-<version>.dmg.sha256`.
