# Refactor step 1: build hygiene - implementation specification

Status: **draft, amendment 2 after Part A (commit `128ae48`) and the S-R1 spikes (2026-12-03).**
Step 1 of the 13-step
migration (`docs/specs/target-architecture.md`, row 1: "one `tests/it/main.rs` per crate,
`doctest = false`, a faster dev profile, nextest"). Decisions **D-R1-1..D-R1-37** (section 9) and
**D-R1-38..D-R1-139** (section 17, "Amendments after Part A"). **Where section 17 and an earlier
section differ, section 17 wins**; Parts B, C and D are built from section 17 first. No open
question remains (section 17.6).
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
| D | Docs and measurement | `docs/PERF.md` (append "Refactor step 1"), `docs/specs/ci.md` (stage texts of `test` and `test-unit`, fail-subject form, `runner=` key, `reason=runner`, amendment line; the stage table rows stay), `ARCHITECTURE.md` (hook_guard path, one invariant), `docs/MAP.md`, `docs/TESTING.md`, `CONTRIBUTING.md` (paths and commands), `docs/STACK.md` (cargo-nextest 0.9.152), `tests/tools/timings.sh` (edit: fail-loud lines, D-R1-111, D-R1-120) |

Order (D-R1-18): AC-0 capture first (before any edit), then A, then B, then C, D last. Each part
is its own commit and is reviewed on its own diff; A and B can merge without C. `.gitignore` is
not touched (`target/` already covers `target/nextest` and `target/r1-head-artifacts`).
`tests/tools/timings.sh` changes only in Part D, by the fail-loud edits of D-R1-111 and D-R1-120;
its rows and commands stay as D-R1-15 and D-R1-25 fix them (D-R1-116).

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
   "$R/$p/tests/tools/timings.sh"`; D-R1-25). The repository's `timings.sh` is not changed (amended by D-R1-116).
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
  Cargo.lock` is empty. `git diff a4d8d4f --stat -- ':(glob)crates/*/src/**'` lists only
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
git diff a4d8d4f --stat -- Cargo.lock ':(glob)crates/*/src/**'          # only arch_rules.rs
just ci fast && just ci full && cat target/ci/last.txt
CI_STRICT=1 CI_PATH="$PWD/target/no-nextest:/usr/bin:/bin:/usr/sbin" just ci full test   # FAIL reason=runner
just clippy && just fmt-check
# D0, after the D-R1-111 / D-R1-120 edits, before AC-9: the D-R1-115 block   # precheck: ok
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
| D-R1-15 | `tests/tools/timings.sh` is not changed in the repository; T2 / T7 keep `cargo test --no-run` (amended by D-R1-111 and D-R1-116: Part D adds the fail-loud edits; rows and commands unchanged) | The rows stay comparable with the step 0 baseline; nextest builds through the same cargo build |
| D-R1-16 | Timings for HEAD and the tree are taken in the same session, 3 alternating rounds, medians, under D-R0-26, and appended to PERF.md | The baseline was taken at `82634d8`; alternating rounds cancel machine drift |
| D-R1-17 | Spikes: S-R1 (nextest 0.9.152 behaviour, output and `--bins` build set) and S-R2 (profile candidates) run before their parts are written; results in section 12 | Same method as step 0's S-1: facts first, then code |
| D-R1-18 | Order: AC-0 capture, then A, B, C, D; each part one commit, reviewed alone; A and B do not wait for C | HEAD evidence must exist before the tree changes; C has its own blocking spike |
| D-R1-19 | Living docs (ARCHITECTURE, MAP, TESTING, CONTRIBUTING, ci.md, STACK) are updated; historical records keep old paths, with one pointer line in MAP.md | Records stay true to their date; agents reading MAP find the move |
| D-R1-20 | No nextest test groups unless S-R1 shows a nextest-only failure; then a group with the smallest `max-threads` that passes, recorded with evidence | Do not guess limits; libtest already ran each binary's tests in parallel |
| D-R1-21 | No `--test-threads` and no `RUST_TEST_THREADS` in the nextest runs | nextest's default (logical CPUs) matches libtest's default per binary |
| D-R1-22 | `mux_real.rs` self-invocation filters become `"mux_real::helper_a"` / `"mux_real::helper_b"`; this is the only test-body change of Part A; commit A greps for any other self-invocation (4.2 step 6) | Inside `it` the test path is module-qualified, so `--exact helper_a` would match nothing and `result_field` would panic (review finding, verified at `mux_real.rs:18-19,103,113`) |
| D-R1-23 | Commit C changes `audit_a016` to check `--nocapture` on the cargo test lines of `scripts/test-run.sh` and `success-output = "immediate"` in `[profile.ci]` of `.config/nextest.toml`; `bug_b_026` unchanged, ci.md table rows kept | The audit's intent (skip lines of passing tests are printed) moves with the runner; without the change Part C fails `just test` |
| D-R1-24 | Multi-filter recipes (`e2e-si`, `e2e-audit`, `bench-stroke-gpu`) and `images.sh` check each filter lists at least one test before running | A filter typo in an OR'ed list would otherwise drop tests silently |
| D-R1-25 | No `git worktree` in step 1: HEAD artefacts are captured before the first edit (AC-0); HEAD timings use `git archive a4d8d4f` extracted outside the repository; measurement copies get only a label patch of `timings.sh` (`TIMINGS_LABEL` instead of `git rev-parse`) | Coordinator ruling; an archive copy has no `.git`, so the header needs an explicit label; the repository script stays unchanged (D-R1-15) (amended by D-R1-116) |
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

### S-R2 record (2026-12-03, 3 rotated rounds, copies /tmp/r1-s2.2QGpoE, D-R0-26, load1 before each run < 5.0 on 10 cores)

| Profile | Row | r1 s | r2 s | r3 s | r4 s | Median s | vs P0 % | Loads (before,after per run) | Status |
|---|---|---|---|---|---|---|---|---|---|
| P0 | T1 | 72.94 | 76.21 | 73.76 | - | 73.76 | - | 2.80,16.28; 3.97,15.52; 4.47,16.09 | ok |
| P0 | T2 | 33.35 | 28.36 | 26.47 | - | 28.36 | - | 4.77,20.80; 4.97,18.16; 4.73,14.35 | ok |
| P0 | T3 | 0.53 | 0.53 | 0.50 | - | 0.53 | - | 4.96,4.72;4.72,4.72;4.72,4.72; 4.69,4.69;4.69,5.04;4.79,4.79; 4.95,4.63;4.63,4.63;4.63,4.63 | ok |
| P0 | T4 | 1.03 | 1.00 | 1.01 | - | 1.01 | - | 4.72,4.72;4.72,4.42;4.42,4.42; 4.79,4.79;4.79,4.65;4.65,4.65; 4.63,4.42;4.42,4.42;4.42,4.42 | ok |
| P0 | T5 | 0.65 | 0.64 | 0.64 | - | 0.64 | - | 4.42,4.42;4.42,4.42;4.42,4.42; 4.65,4.65;4.65,4.65;4.65,4.65; 4.42,4.42;4.42,4.42;4.42,4.15 | ok |
| P0 | T6 | 1.44 | 1.38 | 1.38 | - | 1.38 | - | 4.31,4.31;4.31,4.31;4.31,4.29; 4.90,4.90;4.90,4.90;4.90,4.75; 4.15,4.15;4.15,4.15;4.15,4.05 | ok |
| P0 | T7 | 1.51 | 1.40 | 1.42 | - | 1.42 | - | 4.29,4.82;4.82,4.82;4.82,4.82; 4.75,4.75;4.75,4.53;4.53,4.53; 4.05,4.13;4.13,4.13;4.13,4.13 | ok |
| P1 | T1 | 68.80 | 66.65 | 63.60 | - | 66.65 | -9.6 | 4.88,19.07; 4.87,28.24; 4.44,18.59 | ok |
| P1 | T2 | 25.56 | 23.44 | 24.84 | - | 24.84 | -12.4 | 4.80,16.17; 4.74,9.65; 4.64,10.10 | ok |
| P1 | T3 | 0.67 | 0.50 | 0.50 | - | 0.50 | -5.7 | 4.97,4.89;4.89,4.89;4.89,4.89; 4.72,4.72;4.72,4.72;4.72,4.72; 4.72,4.72;4.72,4.72;4.72,4.72 | ok |
| P1 | T4 | 1.02 | 1.00 | 1.02 | - | 1.02 | 1.0 | 4.89,4.66;4.66,4.66;4.66,4.66; 4.72,4.72;4.72,4.58;4.58,4.58; 4.50,4.50;4.50,4.50;4.50,4.50 | ok |
| P1 | T5 | 0.68 | 0.65 | 0.64 | - | 0.65 | 1.6 | 4.66,4.66;4.66,4.66;4.66,4.45; 4.58,4.58;4.58,4.58;4.58,4.77; 4.50,4.22;4.22,4.22;4.22,4.22 | ok |
| P1 | T6 | 1.41 | 1.38 | 1.38 | - | 1.38 | 0.0 | 4.45,4.45;4.45,4.33;4.33,4.33; 4.77,4.77;4.77,4.77;4.77,4.63; 4.22,4.22;4.22,4.12;4.12,4.12 | ok |
| P1 | T7 | 1.41 | 1.41 | 1.41 | - | 1.41 | -0.7 | 4.33,4.46;4.46,4.46;4.46,4.46; 4.63,4.66;4.66,4.66;4.66,4.66; 4.19,4.19;4.19,4.19;4.19,4.02 | ok |
| P2 | T1 | 61.84 | 59.71 | 61.98 | - | 61.84 | -16.2 | 4.19,10.63; 4.53,11.50; 4.49,12.14 | ok |
| P2 | T2 | 21.87 | 21.01 | 22.30 | - | 21.87 | -22.9 | 4.78,10.16; 4.69,8.44; 4.75,10.42 | ok |
| P2 | T3 | 0.50 | 0.50 | 0.51 | - | 0.50 | -5.7 | 4.72,4.72;4.72,4.72;4.72,4.72; 4.68,4.68;4.68,4.68;4.68,4.55; 4.74,4.74;4.74,4.74;4.74,4.92 | ok |
| P2 | T4 | 1.00 | 1.01 | 1.03 | - | 1.01 | 0.0 | 4.50,4.50;4.50,4.50;4.50,4.50; 4.55,4.55;4.55,4.55;4.55,4.58; 4.92,4.92;4.92,4.92;4.92,5.01 | ok |
| P2 | T5 | 0.65 | 0.67 | 0.65 | - | 0.65 | 1.6 | 4.50,4.50;4.50,4.30;4.30,4.30; 4.58,4.58;4.58,4.58;4.58,4.58; 4.69,4.69;4.69,4.69;4.69,4.69 | ok |
| P2 | T6 | 1.37 | 1.37 | 1.37 | - | 1.37 | -0.7 | 4.30,4.30;4.30,4.27;4.27,4.27; 4.58,4.38;4.38,4.38;4.38,4.38; 4.70,4.70;4.70,4.70;4.70,4.70 | ok |
| P2 | T7 | 1.41 | 1.39 | 1.40 | - | 1.40 | -1.4 | 4.33,4.33;4.33,4.33;4.33,4.33; 4.97,4.97;4.97,4.97;4.97,6.73; 4.97,4.97;4.97,4.81;4.81,4.81 | ok |
| P3 | T1 | 56.24 | 55.10 | 56.12 | - | 56.12 | -23.9 | 4.06,10.15; 4.70,10.36; 4.81,14.63 | ok |
| P3 | T2 | 19.84 | 19.97 | 20.04 | - | 19.97 | -29.6 | 4.81,7.72; 4.86,6.73; 4.71,10.12 | ok |
| P3 | T3 | 0.50 | 0.51 | 0.50 | - | 0.50 | -5.7 | 4.97,4.97;4.97,4.65;4.65,4.65; 4.98,4.66;4.66,4.66;4.66,4.66; 4.94,4.94;4.94,4.94;4.94,4.94 | ok |
| P3 | T4 | 0.99 | 1.02 | 0.98 | - | 0.99 | -2.0 | 4.65,4.65;4.65,4.65;4.65,4.60; 4.66,4.66;4.66,5.65;4.90,4.90; 4.86,4.86;4.86,4.86;4.86,4.86 | ok |
| P3 | T5 | 0.65 | 0.68 | 0.64 | - | 0.65 | 1.6 | 4.60,4.60;4.60,4.60;4.60,4.60; 4.90,4.90;4.90,4.90;4.90,4.83; 4.86,4.86;4.86,4.71;4.71,4.71 | ok |
| P3 | T6 | 1.36 | 1.43 | 1.36 | - | 1.36 | -1.4 | 4.60,4.63;4.63,4.63;4.63,4.63; 4.83,4.83;4.83,4.60;4.60,4.60; 4.71,4.71;4.71,5.61;4.83,4.83 | ok |
| P3 | T7 | 1.40 | 1.51 | 1.40 | - | 1.40 | -1.4 | 4.68,4.68;4.68,4.68;4.68,4.87; 4.74,4.74;4.74,4.74;4.74,5.64; 4.83,4.68;4.68,4.68;4.68,4.68 | ok |

Decision: no change (5.2 step 5: neither P1 nor P3 passes; Part B is empty)

### Runner comparison (D-R1-59; 2026-12-03, `target/r1-runner.sh`, evidence `target/r1-runner/runs.txt` and `outcome.txt`)

```
median stage=test ct=78 nx=110 ratio=1.4103 outcome=cargo
median stage=test-unit ct=36 nx=29 ratio=0.8056 outcome=nextest
```

loads: counted load_before 2.97-4.57, cores=10, 16/16 runs PASS, 12/12 counted

Decision: O-unit (test stays cargo test; test-unit runs on nextest)

### AC-9 build timings (D-R1-119)

| Row | HEAD r1 r2 r3 | HEAD median | tree r1 r2 r3 | tree median | tree vs HEAD % |
|---|---|---|---|---|---|
| T1 | 75.52 73.98 74.26 | 74.26 | 71.65 74.74 73.63 | 73.63 | -0.8 |
| T2 | 31.78 32.28 32.57 | 32.28 | 28.05 27.10 27.46 | 27.46 | -14.9 |
| T3 | 0.50 0.52 0.76 | 0.52 | 0.49 0.50 0.49 | 0.49 | -5.8 |
| T4 | 1.00 1.02 1.01 | 1.01 | 1.00 1.01 1.00 | 1.00 | -1.0 |
| T5 | 0.65 0.66 0.64 | 0.65 | 0.64 0.65 0.65 | 0.65 | +0.0 |
| T6 | 1.38 1.38 1.39 | 1.38 | 1.40 1.38 1.38 | 1.38 | +0.0 |
| T7 | 1.44 1.43 1.45 | 1.44 | 1.40 1.41 1.40 | 1.40 | -2.8 |

loads: load_before 1.68-4.91, cores=10, rounds 3

Decision: AC-9 PASS ("with or without a profile, no T-row is more than 10 % above HEAD's median"; no profile shipped, so the T1 / T6 profile gate does not apply)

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
- **F-3** Comment-only commit: the 24 stale `--test <file>` / `tests/<file>.rs` comment lines of
  D-R1-48 (11 in `crates/*/tests/it/`, 13 in `crates/*/src`) become `--test it <file>::` /
  `tests/it/<file>.rs`; no test name, body or ignore state changes.
- **F-4** If `just test` stays on cargo test (D-R1-59), find why nextest is about 1.6x slower for
  the full suite (one process per test; Metal device and PTY start-up first) before step 12 sets
  test budgets.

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

---

## 17. Amendments after Part A

Written 2026-12-03 by the coordinator's spec writer, against commit `128ae48` (Part A), the
notes `target/step1-progress.md` and `docs/specs/refactor-step1-progress.md`, the logs
`target/r1-*` and the S-R1 logs `target/r1-s1/*`. **Owner rule (in force from 2026-12-03): the
spec decides everything before the build** (names, paths, types and formats, errors and limits,
edge cases, test cases with expected results, acceptance numbers); the developer never chooses.
A point this section does not close is a gap: the developer stops and reports it.

Evidence marks: **(verified)** = read in the commit, a file or a log named in the line;
**(unverified)** = not yet run.

### 17.1 Look-back: decisions taken during AC-0 and Part A that the spec did not cover

| # | What the developer chose | Coordinator ruling |
|---|---|---|
| D-R1-38 | `mod common;` stood on **15** lines, not 10 (render 8: `model_vs_render`, `t_fall`, `t_gold`, `t_lottie`, `t_multipane`, `t_render_config`, `t_stroke`, `t_wanderer`; mux 3: `inproc`, `mux_real`, `sec`; workspace 4: `t_sb_apply`, `t_sb_hit`, `t_sb_layout`, `t_sb_narrow`). The 8 render lines became `use crate::common;`; in the 7 files that also had `use common::...` the `mod common;` line was dropped and only `use crate::common::...` kept, because a separate `use crate::common;` would be unused (verified: `git show -M 128ae48`). | **Accepted**: smallest change, no test body touched. Corrects the counts in section 0, 1.4 and 4.2 item 1. |
| D-R1-39 | Path fixes went into `docs/STACK.md` (`:695`, `:802`, `:818`) and `docs/PERF.md` (`:322`, `:381-382`) in commit A, although section 0 gives both files to Part D (verified: `128ae48` diff). | **Accepted**: path-only, living docs (D-R1-19). Consequences: 8.1 "nothing above it edited" now reads "nothing above it edited by Part D"; Part D's STACK.md edit is only the toolchain row of D-R1-90. |
| D-R1-40 | `docs/DEVIATIONS.md` and `docs/SECURITY-AUDIT.md` keep `tests/<file>.rs` paths as history. | **Accepted**: both are records. `docs/SECURITY-AUDIT.md` joins the historical list of 4.7. |
| D-R1-41 | AC-4 negatives used stems `extra` (R-T1, `crates/inkterm-app/tests/extra.rs`) and `t_sec` (R-T4, `crates/inkterm-app/tests/it/t_sec.rs`, the stem term uses), both in **inkterm-app**, not inkterm-input as AC-4 says (verified: `target/r1-a-ac4.txt`, lines 1, 27-28, 39, 65). | **Accepted**: equivalent. AC-4 now names these two paths; a re-run uses them. |
| D-R1-42 | Part A ran before the S-R1 spikes; S-R1 then ran without Part B (S-R2 is still open). | **Accepted, no conflict**: D-R1-17 binds each spike to its own part (S-R1 -> C, S-R2 -> B), and 6.5 requires Part A applied. S-R1's grammar and behaviour results do not depend on the dev profile; S-R1d's timings are superseded by the runner comparison of D-R1-59, which runs after Part B. D-R1-17 is read this way from now on. |
| D-R1-43 | The negative evidence of the per-filter loop (D-R1-24) is a copy `target/r1-neg/justfile` whose three loops carry `nope_zzz::` / `t_stroke::nope_zzz`, instead of reverted in-tree edits (verified: `diff target/r1-neg/justfile justfile`, lines 220, 260, 293). The outputs of those runs were not saved (`target/r1-ac5.txt` holds only the positive counts). | **Method accepted** (tree untouched). **Correction:** the evidence is NOT VERIFIED until re-run once during Part C's verification: `for r in e2e-si bench-stroke-gpu e2e-audit; do just --justfile target/r1-neg/justfile --working-directory . "$r"; echo "rc=$?"; done 2>&1 \| tee target/r1-ac5-neg.txt`. Expected: the lines `e2e-si: filter nope_zzz:: matches no test`, `bench-stroke-gpu: filter t_stroke::nope_zzz matches no test`, `e2e-audit: filter nope_zzz:: matches no test`, each followed by `rc=1`, and no `running` line of libtest. |
| D-R1-44 | `images.sh` term line: cargo takes one positional filter before `--`, so it reads `cargo test -p inkterm-term --test it -- t_img:: t_img_core::` (verified: `tests/tools/m5/images.sh`, commit diff). | **Accepted**; 4.6 row 19 is corrected to this form. The render line keeps its single positional filter `t_images::`. |
| D-R1-45 | AC-1's `find crates -path '*/tests/*.rs' -not -path '*/tests/it/*'` also matches the 9 files of `crates/inkterm-term/src/tests/`; the developer added `-not -path '*/src/*'`. | **Accepted**; AC-1 and the verification block now read `find crates -path '*/tests/*.rs' -not -path '*/tests/it/*' -not -path '*/src/*' \| wc -l` -> `0`. |
| D-R1-46 | AC-2's doctest proof: an explicit `cargo test --workspace --doc` still prints 8 `running 0 tests` blocks; the developer used a plain `cargo test`, which shows no `Doc-tests` section. | **Accepted**; the AC-2 check becomes `cargo test --workspace --locked --offline -- --list 2>&1 \| grep -c 'Doc-tests'` -> `0`. |
| D-R1-47 | `arch_rules` got 4 sensitivity tests (`clean_layout_has_no_violation`, `a_second_test_target_is_r_t1`, `a_lib_with_doctests_is_r_t2_and_a_testing_bin_is_r_t3`, `the_same_module_stem_in_two_members_is_r_t4`, module `arch_rules::layout_sensitivity`) plus `test_layout_holds`: 5 new tests in the `inkterm` bin (verified: `crates/inkterm-app/src/arch_rules.rs:745-819`, `target/r1-a-ac4.txt` "running 14 tests"). | **Accepted** (R-T3 is covered too). Every count after Part A is HEAD + 5: default build 1803 listed / 50 ignored, `-p inkterm-app --features e2e-hooks` 760 / 55, `-p inkterm-app --features soak --bin inkterm` 665 / 3; stage `test` passed=1758 failed=0 ignored=50 (AC-0: 1753), `test-unit` passed=1121 failed=0 ignored=4 (AC-0: 1116) (verified: `target/r1-a-ci-full.txt`, `target/r1-a-ci-fast.txt`). AC-2 now reads: the tree listing equals the AC-0 listing plus exactly these five `inkterm-app` names, in each of the three builds. |
| D-R1-48 | Stale `--test <file>` / `tests/<file>.rs` text was left in comments of moved files (11 lines in `crates/*/tests/it/`: `ui_selftest_e2e.rs:3,9` (line 9 is an `#[ignore = "..."]` reason), `audit_e2e_features.rs:17`, `audit_e2e_settings.rs:8,10`, `sidebar_gallery_e2e.rs:11`, `inproc.rs:78`, `t_contrast.rs:5`, `audit_b_protocols.rs:7`, `t_multipane.rs:1611`, `t_gold.rs:7`) and in 13 comment lines of `crates/*/src` (verified: grep of 2026-12-03). | **Accepted for step 1**: `src/` is frozen by section 3 and 4.2 allowed no comment edits. New follow-up **F-3** (13.1): one comment-only commit after step 1 rewrites these 24 lines to `--test it <file>::` / `tests/it/<file>.rs`; no test name, body or ignore state changes. |
| D-R1-49 | Commit A also added this spec file (`docs/specs/refactor-step1.md`), which section 0 does not list. | **Accepted.** Rule from now on: each later amendment of this spec is committed together with the next part's commit (B, or C if B is empty, else D). `docs/specs/refactor-step1-progress.md` stays untracked and is never committed (D-R1-99). |
| D-R1-50 | AC-0 also wrote `liveapp-before.txt` and a copy of the artefacts to `~/.local/share/inkterm-refactor/r1-head-artifacts/`; the aborted S-R2 left `/tmp/r1-s2.4qVQjm` because the tool refused `rm -rf`. | **Accepted.** Cleanup rule for every measurement copy of step 1: `rm -rf -- "<the exact mktemp path>"`; if the tool refuses, the hand-off lists that exact command for the owner and the work goes on; an old copy is never reused (S-R2 builds fresh copies, D-R1-64). **Addition (2026-12-03):** each S-R2 or AC-9 run makes its copies in a fresh `mktemp -d /tmp/r1-s2.XXXXXX` (S-R2) or `mktemp -d /tmp/r1-head.XXXXXX` / `mktemp -d /tmp/r1-tree.XXXXXX` (AC-9); stale copies from earlier attempts are listed in the hand-off for the owner's cleanup and are never reused. |

### 17.2 S-R1 results and coordinator rulings (2026-12-03)

S-R1a-e are done (verified: `docs/specs/refactor-step1-progress.md` "S-R1", logs
`target/r1-s1/a.log`, `b1..b3.log`, `c-*.log`, `d*.log`, `e-*.txt`). Section 12 gets these
answers verbatim from that note. Decisions:

- **D-R1-51 Summary grammar and counts (nextest 0.9.152).** The line is
  `^ +Summary \[ *[0-9.]+s\] <N> tests? run: <item>(, <item>)*$`, each `<item>` = `<count> <word>`
  optionally followed by one parenthesised note (`(1 slow)`); words seen: `passed`, `failed`,
  `timed out`, `skipped`; a zero count is omitted; the singular reads `1 test run`.
  `passed=` = sum of `passed`; **`failed=` = sum of every other word except `skipped`**
  (`failed`, `timed out`, and any word not seen in S-R1c, so an unknown outcome makes the stage
  FAIL loudly); `skipped` is never used (it mixes ignored and filtered-out tests, D-R1-27).
  Summed over every Summary line of the log (`all` mode has two). Code: D-R1-73.
- **D-R1-52 Deduplication.** nextest prints each `FAIL`, `SIG<name>` and `TIMEOUT` line twice (in
  the stream and again after the Summary, `final-status-level = "fail"`). The parser reads status
  lines only inside a run segment: from a `^ +Starting [0-9]+ tests? across ` line to the next
  `^ +Summary \[` line. Lines after a Summary are never read. Code: D-R1-74.
- **D-R1-53 Subject.** A nextest status line ends in `<binary-id> <test name>` separated by one
  space (`fx-term::it t_ref::sgr`, `inkterm-app::bin/inkterm x::y`, a lib unit test
  `fx-term tests::unit_ok`), not `::`. This replaces the `<binary-id>::<test>` form of 6.4,
  D-R1-29 and 13; ci.md documents the line form (D-R1-89 E5). The `fail` record of `last.txt` is
  space-separated and `add_fail` squashes blanks to `_`, so the record joins the two parts with
  **`@`** (`fail test test fx-term::it@t_ref::sgr <log>:<n>`), decided by D-R1-106. The libtest subject stays `it::<module>::<test>` (D-R1-29).
- **D-R1-54 Exit codes.** nextest exits 100 with `error: test run failed` after a failed run and
  4 with `error: no tests to run` after an empty selection (the Summary line still prints, `0
  tests run: 0 passed, <k> skipped`); a bad config exits 92 / 96 before any `Starting` line.
  `scripts/test-run.sh` maps every non-zero exit to its own `rc=1`, so a stage never sees 4 or 100;
  the judge works from the text: an empty selection is `reason=no-tests` (D-R1-73); a run that
  never printed `Starting` (config or build error) is FAIL with the generic record
  `fail <stage> exit code=1 <log>:<last non-empty line>` (today's fallback record, no new reason).
- **D-R1-55 Silent skips.** Under nextest a skip line is indented in the captured-output block on
  a line of its own; the pattern prefix is `^[[:space:]]*` instead of `LIBTEST_PREFIX`
  (`^[[:space:]]*skipped: ZDOTDIR is set in the test environment` matches
  `    skipped: ZDOTDIR is set in the test environment (run with env -i)`). Code: D-R1-75.
- **D-R1-56 Fallback PATH (spec defect of S-R1d).** A `CI_PATH` holding only the symlink
  directory has no `bash`, `awk`, `grep` (exit 127). The forced fallback is always
  `CI_PATH="$PWD/target/no-nextest:/usr/bin:/bin:/usr/sbin"` (no `/opt/homebrew/bin`, which holds
  `cargo-nextest`), with the directory made by
  `mkdir -p target/no-nextest && for t in cargo rustc rustdoc cargo-clippy clippy-driver rustfmt cargo-fmt just cargo-deny node; do ln -sf "/opt/homebrew/bin/$t" "target/no-nextest/$t"; done`;
  (`node` because `t_lottie` runs `scripts/lottie-bake-fail.mjs` with it, `t_lottie.rs:707`); check:
  `ls target/no-nextest | wc -l` -> `10`;
  `env -i PATH="$PWD/target/no-nextest:/usr/bin:/bin:/usr/sbin" /bin/bash -c 'command -v cargo-nextest'` prints nothing (exit 1); and
  `env -i PATH="$PWD/target/no-nextest:/usr/bin:/bin:/usr/sbin" HOME="$HOME" /bin/bash -c 'cargo nextest --version'` exits non-zero (`error: no such command: nextest`) (L1).
  This replaces the PATH text of 6.5 S-R1d, AC-6 (b) and the verification block line `CI_STRICT=1 CI_PATH=...`.
- **D-R1-57 Expected numbers after Part A** (replace every older figure of 6.5, 7 and 8):
  `cargo nextest list --workspace` 1803 tests (1753 run + 50 ignored; S-R1b "1753 tests run: 1753
  passed, 50 skipped"); soak selection (`-p inkterm-app --features soak --bin inkterm -E
  'test(/^soak::/)'`) 5 tests, 0 ignored, so its line prints `test-ignored: 0` (AC-0's "3" were
  ignored non-soak tests of the bin); unit selection `--workspace --lib --bin inkterm` 1121 run,
  4 ignored (`test-ignored: 4`). Stage keys under either runner: `test` passed=1758 failed=0
  ignored=50; `test-unit` passed=1121 failed=0 ignored=4.
- **D-R1-58 Unit selection (D-R1-31 applied).** S-R1e: `--lib --bins` still builds the four
  `test = false` binaries (13 `Executable` lines; `--lib --bin inkterm`: 9) (verified:
  `target/r1-s1/e-bins.txt`, `e-bin1.txt`). In every outcome of D-R1-59 the unit tests run with
  exactly one of:
  `cargo nextest run --workspace --lib --bin inkterm --locked --offline --profile ci --no-fail-fast`
  (counted by `cargo nextest list --workspace --lib --bin inkterm --locked --offline --run-ignored only --message-format oneline`)
  or `cargo test --workspace --locked --offline --lib --bin inkterm --no-fail-fast -- --nocapture`.
  AC-1 gains: `cargo test --workspace --lib --bin inkterm --no-run --locked --offline 2>&1 | grep -c Executable` -> `9`.
- **D-R1-59 Runner comparison and per-recipe adoption (coordinator ruling, 2026-12-03).** S-R1d
  (informational, load1 5-12, not D-R0-26) gave `test` nextest 130 / 116 / 117 s vs cargo test
  76 / 74 / 74 s (about 1.6x slower) and `test-unit` 30 / 29 / 30 s vs 37 / 36 / 37 s. Ruling: a
  runner comparison under D-R0-26 decides each recipe separately; **nextest is used for a recipe
  only if its median stage time is at most 5 % above the cargo test median**
  (`median_nx <= 1.05 * median_ct`, computed by `awk`, no rounding); otherwise that recipe stays
  on cargo test with `--nocapture` as today. The measurement is part of AC-9 (its results are
  printed in PERF.md with AC-9's) but **runs before commit C** (step C2 of D-R1-68), because its
  outcome decides what commit C contains. Procedure:
  1. Preconditions: Part B committed or declared empty; the "both" files of D-R1-85 written into
     the working tree uncommitted (C1); `just ci full ci-selftest` PASS; the fallback directory of
     D-R1-56 made and checked.
  2. Runners: NX = default `CI_PATH` (unset); CT = `CI_PATH` of D-R1-56. Stages: `test` (`just ci
     full test`) and `test-unit` (`just ci fast test-unit`).
  3. Warm-up, not counted: each of the four (runner, stage) pairs once, in the order NX-test,
     CT-test, NX-unit, CT-unit.
  4. Three rounds. Order: round 1 and 3: NX-test, CT-test, NX-unit, CT-unit; round 2: CT-test,
     NX-test, CT-unit, NX-unit.
  5. Validity (D-R0-26, 1.9): before each run sample `load1="$(sysctl -n vm.loadavg | awk '{print $2}')"`
     and `cores="$(sysctl -n hw.logicalcpu)"`; the run starts only when `load1 < cores / 2` and
     `pgrep -x cargo` and `pgrep rustc` print nothing; otherwise wait 30 s and sample again, at most
     20 samples (10 minutes); then the run is skipped as NOT VERIFIED and retried once at the end
     of the same round under the same rule. After each run sample load1 again (recorded, not a
     condition: D-R0-26 uses the smaller sample, which is the one before).
  6. The value is the `t=` of the stage line in `target/ci/last.txt`. A run counts only when that
     line is PASS with the D-R1-57 keys and `runner=nextest` (NX) or `runner=cargo-test` (CT); a
     run that is not PASS is not counted, **not retried**, and the comparison goes on; that pair
     then has fewer than 3 counted values and ends NOT VERIFIED under step 8, so the recipe stays
     on cargo test; the failure is reported to the coordinator as a finding (CP5). A warm-up run
     of step 3 that is not PASS stops the comparison: back to C1, report to the coordinator.
  7. Every run appends one line to `target/r1-runner/runs.txt`:
     `round=<k> runner=<nx|ct> stage=<test|test-unit> t=<s> load_before=<x> load_after=<y> cores=<n> status=<PASS|FAIL|NOT-VERIFIED> counted=<0|1>`.
  8. Per (runner, stage): the median of the counted values (3 values: the middle one). A stage
     with fewer than 3 counted values for either runner is **NOT VERIFIED and stays on cargo
     test**.
  9. Outcome = which of `test` and `test-unit` pass the 5 % rule: **O-both**, **O-unit** (only
     `test-unit`), **O-all** (only `test`), **O-none**. Expected from S-R1d (not a prediction to
     rely on): O-unit. The files of each outcome are fixed in D-R1-85. Results go to section 12 and
     to the PERF.md table of D-R1-88.
- **D-R1-60 TMPDIR outside the work tree (added to S-R1c and to every nextest or cargo run of
  step 1 outside `just ci`).** `TMPDIR` (and `HOME`) of a manual spike run must be outside any git
  work tree: with `TMPDIR` inside the repository, `t_lottie::assets_notice` fails its "nogit" case
  (`crates/inkterm-render/tests/it/t_lottie.rs:874`, a `tempfile::TempDir` that must not be inside
  a work tree) (verified: `target/r1-s1/b1-tmpdir-in-repo.log`). Use
  `mktemp -d /tmp/r1-<name>.XXXXXX` for both. `just ci` already does this (`/tmp/ikci.XXXXXX`).

### 17.3 Part B: closed choice points

- **D-R1-61 Exact `Cargo.toml` text.** Each candidate replaces lines 110-112 (the
  `[profile.dev.package."*"]` block, comment included) and nothing else.
  P1:
  ```toml
  [profile.dev.package."*"]
  # Dependencies (font rasteriser, shader compiler) are unusably slow unoptimised. Line tables only
  # for them: faster dev builds; own crates keep full debug info (refactor step 1, D-R1-9, S-R2).
  opt-level = 2
  debug = "line-tables-only"
  ```
  P2 (reference, never shipped): P1's block followed by a blank line and
  `[profile.dev]` / `debug = "line-tables-only"`.
  P3:
  ```toml
  [profile.dev]
  # Refactor step 1 (D-R1-9, D-R1-33, S-R2): line tables for own crates, none for dependencies;
  # full debug info for lldb comes from `cargo build --profile debugging`.
  debug = "line-tables-only"

  [profile.dev.package."*"]
  # Dependencies (font rasteriser, shader compiler) are unusably slow unoptimised.
  opt-level = 2
  debug = false

  [profile.debugging]
  # lldb builds (`cargo build --profile debugging`, output in target/debugging): dev with full debug info.
  inherits = "dev"
  debug = true

  [profile.debugging.package."*"]
  opt-level = 2
  debug = true
  ```
  (`[profile.debugging.package."*"]` repeats `opt-level = 2` so the debugging build never depends
  on whether Cargo copies package overrides through `inherits`; unverified either way, so written
  out.)
- **D-R1-62 Threshold arithmetic (5.2 step 4, AC-9).** With the medians as `timings.sh` prints
  them (seconds, 2 decimals): "at least 10 % below P0" = `(P0 - Pk) / P0 >= 0.10`; "more than 10 %
  above P0" = `(Pk - P0) / P0 > 0.10`; computed with `awk`, the ratio is not rounded. The same
  formulas with HEAD in place of P0 serve AC-9. **5.2 step 5, "both pass" (CP2):** ship P3
  only when `(P1 - P3) / P1 >= 0.10` holds for the T1 medians **and** for the T6 medians
  (same `awk`, no rounding); otherwise ship P1.
- **D-R1-63 Missing values.** A row of a profile is NOT VERIFIED when fewer than 2 of its rounds
  are valid. If after the 3 rounds any row of P0, P1 or P3 is NOT VERIFIED, **one** extra round 4
  runs all four profiles in the order P3 P0 P1 P2; the median is then taken over the valid values
  of rounds 1-4. **Every median of step 1 over valid values (5.2 step 3, AC-9, D-R1-59) is
  computed by `timings.sh`'s `median` function** (`tests/tools/timings.sh:34`): 3 values -> the
  middle one; 2 or 4 values -> the mean of the two middle values, printed with 2 decimals (CP1). A
  candidate passes only when all 7 of its rows **and** all 7 of P0's rows are verified and the
  rule holds; otherwise it does not pass. P2's verification never blocks a decision.
- **D-R1-64 S-R2 run.** Fresh copies (never `/tmp/r1-s2.4qVQjm`): the commands of 5.2 step 1 with
  the candidate text of D-R1-61; the copy directory is written to `target/r1-s2-dir.txt`; the
  driver is `target/r1-s2-run.sh` as it exists (rounds 1-3 rotated as 5.2 step 2), plus round 4
  of D-R1-63 when needed, writing `target/step1-s2/<P>-r<k>.txt` and
  `target/step1-s2/progress.txt`. Before **each** `timings.sh` run the driver applies the wait rule of D-R1-59 step 5 (sample
  every 30 s, at most 20 samples); when the wait is exhausted, S-R2 **stops** (no retry, no
  skipped run) and the developer reports the samples to the coordinator (CP3); inside a run
  `timings.sh` applies its own per-run rule. The owner is asked beforehand to close heavy apps. Copies are removed by D-R1-50 afterwards.
- **D-R1-65 Section 12 S-R2 record.** One table:
  `| Profile | Row | r1 s | r2 s | r3 s | r4 s | Median s | vs P0 % | Loads (before,after per run) | Status |`
  with one line per profile and row (28 lines), `vs P0 %` = `(Pk - P0) / P0 * 100` with one
  decimal, `-` for P0 itself and for a missing value, Status `ok` or `NOT VERIFIED`; then one line
  `Decision: <P1 | P3 | no change> (<the 5.2 step 5 branch that applied>)`.
- **D-R1-66 Commit B.** Only when P1 or P3 ships. Content: `Cargo.toml` (D-R1-61 text),
  `CONTRIBUTING.md` (only with P3, D-R1-67), this spec (sections 12 and 17), nothing else.
  Message subject `refactor: step 1 part B, dev profile <P1|P3>`; body, two lines:
  `S-R2 (3 rotated rounds under D-R0-26): T1 <x> % and T6 <y> % below P0, no row above +10 %.`
  (`<x>`, `<y>`: the `vs P0 %` cells of the shipped profile's T1 and T6 rows in the D-R1-65
  table, one decimal, written without the sign; CP4)
  and `Spec: docs/specs/refactor-step1.md D-R1-9, D-R1-32, D-R1-33, D-R1-61..67.`; no trailer.
  When nothing ships there is no commit B; PERF.md (D-R1-88) says
  `Profile: no change (S-R2: <the 5.2 step 5 branch>)` and the spec amendment rides with commit C.
- **D-R1-67 CONTRIBUTING text for P3** (only if P3 ships): one paragraph appended at the end of
  "### Recipes" (after the fuzz paragraph, before "## Continuous integration"):
  `For lldb, build with full debug info: \`cargo build --profile debugging\` (output in
  \`target/debugging/\`) or \`cargo test --profile debugging\`; the dev profile carries line tables
  only for the workspace and no debug info for dependencies (refactor step 1, Part B).`

### 17.4 Part C: closed choice points

- **D-R1-68 Sequence of Part C.** C1: write the **O-both** versions of every Part C file
  (D-R1-70..82) into the working tree, uncommitted; `just ci full ci-selftest` PASS and
  `just fmt-check`, `just clippy` PASS. C2: the runner comparison of D-R1-59. C3: reduce the tree
  to the outcome's file set (D-R1-85); run AC-1 (incl. the D-R1-58 line), AC-6 for the adopted
  recipes (D-R1-83), the D-R1-43 negative re-run, `just ci full ci-selftest`, `just ci fast`; then
  commit C (D-R1-86).
- **D-R1-69 Parser selection and the runner token.** The judge reads the **first** line of the
  stage log matching `^test-runner: ` (with the recipe prefix `@` of D-R1-72, `just` echoes
  nothing, so it is line 1). If that line starts with `test-runner: nextest ` the nextest branch
  applies, otherwise (another `test-runner:` line or none at all, as in every existing fixture)
  the libtest branch. The runner token is `sed -nE 's/^test-runner: .* runner=([^ ]+)( .*)?$/\1/p'`
  on that line; no token -> no `runner=` key and no runner rule (cannot come from
  `scripts/test-run.sh`). Stages whose log has no `test-runner:` line never get `runner=`.
- **D-R1-70 `.config/nextest.toml`**: exactly the text of 6.2 (accepted by 0.9.152 in S-R1a, a
  bad `required` exits 92 and a bad `status-level` 96, verified `target/r1-s1/a.log`). Mode
  100644. Present in O-both, O-unit and O-all; absent in O-none.
- **D-R1-71 `scripts/test-run.sh`, mode 100755, O-both text:**
  ```bash
  #!/usr/bin/env bash
  # Runner of `just test` (mode `all`) and `just test-unit` (mode `unit`), refactor step 1
  # (docs/specs/refactor-step1.md 6.3 and 17.4, D-R1-11, D-R1-26, D-R1-27, D-R1-34, D-R1-58).
  #
  # cargo-nextest 0.9.152 when `cargo nextest` works, else the cargo test lines of the old recipes.
  # The first output line says which runner is in use (`test-runner: ...`); scripts/ci/run.sh copies
  # it into the stage key `runner=`. A version other than the pin is never a silent fallback: nextest
  # still runs and the line carries `runner=cargo-nextest-mismatch:<ver>`.
  # Both runs of `all` happen even when the first fails (D251); the script exits 1 if any failed.
  # Exit codes: 0 all passed, 1 a run or a count failed, 2 usage.
  set -uo pipefail
  rc=0
  PIN=0.9.152
  mode="${1:-}"
  case "$mode" in
      all | unit) ;;
      *)
          echo "usage: scripts/test-run.sh all|unit" >&2
          exit 2
          ;;
  esac
  cd "$(dirname "$0")/.." || exit 1

  # Number of `#[ignore]` tests of a selection (D-R1-27); on a failed `cargo nextest list` no
  # `test-ignored:` line is printed (never `ignored=0`) and the script fails.
  ignored_count() {
      local n
      n="$(cargo nextest list "$@" --locked --offline --run-ignored only --message-format oneline)" || {
          rc=1
          return
      }
      echo "test-ignored: $(printf '%s\n' "$n" | grep -c .)"
  }

  if ver="$(cargo nextest --version 2>/dev/null | head -1 | awk '{print $2}')" && [ -n "$ver" ]; then
      if [ "$ver" = "$PIN" ]; then
          echo "test-runner: nextest $ver runner=nextest"
      else
          echo "test-runner: nextest $ver runner=cargo-nextest-mismatch:$ver (pinned $PIN)"
      fi
      case "$mode" in
          all)
              cargo nextest run --workspace --locked --offline --profile ci --no-fail-fast || rc=1
              ignored_count --workspace
              cargo nextest run -p inkterm-app --features soak --bin inkterm --locked --offline \
                  --profile ci --no-fail-fast -E 'test(/^soak::/)' || rc=1
              ignored_count -p inkterm-app --features soak --bin inkterm -E 'test(/^soak::/)'
              ;;
          unit)
              cargo nextest run --workspace --lib --bin inkterm --locked --offline --profile ci --no-fail-fast || rc=1
              ignored_count --workspace --lib --bin inkterm
              ;;
      esac
  else
      echo "test-runner: cargo-test (cargo-nextest not found) runner=cargo-test"
      case "$mode" in
          all)
              cargo test --workspace --locked --offline --no-fail-fast -- --nocapture || rc=1
              cargo test -p inkterm-app --features soak --locked --offline --no-fail-fast --bin inkterm soak:: -- --nocapture || rc=1
              ;;
          unit)
              cargo test --workspace --locked --offline --lib --bin inkterm --no-fail-fast -- --nocapture || rc=1
              ;;
      esac
  fi
  exit "$rc"
  ```
  **O-unit** text: the same file minus both `all)` arms (the nextest arm with its 4 commands and
  the fallback arm with its 2 commands), with `all | unit) ;;` -> `unit) ;;`, the usage line
  `usage: scripts/test-run.sh unit`, the first comment line `# Runner of \`just test-unit\` (mode
  \`unit\`), refactor step 1`, and the comment line about "Both runs of `all`" deleted. **O-all**
  text: the same file minus both `unit)` arms, `all | unit) ;;` -> `all) ;;`, usage
  `usage: scripts/test-run.sh all`, first comment line `# Runner of \`just test\` (mode \`all\`),
  refactor step 1`. **O-none**: no file. Edge cases (all outcomes): no argument or an unknown
  mode -> the usage line on stderr, exit 2, no `test-runner:` line; `cargo nextest --version`
  failing or printing an empty second field -> fallback; an older nextest than the minimum ->
  nextest itself refuses (exit 92) and the stage is FAIL `exit code=1` (D-R1-54).
