# Contributing to Inkterm

Thank you for your interest. This file covers the development setup, the spec-first rule and
where tests live. By contributing you agree that your contribution is dual licensed under
`MIT OR Apache-2.0` (see `README.md`, "Licence").

## Development setup

Inkterm builds on macOS 14 or later only.

| Tool | Version | Used for |
|---|---|---|
| Rust (stable) | 1.98.1 for the full gate; 1.91 is the minimum supported version (`rust-version` in `Cargo.toml`) | build, tests, clippy |
| `just` | any recent | task runner (`justfile`) |
| `cargo-deny` | any recent | licence, ban and source checks |
| `rustup` toolchain `nightly-2026-11-15` + `cargo-fuzz` | pinned in the `justfile` (`fuzz_nightly`) | fuzzing only |
| `rustup` toolchain `1.98.1` with `aarch64-apple-darwin` and `x86_64-apple-darwin` | pinned in the `justfile` (`dist_toolchain`) | `just dist` (universal build) only |
| `cargo-audit` | optional | `just audit` (needs the network) |
| `vttest` | optional (`brew install vttest`) | `just vttest` |

There is no `rust-toolchain.toml`: the everyday build uses the stable `rustc` on your `PATH`.
The nightly toolchain is used for `cargo fuzz` only and never for the product build
(`docs/DEVIATIONS.md` D103).

First run (needs the network once):

```sh
just setup      # cargo fetch --locked, and the pinned esctest2 into tools/ (git-ignored)
just check      # the offline gate, must be green before every change is proposed
```

### Recipes

| Recipe | What it does |
|---|---|
| `just check` | `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` (pedantic), `cargo test --workspace`, T-ESC (`just esc`), `cargo deny check licenses bans sources`, and the single-pane feature guard. Offline. |
| `just run [ARGS]` | build and run the release binary from the tree |
| `just bundle` | `target/release/Inkterm.app`, ad-hoc signed |
| `just dist` | universal `Inkterm.app` and DMG in `target/dist-pkg/` |
| `just fuzz TARGET [SECS]` | fuzz one target (default 60 s): `pty_stream`, `kitty_graphics`, `sixel`, `iterm_osc1337`, `key_encoder`, `config_parser`, `mux_frames` |
| `just check-long` | every fuzz target for 2 minutes |
| `just fuzz-gate` | every fuzz target for 30 minutes (release gate) |
| `just vttest` | scripted vttest sections against snapshots (needs `vttest`) |
| `just e2e-hotkey` | hotkey window lifecycle with real windows (needs a GUI session) |
| `just audit` | `cargo audit` and `cargo deny check advisories` (needs the network) |

Fuzz seed corpora are checked in under `fuzz/corpus/<target>`; new inputs from a run go to
`target/fuzz-work/<target>`, reproducers to `fuzz/artifacts/<target>/` (git-ignored). The fuzz
crate is not a workspace member. Details: `fuzz/README.md` and `docs/TESTING.md`, section T-FUZZ.

`just test-unit` runs cargo-nextest 0.9.152 through `scripts/test-run.sh` and falls back to cargo
test when it is not installed (`brew install cargo-nextest`). Interactively, `cargo nextest run
-p <crate>` uses the `default` profile of `.config/nextest.toml` (stops at the first failure,
prints the output of failing tests only; add `--no-capture` to see all output).

## Continuous integration

The GitHub Actions workflows exist in `.github/workflows/` but have not been run yet: no
repository is published, so nothing has been tested on a hosted runner.

- `ci.yml` (push and pull request, read-only token, no secrets): `gate` runs the full gate on
  Rust 1.98.1 (format, clippy, tests, T-ESC, `cargo deny`, the single-pane guard and
  `fuzz-check` with the pinned nightly installed); `msrv` builds and tests on Rust 1.91;
  `x86_64-smoke` builds and tests natively on an Intel runner (D104). Pixel golden tests are
  skipped on hosted runners (D111, D135): CI sets `INKTERM_SKIP_PIXEL_GOLDENS=1` and runs the
  normal `just test`. A test that compares rendered pixels with a golden image, the CPU model
  or fixed colours starts with `if common::skip_pixel_goldens() { return; }`
  (`crates/inkterm-render/tests/it/common/mod.rs`); logic checks do not. `just` and `cargo-deny`
  are installed with `cargo install --locked --version` at the versions pinned in the
  workflow (`JUST_VERSION`, `CARGO_DENY_VERSION`).
