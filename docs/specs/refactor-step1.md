# Refactor step 1: build hygiene - implementation specification

Status: **draft, amendment 1 after the independent review (2026-12-01).** Step 1 of the 13-step
migration (`docs/specs/target-architecture.md`, row 1: "one `tests/it/main.rs` per crate,
`doctest = false`, a faster dev profile, nextest"). Decisions **D-R1-1..D-R1-37** (section 9).
The former open questions Q1-Q3 were ruled by the coordinator on 2026-12-01 (section 10); no item
waits for the owner. cargo-nextest 0.9.152 is installed through Homebrew (owner-approved).

Step 1 changes **how tests are laid out, built and run**, never what the shipped app does. No
`src/` line of any crate changes except the new rule in `crates/inkterm-app/src/arch_rules.rs`
(a unit test, `#[cfg(test)]`). Exactly two test bodies change, each named here with its reason:
the self-invocation filter of `mux_real.rs` (D-R1-22, Part A) and the recipe check of
`audit_a016` (D-R1-23, Part C). The release and dist profiles are not touched unless Part B ships a
dev-only profile (they inherit nothing from dev); the release binary is checked unchanged (AC-8).

Claims marked **(verified)** were checked on 2026-12-01 in this repository, branch
`session-server`, HEAD `a4d8d4f` (the only uncommitted change is `.gitignore`, which this step
does not touch), by reading the files cited and by running the read-only commands of section
1.6 (they built test targets into the default `target/debug`; no app was started). **(unverified)**
marks everything else; section 11 collects those statements. Line numbers are for this HEAD; the
builder re-greps before editing.

---

## 0. Parts, files and order

| Part | What | Files written |
|---|---|---|
| A | Test layout: one integration-test target `it` per crate, `doctest = false`, `test = false` on test-less binaries, the layout rule in `arch_rules`, recipe and script filters | `crates/*/tests/it/main.rs` (new, 9), `git mv` of the 61 `crates/*/tests/*.rs` into `crates/*/tests/it/`, `git mv` of `tests/common/mod.rs` (render, mux, workspace) to `tests/it/common/mod.rs`, `git mv` + rename of 73 insta snapshots (term), edits of 2 `include_*!` paths, 10 `mod common;` lines and the 2 helper-name strings of `mux_real.rs` (D-R1-22), 8 crate manifests (`[lib] doctest = false`, `[[bin]] test = false`), `crates/inkterm-app/src/arch_rules.rs` (edit), `justfile` (edit: `--test` filters, per-filter checks), `tests/tools/bench.sh` (edit: line 357), `tests/tools/m5/images.sh` (edit: lines 95-96) |
| B | Dev profile, only if S-R2 passes the threshold (5.2) | `Cargo.toml` (edit: `[profile.dev.package."*"]` lines 110-112, and for P3 also `[profile.dev]` and a new `[profile.debugging]`) |
| C | nextest as the runner of `just test` and `just test-unit`, with a cargo test fallback; **blocked until the S-R1c fixtures are captured from real nextest 0.9.152 output** (D-R1-30) | `.config/nextest.toml` (new), `scripts/test-run.sh` (new), `justfile` (edit: recipes `test`, `test-unit`), `scripts/ci/run.sh` (edit: runner detection, nextest parser, `runner=` key, `CI_STRICT` runner rule), `scripts/ci/fixtures/fixture-nx-*.sh` (new), `scripts/ci/fixtures/last.golden` (edit), `scripts/ci/selftest.sh` (edit, only if a new check is needed), `crates/inkterm-app/tests/it/audit_e2e_settings.rs` (edit: `audit_a016`, D-R1-23) |
| D | Docs and measurement | `docs/PERF.md` (append "Refactor step 1"), `docs/specs/ci.md` (stage texts of `test` and `test-unit`, fail-subject form, `runner=` key, `reason=runner`, amendment line; the stage table rows stay), `ARCHITECTURE.md` (hook_guard path, one invariant), `docs/MAP.md`, `docs/TESTING.md`, `CONTRIBUTING.md` (paths and commands), `docs/STACK.md` (cargo-nextest 0.9.152) |

Order (D-R1-18): AC-0 capture first (before any edit), then A, then B, then C, D last. Each part
is its own commit and is reviewed on its own diff; A and B can merge without C. `.gitignore` is
not touched (`target/` already covers `target/nextest` and `target/r1-head-artifacts`).
`tests/tools/timings.sh` is not changed in the repository (D-R1-15, D-R1-25).

---

## 1. Facts this spec builds on (verified)

### 1.1 Tools

- `cargo nextest --version`: at the first draft `error: no such command: nextest`; after the
  owner's Homebrew install (amendment 1): `cargo-nextest 0.9.152`, `release: 0.9.152`, `host:
  aarch64-apple-darwin`, binary `/opt/homebrew/bin/cargo-nextest`.
- `cargo 1.98.1 (797e8a9bc 2026-08-05) (Homebrew)`, `rustc 1.98.1 (Homebrew)`. The ci `CI_PATH`
  default is `/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin` (`scripts/ci/run.sh:196`;
  `docs/specs/ci.md` "Stage environment": `~/.cargo/bin` is not on it), so the Homebrew
  `cargo-nextest` is visible to every stage.
- The hosted workflow pins its tools with `cargo install --locked --root "$HOME/.cargo-tools"
  --version ...` (`.github/workflows/ci.yml:64-68`, `just` and `cargo-deny`) and puts
  `$HOME/.cargo-tools/bin` first on its `CI_PATH` (`ci.yml:94-95`). It has no nextest today.
- MSRV is 1.91 (`Cargo.toml` `rust-version`); `debug = "line-tables-only"` needs Cargo 1.71
  (Cargo profiles reference, Context7).

### 1.2 Test binaries today (`cargo test --workspace --no-run`)

74 test executables (verified, `grep -c Executable`): 61 integration targets (`tests/*.rs`), 8
library unit-test targets and 5 binary unit-test targets. A `cargo test` additionally runs 8
rustdoc passes (one per library).

| Crate | `tests/*.rs` files (integration binaries) | Lines in `tests/` | Unit-test binaries (tests) | Doctests |
|---|---|---|---|---|
| inkterm-app | 19 | 4461 | 1: bin `inkterm` (655) | no lib |
| inkterm-audio | 3 | 1376 | 3: lib (35), bin `gen-sounds` (0), bin `trim-sounds` (0) | 0 |
| inkterm-config | 2 | 932 | 1: lib (82) | 0 |
| inkterm-input | 4 | 2922 (+ `tests/data/`) | 1: lib (0) | 0 |
| inkterm-mux-proto | 1 | 748 | 1: lib (0) | 0 |
| inkterm-mux | 3 (+ `tests/common/mod.rs`) | 2239 | 2: lib (23), bin `inkterm-mux` (0) | 0 |
| inkterm-render | 12 (+ `tests/common/mod.rs`, `tests/data/`) | 10609 | 1: lib (170) | 0 |
| inkterm-term | 10 (+ `tests/ref/`, `tests/snapshots/`) | 5492 | 2: lib (148), bin `echo-loop` (0) | 0 |
| inkterm-workspace | 7 (+ `tests/common/mod.rs`) | 2801 | 1: lib (7) | 0 |
| **Total** | **61** | **30 580** | **13** | **0 (8 rustdoc runs)** |

`esctest-harness` (term, `required-features`) and the two term benches (`harness = false`) are
not built by `cargo test` and are not touched. The 61 file stems are unique across crates (`ls
crates/*/tests/*.rs | xargs -n1 basename | sort | uniq -d` prints nothing).

### 1.3 Test counts (the equality baseline for AC-2)

From `<test exe> --list --format terse` and `--list --ignored` per executable (section 1.6):

| Build | Executables | Tests listed | Of them `#[ignore]` |
|---|---|---|---|
| default, `--workspace` | 74 | 1798 | 50 |
| `-p inkterm-app --features e2e-hooks` | 20 | 755 | 55 |
| `-p inkterm-app --features soak --bin inkterm` | 1 | 660 | 3 |

Per crate, default build (executables / tests / ignored): app 20 / 734 / 39; audio 6 / 81 / 2;
config 3 / 107 / 0; input 5 / 32 / 0; mux 5 / 64 / 1; mux-proto 2 / 23 / 0; render 13 / 306 / 5;
term 12 / 350 / 3; workspace 8 / 101 / 0.

In the default build 10 of the 19 app files compile to **0 tests** (they start with
`#![cfg(feature = "e2e-hooks")]`): `mark_cpu`, `mark_e2e`, `reopen_e2e`, `shell_inject_e2e`,
`sidebar_cpu`, `sidebar_e2e`, `sidebar_gallery_e2e`, `vim_render_e2e`, `wanderer_cpu`,
`wanderer_e2e`. They still link 10 empty binaries. The four binaries `echo-loop`, `gen-sounds`,
`trim-sounds` and `inkterm-mux` have 0 unit tests and still link a test binary each.

### 1.4 Tests that depend on being their own binary, on test names or on file paths

Checked by grep over `crates/*/tests/` and `crates/*/src/` (verified):

- **Custom harness:** none. Every `[[test]]` is auto-discovered with the libtest harness; only the
  two term benches have `harness = false` (not tests).
- **Self-invocation by test name:** `crates/inkterm-mux/tests/mux_real.rs:17-25` re-runs its own
  test binary (`std::env::current_exe()`, `:18`) with `--exact <name> --nocapture
  --test-threads=1` (`:19`), called with `"helper_a"` (`:103`) and `"helper_b"` (`:113`). Inside
  `it` the test paths become `mux_real::helper_a` / `mux_real::helper_b`, so `--exact helper_a`
  matches 0 tests and `result_field` panics. This is the one test-body change of Part A
  (D-R1-22). `grep -rnE -- '--exact|current_exe\(\)' crates/*/tests crates/*/src` has one other
  hit, `crates/inkterm-app/src/cli.rs:746` (the app locating itself, not a test), so no other
  self-invocation exists today; commit A re-runs a wider grep (4.2 step 6).
- **Tests that read repository files whose content step 1 changes:**
  - `audit_a016_test_recipes_print_the_skip_lines`
    (`crates/inkterm-app/tests/audit_e2e_settings.rs:481-497`) reads the `justfile` through
    `repo_file` (`:470-479`) and asserts that the bodies of the recipes `test:` and `test-unit:`
    contain `--nocapture`. Part A keeps those bodies (still the cargo test lines); Part C replaces
    them with `scripts/test-run.sh all|unit`, so commit C changes this test (D-R1-23).
  - `bug_b_026_the_ci_spec_table_lists_every_full_stage`
    (`crates/inkterm-app/tests/audit_e2e_features.rs:968-984`) reads `FULL_STAGES` from
    `scripts/ci/run.sh` and requires a row `| \`<stage>\` |` in `docs/specs/ci.md` for each.
    Step 1 adds no `FULL_STAGES` entry (the new fixtures go to `FIXTURE_STAGES`), and **the ci.md
    stage-table rows (`| \`test\` |`, `| \`test-unit\` |` and all others) must stay**; their text
    may change, the `| \`<name>\` |` cell may not.
  - Full grep for tests that read the justfile, run.sh, ci.md or scripts (`grep -rnE
    'repo_file\(|"justfile"|ci\.md"|\.sh"|nextest\.toml|\.config/' crates/*/tests crates/*/src`
    plus `include_str!` / `read_to_string` hits): `audit_e2e_settings.rs:483` (`justfile`),
    `audit_e2e_features.rs:970` (`scripts/ci/run.sh`), `:971` (`docs/specs/ci.md`),
    `crates/inkterm-render/tests/t_lottie.rs:708` (runs `scripts/lottie-bake-fail.mjs`) and `:776`
    (runs `scripts/release-guard.sh`). The two `t_lottie` hits execute scripts that step 1 does
    not change. `crates/inkterm-app/src/apple_events.rs:536` and `src/instance.rs:575` write a
    `run.sh` into a temporary directory (unrelated). No test reads `.config/` or a nextest file.
- **Feature-gated files:** the 10 app files above (`#![cfg(feature = "e2e-hooks")]` as the first
  inner attribute). `hook_guard.rs` is not gated: it asserts `cfg!(feature = "e2e-hooks")` and
  `cfg!(debug_assertions)` against the strings in `env!("CARGO_BIN_EXE_inkterm")`
  (`crates/inkterm-app/tests/hook_guard.rs:14-182`), so it is correct in every feature state and
  profile, in any test target of the package.
- **Crate-level attributes:** every `#![...]` in `tests/*.rs` is `#![cfg(...)]` or
  `#![allow(...)]` (grep `^#!\[`); both are valid as inner attributes of a module file.
- **Shared helper modules:** `mod common;` in render (`t_gold`, `model_vs_render`, `t_multipane`,
  `t_wanderer`, `t_render_config`, `t_fall`), mux (`sec`, `inproc`, `mux_real`; `mux_real.rs:13`
  also has `use common::*;`) and workspace (`t_sb_apply`): 10 lines over 3 `tests/common/mod.rs`.
- **Paths relative to the source file (break when the file moves one directory down):**
  `include_str!("data/xterm-modified-keys-us-apple.tsv")` (`crates/inkterm-input/tests/t_key_mok.rs:18`)
  and `include_bytes!("../../../assets/fonts/monaspace-xenon/MonaspaceXenon-Regular.otf")`
  (`crates/inkterm-render/tests/t_render_config.rs:323`). No other `include_*!`, `file!()` or
  `module_path!()` in `tests/`.
- **Paths from `CARGO_MANIFEST_DIR`** (unaffected by the move): `tests/ref/ours`
  (`crates/inkterm-term/tests/t_ref.rs:104`), `src` scans (`crates/inkterm-mux/tests/sec.rs:419,444`,
  `crates/inkterm-workspace/tests/t_sb_layout.rs:648`), `..` manifests
  (`crates/inkterm-term/tests/feature_guard.rs:9`), assets under `../../assets`, the repo root
  (`audit_*` above).
- **insta snapshots** (`tests/snapshots/`, term only): 18 `t_ref__*.snap` (`t_ref.rs:146`, named
  `stringify!($name)`) and 55 `vttest__*.snap` (`vttest.rs:133,213`). insta names a snapshot
  `<module>__<name>.snap` in a `snapshots` folder next to the test source (insta `Settings` docs,
  Context7); the module prefix of a lib unit test includes the crate name
  (`crates/inkterm-config/src/snapshots/inkterm_config__keys__tests__list_actions_snapshot.snap`),
  so after the move the expected names are `tests/it/snapshots/it__t_ref__<name>.snap` and
  `it__vttest__<name>.snap` **(unverified until the first run, AC-3)**. Each `.snap` header carries
  `source: crates/inkterm-term/tests/<file>.rs`.
- **proptest regression files** for integration tests: none exist (the three
  `proptest-regressions/` files belong to `src/` tests), so nothing moves.
- **Source-text tests that read files by path**: `sound::tests::mech_call_is_first_in_win_key`
  (`crates/inkterm-app/src/sound.rs:1135`, reads `src` through `CARGO_MANIFEST_DIR`, `:1160`),
  `win/input.rs:1101`, `layout/space.rs:2492`, `arch_rules.rs:537`, `mux` `sec.rs` source guards.
  All live in `src/` or read `src/`; the move of `tests/` does not affect them.
- **Process-global state:** `SPAWN_LOCK` (`crates/inkterm-term/src/terminal.rs:26`) serialises
  `openpty` + `FD_CLOEXEC` inside one process (SEC-11); `GPU_CREATIONS`
  (`crates/inkterm-render/src/lib.rs:50`, `e2e-hooks` counter); `OnceLock` caches in
  `render/lottie.rs:201`, `render/mark.rs:64`, `term/reports.rs:139`, `app/macos.rs:388`,
  `app/logging.rs:38`. No test sets or removes an environment variable in its own process (the
  only `set_var` / `remove_var` are in `crates/inkterm-mux/src/sys.rs:134,141`, the server's child
  setup); no test calls `set_current_dir` (the `current_dir` hits are `Command::current_dir`).
  Temporary paths use `tempfile` or `CARGO_TARGET_TMPDIR` plus `std::process::id()`
  (`settings_e2e.rs:22`). After Part A, the tests of one crate share one process under cargo
  test (as the tests of one file did before); AC-11 runs the suite three times to catch a new
  interaction.
- **Serial requirements:** expressed only by the recipes (`--test-threads=1` on every `e2e-*`,
  `bench-*`, `e2e-settings`, `e2e-audit` recipe, `justfile:174-274`), never inside a test.
- **Recipe and script lines that name test targets or use substring filters** (20 lines, 4.6):
  17 in the `justfile` (`:118, 174, 179, 185, 190, 196, 204, 209, 217, 222, 230, 242, 248, 253, 258, 273, 274`), `bench.sh:357`, and `tests/tools/m5/images.sh:95-96` (2). The review counted 19; the exact count is 20.

### 1.5 Where tests are run (the stages that must keep working)

| Runner | Command today | Stage |
|---|---|---|
| `just test` | `cargo test --workspace --locked --offline --no-fail-fast -- --nocapture` and `cargo test -p inkterm-app --features soak ... --bin inkterm soak:: -- --nocapture` (`justfile:88-95`) | full `test` (libtest kind) |
| `just test-unit` | `cargo test --workspace --locked --offline --lib --bins --no-fail-fast -- --nocapture` (`justfile:101-102`) | fast `test-unit` |
| `just wanderer-hook-guard` | `cargo test --release ... --test hook_guard` (`:253`) | full |
| `just e2e-*`, `bench-mark`, `bench-sidebar`, `bench-wanderer`, `bench-stroke-gpu`, `e2e-settings`, `e2e-sound`, `e2e-audit` | `cargo test [--release] ... --test <file> -- --ignored --test-threads=1 [filters]` (`:174-274`) | full |
| `bench.sh` | `cargo test --release -p inkterm-audio --test engine -- --ignored latency --nocapture` (`tests/tools/bench.sh:357`) | full `bench` |
| `just vttest` | `--test vttest -- --ignored` (`:118`) | not a stage |
| `tests/tools/m5/images.sh test` | `cargo test -p inkterm-term --test t_img --test t_img_core`, `cargo test -p inkterm-render --test t_images` (`:95-96`) | not a stage (M5 tool) |
| `ci-selftest` | fixtures only, no cargo (`scripts/ci/selftest.sh`) | full |
| `timings.sh` T2 / T7 | `cargo test --workspace --no-run` (`tests/tools/timings.sh:112`, `:131`) | not a stage |

The ci driver judges libtest stages from libtest text: `^test result: ` (counts, `run.sh:501-504`),
`Running ... (deps/<bin>-<hash>)` (binary of a failure, `:667`), `^test .* \.\.\. FAILED$`, `has
been running for over N seconds` (hang), `process didn't exit successfully ... (signal:` (crash),
and the silent-skip patterns with the libtest same-line prefix `LIBTEST_PREFIX` (`:92-112`; for
`test` and `test-unit`: the two zsh injection skip lines). The fail subject is
`<bin>::<test>` where `<bin>` is the deps file name without its hash (`:667`); for a merged
target that is `it` (`deps/it-<hash>`), which carries no crate name (6.4, D-R1-29).

### 1.6 Commands used (read-only apart from `target/debug`)

```
cargo nextest --version
cargo test --workspace --no-run --locked --offline 2>&1 | grep -c Executable          # 74
cargo test <sel> --no-run --locked --offline --message-format=json  # executables, then per exe:
"$exe" --list --format terse | grep -c ': test$'; "$exe" --list --format terse --ignored | grep -c ': test$'
cargo metadata --offline --locked --format-version 1 --no-deps    # targets, kinds, required-features
cargo test --workspace --locked --offline -- --list               # Doc-tests sections: 8 x "0 tests"
grep -rnE -- '--exact|current_exe\(\)' crates/*/tests crates/*/src
grep -rnE 'repo_file\(|"justfile"|ci\.md"|\.sh"|nextest\.toml|\.config/' crates/*/tests crates/*/src
grep -rn -- '--test ' tests/tools scripts
```

### 1.7 Dev profile today

`Cargo.toml:110-112`: `[profile.dev.package."*"] opt-level = 2` and nothing else; `[profile.dev]`
is not declared. Cargo defaults for `dev` (Cargo profiles reference, Context7): `debug = true`
(full), `incremental = true`, `codegen-units = 256`, and `split-debuginfo` defaults to `unpacked`
on macOS when debug info is on. Override precedence: `package.<name>` > `package."*"` >
`build-override` > `[profile.dev]`, so the `"*"` entry also applies to build scripts and proc
macros. The release profile has `debug = "line-tables-only"` (`Cargo.toml:98-99`); dist inherits
release (`:103-108`).

So the Zed-style knobs `split-debuginfo = "unpacked"` and `incremental = true` are **already in
effect**; the remaining lever is the amount of debug info (Part B).

### 1.8 Baseline numbers (`docs/PERF.md` "Refactor baseline", 82634d8)

| Row | Median s | Max s |
|---|---|---|
| T1 cold `cargo build --workspace` | 73.19 | 73.19 |
| T2 `cargo test --workspace --no-run` on top of T1 | 31.87 | 31.87 |
| T3 hot check app | 0.50 | 1.15 |
| T4 hot build app | 0.98 | 0.98 |
| T5 hot check, term touched | 0.67 | 0.70 |
| T6 hot build, term touched | 1.36 | 1.36 |
| T7 hot test build, app touched | 1.43 | 1.44 |

These were taken at `82634d8`, not at today's HEAD; step 1 compares against HEAD `a4d8d4f`
measured in the same session as the change (AC-9, D-R1-16).

### 1.9 The load rule, quoted

Every timing in this spec is valid only under D-R0-26 of `docs/specs/refactor-step0.md`
(section 8), quoted verbatim and not restated:

> | D-R0-26 | Load threshold = the D261 rule: valid when the smaller 1-minute load sample is below `hw.logicalcpu / 2` (5.0 here); load and core count recorded with every number. The same threshold replaces the 2.0 threshold of the provisional session-server gates of D-SS-73 (coordinator ruling on former T-R0-2) | One load rule across benches; this machine rests at about 2-3. Coordinator addition (2026-12-01): a run is valid only if load1 < hw.logicalcpu/2 AND no agent or cargo/rustc process of ours is running (`pgrep -x cargo; pgrep rustc`, ignoring the measured app's own pid); load1 and the core count are recorded every round; a run above the limit is discarded, not counted |

`timings.sh` implements it (`tests/tools/timings.sh:14-60`, waits and retries per D-R0-2 and
D-R0-31).

---

## 2. Goal

Fewer linked test binaries and faster test builds, with every test still run exactly as before:

- 74 test executables to 18, 0 rustdoc passes instead of 8, the same 1798 tests (50 ignored).
- A faster dev build through less debug info, shipped only when measured (5.2).
- cargo-nextest runs the two "run everything" gates (`just test`, `just test-unit`), so tests of
  different binaries run in parallel and each test runs in its own process.

## 3. Scope and non-goals

In scope: test target layout, manifest flags `doctest` / `test`, the dev profile, the runner of
`just test` / `just test-unit`, the ci parser for that runner, the recipe and script filters
that name test targets, the layout guard, the two named test-body changes, docs and measurements.

Non-goals:

- **No runtime behaviour change.** No `src/` code changes outside the `#[cfg(test)]`
  `arch_rules` module; no feature, dependency or `Cargo.lock` change; release and dist profiles
  untouched.
- **No crate split** (`inkterm-types`, `-core`, `-macos` are steps 2-8) and no `lib.rs` for the
  app (step 2).
- No change to what any test asserts, to test names, or to which tests are `#[ignore]`d, apart
  from D-R1-22 and D-R1-23. Moving a test between files is out of scope.
- No change to the e2e, bench, hook-guard or vttest runners (they stay on `cargo test`, D-R1-10).
- No new test tiers (`INKTERM_SLOW_TESTS`, the test pyramid of the target page is later).
- No repository change to `tests/tools/timings.sh` (D-R1-15); measurement copies outside the
  repository get a one-line label patch (D-R1-25).
- No change to `.github/workflows/*.yml` (follow-up F-1, section 13.1).

---

## 4. Part A: test layout

### 4.1 Layout (D-R1-2..D-R1-5)

For each of the 9 crates:

```
crates/<crate>/tests/
  it/
    main.rs            # new: module list only
    <file>.rs          # git mv from tests/<file>.rs, module name = old file stem
    common/mod.rs      # render, mux, workspace: git mv from tests/common/mod.rs
    snapshots/         # term only: git mv from tests/snapshots/ (renamed, 4.3)
  data/ ref/ ...       # stay where they are
```

`tests/it/main.rs` is auto-discovered by Cargo as the integration target `it` (a subdirectory of
`tests/` with a `main.rs`); no `[[test]]` table and no `autotests = false` (D-R1-2). It contains a
one-paragraph `//!` header naming this spec, then, sorted, one `mod <file>;` per moved file and
`mod common;` where it exists. Nothing else: no `use`, no helpers, no crate attributes. The
existing inner attributes of each file (`#![cfg(feature = "e2e-hooks")]`, `#![allow(...)]`) stay
at the top of that file and now scope the module.

| Crate | `main.rs` modules |
|---|---|
| inkterm-app | `audit_e2e_features audit_e2e_settings fall_e2e hook_guard hotkey_lifecycle lamp_e2e mark_cpu mark_e2e reopen_e2e settings_e2e shell_inject_e2e sidebar_cpu sidebar_e2e sidebar_gallery_e2e ui_selftest_e2e vim_defaults vim_render_e2e wanderer_cpu wanderer_e2e` (19) |
| inkterm-audio | `engine mech mech_assets` |
| inkterm-config | `audit_settings_rows t_cfg` |
| inkterm-input | `t_key t_key_kitty t_key_mok t_mouse` |
| inkterm-mux-proto | `t_ss_proto` |
| inkterm-mux | `common inproc mux_real sec` |
| inkterm-render | `common model_vs_render t_contrast t_fall t_gold t_images t_lamp_shape t_lottie t_mark t_multipane t_render_config t_stroke t_wanderer` |
| inkterm-term | `audit_b_protocols buffer_rows feature_guard m3_protocols t_img t_img_core t_ref t_sec t_sh vttest` |
| inkterm-workspace | `common t_sb_apply t_sb_hit t_sb_layout t_sb_model t_sb_narrow t_sb_session t_sb_status` |

### 4.2 Mechanical edits inside the moved files (commit A)

1. Every `mod common;` line (10 lines, 1.4) becomes `use crate::common;`. A `use common::...`
   line (`mux_real.rs:13` `use common::*;`) becomes `use crate::common::...`.
2. `crates/inkterm-input/tests/it/t_key_mok.rs`: `include_str!("../data/xterm-modified-keys-us-apple.tsv")`.
3. `crates/inkterm-render/tests/it/t_render_config.rs`:
   `include_bytes!("../../../../assets/fonts/monaspace-xenon/MonaspaceXenon-Regular.otf")`.
4. **The one test-body change of Part A (D-R1-22):** in
   `crates/inkterm-mux/tests/it/mux_real.rs`, the two string arguments of `run_helper` become
   `"mux_real::helper_a"` (old `:103`) and `"mux_real::helper_b"` (old `:113`). Nothing else in
   the file changes (`--exact`, `current_exe()` and `result_field` stay). Under nextest the child
   is the same libtest binary invoked with libtest arguments, so this works under both runners.
5. Any other path that the compiler or clippy rejects after the move (for example an item that was
   resolved at the old crate root) is fixed with the smallest path change (`crate::` or
   `super::`); each such fix is listed in the hand-off. No test body, name, assertion or
   `#[ignore]` changes beyond item 4.
6. **Self-invocation grep (part of commit A's hand-off).** Before the commit, run and paste:
   ```
   grep -rnE -- '--exact|current_exe\(\)|--test-threads|"--ignored"|"--list"|"--nocapture"' crates/*/tests crates/*/src
   grep -rnE '"[a-z_0-9]+::[a-z_0-9]+"|run_helper\(|args\(\[[^]]*"(helper|test)_' crates/*/tests
   grep -rnE 'env!\("CARGO_BIN_EXE_|Command::new\(std::env::current_exe' crates/*/tests
   ```
   Every hit that passes a test name to a test binary must use the module-qualified name
   (`<module>::<test>`); a new hit beyond `mux_real.rs` is fixed the same way and named in the
   hand-off (it is a scope change only if more than the name string must change: then stop and ask
   the coordinator). Expected today: `mux_real.rs:18-19`, `:103`, `:113` and `src/cli.rs:746`
   (not a test).
7. Helpers that become `dead_code` only because two files now share a crate are not expected (no
   file is gated except whole app modules, and app has no `common`); if clippy reports one, it is
   fixed by `#[cfg(feature = "e2e-hooks")]` on that helper, never by `#[allow(dead_code)]` on the
   module.

### 4.3 insta snapshots (D-R1-5)

The 73 files in `crates/inkterm-term/tests/snapshots/` move with `git mv` to
`crates/inkterm-term/tests/it/snapshots/` and get the prefix `it__`
(`t_ref__sgr.snap` -> `it__t_ref__sgr.snap`). The `source:` header line is rewritten to the new
path (`crates/inkterm-term/tests/it/t_ref.rs` / `.../it/vttest.rs`); the `expression:` line and
the body stay byte-identical (checked in AC-3). The 4 `src/snapshots/` files of config and render
are not touched. If the first run shows that insta expects a different name, the builder renames to
the name insta reports in the `.snap.new` file and records it in section 12; the bodies still must
not change.

### 4.4 Manifests (D-R1-6, D-R1-7)

- `doctest = false` in a `[lib]` table of all 8 library crates (`inkterm-term`, `-input`,
  `-config`, `-audio`, `-render`, `-workspace`, `-mux-proto`, `-mux`); `inkterm-mux` already has a
  `[lib]` table (`crates/inkterm-mux/Cargo.toml:12-14`), the others get `[lib]` with only
  `doctest = false` (Cargo keeps the default name and path).
- `test = false` on the four `[[bin]]` tables with 0 unit tests: `echo-loop`
  (`crates/inkterm-term/Cargo.toml`), `gen-sounds`, `trim-sounds` (`crates/inkterm-audio/Cargo.toml`),
  `inkterm-mux` (`crates/inkterm-mux/Cargo.toml`). Integration tests that use
  `CARGO_BIN_EXE_inkterm-mux` still get the binary built (Cargo builds the package's binaries for its
  integration tests independently of the `test` flag; **unverified**, AC-1 and AC-2 run the mux
  tests). Whether `cargo test --lib --bins` still builds these four as test binaries is checked in
  S-R1e (6.5); if it does, `scripts/test-run.sh unit` and its fallback select `--lib --bin inkterm`
  instead of `--lib --bins` (D-R1-31).
- The app's `[[bin]] inkterm` keeps its unit tests (655). The `esctest-harness` bin is unchanged.

### 4.5 Layout guard in `arch_rules` (D-R1-8)

A new test in `crates/inkterm-app/src/arch_rules.rs`, `test_layout_holds`, reads `cargo metadata
--format-version 1 --offline --locked --no-deps --manifest-path <workspace>/Cargo.toml` (the same
`CARGO` lookup as `cargo_metadata`, `arch_rules.rs:536-558`) and lists the files of each
member's `tests/it/` directory, and fails with a list of every violation of:

- **R-T1** every workspace member has at most one target of kind `test`, and if it has one, its
  name is `it` and its `src_path` ends in `tests/it/main.rs`;
- **R-T2** every target of kind `lib` has `"doctest": false`;
- **R-T3** every target of kind `bin` other than `inkterm` and `esctest-harness` has `"test": false`;
- **R-T4** the stems of the `tests/it/*.rs` files other than `main.rs`, and of the
  `tests/it/<dir>/mod.rs` modules other than `common`, are unique across the workspace, so the
  libtest fail subject `it::<module>::<test>` names one crate (D-R1-29).

The checks run on parsed lists (`(member, kind, name, src_path, test, doctest)` and `(member,
module)`) so that three synthetic sensitivity tests (as D-R0-22) prove the rules can fail: a
second test target `foo` (R-T1), a lib whose `doctest` is `true` (R-T2), the same module stem in
two members (R-T4). A new crate (steps 2-8) gets the same layout or fails this test.
`ARCHITECTURE.md` gains one invariant with this guard (4.7).

### 4.6 Recipe and script filters (D-R1-14, D-R1-24)

Every `--test <file>` becomes `--test it` plus a module filter `<file>::`; libtest filters are
substrings of the full path (`<module>::<test>`), and the `::` suffix keeps `mark_e2e::` from
matching `mark_cpu::` and `t_img::` from matching `t_img_core::`. Several filters are OR'ed by
libtest, so a multi-file selection lists each. 20 lines change (19 table rows; row 19 covers two script lines):

| # | Recipe / script (line) | New test selection |
|---|---|---|
| 1 | `e2e-hotkey` (`justfile:174`) | `--test it -- --ignored --test-threads=1 hotkey_lifecycle::` |
| 2 | `e2e-fall` (`:179`) | `--test it -- --ignored --test-threads=1 fall_e2e::` |
| 3 | `e2e-lamp` (`:185`) | `... lamp_e2e::` |
| 4 | `e2e-wanderer` (`:190`) | `--features e2e-hooks --test it -- ... wanderer_e2e::` |
| 5 | `e2e-mark` (`:196`) | `... mark_e2e::` |
| 6 | `e2e-sidebar` (`:204`) | `... sidebar_e2e::` |
| 7 | `e2e-reopen` (`:209`) | `... reopen_e2e::` |
| 8 | `e2e-si` (`:217`) | `... shell_inject_e2e:: vim_render_e2e::` (multi-filter, checked) |
| 9 | `bench-mark` (`:222`) | `--release ... --test it -- --ignored --nocapture --test-threads=1 mark_cpu::` |
| 10 | `bench-sidebar` (`:230`) | `... sidebar_cpu::` |
| 11 | `bench-wanderer` (`:242`) | `... wanderer_cpu::` |
| 12 | `bench-stroke-gpu` (`:248`) | `-p inkterm-render --test it -- ... t_stroke::stroke_gpu t_stroke::mark_gpu t_stroke::mark_cpu` (multi-filter, checked) |
| 13 | `wanderer-hook-guard` (`:253`) | `cargo test --release ... -p inkterm-app --test it hook_guard::` |
| 14 | `e2e-settings` (`:258`) | `--test it -- --ignored --test-threads=1 settings_e2e::set_offscreen_window_writes_file` |
| 15 | `e2e-audit` bootstrap (`:273`) | deleted (the file exists and moves; the line would recreate it at the old path) |
| 16 | `e2e-audit` (`:274`) | `--test it -- --ignored --test-threads=1 --skip deferred_ audit_e2e_settings:: audit_e2e_features::` (multi-filter, checked) |
| 17 | `vttest` (`:118`) | `--test it -- --ignored --nocapture vttest::` |
| 18 | `bench.sh:357` | `cargo test --release ... -p inkterm-audio --test it -- --ignored engine::latency --nocapture` |
| 19 | `tests/tools/m5/images.sh:95-96` | `cargo test -p inkterm-term --test it t_img:: t_img_core::` and `cargo test -p inkterm-render --test it t_images::` |

Recipe comments naming `tests/<file>.rs` or `--test <file>` (`justfile:263-270` and others) get
the new path / form. `e2e-sound` (`--bin inkterm`) and the soak line of `just test` are unit tests
and do not change. `net-guard` excludes `/(tests?|benches)/` paths, which still matches
`tests/it/`.

**Per-filter non-zero check (D-R1-24).** The three multi-filter recipes (`e2e-si`, `e2e-audit`,
`bench-stroke-gpu`) become bash recipes (`#!/usr/bin/env bash`, `set -euo pipefail`) that, before
the run, list each filter on its own with the run's exact cargo flags and fail when one matches
nothing:

```
for f in shell_inject_e2e:: vim_render_e2e::; do
    out="$(cargo test --locked --offline -p inkterm-app --features e2e-hooks --test it -- --list --format terse --ignored "$f")" \
        || { echo "e2e-si: build or list failed for filter $f"; exit 1; }
    n="$(printf '%s\n' "$out" | grep -c ': test$' || true)"
    [ "$n" -gt 0 ] || { echo "e2e-si: filter $f matches no test"; exit 1; }
done
cargo test --locked --offline -p inkterm-app --features e2e-hooks --test it -- --ignored --test-threads=1 shell_inject_e2e:: vim_render_e2e::
```

`e2e-audit` lists with the same `--release --features e2e-hooks` and `--skip deferred_`;
`bench-stroke-gpu` with `--release`. The listing reuses the run's build (same flags), so it adds
no compile. Cargo's exit status is checked separately from the count (review nit 3): a build or list
failure reports "build or list failed", never "matches no test". `images.sh` (not a stage) gets the same loop for its two `t_img` filters.

### 4.7 Docs of Part A

`ARCHITECTURE.md`: the hook_guard guard path becomes `crates/inkterm-app/tests/it/hook_guard.rs`
(`:122`), and one invariant is added to "Invariants": "**Each crate has at most one integration
test target, `tests/it/main.rs`, with module names unique across crates; libraries have no
doctests; binaries without unit tests are not test targets.** Guard: `arch_rules`
(`test_layout_holds`)." `docs/MAP.md`, `docs/TESTING.md` and `CONTRIBUTING.md:126` get the new
paths and `--test it <file>::` forms. Historical records (`docs/audit/*`, specs of finished
features, `docs/DEVIATIONS.md`, `docs/m6/*`, `SPEC.md`) keep their old paths; `docs/MAP.md` gets one
line: "Integration tests moved to `tests/it/<file>.rs` in refactor step 1; older documents cite
`tests/<file>.rs`." (D-R1-19).

---

## 5. Part B: dev profile (D-R1-9, D-R1-32, D-R1-33)

### 5.1 Candidates

| Profile | `Cargo.toml` content (dev only; release and dist unchanged) |
|---|---|
| P0 | HEAD: `[profile.dev.package."*"] opt-level = 2` |
| P1 | P0 + `debug = "line-tables-only"` in `[profile.dev.package."*"]` (own crates keep full debug info) |
| P2 | P1 + `[profile.dev] debug = "line-tables-only"` (everything line tables; reference only, not shippable: it has no lldb escape) |
| P3 | `[profile.dev] debug = "line-tables-only"`, `[profile.dev.package."*"] opt-level = 2, debug = false`, plus `[profile.debugging] inherits = "dev"`, `debug = true` and `[profile.debugging.package."*"] debug = true` (lldb builds with `cargo build --profile debugging`, output in `target/debugging`) |

`split-debuginfo` and `incremental` are not written in any candidate: they already are `unpacked`
and `true` for dev on macOS (1.7). `codegen-units`, the linker and `build-override` are not
changed (the `"*"` entry outranks `build-override`; no evidence points at the linker: T4 0.98 s,
T7 1.43 s). `[profile.test]` inherits dev.

### 5.2 Spike S-R2 and the threshold

S-R2 runs before commit B, on the tree with Part A applied, under D-R0-26 (1.9):

1. Make four copies of the working tree **outside the repository** (no worktree, no commit):
   `R="$(mktemp -d /tmp/r1-s2.XXXXXX)"; for p in P0 P1 P2 P3; do mkdir "$R/$p"; rsync -a
   --exclude target --exclude .git ./ "$R/$p/"; done`, then edit only `"$R/$p/Cargo.toml"` to the
   candidate of 5.1, and in each copy patch only `tests/tools/timings.sh` so that the header uses a
   label instead of `git rev-parse` (`sed -i '' 's/\$(git rev-parse --short HEAD)/${TIMINGS_LABEL:?}/'
   "$R/$p/tests/tools/timings.sh"`; D-R1-25). The repository's `timings.sh` is not changed.
2. Three rounds; in each round run `TIMINGS_LABEL=<p>-r<k> "$R/$p/tests/tools/timings.sh"` once
   per profile, rotating the order (round 1: P0 P1 P2 P3, round 2: P1 P2 P3 P0, round 3: P2 P3 P0
   P1), so every profile sees early and late machine states. Each run's rows are valid only under
   D-R0-26; a NOT VERIFIED row is retried by the script and, if still NOT VERIFIED, that round's
   value is missing (never counted).
3. Per profile and row, the reported value is the **median of the three rounds' values** (each
   round's T3-T7 value is already the median of 3 runs). A row with fewer than 2 valid rounds is
   NOT VERIFIED for that profile.
4. **Threshold (one rule, also used by AC-9):** a candidate passes when its T1 **and** T6 medians
   are each at least **10 %** below P0's, and no T-row median is more than **10 %** above P0's.
5. **Decision (coordinator ruling on former Q1):** own crates keep full debug info (P0 or P1)
   unless a candidate passes:
   - neither P1 nor P3 passes: no profile change; Part B is empty and PERF.md says so;
   - only P1 passes: ship P1;
   - only P3 passes: ship P3;
   - both pass: ship P1 unless P3's T1 and T6 medians are each at least 10 % below P1's (the
     smaller change wins a tie).
   P2 is measured as the reference for "everything line tables" and never shipped.
6. All 4 x 3 x 7 values, loads and the decision go to section 12; the copies are deleted
   afterwards (`rm -rf "$R"`, only that directory). Expected duration: about 12 timings runs of
   5-15 minutes each, dominated by T1 and the D-R0-31 wait **(unverified)**.

If P3 ships, `CONTRIBUTING.md` documents `cargo build --profile debugging` (and `cargo test
--profile debugging`) for lldb sessions.

---

## 6. Part C: nextest

### 6.1 Which runs switch (D-R1-10)

| Run | Runner after step 1 | Why |
|---|---|---|
| `just test` (both lines) | nextest 0.9.152, fallback cargo test | the whole suite: parallel across binaries, one process per test |
| `just test-unit` | nextest 0.9.152, fallback cargo test | same, unit targets only |
| `e2e-*`, `bench-*`, `wanderer-hook-guard`, `e2e-settings`, `e2e-sound`, `e2e-audit`, `vttest`, `bench.sh`, `images.sh` | cargo test, unchanged apart from 4.6 | serial `--ignored --test-threads=1` runs of a few GUI or timing tests: nextest would run them serially too (its `--no-capture` forces one test at a time, nextest docs) and their skip / timestamp / bench parsing reads libtest `--nocapture` output |
| `timings.sh` T2 / T7 | `cargo test --no-run`, unchanged | build measurement only; nextest builds through the same cargo test build (D-R1-15) |

Doctests: nextest does not run doctests (nextest docs). With `doctest = false` on every library
(4.4) and 0 doctests today (1.2), nothing is lost; R-T2 keeps it that way. A future doctest needs
the flag removed and a `cargo test --doc` line added to `scripts/test-run.sh`.

### 6.2 `.config/nextest.toml` (D-R1-12)

```toml
# Refactor step 1 (docs/specs/refactor-step1.md, D-R1-12). `required` is a minimum only: nextest
# refuses an older version; the exact pin (0.9.152) is checked by scripts/test-run.sh (D-R1-26).
nextest-version = { required = "0.9.152" }

[store]
dir = "target/nextest"

[profile.default]
# Interactive runs: stop early, show output of failures only (nextest defaults otherwise).
retries = 0
slow-timeout = { period = "60s" }

[profile.ci]
# `just test` / `just test-unit` in ci: like `--no-fail-fast` today; no retries (a flaky test fails
# as under cargo test); a slow test is reported, never killed (the stage timeout stays the bound);
# successful tests' output is printed so the driver can find silent-skip lines (audit_a016).
fail-fast = false
retries = 0
slow-timeout = { period = "60s" }
success-output = "immediate"
failure-output = "immediate-final"
status-level = "pass"
final-status-level = "fail"
```

`nextest-version` is a **minimum** (`required`): a newer nextest (for example a later Homebrew
upgrade) runs without complaint, so it is not the pin. The exact version check is in
`scripts/test-run.sh` (6.3). The placement of `nextest-version` at the top level and the key
values `status-level` / `final-status-level` are checked against 0.9.152 in S-R1a. No test groups
in step 1 (D-R1-20): S-R1 adds a group only if a test fails or flakes under nextest's parallel
processes and passes under cargo test; then the group (for example `gpu = { max-threads = 2 }`
with `filter = 'package(inkterm-render)'`) and its evidence are recorded in section 12 and as a
decision amendment. No JUnit output (the stage log is the one record, D253).

### 6.3 `scripts/test-run.sh` (D-R1-11, D-R1-26, D-R1-27)

bash 3.2, `set -uo pipefail`, `rc=0` initialised before any command (D-R1-34), called as
`scripts/test-run.sh all` (by `just test`) or `scripts/test-run.sh unit` (by `just test-unit`).
`PIN=0.9.152` is a constant at the top. It prints exactly one `test-runner:` line first, then
runs:

```
rc=0
PIN=0.9.152
if ver="$(cargo nextest --version 2>/dev/null | head -1 | awk '{print $2}')" && [ -n "$ver" ]; then
    if [ "$ver" = "$PIN" ]; then echo "test-runner: nextest $ver runner=nextest"
    else echo "test-runner: nextest $ver runner=cargo-nextest-mismatch:$ver (pinned $PIN)"; fi
    all:  cargo nextest run --workspace --locked --offline --profile ci --no-fail-fast || rc=1
          n="$(cargo nextest list --workspace --locked --offline --run-ignored only --message-format oneline)" \
              && echo "test-ignored: $(printf '%s\n' "$n" | grep -c .)" || rc=1
          cargo nextest run -p inkterm-app --features soak --bin inkterm --locked --offline \
                --profile ci --no-fail-fast -E 'test(/^soak::/)' || rc=1
          n="$(cargo nextest list -p inkterm-app --features soak --bin inkterm --locked --offline --run-ignored only -E 'test(/^soak::/)' --message-format oneline)" \
              && echo "test-ignored: $(printf '%s\n' "$n" | grep -c .)" || rc=1
    unit: cargo nextest run --workspace --lib --bins --locked --offline --profile ci --no-fail-fast || rc=1
          n="$(cargo nextest list --workspace --lib --bins ... --run-ignored only --message-format oneline)" \
              && echo "test-ignored: $(printf '%s\n' "$n" | grep -c .)" || rc=1
else
    echo "test-runner: cargo-test (cargo-nextest not found) runner=cargo-test"
    all:  the two cargo test lines of justfile:92-93, unchanged (both with -- --nocapture), each || rc=1
    unit: the cargo test line of justfile:102, unchanged (with -- --nocapture) || rc=1
fi
exit "$rc"
```

- If a `cargo nextest list` for `test-ignored:` exits non-zero, `rc=1` is set and no `test-ignored:`
  line (in particular never `ignored=0`) is printed for it (review nit 2).
- A version mismatch is **never a silent fallback**: nextest still runs, and the mismatch is
  visible as the stage key `runner=cargo-nextest-mismatch:<ver>` (6.4). `nextest-version`'s
  minimum still refuses an older version.
- `test-ignored:` lines give the number of `#[ignore]` tests **in the selected set** (D-R1-27),
  the same quantity libtest reports as `ignored` (a test excluded by a filter is "filtered out" in
  libtest, not ignored). Under nextest the summary's `skipped` mixes ignored and filtered-out tests
  (the soak line filters 655 of 660), so it is not used for `ignored=`.
- `--lib --bins` becomes `--lib --bin inkterm` in both branches if S-R1e shows that `--bins`
  still builds the `test = false` binaries (D-R1-31).
- The exact flags of `cargo nextest list` (`--message-format oneline`, `--run-ignored`) are
  checked against 0.9.152 in S-R1a; if `list` output differs, the counting command is adjusted and
  recorded in section 12.

Both `all` lines run even when the first fails and the script exits 1 if either failed (D251).
The recipes become `test: scripts/test-run.sh all` and `test-unit: scripts/test-run.sh unit`, so a
stage stays "exactly one `just <recipe>`" (`run.sh:138-144`). Interactive use of `cargo nextest
run` (default profile) is documented in `CONTRIBUTING.md`; `--profile ci` is for the scripts.

**`audit_a016` (D-R1-23, commit C).** The test is changed to check what now prints the skip lines:
`scripts/test-run.sh` must contain `--nocapture` on each of its `cargo test` fallback lines (three
lines), and `.config/nextest.toml` must contain `success-output = "immediate"` inside its
`[profile.ci]` table. The message names both files. The test keeps its name and stays not
ignored. `bug_b_026` needs no change; the ci.md stage-table rows stay (1.4).

### 6.4 ci driver (D-R1-13, D-R1-28, D-R1-29)

`scripts/ci/run.sh` changes only for the stages `test` and `test-unit`, plus the fail-subject
rule of libtest stages:

- `stage_kind`: unchanged (`libtest`); `judge` selects the parser by the log's first
  `^test-runner: ` line: `nextest ...` -> the nextest branch, anything else (or no such line, as in
  every existing fixture) -> today's libtest branch. Every other stage is untouched.
- **nextest branch.** `passed` and `failed` summed over every nextest `Summary` line (grammar
  from the S-R1c logs of 0.9.152); `ignored` = sum of the `test-ignored:` lines (D-R1-27);
  `no-tests`: no `Summary` line, or passed + failed = 0. Fail records (`fail test`): every `FAIL
  [`, `SIG<name> [` (also `reason=crash`) and `TIMEOUT [` line; subject
  `<binary-id>::<test>` (nextest's binary id carries the crate, e.g.
  `inkterm-term::it::t_ref::sgr`). Hang: `SLOW [> ` lines become `hang` records only when the stage
  timed out (as today).
- **libtest fail subject (D-R1-29).** The reviewer asked to derive the crate from the deps path
  of `run.sh:667`; that is not possible: cargo names the merged executable `deps/it-<hash>` for
  every crate, and the `Running tests/it/main.rs (...)` line has no crate either (verified form:
  `Running tests/<file>.rs (target/debug/deps/<file>-<hash>)`, 1.5). So the libtest subject
  becomes `it::<module>::<test>` (e.g. `it::t_ref::sgr`), and R-T4 (4.5) keeps module stems
  unique across crates so that the module names the crate. `docs/specs/ci.md` documents this
  subject form (fail-record section and D253 amendment line), and notes that a failure in `common`
  shows the subject `it::common::...`, because `common` is exempt from R-T4 (review nit 3).
- **Silent skips.** For the nextest branch the prefix is `^[[:space:]]*` instead of
  `LIBTEST_PREFIX`, because nextest prints captured output in its own block, possibly indented
  (shape fixed by the S-R1c logs).
- **Keys.** The stage line of `test` and `test-unit` gains `runner=nextest`, `runner=cargo-test`
  or `runner=cargo-nextest-mismatch:<ver>` (copied from the `test-runner:` line, after the
  counts), e.g. `stage test-unit PASS t=41s passed=1688 failed=0 ignored=31 runner=nextest`.
- **`CI_STRICT=1` (coordinator ruling on former Q3, D-R1-28).** When `CI_STRICT=1` and the key
  is `runner=cargo-test` or `runner=cargo-nextest-mismatch:*`, the stage is FAIL `reason=runner`
  (`fail <stage> runner <key> <log>:<line of test-runner:>`), added to the D253 reason list. It
  is off by default (as `CI_STRICT` is); turning `CI_STRICT=1` on for merges is a step-12 gate
  decision of the overall coordinator.
- **Fixtures (T-CI).** New fixture scripts, each printing a real nextest 0.9.152 log captured in
  S-R1c plus a `test-runner:` first line and `test-ignored:` lines: `fixture-nx-pass`,
  `fixture-nx-fail`, `fixture-nx-crash`, `fixture-nx-silent`, `fixture-nx-notests`,
  `fixture-nx-mismatch` (a pass log with `runner=cargo-nextest-mismatch:0.9.999`; run once plain,
  PASS with the key, and once with `CI_STRICT=1`, FAIL `reason=runner`), added to
  `FIXTURE_STAGES` with `stage_kind` `libtest` and the silent-skip pattern of
  `fixture-nx-silent`; `last.golden` gets their expected lines. The existing 28 fixtures keep their
  golden lines, except where a fail subject now reads `it::...` (none of the existing fixtures
  prints a `deps/it-` path, so none changes; checked in AC-7).
- `docs/specs/ci.md`: stage 5 (`test`) and fast stage 3 (`test-unit`) say "`just test` /
  `just test-unit` through `scripts/test-run.sh`: cargo-nextest 0.9.152 (profile `ci`) or, when it
  is not installed, the cargo test lines"; "every unit, integration and doc test" becomes "every
  unit and integration test (no library has doctests, `doctest = false`)"; the key list gets
  `runner=`, `reason=runner` joins the D253 list, the fail-record section gets the two subject
  forms; the fixture list gets the six `fixture-nx-*`; one amendment line under the D251 row:
  "Refactor step 1 (2026-12, D-R1-10..13, D-R1-26..29): `test` and `test-unit` run through
  nextest with a cargo test fallback; `CI_STRICT=1` fails a fallback or version mismatch." The
  `| \`<stage>\` |` cells of the stage table do not change (bug_b_026).

### 6.5 Spike S-R1 (first task of Part C; possible now, nextest 0.9.152 is installed)

**Commit C is blocked until S-R1c's fixtures are captured from real nextest 0.9.152 output**
(D-R1-30). Run on the tree with Part A (and B) applied, isolated like a ci stage (`env -i`, own
`HOME` / `TMPDIR`, as `run.sh` does), never touching the live app:

- S-R1a `cargo nextest --version` (expected `cargo-nextest 0.9.152`); check `.config/nextest.toml`
  is accepted (`nextest-version` placement, `status-level`, `final-status-level`), and the flags of
  6.3 (`--locked --offline`, `--lib --bins`, `-p`, `--features`, `--bin`, `-E
  'test(/^soak::/)'`, `list --run-ignored only --message-format oneline`).
- S-R1b `cargo nextest run --workspace --locked --offline --profile ci --no-fail-fast` three
  times: every run passes; run count + ignored = 1798 and ignored = 50 (1.3). Any test that fails
  under nextest but passes under cargo test in the same tree is listed with its cause; Metal or PTY
  contention gets a test group (6.2); a real isolation bug in a test is a scope change and goes to
  the coordinator first.
- S-R1c Capture the real text of: a pass run, a forced failure, a forced `SIGABRT`, a test that
  prints `skipped: ZDOTDIR is set in the test environment`, a filter matching no test (scratch
  copies under `target/`, never committed). These become the fixture scripts and fix the parser
  grammar of 6.4.
- S-R1d Wall time of the `test` and `test-unit` stages, nextest vs fallback (fallback forced with
  `CI_PATH` pointing at a directory under `target/` that holds symlinks to `cargo`, `rustc`,
  `rustdoc`, `cargo-clippy`, `clippy-driver`, `rustfmt`, `cargo-fmt`, `just`, `cargo-deny` but not
  `cargo-nextest`), each 3 runs under D-R0-26 (1.9). Informational; recorded in PERF.md (8.1).
- S-R1e Does `cargo test --workspace --lib --bins --no-run` (and the nextest equivalent) still
  build `echo-loop`, `gen-sounds`, `trim-sounds` and `inkterm-mux` as test executables after
  `test = false`? Count `Executable` lines. If yes, `unit` mode switches to `--lib --bin inkterm`
  (D-R1-31) and AC-6 compares that selection.

---

## 7. Acceptance criteria

"HEAD" means `a4d8d4f`. No `git worktree` is used anywhere in step 1 (D-R1-25): HEAD's test
listings, release binary and ci results are captured from the unchanged tree **before the first
edit** into `target/r1-head-artifacts/` (AC-0); HEAD's build timings come from a `git archive`
copy outside the repository (AC-9). All cargo commands carry `--locked --offline`.

- **AC-0 HEAD capture (first task of step 1, before any edit; `git status --short` shows only
  `.gitignore`).** Into `target/r1-head-artifacts/`: `head.txt` (`git rev-parse HEAD`); the six
  AC-2 listings (`list-default.txt`, `ign-default.txt`, `list-e2e.txt`, `ign-e2e.txt`,
  `list-soak.txt`, `ign-soak.txt`); the per-recipe `--list --ignored` counts of AC-5
  (`recipes.txt`, one line per row of 4.6 with HEAD's `--test <file>` form); a copy of the default
  release binary (`inkterm-release`, from `cargo build --release --locked --offline -q -p
  inkterm-app --bin inkterm`); `last.txt` of one `just ci full` run (`ci-full-last.txt`, plus its
  stage logs' `t=` values) and of one `just ci fast` run (`ci-fast-last.txt`).
- **AC-1 Binary count.** `cargo test --workspace --no-run 2>&1 | grep -c Executable` prints
  **18** (HEAD: 74): 9 `it` + 8 libraries + the app binary. `cargo test -p inkterm-app --features
  e2e-hooks --no-run 2>&1 | grep -c Executable` prints **2** (HEAD: 20). `find crates -path
  '*/tests/*.rs' -not -path '*/tests/it/*' | wc -l` prints 0.
- **AC-2 Same tests.** The listing script (kept in the hand-off, not committed; the same script
  produced the AC-0 files) lists `<package> <test>` for every executable of the three builds of
  1.3 with `--list --format terse` and again with `--ignored`; on the HEAD files an integration
  target's tests are rewritten to `<file>::<test>`, and executables with 0 tests are dropped.
  `diff` of the sorted tree listings against the AC-0 files is empty for all six. Totals: default
  1798 / 50 ignored, e2e-hooks app 755 / 55, soak 660 / 3. Doctests: `cargo test --workspace
  --doc` runs no doctest.
- **AC-3 Snapshots.** `cargo test -p inkterm-term --test it t_ref::` passes with
  `INSTA_UPDATE=no` and leaves no `*.snap.new` (`find crates -name '*.snap.new'` empty); for each
  of the 73 moved files, the content after the header is byte-identical to HEAD's (`git diff -M
  a4d8d4f --stat` plus `git diff -M a4d8d4f -- crates/inkterm-term/tests` showing only the
  `source:` lines). The 55 `vttest` snapshots are checked with `just vttest` when vttest is
  installed; otherwise AC-3 states "vttest snapshots: content identical, run NOT VERIFIED".
- **AC-4 Layout guard.** `cargo test -p inkterm-app --bin inkterm arch_rules::` passes, including
  `test_layout_holds` and its three sensitivity tests. Manual negative checks (reverted, `git
  status` unchanged afterwards): create `crates/inkterm-input/tests/extra.rs` with one test, the
  guard fails naming R-T1 and `inkterm-input`; create `crates/inkterm-input/tests/it/t_sec.rs`
  (a stem used by term), the guard fails naming R-T4; remove both files.
- **AC-5 Recipe and script filters.** For every row of 4.6, the new selection lists the same tests
  as HEAD's `recipes.txt`: `cargo test <flags> --test it -- --list --format terse --ignored
  <filters>` (rows 13: without `--ignored`) gives the same names, module-qualified. Expected
  counts: hotkey 5, fall 1, lamp 3, wanderer_e2e 1, mark_e2e 1, sidebar_e2e 4, reopen 1,
  shell_inject + vim_render 1 + 3, mark_cpu 1, sidebar_cpu 2, wanderer_cpu 1, t_stroke 3, settings
  filter 1, audit 7 + 18 before `--skip deferred_`, vttest 2, engine latency 2, hook_guard 12
  non-ignored; `images.sh` (not ignored): `t_img::` 40, `t_img_core::` 51, `t_images::` 2 tests,
  i.e. the old per-file counts. Each multi-filter recipe fails when one of its filters is replaced
  by a filter that matches nothing (one manual run per recipe, reverted).
- **AC-6 Runner equivalence (Part C).** (a) Per test: `cargo nextest list --workspace
  --run-ignored all --message-format oneline` (and the e2e-hooks and soak selections) normalised
  to `<package> <test>` (binary id cut at its first `::`) equals the AC-2 tree listing; the
  `--run-ignored only` lists equal the AC-2 `ign-*` lists. (b) Per stage: `just ci full
  test` and `just ci fast` pass with `runner=nextest` and, forced as in S-R1d, with
  `runner=cargo-test`; the `passed`, `failed` and `ignored` keys of `test` and of `test-unit` are
  equal between the two runners, where `ignored` means in both runners the number of `#[ignore]`
  tests in the selected set, including the soak line (libtest `ignored` sum; nextest
  `test-ignored:` sum; D-R1-27). Expected `test`: ignored = 50 + the soak line's ignored soak
  tests. (c) `CI_STRICT=1 just ci full test` with the forced fallback is FAIL `reason=runner`;
  without `CI_STRICT` it is PASS `runner=cargo-test`.
- **AC-7 CI gates.** `just ci fast` PASS. `just ci full` on the tree gives every stage the same
  status as AC-0's `ci-full-last.txt`; the only allowed difference is `bench-wanderer`, red by
  design (step 0 DoD). Stage `t=` values of `wanderer-hook-guard`, `e2e-audit`, `bench-mark`,
  `bench-sidebar`, `bench-wanderer`, `test`, `test-unit` are compared with AC-0 and a rise above
  10 % is named in PERF.md. `just ci full ci-selftest` passes with the new fixtures and golden.
  `just clippy` (all three lines) and `just fmt-check` pass.
- **AC-8 Release behaviour unchanged.** The step 0 B-8 strings diff against the AC-0 binary is
  empty: `diff <(strings target/r1-head-artifacts/inkterm-release | grep -o 'INKTERM_[A-Z0-9_]*' |
  sort -u) <(strings target/release/inkterm | grep -o 'INKTERM_[A-Z0-9_]*' | sort -u)`. `git diff
  a4d8d4f -- Cargo.toml` shows only Part B's lines (if any) and no `[profile.release]` /
  `[profile.dist]` line; `cargo test --release -p inkterm-app --test it hook_guard::` and `cargo
  test -p inkterm-app --features e2e-hooks --test it hook_guard::` pass. `git diff a4d8d4f --
  Cargo.lock` is empty. `git diff a4d8d4f --stat -- 'crates/*/src'` lists only
  `crates/inkterm-app/src/arch_rules.rs`.
- **AC-9 Build timings (D-R1-16, D-R1-25).** Two copies outside the repository, both with only
  the label patch of 5.2 step 1 in `tests/tools/timings.sh`:
  `H="$(mktemp -d /tmp/r1-head.XXXXXX)"; git archive a4d8d4f | tar -x -C "$H"` (HEAD) and
  `T="$(mktemp -d /tmp/r1-tree.XXXXXX)"; rsync -a --exclude target --exclude .git ./ "$T/"` (the
  tree with all parts). Three rounds alternating `TIMINGS_LABEL=head-r<k> "$H/tests/tools/timings.sh"`
  and `TIMINGS_LABEL=tree-r<k> "$T/tests/tools/timings.sh"` (round 2 starts with the tree), every
  run under D-R0-26 (1.9). Per row, the median of the three rounds' values. The **same threshold
  as 5.2 step 4** applies: if Part B shipped a profile, T1 and T6 are each at least 10 % below
  HEAD's median; with or without a profile, no T-row is more than 10 % above HEAD's median. A row
  above that is a regression: named in PERF.md with numbers and a cause, and step 1 is not done
  until the coordinator accepts it or it is fixed. Expected gains, reported but not gating: T2 at
  least 30 % lower (61 integration crates become 9), T7 at least 20 % lower (20 app test binaries
  become 2); T3 / T5 are not expected to move (`cargo check` emits no debug info and builds no test
  target). Results go to `docs/PERF.md` (8.1); NOT VERIFIED rows keep their loads. Both copies are
  deleted afterwards (`rm -rf "$H" "$T"`).
- **AC-10 Hygiene.** `git status --short` lists only paths of section 0 (plus the pre-existing
  `.gitignore`); `find crates -name '*.snap.new'` is empty; `git worktree list` shows one entry;
  the live-app check of step 0 section 6.2 (`pgrep -x inkterm -l; ls -l
  "$TMPDIR"/inkterm-"$(id -u)"/`) is identical before and after every run session.
- **AC-11 Shared-process stability (Part A, before Part C).** Three consecutive `just test` runs
  with cargo test (no nextest involved: Part C is not applied yet), each through the ci driver
  (`just ci full test`), all PASS with `passed`, `failed`, `ignored` equal across the three runs
  and equal to AC-0's `test` stage keys. A failure that appears in any of the three is analysed
  (tests of one crate now share one process) before Part A is committed.

Verification block (copy into the hand-off with outputs):

```
# AC-0, before the first edit
mkdir -p target/r1-head-artifacts && git rev-parse HEAD > target/r1-head-artifacts/head.txt
cargo build --release --locked --offline -q -p inkterm-app --bin inkterm && cp target/release/inkterm target/r1-head-artifacts/inkterm-release
just ci fast; cp target/ci/last.txt target/r1-head-artifacts/ci-fast-last.txt
just ci full; cp target/ci/last.txt target/r1-head-artifacts/ci-full-last.txt
# after the parts
cargo test --workspace --no-run --locked --offline 2>&1 | grep -c Executable                       # 18
cargo test -p inkterm-app --features e2e-hooks --no-run --locked --offline 2>&1 | grep -c Executable # 2
find crates -path '*/tests/*.rs' -not -path '*/tests/it/*' | wc -l                                  # 0
INSTA_UPDATE=no cargo test --locked --offline -p inkterm-term --test it t_ref:: ; find crates -name '*.snap.new' | wc -l   # pass, 0
cargo test --locked --offline -p inkterm-app --bin inkterm arch_rules::                              # pass
cargo build --release --locked --offline -q -p inkterm-app --bin inkterm
diff <(strings target/r1-head-artifacts/inkterm-release | grep -o 'INKTERM_[A-Z0-9_]*' | sort -u) \
     <(strings target/release/inkterm | grep -o 'INKTERM_[A-Z0-9_]*' | sort -u) && echo AC-8-ok
cargo test --release --locked --offline -p inkterm-app --test it hook_guard::
cargo test --locked --offline -p inkterm-app --features e2e-hooks --test it hook_guard::
git diff a4d8d4f --stat -- Cargo.lock 'crates/*/src'          # only arch_rules.rs
just ci fast && just ci full && cat target/ci/last.txt
CI_STRICT=1 CI_PATH="$PWD/target/no-nextest:/usr/bin:/bin:/usr/sbin" just ci full test   # FAIL reason=runner
just clippy && just fmt-check
git worktree list | wc -l                                      # 1
```

---

## 8. Measurement and records

### 8.1 Where the numbers go

`docs/PERF.md` gets one appended section after "Refactor baseline", nothing above it edited:

```
## Refactor step 1 (build hygiene, <date>)

Machine, rustc, cargo-nextest 0.9.152, HEAD a4d8d4f (git archive copy) vs tree (copy), cores, load rule D-R0-26.
Test binaries: 74 -> 18 (default), 20 -> 2 (app, e2e-hooks); rustdoc passes 8 -> 0; tests 1798 / 50 ignored, unchanged.
Profile: <P1 | P3 | no change>, S-R2 medians in docs/specs/refactor-step1.md section 12.

### Build timings, 3 alternating rounds, medians
| Row | HEAD median s | Tree median s | Change | Threshold / expectation | Valid rounds | Load per run | Status |

### Test stages (informational)
| Stage | Runner | Median s of 3 | Load | Status |
```

### 8.2 What is informational

The `test` / `test-unit` stage wall times (S-R1d) have no gate in step 1: they depend on the
nextest scheduling and on Metal start-up per process. They are recorded so step 12 (merge gates)
can set budgets. The T2 / T7 gains are expectations reported against their figures, not gates;
the gate is the 10 % threshold of AC-9.

---

## 9. Decisions

| # | Decision | Reason |
|---|---|---|
| D-R1-1 | Step 1 changes test layout, test manifest flags, the dev profile and the runner of `test` / `test-unit` only; no runtime code, no crate split, no dependency | Owner's migration plan (each step ships alone); step 2+ split crates |
| D-R1-2 | One integration target per crate at `tests/it/main.rs`, auto-discovered as `it`, a module list only; old file stems become module names unchanged; no `autotests = false` | matklad's "one test binary" layout (used in rust-analyzer, unverified, section 11); auto-discovery plus the guard R-T1 catches a stray `tests/foo.rs`, whereas `autotests = false` would silently not run it |
| D-R1-3 | `tests/common/mod.rs` moves to `tests/it/common/mod.rs`, declared once; per-file `mod common;` becomes `use crate::common;` | One copy of the helpers per binary instead of one per file |
| D-R1-4 | Data folders (`tests/data`, `tests/ref`) stay; the 2 source-relative `include_*!` paths gain one `../` | Smallest change; `CARGO_MANIFEST_DIR` paths keep working |
| D-R1-5 | The 73 term snapshots move to `tests/it/snapshots/it__<old name>`, `source:` header updated, bodies byte-identical | insta names files `<module>__<name>` next to the source; renaming the files keeps the tests unchanged (no `with_settings!`) |
| D-R1-6 | `doctest = false` on all 8 libraries | 0 doctests exist (8 rustdoc runs of 0 tests, verified); nextest cannot run doctests (nextest docs); common in large workspaces such as Zed (unverified, section 11) |
| D-R1-7 | `test = false` on `echo-loop`, `gen-sounds`, `trim-sounds`, `inkterm-mux` | 0 unit tests each, 4 empty test binaries linked per run |
| D-R1-8 | `arch_rules::test_layout_holds` enforces R-T1..R-T4 from `cargo metadata --no-deps` and the `tests/it/` listings, with synthetic sensitivity tests | No unchecked invariant (target architecture principle, D-R0-17); runs in `just ci fast` |
| D-R1-9 | Dev profile changes only when S-R2 shows a candidate passing the threshold of 5.2; candidates P1 and P3, P2 measured as reference; `split-debuginfo` / `incremental` not written (already the macOS dev defaults) | Measured, not assumed; the default keeps full debug info of own crates (coordinator ruling on former Q1) |
| D-R1-10 | nextest runs only `just test` and `just test-unit`; e2e, bench, hook-guard, settings, sound, audit, vttest, `bench.sh` and `images.sh` stay on cargo test | Those are serial, `--ignored`, GUI or timing runs whose parsers read libtest `--nocapture` output; nextest's no-capture mode is serial, so it gains nothing there |
| D-R1-11 | `scripts/test-run.sh` picks nextest when `cargo nextest` works, else the old cargo test lines; first log line `test-runner: ...`; stage key `runner=` | The hosted runner and a fresh machine have no nextest; the fallback keeps the gate, the key keeps it visible (coordinator ruling on former Q3: keep the fallback) |
| D-R1-12 | `.config/nextest.toml`: `nextest-version = { required = "0.9.152" }` (a minimum), `ci` profile with `fail-fast = false`, `retries = 0`, `slow-timeout` 60 s without terminate, success output immediate | Same semantics as `--no-fail-fast` and the libtest 60 s notice; no retries so flakes are not hidden; output for the silent-skip check |
| D-R1-13 | `run.sh` gets a nextest parser selected by the `test-runner:` line, real-output fixtures `fixture-nx-*`, golden lines; the libtest parser and all other stages are unchanged apart from the subject rule of D-R1-29 | Keep T-CI coverage of every parser; no stage loses its checks |
| D-R1-14 | Recipes and scripts select `--test it` plus `<file>::` module filters (20 lines, 4.6); the `e2e-audit` bootstrap line is deleted | Same tests per recipe (AC-5); `::` prevents substring collisions |
| D-R1-15 | `tests/tools/timings.sh` is not changed in the repository; T2 / T7 keep `cargo test --no-run` | The rows stay comparable with the step 0 baseline; nextest builds through the same cargo build |
| D-R1-16 | Timings for HEAD and the tree are taken in the same session, 3 alternating rounds, medians, under D-R0-26, and appended to PERF.md | The baseline was taken at `82634d8`; alternating rounds cancel machine drift |
| D-R1-17 | Spikes: S-R1 (nextest 0.9.152 behaviour, output and `--bins` build set) and S-R2 (profile candidates) run before their parts are written; results in section 12 | Same method as step 0's S-1: facts first, then code |
| D-R1-18 | Order: AC-0 capture, then A, B, C, D; each part one commit, reviewed alone; A and B do not wait for C | HEAD evidence must exist before the tree changes; C has its own blocking spike |
| D-R1-19 | Living docs (ARCHITECTURE, MAP, TESTING, CONTRIBUTING, ci.md, STACK) are updated; historical records keep old paths, with one pointer line in MAP.md | Records stay true to their date; agents reading MAP find the move |
| D-R1-20 | No nextest test groups unless S-R1 shows a nextest-only failure; then a group with the smallest `max-threads` that passes, recorded with evidence | Do not guess limits; libtest already ran each binary's tests in parallel |
| D-R1-21 | No `--test-threads` and no `RUST_TEST_THREADS` in the nextest runs | nextest's default (logical CPUs) matches libtest's default per binary |
| D-R1-22 | `mux_real.rs` self-invocation filters become `"mux_real::helper_a"` / `"mux_real::helper_b"`; this is the only test-body change of Part A; commit A greps for any other self-invocation (4.2 step 6) | Inside `it` the test path is module-qualified, so `--exact helper_a` would match nothing and `result_field` would panic (review finding, verified at `mux_real.rs:18-19,103,113`) |
| D-R1-23 | Commit C changes `audit_a016` to check `--nocapture` on the cargo test lines of `scripts/test-run.sh` and `success-output = "immediate"` in `[profile.ci]` of `.config/nextest.toml`; `bug_b_026` unchanged, ci.md table rows kept | The audit's intent (skip lines of passing tests are printed) moves with the runner; without the change Part C fails `just test` |
| D-R1-24 | Multi-filter recipes (`e2e-si`, `e2e-audit`, `bench-stroke-gpu`) and `images.sh` check each filter lists at least one test before running | A filter typo in an OR'ed list would otherwise drop tests silently |
| D-R1-25 | No `git worktree` in step 1: HEAD artefacts are captured before the first edit (AC-0); HEAD timings use `git archive a4d8d4f` extracted outside the repository; measurement copies get only a label patch of `timings.sh` (`TIMINGS_LABEL` instead of `git rev-parse`) | Coordinator ruling; an archive copy has no `.git`, so the header needs an explicit label; the repository script stays unchanged (D-R1-15) |
| D-R1-26 | `scripts/test-run.sh` compares `cargo nextest --version` with the pin 0.9.152; a mismatch runs nextest anyway and shows `runner=cargo-nextest-mismatch:<ver>`; never a silent fallback | `nextest-version.required` is only a minimum; the output grammar the parser and fixtures rely on belongs to one version |
| D-R1-27 | `ignored` means, in both runners, the number of `#[ignore]` tests in the selected set; nextest's is printed by `test-run.sh` as `test-ignored:` from `cargo nextest list --run-ignored only` with the run's selection | nextest's `skipped` mixes ignored and filtered-out tests (the soak line filters 655 of 660); one definition makes AC-6 comparable |
| D-R1-28 | `CI_STRICT=1` turns `runner=cargo-test` and `runner=cargo-nextest-mismatch:*` into FAIL `reason=runner`; off by default; switching it on is a step-12 gate decision of the overall coordinator | Coordinator ruling on former Q3 |
| D-R1-29 | libtest fail subjects of merged targets read `it::<module>::<test>`; nextest subjects `<crate>::it::<module>::<test>`; R-T4 keeps module stems unique across crates; ci.md documents both | The crate cannot be derived from `deps/it-<hash>` (every crate's target is named `it`); a unique module stem identifies the crate |
| D-R1-30 | Commit C is blocked until S-R1c's fixtures are captured from real nextest 0.9.152 output | Fixtures must come from the pinned version, not from documentation |
| D-R1-31 | If S-R1e shows `--bins` still builds `test = false` binaries, `unit` mode (both branches) selects `--lib --bin inkterm` | Keeps the binary count of AC-1 true for `test-unit` |
| D-R1-32 | One threshold for shipping a profile and for AC-9: T1 and T6 at least 10 % below the reference, no T-row more than 10 % above it | Coordinator ruling: one rule, applied the same way in the spike and in acceptance |
| D-R1-33 | S-R2 alternates P0..P3 per run, 3 rounds with rotated order, medians of rounds; if P3 ships, `[profile.debugging] inherits = "dev"` with full debug info is the lldb build | Alternation cancels drift; P3 keeps an lldb escape when own crates lose full debug info |
| D-R1-34 | `scripts/test-run.sh` initialises `rc=0` before use under `set -u` | `set -u` aborts on an unset `rc` at `exit "$rc"` |
| D-R1-35 | The hosted workflow is out of step 1's scope; pinning nextest there (`cargo install --locked --root "$HOME/.cargo-tools" --version 0.9.152 cargo-nextest`, beside `just` and `cargo-deny`, `ci.yml:64-68`, cache key extended) is follow-up F-1 | Step 1's file list does not include `.github/`; until F-1 the hosted runner shows `runner=cargo-test`, which `CI_STRICT` (off) does not fail |
| D-R1-36 | `D-R0-26` is quoted verbatim (1.9) and referenced, never restated | Coordinator ruling; one source of truth for the load rule |
| D-R1-37 | `audit_a016`'s and `mux_real`'s changes are the only test-body edits of step 1; any further one is a scope change for the coordinator | Keeps "same tests" (AC-2) auditable |

---

## 10. Coordinator rulings (2026-12-01, resolved)

The former open questions are decided; no item waits for the owner.

- Former **Q1** (debug info of own crates): own crates keep full debug info unless P1 or P3 passes
  the one threshold of 5.2; P3 (workspace `line-tables-only`, dependencies `debug = false`, plus
  `[profile.debugging]` with full debug info) was added as option (d). Recorded as D-R1-9,
  D-R1-32, D-R1-33.
- Former **Q2** (install): cargo-nextest 0.9.152 installed through Homebrew (owner-approved),
  pinned in `scripts/test-run.sh` and as the minimum in `.config/nextest.toml`. Recorded as
  D-R1-12, D-R1-26; the hosted pin is follow-up F-1 (D-R1-35).
- Former **Q3** (is nextest required): keep the fallback; `CI_STRICT=1` fails a fallback or a
  version mismatch; off by default, its use is a step-12 decision. Recorded as D-R1-11, D-R1-28.

---

## 11. Unverified statements (collected)

- insta's expected snapshot names after the move (`it__t_ref__<name>.snap`) (AC-3).
- Cargo builds `[[bin]]` targets with `test = false` for the package's integration tests
  (`CARGO_BIN_EXE_inkterm-mux`) (AC-1, AC-2 run the mux tests); whether `--lib --bins` still
  builds them as test executables (S-R1e).
- nextest 0.9.152 accepts the config of 6.2 and passes the flags of 6.3 through; `cargo nextest
  list --run-ignored only --message-format oneline` prints one line per test (S-R1a).
- The exact nextest 0.9.152 output grammar (`Summary` line, `FAIL` / `SIG*` / `TIMEOUT` / `SLOW`
  lines, indentation of captured output) (S-R1c).
- That ~1800 single-test processes, many creating a Metal device or a PTY, pass in parallel
  without contention (S-R1b).
- The S-R2 duration estimate and the expected T2 / T7 gains (measured in S-R2 and AC-9).
- That rust-analyzer and Zed use the one-test-binary layout and `doctest = false` on their crates
  (stated as the mainstream reference from memory, not re-read for this spec).

## 12. Spike results

(Filled by the builder: AC-0 capture listing, S-R2 table P0 / P1 / P2 / P3 x T1..T7 x 3 rounds
with loads and the profile decision, S-R1a-e answers, the 4.2 step 6 grep output, any test group
and any snapshot-name correction, each with the commands used.)

---

## 13. Risks

| Risk | Effect | Mitigation |
|---|---|---|
| A moved file fails to compile (path resolved at the old crate root, `common` paths) | Part A does not build | Mechanical fixes only (4.2), listed in the hand-off; AC-2 proves no test was lost |
| A test passes its own test name to a binary (as `mux_real`) | 0 tests match, the test panics or silently passes | D-R1-22 fix; 4.2 step 6 grep; AC-2 / AC-11 runs |
| A test reads the justfile, run.sh or ci.md (`audit_a016`, `bug_b_026`) | Part C fails `just test` | D-R1-23; ci.md table cells kept; the 1.4 grep lists every reader |
| Tests of one crate now share one process under cargo test | A new interaction between former separate binaries | AC-11 three consecutive runs before Part C |
| One `it` per crate recompiles all of that crate's test modules on any test-file edit (render: 10 609 lines, app 4461) | A test-only edit cycle can get slower than with one small binary | Incremental compilation; informational check in the hand-off: touch one render test file, time `cargo test -p inkterm-render --no-run` on HEAD copy and tree |
| Release stages (`wanderer-hook-guard`, `e2e-audit`, `bench-mark`, `bench-sidebar`, `bench-wanderer`) now compile the whole app `it` in release instead of one file | Those stage times can rise | Shared build across those stages; `t=` compared in AC-7 |
| Substring filters match a test in another module, or a filter matches nothing | A recipe runs extra or fewer tests | `<file>::` filters; per-filter non-zero check (D-R1-24); AC-5 |
| nextest runs each test in its own process, in parallel across crates | Metal device start-up per test, PTY or descriptor pressure | S-R1b three runs; test groups only with evidence (D-R1-20) |
| A Homebrew upgrade moves nextest past 0.9.152 | The parser meets a new output grammar | D-R1-26 mismatch key; `CI_STRICT=1` fails it; fixtures from 0.9.152 |
| Silent-skip lines not printed or indented differently | An early-return skip passes unseen | `success-output = "immediate"` (checked by `audit_a016`); `fixture-nx-silent` from a real run |
| The fallback hides a missing nextest | Two runners in use | `runner=` key; `CI_STRICT=1` (D-R1-28) |
| Less debug info | Stepping into code in lldb shows no locals | Shipped only past the threshold; P3 brings `--profile debugging`; release is unchanged |
| Libtest fail subject `it::...` hides the crate | A reader cannot tell which crate failed | R-T4 unique stems; ci.md documents the form (D-R1-29) |
| A later doctest is silently not run | Documentation example untested | R-T2 fails when `doctest` is turned back on without the runner change (6.1) |
| T2 is load-sensitive (T1 drives load1 to about 30, D-R0-31) | T2 NOT VERIFIED in a round | Three rounds; a row needs 2 valid rounds |
| Disk use of four S-R2 copies and two AC-9 copies (each with its own `target/timings`) | A full disk aborts a run | Copies outside the repository, deleted after use; S-R2 can run one copy at a time per round if space is short |

### 13.1 Follow-ups (not in step 1)

- **F-1** Hosted CI pins nextest like `just` and `cargo-deny`: `CARGO_NEXTEST_VERSION: "0.9.152"`
  in `ci.yml` `env`, `cargo install --locked --root "$HOME/.cargo-tools" --version
  "$CARGO_NEXTEST_VERSION" cargo-nextest` in the "Install just and cargo-deny" step
  (`ci.yml:64-68`), the cache key of `ci.yml:62` extended with the nextest version. `ci.yml:94-95`
  already puts `$HOME/.cargo-tools/bin` on `CI_PATH`. Until then hosted runs show
  `runner=cargo-test`.
- **F-2** Whether `CI_STRICT=1` becomes part of the merge gate (step 12).

---

## 14. Rollback

Each part is one commit, so rollback is `git revert` of that commit; there is no data or state
migration, and the shipped app is unaffected by any of them.

- **Triggers:** an unexplained AC-2 difference; any ci stage changing status against AC-0 (AC-7);
  a non-empty AC-8 diff; a T-row more than 10 % above HEAD that the coordinator does not accept; a
  test that fails under nextest but passes under cargo test and cannot be fixed by a test group;
  an AC-11 failure.
- **Part C only** (nextest trouble): revert the Part C commit; `just test` / `just test-unit` are
  back to the cargo test lines, `run.sh` to the libtest parser, the fixtures and golden to the
  Part A state, `audit_a016` to its justfile check. `.config/nextest.toml` goes with it. About 5
  minutes; verify with `just ci full ci-selftest` and `just ci fast`.
- **Part B only:** revert the `Cargo.toml` commit; the next build rebuilds with the old debug
  info (one cold build, about T1). Verify with `git diff a4d8d4f -- Cargo.toml` empty.
- **Part A:** revert restores `tests/*.rs`, `tests/common`, the snapshots, `mux_real.rs`'s
  strings, the manifests, the recipes, `bench.sh`, `images.sh` and `arch_rules.rs` (Part C must be
  reverted first because its recipes and `audit_a016` assume the new layout). Verify with AC-1 on
  the reverted tree printing 74 and `just ci fast` PASS.

## 15. Constraints for the implementer

- Step 0 section 6 applies unchanged: the live `/Applications/Inkterm.app`, its config, state,
  logs and `$TMPDIR/inkterm-<uid>/` are hands-off; every app run uses a binary from this tree with
  its own `HOME` / `TMPDIR`, hidden, `--exit-after`; no `pkill` / `killall` / `kill` by name.
- No commits, pushes or stashes without the owner's approval; **no `git worktree`** (D-R1-25);
  measurement copies only via `git archive` / `rsync` into `mktemp -d /tmp/...` directories outside
  the repository, deleted afterwards (only those directories).
- No new crate or dependency; `Cargo.lock` byte-identical. No tool installs (nextest 0.9.152 is
  already installed).
- Moves use `git mv` so history follows the files.

## 16. Definition of done

- AC-0..AC-11 met, outputs of section 7 kept in the reviewer hand-off; section 12 filled.
- `docs/PERF.md` "Refactor step 1" appended; regressions named (AC-9).
- Independent review of each part's diff against this spec.