- **D-R1-72 justfile recipes.** Adopted recipe(s) (O-both: both; O-unit: `test-unit`; O-all:
  `test`):
  ```
  # Both runs go through scripts/test-run.sh (refactor step 1, D-R1-11): cargo-nextest 0.9.152, or
  # the cargo test lines when it is missing; both run even when the first fails (D251).
  test:
      @scripts/test-run.sh all

  # `just ci fast` stage (D251): unit tests in src/ only (no tests/ targets, no doc tests), through
  # scripts/test-run.sh (refactor step 1, D-R1-11, D-R1-58).
  test-unit:
      @scripts/test-run.sh unit
  ```
  Each replaces the recipe of the same name and its comment block (`justfile:87-94` for `test`,
  `:100-102` for `test-unit` at `128ae48`). A `test` recipe that stays on cargo test is unchanged.
  A `test-unit` recipe that stays on cargo test (O-all, O-none) becomes:
  ```
  # `just ci fast` stage (D251): unit tests in src/ only (no tests/ targets, no doc tests);
  # `--bin inkterm`, not `--bins`: the other binaries are `test = false` (D-R1-31, D-R1-58).
  test-unit:
      cargo test --workspace --locked --offline --lib --bin inkterm --no-fail-fast -- --nocapture
  ```