- `release.yml` (tag `v*` or manual run): runs `just dist` and creates a **draft** release with
  the DMG and its SHA-256 file (D117). It never publishes. Steps for the owner: `RELEASE.md`.
- Every action is pinned to a full commit SHA; the SHAs in the files are placeholders until
  they are resolved (`RELEASE.md`, "Before the first run").

## Spec first

`SPEC.md` is the single source of truth for behaviour. Every behaviour is written into the spec
before code is written for it:

1. A gap, ambiguity or change of behaviour is not decided in code. Propose it first.
2. Each decision gets a numbered entry (`D<n>`) in `docs/DEVIATIONS.md` with the spec section,
   the decision, the reason and impact, and its status (accepted by the owner, or a builder
   decision that follows mainstream macOS terminals such as Terminal.app, iTerm2, Ghostty,
   WezTerm and Alacritty).
3. `SPEC.md` is amended in the same step and refers to that D-number.
4. Then the code and its tests follow the amended spec.

A change to a MUST requirement needs the owner's approval. New dependencies need a line in
`docs/STACK.md` with licence and reason, an exact version pin, and a licence on the
`deny.toml` allow-list (MIT, Apache-2.0, BSD, ISC, Zlib, MPL-2.0; OFL for fonts).

Other rules from `SPEC.md` section 13:

- Every bug fix comes with a regression test in the suite that would have caught it.
- No `unwrap` / `expect` on data from the PTY, the configuration or files; clippy pedantic
  warnings are reviewed, not blanket-allowed. `unsafe` only in the AppKit glue of
  `inkterm-app` or where a dependency requires it, each block with a `// SAFETY:` comment.
- No network access at runtime; build-time network only for `cargo fetch`, `just setup` and
  `just audit`.
- Everything in the repository is in English. Commit messages follow Conventional Commits.
- No third-party asset without a recorded compatible licence in `assets/ASSETS.md` and
  `NOTICE`.

## Workspace and test layout

```
crates/
  inkterm-term/     terminal core wrapper, pre-parser, images, shell marks (headless)
  inkterm-input/    key and mouse encoders (pure, headless)
  inkterm-config/   schema, defaults, validation, reload (headless)
  inkterm-audio/    sound bank and mixer
  inkterm-render/   glyph atlas, passes A and B, golden-image harness
  inkterm-app/      the app library `inkterm` and the thin `inkterm` binary: windows, tabs, splits, menus, IME, hotkey, session
assets/             fonts, sounds, shell integration, icon; provenance in assets/ASSETS.md
shaders/            WGSL shaders
tests/              workspace test data: golden images, esctest known-good / known-fail lists
fuzz/               cargo-fuzz targets and seed corpora (not a workspace member)
docs/               STACK.md, DEVIATIONS.md, TESTING.md, PERF.md, SECURITY-AUDIT.md
```

- **Unit tests** sit next to the code (`#[cfg(test)]` modules, and `src/tests/` in
  `inkterm-term`). The app's security tests are in `crates/inkterm-app/src/t_sec_app.rs`.
  The app's unit tests are in its library target: `cargo test -p inkterm-app --lib <filter>`.
- **Integration tests** are in `crates/<crate>/tests/it/`, one test target `it` per
  crate whose `main.rs` lists the modules (refactor step 1): `t_ref.rs`, `t_sec.rs`, `t_img.rs`, `t_sh.rs`, `vttest.rs` (term);
  `t_key*.rs`, `t_mouse.rs` (input); `t_cfg.rs` (config); `t_gold.rs`, `t_contrast.rs`,
  `t_multipane.rs` and others (render); `hotkey_lifecycle.rs` (app, ignored by default). Run one
  file with `cargo test -p <crate> --test it <file>::`. A new file needs a `mod <file>;` line in
  `main.rs` and a stem no other crate uses (`arch_rules` R-T4).
- **Snapshots**: `insta` snapshots next to the tests that own them. After an intended change,
  run the test with `INSTA_UPDATE=always` and review the diff.
- **Golden images**: `tests/golden/*.png`, rendered headless through Metal. Regenerate with
  `INKTERM_UPDATE_GOLDEN=1 cargo test -p inkterm-render --test it t_gold::` and review every changed
  image; GPU tests skip without a Metal adapter.

`docs/TESTING.md` lists every suite, how to run it and what it covers.

## Proposing a change

1. Spec and D-entry first (above), if behaviour changes.
2. Implement with tests; `just check` green.
3. Describe what changed and which spec section or D-entry it implements.

Security issues are not reported in public issues; see `SECURITY.md`.