- **D-R1-73 `run.sh`: counts and no-tests (nextest branch).** A new global directly after
  `scripts/ci/run.sh:92` (the line `LIBTEST_PREFIX='^(test [^ ]+ \.\.\. )?'`; D-R1-121):
  ```bash
  # nextest 0.9.152 Summary lines (refactor step 1, D-R1-51): passed, failed (= every count but
  # passed and skipped), test-ignored: lines, number of Summary lines, number with 0 tests run.
  NX_COUNTS='
  /^ +Summary \[ *[0-9.]+s\] [0-9]+ tests? run: / {
      runs++
      s = $0
      sub(/^ +Summary \[ *[0-9.]+s\] /, "", s)
      if (s ~ /^0 tests run: /) zero++
      sub(/^[0-9]+ tests? run: /, "", s)
      gsub(/ \([^)]*\)/, "", s)
      n = split(s, item, ", ")
      for (i = 1; i <= n; i++) {
          x = item[i]
          sub(/ \([^)]*\)$/, "", x)
          if (match(x, /^[0-9]+ /) == 0) continue
          c = substr(x, 1, RLENGTH - 1) + 0
          w = substr(x, RLENGTH + 1)
          if (w == "passed") p += c
          else if (w != "skipped") f += c
      }
  }
  /^test-ignored: [0-9]+$/ { ig += $2 }
  END { printf "%d %d %d %d %d\n", p, f, ig, runs, zero }'
  ```
  In `judge`, the runner detection of D-R1-69 runs first (locals `nx=0 runner="" runln="" runs=0
  zero=0`); for kind `libtest` or `fixture` with `nx=1` the counts come from
  `read -r p f ig runs zero < <(awk "$NX_COUNTS" "$log")` and `have_result="$runs"`; with `nx=0`
  nothing changes. The libtest no-tests block runs only when `nx=0`. For `nx=1` it is replaced by:
  when `STAGE_TIMEOUT != 1`, `INTERRUPTED != 1` and `REASON != crash`, and either
  (`STATUS = PASS` and `runs = 0`) or (`runs > 0` and (`zero > 0` or `p + f = 0`)): `STATUS=FAIL`,
  `REASON=no-tests`, `add_fail "$name" exit "no-tests" <last non-empty line>` (same line rule as
  today). `zero > 0` makes a stage with one empty run FAIL even when the other run had tests
  (each nextest run of `test-run.sh` must run at least one test).
- **D-R1-74 `run.sh`: fail, crash and hang records (nextest branch).** Globals:
  ```bash
  # Status lines inside a run segment only (D-R1-52): the copies after a Summary are not read.
  NX_FAILS='
  /^ +Starting [0-9]+ tests? across / { inrun = 1; next }
  /^ +Summary \[/ { inrun = 0; next }
  inrun && /^ *(FAIL|TIMEOUT|SIG[A-Z0-9]+) \[/ {
      s = $0; sub(/^ *[A-Z0-9]+ \[[^)]*\) /, "", s); sp = index(s, " ")
      printf "%d\t%s@%s\n", NR, substr(s, 1, sp - 1), substr(s, sp + 1)
  }'
  NX_CRASH='
  /^ +Starting [0-9]+ tests? across / { inrun = 1; next }
  /^ +Summary \[/ { inrun = 0; next }
  inrun && /^ *SIG[A-Z0-9]+ \[/ { printf "%d\t%s\n", NR, $1; exit }'
  NX_HANGS='
  /^ +Starting [0-9]+ tests? across / { inrun = 1; next }
  /^ +Summary \[/ { inrun = 0; next }
  inrun && /^ *SLOW \[/ { s = $0; sub(/^ *SLOW \[[^)]*\) /, "", s); if (!(s in first)) { first[s] = NR; order[++k] = s }; next }
  inrun && /^ *(PASS|FAIL|TIMEOUT|LEAK|SKIP|SIG[A-Z0-9]+) \[/ { s = $0; sub(/^ *[A-Z0-9]+ \[[^)]*\) /, "", s); done[s] = 1 }
  END { for (i = 1; i <= k; i++) if (!(order[i] in done)) { s = order[i]; sp = index(s, " "); printf "%d\t%s@%s\n", first[s], substr(s, 1, sp - 1), substr(s, sp + 1) } }'
  ```
  With `nx=1`: (a) right after the exit-status block, if `STATUS = FAIL`, `REASON` is empty and
  `awk "$NX_CRASH" "$log"` prints a line, `REASON=crash`; (b) in the fail-record block the test
  records come from `awk "$NX_FAILS" "$log"` instead of the libtest awk (kind `test`); (c) under
  `STAGE_TIMEOUT = 1` the hang records come from `awk "$NX_HANGS" "$log"` (kind `hang`; a test
  with a `SLOW` line and no later terminal status line), followed by today's `timeout` record;
  (d) the crash record uses the `NX_CRASH` line: `add_fail "$name" crash "signal=<SIGNAME>" <its
  line>`. Expected on the fixtures: D-R1-80.
- **D-R1-75 `run.sh`: silent skips.** In the silent-skip loop, with `nx=1` each pattern becomes
  `pat="^[[:space:]]*${pat#"$LIBTEST_PREFIX"}"` before the `grep -nE`, and the subject extraction
  becomes `sed -n "${n}p" "$log" | sed -E 's/^test [^ ]+ \.\.\. //; s/^[[:space:]]+//' | awk '{ print $1 }'`
  (it yields `skipped:` as today). The `timestamps` rule is not changed (its stage stays on cargo test).
- **D-R1-76 `run.sh`: keys and the `CI_STRICT` runner rule.** Kind `libtest`:
  `KEYS="passed=$p failed=$f ignored=$ig"` then `[ -n "$runner" ] && KEYS="$KEYS runner=$runner"`.
  Right after the keys block and before the fail-record block:
  ```bash
  # CI_STRICT=1 (D-R1-28): a cargo test fallback or another nextest version is a FAIL.
  if [ "${CI_STRICT:-}" = 1 ] && { [ "$runner" = cargo-test ] || [ "${runner#cargo-nextest-mismatch:}" != "$runner" ]; }; then
      if [ "$STATUS" != FAIL ]; then STATUS=FAIL; REASON=runner; fi
      add_fail "$name" runner "$runner" "$runln"
  fi
  ```
  The generic record guard gains `[ "$REASON" != runner ]` (no `exit code=0` record for a runner
  FAIL). A stage already FAIL for another reason keeps that reason and gets the runner record too.
  Example lines: `stage test-unit FAIL t=31s reason=runner passed=1121 failed=0 ignored=4 runner=cargo-test`,
  `fail test-unit runner cargo-test target/ci/<run>/test-unit.log:1`.
- **D-R1-77 Fixture exit codes.** The real stage exits through `scripts/test-run.sh` (0 or 1), so
  `fixture-nx-fail.sh` and `fixture-nx-crash.sh` end with `exit 1` (not 100) and
  `fixture-nx-notests.sh` with `exit 1` (not 4), and the first comment line of
  `fixture-nx-notests.sh` becomes `# T-CI fixture: a nextest run whose filter matches no test (\`0 tests run\`, exit 1).`
  (L2); their printed text stays the captured 0.9.152
  output. The other three end with exit 0 (no `exit` line).
- **D-R1-78 Seventh fixture `scripts/ci/fixtures/fixture-nx-fallback.sh`** (covers
  `runner=cargo-test`), exact text:
  ```bash
  # T-CI fixture: the cargo test fallback of scripts/test-run.sh (runner=cargo-test, D-R1-11, D-R1-78).
  echo "test-runner: cargo-test (cargo-nextest not found) runner=cargo-test"
  echo "running 1 test"
  echo "test a::ok ... ok"
  echo
  echo "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s"
  ```
- **D-R1-79 `run.sh` stage tables.** `stage_kind`: a new line `fixture-nx-*) echo libtest ;;`
  directly after `fixture-notests) echo libtest ;;`. `FIXTURE_STAGES` appends, in this order,
  `fixture-nx-pass fixture-nx-fail fixture-nx-crash fixture-nx-silent fixture-nx-notests fixture-nx-mismatch fixture-nx-fallback fixture-nx-notes`
  (`fixture-nx-notes`: D-R1-101).
  `silent_skip_patterns` gains `fixture-nx-silent) echo "${LIBTEST_PREFIX}skipped: ZDOTDIR is set in the test environment" ;;`
  after the `fixture-silent-login` line. `stage_timeout`, `FULL_STAGES`, `FAST_STAGES` unchanged.
- **D-R1-80 `scripts/ci/fixtures/last.golden`.** Header becomes
  `ci fixtures FAIL run=RUN sha=SHA dirty=D t=Ns pass=12 fail=20 skip=4`; after the line of
  `fixture-silent-login` eight lines are inserted:
  ```
  stage fixture-nx-pass PASS t=Ns passed=5 failed=0 ignored=2 runner=nextest
  stage fixture-nx-fail FAIL t=Ns passed=1 failed=1 ignored=2 runner=nextest
  stage fixture-nx-crash FAIL t=Ns reason=crash passed=1 failed=1 ignored=2 runner=nextest
  stage fixture-nx-silent FAIL t=Ns reason=unexpected-skip passed=15 failed=0 ignored=0 runner=nextest
  stage fixture-nx-notests FAIL t=Ns reason=no-tests passed=0 failed=0 ignored=0 runner=nextest
  stage fixture-nx-mismatch PASS t=Ns passed=5 failed=0 ignored=2 runner=cargo-nextest-mismatch:0.9.999
  stage fixture-nx-fallback PASS t=Ns passed=1 failed=0 ignored=0 runner=cargo-test
  stage fixture-nx-notes PASS t=Ns passed=5 failed=0 ignored=2 runner=nextest
  ```
  and `fail all more 63` becomes `fail all more 68` (the 5 new records fold into the overflow;
  every earlier line is unchanged, so the 28 existing fixtures keep their golden lines).
  The 5 records themselves (checked by D-R1-81, line numbers verified by running the fixture
  scripts on 2026-12-03): `fixture-nx-fail test fx-term::it@t_bad::forced_failure <log>:15`;
  `fixture-nx-crash test fx-term::it@t_bad::forced_abort <log>:5`;
  `fixture-nx-crash crash signal=SIGABRT <log>:5`; `fixture-nx-silent skip skipped: <log>:59`;
  `fixture-nx-notests exit no-tests <log>:9`.
- **D-R1-81 `scripts/ci/selftest.sh` additions**, inserted after the D261 `CI_STRICT=1` block
  (`selftest.sh:143-147` at `128ae48`):
  ```bash
  # Refactor step 1 (D-R1-52, D-R1-74): nextest records, each counted once.
  DNX="$OUT/tnx"
  mkdir -p "$DNX"
  drv "$DNX" fixture-nx-fail fixture-nx-crash fixture-nx-silent fixture-nx-notests
  eq "T-CI-1 nextest fixtures: exit 1" "$RC" 1
  check "T-CI-1 nextest FAIL record" grep -q '^fail fixture-nx-fail test fx-term::it@t_bad::forced_failure .*/fixture-nx-fail\.log:15$' "$DNX/last.txt"
  check "T-CI-1 nextest FAIL record not repeated" test "$(grep -c '^fail fixture-nx-fail test ' "$DNX/last.txt")" = 1
  check "T-CI-1 nextest SIGABRT test record" grep -q '^fail fixture-nx-crash test fx-term::it@t_bad::forced_abort .*/fixture-nx-crash\.log:5$' "$DNX/last.txt"
  check "T-CI-1 nextest SIGABRT crash record" grep -q '^fail fixture-nx-crash crash signal=SIGABRT .*/fixture-nx-crash\.log:5$' "$DNX/last.txt"
  check "T-CI-1 nextest silent skip (indented)" grep -q '^fail fixture-nx-silent skip skipped: .*/fixture-nx-silent\.log:59$' "$DNX/last.txt"
  check "T-CI-1 nextest empty selection is no-tests" grep -q '^fail fixture-nx-notests exit no-tests .*/fixture-nx-notests\.log:9$' "$DNX/last.txt"
  # D-R1-28, D-R1-76: CI_STRICT=1 fails a fallback or another nextest version, not the pinned one.
  DNS="$OUT/tnxs"
  mkdir -p "$DNS"
  CI_STRICT=1 drv "$DNS" fixture-nx-pass fixture-nx-mismatch fixture-nx-fallback
  eq "T-CI-1 CI_STRICT=1 runner rule: exit 1" "$RC" 1
  check "T-CI-1 CI_STRICT=1 pinned nextest stays PASS" grep -q '^stage fixture-nx-pass PASS t=[0-9]*s passed=5 failed=0 ignored=2 runner=nextest$' "$DNS/last.txt"
  check "T-CI-1 CI_STRICT=1 version mismatch is FAIL reason=runner" grep -q '^stage fixture-nx-mismatch FAIL t=[0-9]*s reason=runner passed=5 failed=0 ignored=2 runner=cargo-nextest-mismatch:0\.9\.999$' "$DNS/last.txt"
  check "T-CI-1 CI_STRICT=1 fallback is FAIL reason=runner" grep -q '^stage fixture-nx-fallback FAIL t=[0-9]*s reason=runner passed=1 failed=0 ignored=0 runner=cargo-test$' "$DNS/last.txt"
  check "T-CI-1 CI_STRICT=1 runner record" grep -q '^fail fixture-nx-mismatch runner cargo-nextest-mismatch:0\.9\.999 .*/fixture-nx-mismatch\.log:1$' "$DNS/last.txt"
  ```
  The fixtures are part of the step in every outcome except O-none (D-R1-85).
- **D-R1-82 `audit_a016` (D-R1-23), exact new body** (one test, same name, not ignored; it holds
  in every outcome, so commit C edits it in O-both, O-unit and O-all and leaves it unchanged in
  O-none):
  ```rust
  #[test]
  fn audit_a016_test_recipes_print_the_skip_lines() {
      let just = repo_file("justfile");
      for recipe in ["test:", "test-unit:"] {
          let body: String = just
              .lines()
              .skip_while(|l| !l.starts_with(recipe))
              .skip(1)
              .take_while(|l| l.starts_with(' ') || l.is_empty())
              .collect::<Vec<_>>()
              .join("\n");
          if body.contains("scripts/test-run.sh") {
              let script = repo_file("scripts/test-run.sh");
              let fallback: Vec<&str> = script
                  .lines()
                  .map(str::trim_start)
                  .filter(|l| l.starts_with("cargo test "))
                  .collect();
              assert!(
                  !fallback.is_empty() && fallback.iter().all(|l| l.contains("--nocapture")),
                  "recipe `{recipe}` runs scripts/test-run.sh, whose cargo test fallback lines must all carry \
                   --nocapture, or `skipped: ...` lines of passing tests are never printed and \
                   `silent_skip_patterns` of scripts/ci/run.sh cannot match:\n{}",
                  fallback.join("\n")
              );
              let nextest = repo_file(".config/nextest.toml");
              let ci: Vec<&str> = nextest
                  .lines()
                  .skip_while(|l| l.trim() != "[profile.ci]")
                  .skip(1)
                  .take_while(|l| !l.trim_start().starts_with('['))
                  .collect();
              assert!(
                  ci.iter().any(|l| l.trim() == r#"success-output = "immediate""#),
                  "recipe `{recipe}` runs scripts/test-run.sh, so [profile.ci] of .config/nextest.toml must \
                   set success-output = \"immediate\", or `skipped: ...` lines of passing tests are never \
                   printed under nextest:\n{}",
                  ci.join("\n")
              );
          } else {
              assert!(
                  body.contains("--nocapture"),
                  "recipe `{recipe}` runs `cargo test` without --nocapture, so `skipped: ...` lines of passing \
                   tests are never printed and `silent_skip_patterns` of scripts/ci/run.sh cannot match:\n{body}"
              );
          }
      }
  }
  ```
  Test cases (run once each by hand during C3, reverted, `git status` unchanged afterwards):
  remove `-- --nocapture` from the fallback `unit` line of `scripts/test-run.sh` -> the test fails
  with the first message; change `success-output = "immediate"` to `"final"` -> fails with the
  second message (only in outcomes where a recipe calls `scripts/test-run.sh`); remove
  `-- --nocapture` from a recipe that stays on cargo test -> fails with the third message.
- **D-R1-83 AC-6, amended.** Applies to each adopted recipe only. (a) `cargo nextest list
  --workspace --run-ignored all --message-format oneline` normalised to `<package> <test>`
  (binary id cut at its first `::`, the test name after the space) equals the AC-2 tree listing
  (1803 lines); the e2e-hooks selection (760) and the soak bin selection (665) likewise; the
  `--run-ignored only` lists equal the AC-2 `ign-*` lists (50 / 55 / 3). (b) For each adopted
  stage, `passed`, `failed`, `ignored` are equal under `runner=nextest` and under the forced
  fallback (D-R1-56): `test` 1758 / 0 / 50, `test-unit` 1121 / 0 / 4. (c) With the forced
  fallback, `CI_STRICT=1 just ci full test` (O-both, O-all) and `CI_STRICT=1 just ci fast
  test-unit` (O-both, O-unit) are FAIL `reason=runner`; without `CI_STRICT` they are PASS with
  `runner=cargo-test`. A recipe that stays on cargo test has no AC-6 item.
- **D-R1-84 AC-1, amended.** The D-R1-45 `find` and the D-R1-58 `--lib --bin inkterm` count (9)
  join AC-1 and the verification block.
- **D-R1-85 Files of commit C per outcome** (the only files commit C may contain; the spec
  amendment rides along per D-R1-49):

  | File | O-both | O-unit | O-all | O-none |
  |---|---|---|---|---|
  | `.config/nextest.toml` (new, D-R1-70) | yes | yes | yes | no |
  | `scripts/test-run.sh` (new, D-R1-71) | both modes | `unit` only | `all` only | no |
  | `justfile` `test:` | `@scripts/test-run.sh all` | unchanged | `@scripts/test-run.sh all` | unchanged |
  | `justfile` `test-unit:` | `@scripts/test-run.sh unit` | `@scripts/test-run.sh unit` | cargo line with `--bin inkterm` | cargo line with `--bin inkterm` |
  | `scripts/ci/run.sh` (D-R1-69, 73-76, 79) | yes | yes | yes | no |
  | `scripts/ci/fixtures/fixture-nx-*.sh` (8, D-R1-77, 78, 101) | yes | yes | yes | no: the 6 untracked spike files move to `target/r1-s1/fixtures-unused/` |
  | `scripts/ci/fixtures/last.golden` (D-R1-80) | yes | yes | yes | no |
  | `scripts/ci/selftest.sh` (D-R1-81) | yes | yes | yes | no |
  | `audit_e2e_settings.rs` `audit_a016` (D-R1-82) | yes | yes | yes | no |

  In O-none, commit C is the one `test-unit` line (plus the spec); the nextest install stays on
  the machine (removing it is the owner's choice, not part of step 1).
- **D-R1-86 Commit C message.** Subject by outcome: O-both `refactor: step 1 part C, nextest for
  test and test-unit`; O-unit `refactor: step 1 part C, nextest for test-unit`; O-all
  `refactor: step 1 part C, nextest for test`; O-none `refactor: step 1 part C, test-unit selects
  the inkterm bin only`. Body, two lines: `Runner comparison (D-R1-59, 3 rounds under D-R0-26):
  test <nx> s vs <ct> s, test-unit <nx> s vs <ct> s (medians).` and `Spec:
  docs/specs/refactor-step1.md D-R1-10..13, D-R1-23, D-R1-26..31, D-R1-51..86.`; no trailer.

### 17.5 Part D and acceptance: closed choice points

- **D-R1-87 Order after commit C.** D1: AC-9 build timings on the tree at commit C (the `T`
  copy of AC-9 is `rsync` of that tree; HEAD copy as in AC-9). D2: the Part D doc edits
  (D-R1-88..93) in the working tree. D3: AC-7 (`just ci fast`, `just ci full`, `just ci full
  ci-selftest`, `just clippy`, `just fmt-check`) on that tree, because `bug_b_026` reads
  `docs/specs/ci.md`; AC-8, AC-10. D4: commit D (D-R1-94). AC-7's expected stage keys: `test`
  passed=1758 failed=0 ignored=50, `test-unit` passed=1121 failed=0 ignored=4, each with
  `runner=nextest` if adopted (D-R1-59), without `runner=` otherwise; every other stage the status
  of AC-0's `ci-full-last.txt` (`bench-wanderer` may differ, step 0 DoD). If any other stage's
  status differs from AC-0's, the developer **stops** before D4 and reports the stage line and
  its `fail` lines to the coordinator; no fix, no re-run to get a pass (CP7).
- **D-R1-88 `docs/PERF.md` section, exact form** (appended after the last line of the file; 8.1
  is replaced by this):
  ```
  ## Refactor step 1 (build hygiene, <YYYY-MM-DD of D1>)

  Machine: <sysctl -n machdep.cpu.brand_string>, macOS <sw_vers -productVersion>, <rustc -V>, cargo-nextest 0.9.152, cores <hw.logicalcpu>. HEAD `a4d8d4f` (git archive copy) vs tree `<short sha of commit C>` (rsync copy). Load rule D-R0-26 (docs/specs/refactor-step0.md section 8).
  Test binaries: 74 -> 18 (default), 20 -> 2 (app, e2e-hooks); rustdoc passes 8 -> 0; tests 1798 / 50 ignored at HEAD, 1803 / 50 in the tree (+5 `arch_rules` layout tests).
  Profile: <P1 | P3 | no change (S-R2: <branch>)>; S-R2 medians in docs/specs/refactor-step1.md section 12.
  Runners: <one of: `just test` and `just test-unit` on cargo-nextest 0.9.152 | `just test-unit` on cargo-nextest 0.9.152, `just test` on cargo test | `just test` on cargo-nextest 0.9.152, `just test-unit` on cargo test | both on cargo test> (D-R1-59).

  ### Build timings, 3 alternating rounds, medians
  | Row | HEAD median s | Tree median s | Change % | Threshold / expectation | Valid rounds (HEAD / tree) | Loads HEAD | Loads tree | Status |
  |---|---|---|---|---|---|---|---|---|

  ### Test runners (D-R1-59), 3 alternating rounds, medians of the stage `t=`
  | Stage | nextest median s | cargo test median s | nextest / cargo | Rule | Counted runs (nextest / cargo) | Loads before,after | Decision |
  |---|---|---|---|---|---|---|---|
  ```
  Rows T1..T7 in that order. `Change %` = `(tree - HEAD) / HEAD * 100`, one decimal, with sign.
  `Threshold / expectation` cells, exactly: T1 and T6 `gate: <= +10 %` and, if a profile
  shipped, `; profile gate: <= -10 %`; T2 `expected <= -30 % (not a gate); gate: <= +10 %`; T7
  `expected <= -20 % (not a gate); gate: <= +10 %`; T3 and T5 `not expected to move; gate: <= +10 %`;
  T4 `gate: <= +10 %`. `Status`: `ok`, `REGRESSION` (a gate is missed: one more line under the
  table, `Regression T<n>: <numbers>, cause: <cause>`, and step 1 waits for the coordinator) or
  `NOT VERIFIED` (`-` in the number cells, loads kept). Runner table: `nextest / cargo` = ratio
  with 3 decimals; `Rule` = `nextest if <= 1.050`; `Decision` = `nextest`, `cargo test` or
  `cargo test (NOT VERIFIED)`. Loads are `before,after` per run, `;` between runs. Nothing above
  this section is edited by Part D (D-R1-39).
- **D-R1-89 `docs/specs/ci.md` edits, exact** (E-numbers for the hand-off; "adopted" = per
  D-R1-59):
  - E1, line 98 (`test` row): O-both / O-all: `` `just test` with `--no-fail-fast`, both lines
    run before it fails (D251): every unit, integration and doc test, `` ->
    `` `just test` through `scripts/test-run.sh all`: cargo-nextest 0.9.152 (profile `ci`) or,
    when it is not installed, the two cargo test lines with `--no-fail-fast`; both runs happen
    before it fails (D251): every unit and integration test (no library has doctests,
    `doctest = false`), ``. O-unit / O-none: only `every unit, integration and doc test` ->
    `every unit and integration test (no library has doctests, \`doctest = false\`)`.
  - E2, line 131 (`test-unit` row, "Runs" cell): O-both / O-unit: `` `just test-unit` through
    `scripts/test-run.sh unit`: cargo-nextest 0.9.152 (profile `ci`, `--workspace --lib --bin
    inkterm`) or, when it is not installed, `cargo test --workspace --locked --offline --lib --bin
    inkterm --no-fail-fast -- --nocapture` (unit tests in `src/`, no `tests/` targets, no doc
    tests) ``. O-all / O-none: `` `cargo test --workspace --locked --offline --lib --bin inkterm
    --no-fail-fast -- --nocapture` (unit tests in `src/`, no `tests/` targets, no doc tests) ``.
  - E3, lines 134-136, the sentence starting "Whether `--lib --bins` with" through "the target
    filters per package." -> `` `--workspace --lib --bin inkterm` is accepted although
    `inkterm-app` has no library target (refactor step 1, S-R1a); `--bin inkterm` replaced
    `--bins`, which also links the four `test = false` binaries (D-R1-31). ``
  - E4, after "the sums of every `test result:` line in the log;" (line 279), O-both / O-unit /
    O-all: `` under nextest (a log whose first `test-runner:` line starts with
    `test-runner: nextest `), `passed=` and `failed=` come from the nextest `Summary` lines
    (`failed` also counts `timed out` and every other count except `skipped`) and `ignored=` is the
    sum of the `test-ignored:` lines printed by `scripts/test-run.sh`; a stage whose log has a
    `test-runner:` line also carries `runner=nextest`, `runner=cargo-test` or
    `runner=cargo-nextest-mismatch:<ver>` after the counts (refactor step 1, D-R1-11, D-R1-27); ``
  - E5, fail-record subjects: a new bullet inserted between the "Silent early-return skips"
    bullet (ends at line 427, "signal.") and the "No tests:" bullet (line 428), all outcomes; the
    nextest sentences only when a recipe is adopted: `` - Subjects of `test` records: libtest
    `<bin>::<test>`, `<bin>` being the deps file name without its hash; for the merged integration
    target of a crate (refactor step 1) that is `it::<module>::<test>` (e.g. `it::t_ref::sgr`):
    module stems are unique across crates (`arch_rules` R-T4), so the module names the crate; a
    failure in a shared helper module reads `it::common::...`. nextest prints a status line
    `FAIL [ <time>] (<i>/<n>) <binary-id> <test>` (also `SIG<name>`, `TIMEOUT`), e.g.
    `inkterm-term::it t_ref::sgr` or `inkterm-app::bin/inkterm x::y`, and repeats it after its
    `Summary`; the driver reads only the first copy and writes the subject
    `<binary-id>@<test>` (e.g. `inkterm-term::it@t_ref::sgr`). ``
  - E6, silent skips (adopted outcomes): after "the bare form on a line of its own still matches
    (verified: ...)." add: `` Under nextest a skip line sits indented in the captured-output block,
    so for a nextest log each pattern's optional libtest prefix is replaced by `^[[:space:]]*`
    (refactor step 1, D-R1-55). ``
  - E7, no tests (adopted outcomes): after the "No tests:" bullet's first sentence add: `` Under
    nextest: a log with no `Summary` line that would otherwise PASS, a `Summary` line with `0 tests
    run` (nextest itself prints `error: no tests to run`), or passed + failed = 0 is FAIL
    `reason=no-tests`. ``
  - E8, FAIL reasons (adopted outcomes): in the FAIL-reason list (lines 296-300) add after the `provisional`
    item: `` `runner` (`CI_STRICT=1` and `runner=cargo-test` or `runner=cargo-nextest-mismatch:<ver>`,
    refactor step 1, D-R1-28) ``; in the D253 row (line 848) the list `(... , \`provisional\`)`
    becomes `(... , \`provisional\`, \`runner\`)`.
  - E9, fixture table (adopted outcomes): eight rows after `fixture-notests` (line 754), verbatim
    (CP9):
    ```
    | `fixture-nx-pass` | real cargo-nextest 0.9.152 log of 5 passing tests (two print a `skipped:` line that is not this stage's pattern) after `test-runner: nextest 0.9.152 runner=nextest`, then `test-ignored: 2`; exits 0 | `PASS passed=5 failed=0 ignored=2 runner=nextest` |
    | `fixture-nx-fail` | real 0.9.152 log with one `FAIL` line, repeated after the `Summary` line, then `error: test run failed` and `test-ignored: 2`; exits 1 | `FAIL passed=1 failed=1 ignored=2 runner=nextest`, `fail ... test fx-term::it@t_bad::forced_failure <log>:15` (once) |
    | `fixture-nx-crash` | real 0.9.152 log with one `SIGABRT` line, repeated after the `Summary` line, then `error: test run failed` and `test-ignored: 2`; exits 1 | `FAIL reason=crash passed=1 failed=1 ignored=2 runner=nextest`, `fail ... test fx-term::it@t_bad::forced_abort <log>:5`, `fail ... crash signal=SIGABRT <log>:5` |
    | `fixture-nx-silent` | real 0.9.152 log of 15 passing tests, one printing `skipped: ZDOTDIR is set in the test environment (run with env -i)` indented in its captured output, then `test-ignored: 0`; exits 0 | `FAIL reason=unexpected-skip passed=15 failed=0 ignored=0 runner=nextest`, `fail ... skip skipped: <log>:59` |
    | `fixture-nx-notests` | real 0.9.152 log of an empty selection (`0 tests run: 0 passed, 660 skipped`, `error: no tests to run`), then `test-ignored: 0`; exits 1 | `FAIL reason=no-tests passed=0 failed=0 ignored=0 runner=nextest`, `fail ... exit no-tests <log>:9` |
    | `fixture-nx-mismatch` | the `fixture-nx-pass` log after `test-runner: nextest 0.9.999 runner=cargo-nextest-mismatch:0.9.999 (pinned 0.9.152)`; exits 0 | `PASS passed=5 failed=0 ignored=2 runner=cargo-nextest-mismatch:0.9.999`; with `CI_STRICT=1`: `FAIL reason=runner`, `fail ... runner cargo-nextest-mismatch:0.9.999 <log>:1` |
    | `fixture-nx-fallback` | `test-runner: cargo-test (cargo-nextest not found) runner=cargo-test` and the libtest block of `fixture-pass`; exits 0 | `PASS passed=1 failed=0 ignored=0 runner=cargo-test`; with `CI_STRICT=1`: `FAIL reason=runner` |
    | `fixture-nx-notes` | the `fixture-nx-pass` log whose `Summary` line reads `5 tests run: 5 passed (1 slow, 1 leaky), 6 skipped` (derived, not captured); exits 0 | `PASS passed=5 failed=0 ignored=2 runner=nextest` (parenthesised notes are not counts) |
    ```
  - E10, D251 row (line 846), appended at the end of its "Decision" cell: O-both `` Refactor step 1
    (2026-12, D-R1-10..13, D-R1-26..29, D-R1-51..86): `test` and `test-unit` run through
    `scripts/test-run.sh` (cargo-nextest 0.9.152 with a cargo test fallback); `CI_STRICT=1` fails a
    fallback or version mismatch. ``; O-unit: the same with `` `test-unit` runs through ... ;
    `test` stays on cargo test (D-R1-59) ``; O-all: mirrored; O-none: `` Refactor step 1 (2026-12,
    D-R1-31, D-R1-59): both stay on cargo test; `test-unit` selects `--lib --bin inkterm`. `` The
    `| \`<stage>\` |` cells of the stage table do not change (`bug_b_026`).
- **D-R1-90 `docs/STACK.md`**: one row added at the end of the "## Toolchain" table (after the
  `rust-version` row): adopted outcomes `` | cargo-nextest | 0.9.152 (Homebrew, `/opt/homebrew/bin/cargo-nextest`); exact pin checked by `scripts/test-run.sh`, minimum in `.config/nextest.toml`; runs <`just test` and `just test-unit` / `just test-unit` / `just test`> (refactor step 1, D-R1-59) | ``;
  O-none `` | cargo-nextest | 0.9.152 installed (Homebrew), not used: slower than cargo test here (refactor step 1, D-R1-59, PERF.md) | ``.
- **D-R1-91 `CONTRIBUTING.md`.** (a) The "Integration tests" bullet of "## Workspace and test
  layout" (`CONTRIBUTING.md:119-122` at `128ae48`, four lines from "- **Integration tests**" to "(app, ignored by default).") becomes: `` - **Integration tests** are in
  `crates/<crate>/tests/it/`, one test target `it` per crate whose `main.rs` lists the modules
  (refactor step 1): `t_ref.rs`, `t_sec.rs`, `t_img.rs`, `t_sh.rs`, `vttest.rs` (term);
  `t_key*.rs`, `t_mouse.rs` (input); `t_cfg.rs` (config); `t_gold.rs`, `t_contrast.rs`,
  `t_multipane.rs` and others (render); `hotkey_lifecycle.rs` (app, ignored by default). Run one
  file with `cargo test -p <crate> --test it <file>::`. A new file needs a `mod <file>;` line in
  `main.rs` and a stem no other crate uses (`arch_rules` R-T4). `` (b) Adopted outcomes: one
  paragraph at the end of "### Recipes" (before D-R1-67's paragraph if P3 shipped): `` `just test`
  / `just test-unit` <both | `just test-unit` only | `just test` only> run cargo-nextest 0.9.152
  through `scripts/test-run.sh` and fall back to cargo test when it is not installed
  (`brew install cargo-nextest`). Interactively, `cargo nextest run -p <crate>` uses the
  `default` profile of `.config/nextest.toml` (stops at the first failure, prints the output of
  failing tests only; add `--no-capture` to see all output). ``
- **D-R1-92 `docs/MAP.md`** (adopted outcomes): two lines directly after the
  `- scripts/ci/run.sh - ...` line (`docs/MAP.md:260`): `` - scripts/test-run.sh - runner of
  <`just test` / `just test-unit` per outcome>: cargo-nextest 0.9.152 (pin checked) or the cargo
  test fallback; first output line `test-runner: ... runner=<key>` (refactor step 1, D-R1-11) ``
  and `` - .config/nextest.toml - nextest profiles `default` (interactive) and `ci` (scripts),
  minimum version 0.9.152 (refactor step 1, D-R1-12) ``. O-none: no MAP change.
- **D-R1-93 `docs/TESTING.md`** (O-both, O-all only; O-unit, O-none: no TESTING change; CP8).
  Lines 4-5 (the wrapped `` `cargo test`` / ``--workspace` ``) become exactly these two lines (the
  rest of line 5 after `` --workspace`, `` is kept unchanged):
  ```
  --all-targets -- -D warnings` (pedantic, reviewed exceptions in `Cargo.toml`), `just test`
  (cargo-nextest 0.9.152 through `scripts/test-run.sh`, or `cargo test --workspace` without it), T-ESC (`just esc`, needs `just setup` once), ...
  ```
  where `...` stands for the unchanged remainder of today's line 5 (`` `cargo deny check licenses
  bans sources`, `` through `` allowed). `just audit` runs the advisory ``). Line 457 becomes:
  ```
  All rows below run inside `just check` (`just test`: cargo-nextest 0.9.152, or `cargo test --workspace` without it) unless marked otherwise.
  ```
- **D-R1-94 Commit D.** Files: `docs/PERF.md`, `docs/specs/ci.md`, `docs/STACK.md`,
  `CONTRIBUTING.md`, `docs/MAP.md` (adopted outcomes), `docs/TESTING.md` (O-both, O-all),
  `tests/tools/timings.sh` (D-R1-111, D-R1-120; D-R1-116), this spec (section 12 and amendments), `docs/specs/refactor-step0.md` (D-R1-136). Subject `docs: step 1 part D, measurements and docs`; body two
  lines: `AC-9 timings (3 alternating rounds under D-R0-26) and the runner comparison in
  docs/PERF.md; ci.md documents the runner, keys and subjects.` and `Spec:
  docs/specs/refactor-step1.md D-R1-87..99, D-R1-111, D-R1-120.`; no trailer.
- **D-R1-95 AC-10, amended.** Allowed in `git status --short` besides section 0's paths: the
  pre-existing `.gitignore` change and the untracked `docs/specs/refactor-step1-progress.md`.
  From D0 until commit D, ` M tests/tools/timings.sh` is also allowed (a section 0 Part D path,
  D-R1-116); after commit D it is clean.
  In O-none, `scripts/ci/fixtures/fixture-nx-*.sh` are gone from the tree (moved, D-R1-85).
- **D-R1-96 AC-9 copies.** `T` is the tree at commit C (Parts A-C); Part D does not change build
  inputs. AC-9's threshold is unchanged (D-R1-32, arithmetic D-R1-62).
- **D-R1-97 Expected-number sweep.** Every older figure in sections 6.5 (S-R1b "1798"), 7 (AC-2
  totals, AC-6 "ignored = 50 + the soak line's") and 8.1 is read through D-R1-47 and D-R1-57;
  where they differ, those two win.
- **D-R1-98 Follow-ups added to 13.1.** **F-3** comment-only path fix (D-R1-48). **F-4** if
  `test` stays on cargo test, find why nextest is about 1.6x slower for the full suite (one
  process per test; Metal device and PTY start-up are the first suspects) before step 12 sets
  test budgets.
- **D-R1-99 Working notes.** `docs/specs/refactor-step1-progress.md`, `target/step1-progress.md`
  and the `target/r1-*` scratch files are never committed; the spec is the record (section 12
  copies their answers).

### 17.6 Open questions for the coordinator

None. Former Q-R1-4 (record subject separator) is decided as D-R1-106.

### 17.7 Count

Look-back amendments: D-R1-38..D-R1-50 (13). Choice points closed for Parts B-D, the spikes and
the scripts: D-R1-51..D-R1-99 (49), review round 1: D-R1-100..D-R1-105 (6 new) plus CP1-CP9,
M1, M2, L1, L2 amended in place (D-R1-56, 59, 62, 63, 64, 66, 73, 77, 79, 80, 85, 87, 89, 93).
Later rulings: D-R1-106..D-R1-108 (3, end of 17.8), D-R1-109..D-R1-114 (6, 17.9),
D-R1-115..D-R1-126 (12, 17.10; amended in place: section 0, 5.2 step 1, D-R1-15, 25, 73, 94, 95,
110, 111, 113, 117, 118 and the section 7 verification block), D-R1-127..D-R1-129 (3, 17.11;
section 12 runner record added), D-R1-130..D-R1-134 (5, 17.12), D-R1-135..D-R1-139 (5, 17.13). Total D-R1-38..D-R1-139: 102 decisions.
Open: none (Q-R1-4 decided as D-R1-106).

### 17.8 Review round 1 (2026-12-03): new decisions

- **D-R1-100 AC-9 missing values and waits (CP6).** AC-9 applies D-R1-63 with **HEAD and tree in
  place of P0..P3**: a row is NOT VERIFIED with fewer than 2 valid rounds; if any row of HEAD or
  tree is NOT VERIFIED after 3 rounds, one round 4 runs, tree first (the alternation continues);
  medians by `timings.sh`'s `median` (CP1). Before each `timings.sh` run the wait rule of
  D-R1-64 applies (exhausted -> stop AC-9 and report). After round 4, a row still NOT VERIFIED is
  written `NOT VERIFIED` in PERF.md (D-R1-88); if it is a gated row of a shipped profile (T1 or
  T6), step 1 is not done until the coordinator rules; any other NOT VERIFIED row is reported,
  not counted as a regression.
- **D-R1-101 Fixture `scripts/ci/fixtures/fixture-nx-notes.sh` (M1).** Made from
  `fixture-nx-pass.sh` by exactly:
  `sed -e '1s/.*/# T-CI fixture: fixture-nx-pass with two notes on the Summary line (1 slow, 1 leaky) (D-R1-101)./' -e '2s/.*/# Derived from real cargo-nextest 0.9.152 output (S-R1c); only the Summary notes are synthetic./' -e 's/5 tests run: 5 passed, 6 skipped/5 tests run: 5 passed (1 slow, 1 leaky), 6 skipped/' scripts/ci/fixtures/fixture-nx-pass.sh > scripts/ci/fixtures/fixture-nx-notes.sh`.
  Expected: golden line `stage fixture-nx-notes PASS t=Ns passed=5 failed=0 ignored=2 runner=nextest`
  (D-R1-80); `awk "$NX_COUNTS"` on its output prints `5 0 2 1 0` (without the `gsub` of D-R1-73 it
  would print `5 1 2 1 0`: `1 leaky)` counted as failed). Selftest line after the D-R1-81 block:
  `check "T-CI-1 nextest Summary notes are not counts" grep -q '^stage fixture-nx-notes PASS t=[0-9]*s passed=5 failed=0 ignored=2 runner=nextest$' "$D1/last.txt"`.
- **D-R1-102 The three manual `audit_a016` cases of D-R1-82, exact.** Each: `mkdir -p
  target/r1-a016 && cp <file> target/r1-a016/orig`; apply the edit; run
  `cargo test --locked --offline -p inkterm-app --test it audit_e2e_settings::audit_a016`; expect
  `test result: FAILED. 0 passed; 1 failed` and a panic message starting `` recipe `test:` `` or
  `` recipe `test-unit:` `` (the first recipe checked, in that order) followed by the words of
  the message named below; restore with `cp target/r1-a016/orig <file>` and check
  `cmp target/r1-a016/orig <file>` exits 0. Edits: (1) `scripts/test-run.sh`:
  `sed -i '' 's/ -- --nocapture || rc=1$/ || rc=1/' scripts/test-run.sh` -> "whose cargo test
  fallback lines must all carry"; (2) `.config/nextest.toml`:
  `sed -i '' 's/^success-output = "immediate"$/success-output = "final"/' .config/nextest.toml`
  -> "must set success-output"; (3) only in O-unit and O-all, `justfile`:
  `sed -i '' 's/ -- --nocapture || rc=1$/ || rc=1/; s/--lib --bin inkterm --no-fail-fast -- --nocapture$/--lib --bin inkterm --no-fail-fast/' justfile`
  -> "runs `cargo test` without --nocapture". Outputs go to `target/r1-a016/cases.txt`.
- **D-R1-103 Outcome wording.** RUNSET = O-both `` `just test` and `just test-unit` ``, O-unit
  `` `just test-unit` ``, O-all `` `just test` ``. Every `<...>` outcome placeholder of
  D-R1-88, D-R1-90, D-R1-91 (b) and D-R1-92 is filled with RUNSET; D-R1-91 (b) starts O-both
  `` `just test` and `just test-unit` run cargo-nextest 0.9.152 through `scripts/test-run.sh` and
  fall back to cargo test when it is not installed ``, O-unit / O-all `` <RUNSET> runs
  cargo-nextest 0.9.152 through `scripts/test-run.sh` and falls back to cargo test when it is not
  installed ``, the rest of the paragraph as written.
- **D-R1-104 Number formats of the runner comparison.** Stage times are the integer `t=` values;
  a median of 3 integers is written as an integer; a NOT VERIFIED median is `-` in PERF.md and
  `n/a` in the commit C body (D-R1-86); `nextest / cargo` has 3 decimals.
- **D-R1-105 PERF.md, AC-7 stage times (informational).** A third table at the end of the
  D-R1-88 section: `### Stage times vs AC-0 (AC-7, informational)` /
  `| Stage | AC-0 t s | Tree t s | Change % | Note |` with the rows `wanderer-hook-guard`,
  `e2e-audit`, `bench-mark`, `bench-sidebar`, `bench-wanderer`, `test`, `test-unit` (AC-0 values
  from `target/r1-head-artifacts/ci-full-last.txt` / `ci-fast-last.txt`, tree values from the D3
  run); `Change %` one decimal with sign; `Note` = `rise above 10 %` when Change % > 10.0, else
  empty.
- **D-R1-106 Record subject separator (former Q-R1-4, coordinator decision 2026-12-03).** A
  nextest `fail` record joins `<binary-id>` and `<test>` with `@` (`fx-term::it@t_ref::sgr`),
  because the record is space-separated and `add_fail` turns blanks into `_`; `@` never occurs in
  a binary id or a Rust test path, so it cannot collide. Used by D-R1-74, D-R1-80, D-R1-81 and
  D-R1-89 E5 as written.
- **D-R1-107 `target/` in every measurement copy (coordinator ruling, 2026-12-03).** `rsync
  --exclude target` (5.2 step 1, AC-9 tree copy) and `git archive` (AC-9 HEAD copy; `target/` is
  not tracked) leave no `target/` directory, and `timings.sh` then fails at
  `mktemp "$root/target/timings-time.XXXXXX"` (`tests/tools/timings.sh:37`, verified). Rule:
  right after each copy is made, `mkdir -p "<copy>/target"`: for S-R2 `mkdir -p "$R/$p/target"`
  for each of P0, P1, P2, P3 right after its `rsync`; for AC-9 `mkdir -p "$H/target"` right after
  the `git archive ... | tar -x -C "$H"` and `mkdir -p "$T/target"` right after its `rsync`. The
  AC-9 text of section 7 did not have this step; this line adds it.
- **D-R1-108 S-R2 driver `target/r1-s2-run.sh` (coordinator ruling, 2026-12-03; replaces "as it
  exists" in D-R1-64; accepted as now built).** Required behaviour, exactly:
  1. Reads the copy root `R` from `target/r1-s2-dir.txt`; writes to `target/step1-s2/`.
  2. Exports `CARGO_HOME="$HOME/.cargo"` and `RUSTUP_HOME="$HOME/.rustup"` (the real ones, read
     before `HOME` changes; cargo runs `--offline`), then `HOME` and `TMPDIR` set to two fresh
     `mktemp -d /tmp/r1-home.XXXXXX` / `mktemp -d /tmp/r1-tmp.XXXXXX` directories, outside the
     repository (D-R1-60).
  3. Rounds are its arguments (default `1 2 3`; `4` for D-R1-63); orders: round 1 `P0 P1 P2 P3`,
     round 2 `P1 P2 P3 P0`, round 3 `P2 P3 P0 P1`, round 4 `P3 P0 P1 P2`.
  4. Before each `timings.sh` run, the wait rule of D-R1-59 step 5: sample load1
     (`sysctl -n vm.loadavg`, field 2) and `hw.logicalcpu`; go when `load1 < cores / 2` and
     `pgrep -x cargo` and `pgrep rustc` print nothing; else `sleep 30` and sample again, at most 20
     samples. Each sample appends `SAMPLE <P> r<k> n=<i> load1=<x> cores=<n> <HH:MM:SS>` to
     `target/step1-s2/progress.txt`.
  5. When the 20 samples run out: append `WAIT-EXHAUSTED <P> round <k> <time>: STOP` and `EXIT`,
     exit 3, no further run (CP3, D-R1-64: the developer reports to the coordinator).
  6. Each run: append `START <P> round <k> <time> load=<vm.loadavg> cores=<n>`, run
     `TIMINGS_LABEL="<P>-r<k>" "$R/<P>/tests/tools/timings.sh" > target/step1-s2/<P>-r<k>.txt 2>&1`,
     append `END <P> round <k> rc=<rc> <time>`; after the last round append `DONE rounds <list>`.
  The file stays a scratch file under `target/` (never committed, D-R1-99); its text is the
  evidence of section 12.

### 17.9 After the Part B review (2026-12-03; Part B PASS, outcome "no change", no commit B)

- **D-R1-109 Section 12 S-R2 record.** The record follows D-R1-65 exactly: the table, then one
  line `Decision: no change (5.2 step 5: neither P1 nor P3 passes; Part B is empty)`. No summary
  line before it and no list of stale copies (those exist only in the owner's command of
  D-R1-112). Applied in section 12.
- **D-R1-110 Old S-R2 outputs.** `target/step1-s2-old/` and `target/step1-s2-invalid1/` may stay;
  they are never an input to any decision. AC-9 and every later spike write only to fresh
  directories (`target/r1-ac9/`, `target/r1-runner/`, `target/r1-ac9pre/`, each created empty;
  if one already exists, the run prints its STOP line and exits 3 instead of reusing it: D-R1-115,
  D-R1-117, D-R1-119).
- **D-R1-111 `tests/tools/timings.sh` fails loudly (Part D; amends D-R1-15 and D-R1-25).** This
  is the one repository change to `timings.sh` in step 1; rows, commands and medians are
  unchanged. Exact edits of `tests/tools/timings.sh` (line numbers at `128ae48`):
  1. Lines 37-38 (`tf="$(mktemp "$root/target/timings-time.XXXXXX")"` and the `trap` line) become:
     ```bash
     tf="$(mktemp "${TMPDIR:-/tmp}/timings-time.XXXXXX" 2>/dev/null)" || tf=""
     if [[ -z "$tf" ]]; then
         echo "timings: status=fail reason=tempfile dir=${TMPDIR:-/tmp}"
         exit 2
     fi
     trap 'rm -f "$tf"' EXIT
     ```
     (the time file moves to `TMPDIR`, so a copy without `target/` no longer breaks it; D-R1-107
     stays as written).
  2. In `print_row`, after `[[ "$oks" == *0* ]] && st=not-verified` add:
     ```bash
         local nv
         nv="$(printf '%s\n' $list | grep -c .)"
         if [[ "$nv" -lt "$runs" ]]; then st=fail; fail=1; fi
     ```
     (a run without a wall time leaves a gap in `list`, so fewer values than `runs` = `fail`).
  3. Before the two `printf 'timings: T1 ...'` / `T2` lines add
     `st_of() { if [[ -z "$1" ]]; then echo fail; elif [[ "$2" == 1 ]]; then echo ok; else echo not-verified; fi; }`
     and `[[ -z "$t1s" || -z "$t2s" ]] && fail=1`; in the two lines the status argument
     `"$([[ "$t1ok" == 1 ]] && echo ok || echo not-verified)"` becomes `"$(st_of "$t1s" "$t1ok")"`
     (T2: `"$(st_of "$t2s" "$t2ok")"`).
  4. Header comment: `Exit 0 always (it is a measurement), 2` / `# when a cargo command itself
     fails.` becomes `Exit 0 always (it is a measurement), 2` / `# when a cargo command fails, the
     time file cannot be created or a row has no wall time (status=fail, refactor step 1, D-R1-111).`
  The existing `[[ "$fail" -ne 0 ]] && exit 2` gives rc 2. Order (amends D-R1-87): **D0**, before
  AC-9: these edits in the working tree, then the precheck; D1 (AC-9) then measures **both**
  copies with this script: `mkdir -p "$H/target"` and then `cp tests/tools/timings.sh
  "$H/tests/tools/timings.sh"` right after the HEAD archive is extracted (before the label patch;
  D-R1-119), so HEAD and tree use the same
  measuring script (the `T` copy gets it by `rsync`). Commit D carries the file.
  Edit 5 (`attempt()`) is D-R1-120. **AC-9 precheck: superseded by the block of D-R1-115** (the
  text below is the old form, kept for the record; do not run it):
  ```bash
  mkdir target/r1-ac9pre && d="$(mktemp -d /tmp/r1-nowrite.XXXXXX)" && chmod 500 "$d"
  TMPDIR="$d" tests/tools/timings.sh > target/r1-ac9pre/out.txt 2>&1; echo "rc=$?" >> target/r1-ac9pre/out.txt
  chmod 700 "$d" && rmdir "$d"
  ```
  Expected `target/r1-ac9pre/out.txt`, exactly two lines: `timings: status=fail reason=tempfile
  dir=<the mktemp path>` and `rc=2`; no cargo command runs (the script stops before the header
  line). Any other content: AC-9 does not start; report to the coordinator.
- **D-R1-112 Owner cleanup of S-R2 leftovers.** Exactly
  `rm -rf -- /tmp/r1-s2.2QGpoE /tmp/r1-s2.4qVQjm /tmp/r1-s2.UE6dmA /tmp/r1-home.3xhR1L /tmp/r1-home.SR091r /tmp/r1-tmp.9vSImy /tmp/r1-tmp.zAfjeD`.
  Only the owner runs it; no agent runs it or any part of it.
- **D-R1-113 Runner-comparison driver `target/r1-runner.sh`** (C2 of D-R1-68; scratch, never
  committed; location D-R1-117, runs.txt and exit rules D-R1-118, which win over this item where
  they differ). Required behaviour, exactly: (1) refuses to start if `target/r1-runner/` exists:
  prints `r1-runner: STOP exists target/r1-runner` and exits 3; (2) checks
  the fallback directory of D-R1-56 (10 entries, `cargo nextest --version` failing) and exits 2
  with `r1-runner: fallback dir not ready` otherwise, having created nothing; only then
  `mkdir target/r1-runner` (order D-R1-123); (3) runs the warm-up of D-R1-59 step 3, then
  rounds 1-3 in the orders of step 4, each run as `just ci full test` or `just ci fast test-unit`
  with `CI_PATH` unset (NX) or `CI_PATH="$PWD/target/no-nextest:/usr/bin:/bin:/usr/sbin"` (CT);
  (4) before each run the wait rule of D-R1-59 step 5; a run skipped by an exhausted wait is
  retried once after the round's fourth run, in the round's order; (5) after each run copies
  `target/ci/last.txt` to `target/r1-runner/<round>-<nx|ct>-<stage>.last.txt` and appends the
  step 7 line to `runs.txt` (`round=0` for warm-up runs, `counted=0`); (6) a warm-up run that is
  not PASS: append `WARMUP-FAIL <runner> <stage>`, exit 3 (CP5 rule); (7) at the end appends
  `DONE`. The medians and the outcome are computed afterwards from `runs.txt` by the exact `awk`
  command of D-R1-118.
- **D-R1-114 Part C placements left open.** (a) `NX_FAILS`, `NX_CRASH`, `NX_HANGS` are defined
  directly after `NX_COUNTS`, in that order, which itself follows the `LIBTEST_PREFIX=` line of
  `scripts/ci/run.sh`. (b) The D-R1-81 block is inserted directly after
  `scripts/ci/selftest.sh:147` (the line `check "T-CI-1 D261 CI_STRICT=1: stage FAIL
  reason=provisional" ...`); the D-R1-101 check follows it. (c) New fixture files have mode
  100644 like the existing ones (`fixture-pass.sh` is 100644); `scripts/test-run.sh` is 100755.
  (d) If `just ci full ci-selftest` fails in C1, the developer stops and reports; C2 does not
  start.


### 17.10 After the 17.9 spec review (2026-12-03; coordinator rulings)

- **D-R1-115 AC-9 precheck, one fail-closed block (replaces the D-R1-111 precheck).** Run in D0,
  from the repository root, after the D-R1-111 and D-R1-120 edits and before AC-9; it is also the
  `D0` line of the section 7 verification block. Exact text:
  ```bash
  ( set -eu
    d=target/r1-ac9pre
    if [ -e "$d" ]; then echo "precheck: STOP exists $d"; exit 3; fi
    mkdir -p target
    mkdir "$d"
    nw="$(mktemp -d /tmp/r1-nowrite.XXXXXX)"
    chmod 500 "$nw"
    rc=0
    TMPDIR="$nw" tests/tools/timings.sh > "$d/out.txt" 2>&1 || rc=$?
    echo "rc=$rc" >> "$d/out.txt"
    chmod 700 "$nw"
    if printf 'timings: status=fail reason=tempfile dir=%s\nrc=2\n' "$nw" | cmp -s - "$d/out.txt"; then ok=1; else ok=0; fi
    rmdir "$nw"
    if [ "$ok" = 1 ]; then echo "precheck: ok"; else echo "precheck: FAIL"; cat "$d/out.txt"; exit 4; fi )
  ```
  Expected: stdout exactly `precheck: ok`, exit status 0; `target/r1-ac9pre/out.txt` holds exactly
  `timings: status=fail reason=tempfile dir=/tmp/r1-nowrite.<6 chars>` and `rc=2`; no cargo
  command runs. Exit 3 (`precheck: STOP exists ...`) or 4 (`precheck: FAIL` plus the file): AC-9
  does not start, the developer reports to the coordinator. Verified on a scratch copy of
  `timings.sh` with the D-R1-111 edit 1 applied: first run `precheck: ok` / exit 0, second run
  `precheck: STOP exists target/r1-ac9pre` / exit 3.
- **D-R1-116 `tests/tools/timings.sh` is a Part D file.** It is listed in section 0 (Part D row),
  in commit D (D-R1-94, with its Spec line) and allowed by AC-10 (D-R1-95) from D0 until commit D.
  D-R1-15 and the section 0 order paragraph are amended in place: the rows and commands of
  `timings.sh` stay; only the fail-loud lines of D-R1-111 and D-R1-120 change.
- **D-R1-117 Runner driver location.** The driver of D-R1-113 is the file `target/r1-runner.sh`
  (scratch, never committed). Its output directory `target/r1-runner/` must not exist when it
  starts; if it exists the driver prints `r1-runner: STOP exists target/r1-runner` and exits 3,
  nothing else. Otherwise, after the fallback check (D-R1-123), it runs `mkdir target/r1-runner`
  and writes only there:
  `runs.txt`, `progress.txt` and the `<round>-<nx|ct>-<stage>.last.txt` copies (round `0` for
  warm-up). D-R1-110 and D-R1-113 are amended in place.
- **D-R1-118 `runs.txt`, waits, exit codes and the outcome command (amends D-R1-59 steps 5, 7, 8
  and D-R1-113).**
  1. Run id: `<round>-<nx|ct>-<stage>` (`0-` for warm-up), e.g. `1-nx-test`, `2-ct-test-unit`.
  2. Line of a run that ran: `run=<id> round=<k> runner=<nx|ct> stage=<test|test-unit> t=<s>
     load_before=<x> load_after=<y> cores=<n> status=<PASS|FAIL> counted=<0|1>`, one
     line, fields in this order. `t=` is plain seconds without the trailing `s`, taken from the
     stage line of `target/ci/last.txt` with
     `awk -v s="<stage>" '$1 == "stage" && $2 == s { v = $4; sub(/^t=/, "", v); sub(/s$/, "", v); print v; exit }' target/ci/last.txt`;
     `status` is field 3 of that line, read and recorded per D-R1-124. `load_before` is the `load1` of the sample that let the run
     start, `load_after` one `load1` sample taken right after the run. `counted=1` only when round >= 1, status PASS and the
     runner key matches (D-R1-59 step 6).
  3. Wait (D-R1-59 step 5) before **every** run, warm-up included. Each sample appends
     `SAMPLE <id> n=<i> load1=<x> cores=<n> <HH:MM:SS>` to `progress.txt`; each run appends
     `START <id> <HH:MM:SS>` before and `END <id> rc=<rc> <HH:MM:SS>` after.
  4. Exhausted wait of a counted-round run: append `run=<id> t=- status=skipped-wait` to
     `runs.txt` and go on with the round; the run is retried once after the round's fourth run, in
     the round's order. If the retry's wait is exhausted too: append
     `run=<id> t=- status=skipped-wait-final` to `runs.txt` and `WAIT-EXHAUSTED <id>: STOP` and
     `EXIT` to `progress.txt`, exit 3; no outcome is computed and the developer reports to the
     coordinator.
  5. Warm-up: an exhausted wait appends `WARMUP-FAIL <nx|ct> <stage> wait`, a run that is not PASS
     appends `WARMUP-FAIL <nx|ct> <stage> <status>`, each to `runs.txt` and `progress.txt`; then
     exit 3 (back to C1, D-R1-59 step 6).
  6. Normal end: append `DONE` to `runs.txt` and `progress.txt`, exit 0.
  7. Outcome, run by the developer after exit 0, exact command (prints two lines, `test` then
     `test-unit`):
     ```bash
     awk '
     function med(k,   a, b, c) { a = v[k, 1]; b = v[k, 2]; c = v[k, 3]; if ((a <= b && b <= c) || (c <= b && b <= a)) return b; if ((b <= a && a <= c) || (c <= a && a <= b)) return a; return c }
     / counted=1( |$)/ { r = ""; s = ""; t = ""; for (i = 1; i <= NF; i++) { split($i, kv, "="); if (kv[1] == "runner") r = kv[2]; else if (kv[1] == "stage") s = kv[2]; else if (kv[1] == "t") t = kv[2] }; k = s SUBSEP r; n[k]++; v[k, n[k]] = t + 0 }
     END { split("test test-unit", st, " "); for (j = 1; j <= 2; j++) { s = st[j]; kc = s SUBSEP "ct"; kn = s SUBSEP "nx"; if (n[kc] != 3 || n[kn] != 3) { printf "median stage=%s ct=- nx=- ratio=- outcome=cargo status=NOT-VERIFIED\n", s; continue }; c = med(kc); x = med(kn); printf "median stage=%s ct=%s nx=%s ratio=%.4f outcome=%s\n", s, c, x, x / c, (x <= 1.05 * c) ? "nextest" : "cargo" } }
     ' target/r1-runner/runs.txt
     ```
     Line form `median stage=<test|test-unit> ct=<s> nx=<s> ratio=<nx/ct> outcome=<nextest|cargo>`;
     `outcome=nextest` iff `median_nx <= 1.05 * median_ct` on the unrounded values (the 4-decimal
     `ratio` is for reading only). With exactly 3 counted values the median is the middle value,
     the same result as `timings.sh`'s `median` (D-R1-63). A stage with other than 3 counted
     values per runner prints `ct=- nx=- ratio=- outcome=cargo status=NOT-VERIFIED` (D-R1-59 step
     8). D-R1-59 step 9 maps the two `outcome=` values to O-both / O-unit / O-all / O-none.
     Verified with the macOS `awk` on a sample `runs.txt` (one stage with 3 + 3 values, one with
     3 + 2): `median stage=test ct=74 nx=117 ratio=1.5811 outcome=cargo` and the NOT-VERIFIED line.
- **D-R1-119 AC-9 copies and driver `target/r1-ac9.sh`** (scratch, never committed).
  1. Copies, in D1, in this order: `H="$(mktemp -d /tmp/r1-head.XXXXXX)"; git archive a4d8d4f | tar
     -x -C "$H"`; `mkdir -p "$H/target"`; `cp tests/tools/timings.sh "$H/tests/tools/timings.sh"`;
     the label patch of 5.2 step 1 in `$H`; then
     `T="$(mktemp -d /tmp/r1-tree.XXXXXX)"; rsync -a --exclude target --exclude .git ./ "$T/"`;
     `mkdir -p "$T/target"`; the label patch in `$T`. Then
     `printf '%s\n%s\n' "$H" "$T" > target/r1-ac9-dirs.txt` (line 1 HEAD, line 2 tree; overwritten
     on each attempt).
  2. Start: with no argument or `1 2 3`, if `target/r1-ac9/` exists the driver prints
     `r1-ac9: STOP exists target/r1-ac9` and exits 3; otherwise `mkdir target/r1-ac9`. With the
     argument `4` (D-R1-100), it requires `target/r1-ac9/progress.txt` ending in
     `DONE rounds 1 2 3` and no `head-r4.txt` / `tree-r4.txt`; otherwise it prints
     `r1-ac9: STOP round 4 not allowed` and exits 3. If either path of `target/r1-ac9-dirs.txt`
     lacks an executable `tests/tools/timings.sh`, it prints `r1-ac9: STOP copies not ready` and
     exits 3.
  3. Environment as D-R1-108 item 2 (real `CARGO_HOME` / `RUSTUP_HOME` exported, fresh
     `mktemp -d /tmp/r1-home.XXXXXX` / `mktemp -d /tmp/r1-tmp.XXXXXX` as `HOME` / `TMPDIR`).
  4. Orders: rounds 1 and 3 `head tree`; round 2 `tree head`; round 4 `tree head` (D-R1-100).
  5. Wait before each run exactly as D-R1-108 items 4 and 5, with `<P>` = `head` or `tree`, lines
     to `target/r1-ac9/progress.txt`: `SAMPLE <head|tree> r<k> n=<i> load1=<x> cores=<n>
     <HH:MM:SS>`; exhausted: `WAIT-EXHAUSTED <head|tree> round <k> <HH:MM:SS>: STOP`, `EXIT`,
     exit 3 (stop AC-9 and report, D-R1-100).
  6. Each run: `START <head|tree> round <k> <HH:MM:SS> load=<vm.loadavg> cores=<n>`, then
     `TIMINGS_LABEL="<head|tree>-r<k>" "<H|T>/tests/tools/timings.sh" >
     target/r1-ac9/<head|tree>-r<k>.txt 2>&1`, then `END <head|tree> round <k> rc=<rc>
     <HH:MM:SS>`; a non-zero `rc` is recorded and the rounds go on (the rows it leaves are judged
     by D-R1-100). After the last round of the call: `DONE rounds <list>`, exit 0.
  7. Output files, exactly: `target/r1-ac9/progress.txt`, `target/r1-ac9/head-r<k>.txt`,
     `target/r1-ac9/tree-r<k>.txt` (k = 1..3, and 4 if run). Copies are removed by D-R1-50.
- **D-R1-120 `attempt()` truncates the time file.** In `tests/tools/timings.sh` `attempt()`, the
  line `: > "$tf"` is inserted directly before `/usr/bin/time -p -o "$tf" "$@" >/dev/null 2>&1`
  (`tests/tools/timings.sh:46` at `128ae48`), with the same indentation, so a run whose
  `/usr/bin/time` writes nothing cannot reuse the previous run's `real` line. Part D, commit D
  (D-R1-116).
- **D-R1-121 `NX_COUNTS` placement.** `NX_COUNTS` is inserted directly after
  `scripts/ci/run.sh:92` (`LIBTEST_PREFIX='^(test [^ ]+ \.\.\. )?'`), then `NX_FAILS`,
  `NX_CRASH`, `NX_HANGS` (D-R1-114 a). D-R1-73's wording is fixed in place.
- **D-R1-122 Stale-copy listing.** The hand-off listing of D-R1-50 stays: every S-R2 or AC-9
  hand-off lists the exact stale paths for the owner's cleanup. D-R1-109 limits only the section
  12 record (no stale-copy list there); the two do not conflict.
- **D-R1-123 Runner driver start order.** `target/r1-runner.sh` starts in exactly this order:
  (1) if `target/r1-runner/` exists: `r1-runner: STOP exists target/r1-runner`, exit 3; (2) the
  fallback check of D-R1-113 (2): on failure `r1-runner: fallback dir not ready`, exit 2, nothing
  created; (3) `mkdir target/r1-runner`. A stale `target/r1-runner/` left by any STOP is removed
  only by the owner: the developer stops and reports the exact command
  `rm -rf -- target/r1-runner` (run from the repository root) and never runs it. D-R1-113 and
  D-R1-117 are amended in place.
- **D-R1-124 `last.txt` freshness and status.** Before each run (warm-up included) the runner
  driver runs `rm -f target/ci/last.txt`. After the run, if `target/ci/last.txt` is missing or has
  no `stage <stage> ` line, the runs.txt line carries `t=- status=FAIL counted=0` (the other fields
  as D-R1-118 item 2), and the `.last.txt` copy is skipped. A stage line whose field 3 is anything
  other than `PASS` is recorded `status=FAIL counted=0` with its `t=`. A warm-up run recorded
  `status=FAIL` is a WARMUP-FAIL (D-R1-118 item 5). `target/r1-ac9.sh` does not read `last.txt`
  (it reads only `timings.sh` output, D-R1-119), so this rule does not apply to it.
- **D-R1-125 Stale "not changed" wording.** 5.2 step 1 ("The repository's `timings.sh` is not
  changed") and the D-R1-25 row ("the repository script stays unchanged") are marked
  `(amended by D-R1-116)` in place.
- **D-R1-126 Precheck leftovers.** If the D-R1-115 block is interrupted, any `/tmp/r1-nowrite.*`
  directory it leaves (possibly mode 500) goes into the D-R1-122 stale listing of the hand-off with
  its exact path, for the owner's cleanup (`chmod 700 -- <path> && rmdir -- <path>`); the developer
  never removes it. A left `target/r1-ac9pre/` is handled like D-R1-123: the developer reports
  `rm -rf -- target/r1-ac9pre` for the owner and does not rerun the precheck until it is gone.

### 17.11 After Part C (2026-12-03; runner comparison done, outcome O-unit)

- **D-R1-127 rustfmt wins on formatting only.** The developer wrapped one line of the D-R1-82
  `audit_a016` body (the `ci.iter().any(...)` line) as rustfmt prints it, because the exact spec
  text failed `just fmt-check`. Accepted. General rule for every code body in this spec: the
  content (tokens, order, strings, logic) is normative; where `cargo fmt` formats it differently,
  the rustfmt output is used and no ruling is needed.
- **D-R1-128 Runner comparison record (D-R1-59 step 9).** Section 12 holds a "Runner comparison
  (D-R1-59)" record: the two lines of the D-R1-118 `awk` command copied from
  `target/r1-runner/outcome.txt`, one `loads:` line and one `Decision:` line. Result: `test`
  ct=78 nx=110 (stays on cargo test), `test-unit` ct=36 nx=29 (nextest): **O-unit**; the files
  of commit C are the O-unit set of D-R1-85. The `loads:` line is computed from `runs.txt`
  (verified 2026-12-03): `load_before` of the 12 `counted=1` runs spans 2.97-4.57 (2.13 is the
  first warm-up run, counted=0), `cores=10`, 16 of 16 lines PASS, 12 of them counted.
- **D-R1-129 AC-6 evidence under O-unit.** Only `test-unit` is adopted, so the blocking AC-6 (a)
  evidence is the unit selection: 1125 listed, 4 of them ignored (coordinator figure, not checked
  here). The workspace, e2e-hooks and soak listings of D-R1-83 (a) are extra evidence and do
  not block. D-R1-83 (b) and (c) apply to `test-unit` only.

### 17.12 Part D rulings

- D-R1-130: D-R1-89 E2. The ci.md line 131 "Runs" cell is replaced entirely by the E2 O-unit text; the "new recipe:" prefix is dropped.
- D-R1-131: D-R1-89 E10. Append to the end of the D251 "Deviation / interpretation" cell, exactly: "Refactor step 1 (2026-12, D-R1-10..13, D-R1-26..29, D-R1-51..86): `test-unit` runs through `scripts/test-run.sh` (cargo-nextest 0.9.152 with a cargo test fallback); `CI_STRICT=1` fails a fallback or version mismatch; `test` stays on cargo test (D-R1-59)."
- D-R1-132: D-R1-94 spec content for commit D. Section 12 gets an "AC-9 build timings (D-R1-119)" record. It is a table with columns Row | HEAD r1 r2 r3 | HEAD median | tree r1 r2 r3 | tree median | tree vs HEAD % (one decimal), one row per T1-T7. Then one line `loads: load_before <min>-<max>, cores=10, rounds <n>`. Then one line `Decision: AC-9 <PASS|FAIL> (<the AC-9 criterion from the spec, quoted>)`. Copy the numbers from the AC-9 output files by script; do not retype them. Add 17.12, these rulings, and the AC-9 record to the commit D file list.
- D-R1-133: the minor readings are accepted as stated: the D-R1-88 Profile line "no change (S-R2: neither P1 nor P3 passes)"; the Runners line "`just test-unit` on cargo-nextest 0.9.152, `just test` on cargo test"; the E8 `runner` item goes after the `provisional` item in the same list.
- D-R1-134: the `e2e-sound` failure of the D3 `just ci full` run is classified, not fixed. Exact steps, each gated by D-R0-26: (1) record the audio state: `system_profiler SPAudioDataType | grep -E 'Default Output Device|Output Source|^ {8}[A-Za-z].*:$'`, saved to target/r1-d3/audio.txt; (2) on the tree, run only that stage with the single-stage form of `just ci` (if run.sh has none, STOP and report) and copy last.txt to target/r1-d3/e2e-sound-rerun1.txt; (3a) if step 2 PASSes: run `just ci full` once more; if every stage matches AC-0, that run supplies the D3 stage times and progress.md records "e2e-sound: one transient device failure, rerun PASS (D-R1-134)", then PERF.md, AC-8 and staging per D-R1-94 continue; if `ci full` fails again in any stage, STOP; (3b) if step 2 FAILs: run the same stage in the HEAD copy /tmp/r1-head.wiLfXa (a4d8d4f) with the same isolated HOME/TMPDIR rules, save the result to target/r1-d3/e2e-sound-head.txt, then STOP and report both results plus audio.txt. The live app and the system audio settings are never touched. (amended by D-R1-135)

### 17.13 Amendments of 2026-12-03

- D-R1-135: coordinator ruling D-R0-26a (owner decision, 2026-12-03; docs/specs/refactor-step0.md 2.1 and section 8) applies to every run made after this date: no wait for load1 (load1 and cores still recorded per run/round); the wait loops of the drivers of this spec keep only the "no cargo / rustc of ours" condition (20 samples, 30 s apart, exhausted = the old WAIT-EXHAUSTED stop); A/B rows keep interleaved rounds and medians; an absolute-number gate does not block and is reported with its loads as NOT VERIFIED; runs already made under D-R0-26 (S-R2 record, runner comparison, AC-9 of commit D) stay valid and are not re-run.
- D-R1-136: the bench GPU time/frame row (4.165 ms against the 4 ms budget) is an absolute-number gate. Under D-R0-26a it does not block: it is reported with its load as NOT VERIFIED. Step 1 changes no runtime code, so this is decided by AC-8, not by more ci runs; no third `ci full`. (1) AC-8 runs now, exactly as specified, including the release-binary comparison against the HEAD artifacts, and all of it is recorded. (2) If AC-8 PASSes: both `ci full` failures (e2e-sound in run 1, the bench GPU row in run 2) are classified as machine state, NOT VERIFIED, non-blocking; run 2 (20261203T105604Z-11731) is the D3 run for the D-R1-105 stage-times table, with the bench row annotated "GPU time/frame 4.165 ms > 4 ms budget, NOT VERIFIED (D-R0-26a, load1 1.95), release binary identical to HEAD (AC-8)"; docs/PERF.md is written per D-R1-88 and D-R1-105; exactly the planned commit D list (D-R1-94 plus docs/specs/refactor-step0.md) is staged; the cached stat and status are reported. (3) If AC-8 FAILs or cannot determine identity: STOP and report. /tmp/r1-head.wiLfXa is kept until the coordinator says otherwise.
- D-R1-137: AC-8 (line ~795) uses `git diff a4d8d4f --stat -- ':(glob)crates/*/src/**'`, expected to list only crates/inkterm-app/src/arch_rules.rs; the plain 'crates/*/src' pathspec matches no file. AC-8 runs its cmp of target/release/inkterm after the hook_guard --release tests, or compares the deps binary named in ac8.txt. The 2026-12-03 run is valid: its cmp ran before the rebuild.
- D-R1-138: ratify these Part D choices as recorded: the CONTRIBUTING (b) wording "`just test-unit` runs ... and falls back"; the Decision-line suffix; loads from the per-round SAMPLE values; the bench, Tree values and e2e-sound lines under the stage-times table (D-R1-105 has no bench row); keeping "bash 3.2 compatible." in the timings.sh header.
- D-R1-139: in-place fixes. 17.7 enumeration adds "D-R1-130..D-R1-134 (5, 17.12), D-R1-135..D-R1-139 (5, 17.13)". D-R1-134 gets "(amended by D-R1-135)". The D-R1-94 file list adds docs/specs/refactor-step0.md (D-R1-136).
