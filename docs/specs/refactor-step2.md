# Refactor step 2: `inkterm-app` gets `lib.rs` and a thin `main.rs` - implementation specification

Status: **draft 3 (2026-12-03), coordinator rulings D-R2-45..D-R2-52 and the spec-review rulings
D-R2-53..D-R2-66 applied, sweep closures D-R2-67..D-R2-70, the rulings D-R2-71..D-R2-73 on the draft 3 open items and
the re-review rulings D-R2-74..D-R2-82, D-R2-83 (load rule D-R0-26a) D-R2-84, D-R2-85 (the tools under D-R0-26a) and D-R2-86 (only guard-clean runs count) added; written while step 1 Part D is
still open (step 2 starts only after its commit exists, D-R2-49).** Step 2 of the 13-step
migration (`docs/specs/target-architecture.md`, row 2: "`inkterm-app` gets a `lib.rs` and a thin
`main.rs` | tests can call app code; unblocks steps 3 to 8"). Scope approved by the owner (relayed
by the coordinator): step 2 only; step 3 and later are out of scope. Decisions **D-R2-1..D-R2-92**
(92 in total, section 9). Section 16 records the coordinator's rulings on the items of draft 1;
section 17 records that the draft 3 open items are closed (D-R2-71..D-R2-73) and that O-4 and O-5,
opened by D-R0-26a, are closed (D-R2-84, D-R2-85).

**Owner rule (in force from 2026-12-03): the spec decides everything before the build** (names,
paths, contents, commands, expected numbers); the developer never chooses. A point this spec does
not close is a gap: **the developer stops and reports it** (section 14.3).

Step 2 moves the crate root of `inkterm-app` from a binary to a library and changes nothing the
shipped app does. Every module, its attributes and the start-up sequence stay byte-identical; the
only new runtime code is the three code lines of the new `src/main.rs`.

Claims marked **(verified)** were checked on 2026-12-03 in `~/Documents/inkterm`, branch
`session-server`, HEAD `dc7ffbe` (step 1 Part C) plus the uncommitted Part D edits of step 1
(`CONTRIBUTING.md`, `docs/MAP.md`, `docs/STACK.md`, `docs/specs/ci.md`, `tests/tools/timings.sh`),
by reading the files cited and by `cargo metadata --no-deps` (no build, no test and no app was
run for this spec). **(sourced)** = taken from the step 1 record (`docs/specs/refactor-step1.md`),
not re-measured. **(unverified)** = not yet run; section 10 collects those. Line numbers are of
that working tree; **the quoted anchor text is normative, the line number is a hint**. An anchor
that is not found exactly as often as stated is a gap (stop and report).

---

## 0. Parts, files and order

| Part | What | Files written |
|---|---|---|
| A | The library target, the thin binary, the guards, the recipe and script selections, the living docs | `crates/inkterm-app/src/lib.rs` (`git mv` of `src/main.rs`, then 3 edits), `crates/inkterm-app/src/main.rs` (new, 7 lines), `crates/inkterm-app/Cargo.toml` (edit), `crates/inkterm-app/src/arch_rules.rs` (edit), `crates/inkterm-app/src/audit_b_tests.rs` (1 comment line), `crates/inkterm-app/src/layout/space.rs` (1 comment line), `crates/inkterm-app/tests/it/lib_api.rs` (new), `crates/inkterm-app/tests/it/main.rs` (1 line), `justfile` (2 lines), `scripts/test-run.sh` (3 lines + 1 comment line), `tests/tools/timings.sh` (1 line + 2 comment lines of 4.6, and the 4.9 patch), `tests/tools/baseline.sh` (4.9 patch), `tests/tools/bench.sh` (4.9 patch), `tests/tools/latency-summary.py` (4.9 patch), `scripts/ci/selftest.sh` (1 line, 4.9 patch), `ARCHITECTURE.md`, `docs/MAP.md`, `docs/TESTING.md`, `CONTRIBUTING.md`, `docs/specs/ci.md` (edits of 4.8), `docs/specs/refactor-step2.md` (this spec) |
| B | Measurements and their record | `docs/PERF.md` (append "Refactor step 2"), `docs/specs/refactor-step2.md` (section 12) |

Order (D-R2-33): preconditions P-1..P-5, AC-0 capture before the first edit, Part A, its
acceptance, review, commit A; then Part B on the tree at commit A, its acceptance, review, commit
B. Section 6 lists every step. Not touched by any part: the workspace `Cargo.toml`, `Cargo.lock`,
`.gitignore`, `.github/`, `.config/nextest.toml`, `scripts/ci/*` (except the one line of
`scripts/ci/selftest.sh` in 4.9), every other crate, every file of
`crates/inkterm-app/src/` not named above.

---

## 1. Facts this spec builds on

### 1.1 The app crate today (verified)

- `inkterm-app` has two targets (`cargo metadata --no-deps`): bin `inkterm`
  (`crates/inkterm-app/src/main.rs`, `test = true`) and test `it`
  (`crates/inkterm-app/tests/it/main.rs`). No lib target. Manifest:
  `crates/inkterm-app/Cargo.toml:21-23` is the only target table:
  ```toml
  [[bin]]
  name = "inkterm"
  path = "src/main.rs"
  ```
- `crates/inkterm-app/src/main.rs` is 234 lines: a 3-line `//!` header (`:1-3`), 51 `mod`
  declarations with their attributes (`:5-69`), 4 `use` lines (`:71-77`), the debug-only helper
  `render_ipc_dialog_flag` (`:79-97`) and `fn main() -> ExitCode` (`:99-234`). It has no
  crate-level attribute (`#![...]`), no test and no `include_*!`.
- Every module is private (`mod x;`). 8 are `#[cfg(test)]` (`arch_rules`, `audit_b_tests`,
  `image_e2e`, `lamp_pty`, `mark_pty`, `shell_inject_pty`, `sidebar_pty`, `t_sec_app`), 1 is
  `#[cfg(feature = "soak")]` (`soak`), 1 is `#[cfg(debug_assertions)]` (`ui_selftest`), 1 carries
  `#[allow(dead_code, reason = ...)]` (`ipc`).
- The binary's crate name is `inkterm`, so module paths are `inkterm::app`, `inkterm::win`, ...;
  `tracing` takes its default target from the module path. `logging::enabled_for`
  (`crates/inkterm-app/src/logging.rs:55-62`) treats a target as Inkterm's own when it is
  `inkterm`, starts with `inkterm::` or starts with `inkterm_`.
- No file of `crates/inkterm-app/src` or `tests/it` uses `module_path!`, `type_name`,
  `CARGO_PKG_NAME`, `CARGO_CRATE_NAME` or `CARGO_BIN_NAME` (grep, 0 hits). The only
  `current_exe` is `crates/inkterm-app/src/cli.rs:746` (the app locating its assets, not a test).
  Unit tests in `src/` never start the binary; the integration tests find it through
  `env!("CARGO_BIN_EXE_inkterm")` (`tests/it/hook_guard.rs:16` and others).
- Tests that read source files by path read directories or named files, never `main.rs` for its
  content: `sound.rs:1160`, `win/input.rs:1101`, `layout/space.rs:2492` scan `src/`;
  `arch_rules.rs:537,721` read the workspace manifest. `layout/space.rs:2353` mentions `main.rs`
  in a comment only. The scan of `layout/space.rs` (`mod hook_guard`, `:2344-2500`) reads every
  file of `src/`; `lib.rs` will hold what `main.rs` holds today, the new `main.rs` holds no tab
  mutator.
- `inkterm-app` has no insta snapshots (insta is not a dev-dependency,
  `crates/inkterm-app/Cargo.toml:58-60`); `crates/inkterm-app/proptest-regressions/` is keyed by
  source file path and is not affected by a new crate root in the same `src/`.
- Workspace lints (`Cargo.toml:79-96`): `clippy::all` and `clippy::pedantic` at warn (the gates
  run `-D warnings`), `unwrap_used`, `expect_used`, `undocumented_unsafe_blocks`. No
  `missing_docs`, no `unreachable_pub`. `clippy.toml`: `allow-unwrap-in-tests`,
  `allow-expect-in-tests`.

### 1.2 Who selects the app's unit tests by target (verified)

`grep -rnE -- '--bin inkterm|bin/inkterm'` over `justfile`, `scripts`, `tests/tools`, `.github`,
`.config`, `crates/*/src`, `crates/*/tests` and the living docs:

| Place | Text today | Kind |
|---|---|---|
| `justfile:93` (recipe `test`, second line) | `cargo test -p inkterm-app --features soak --locked --offline --no-fail-fast --bin inkterm soak:: -- --nocapture \|\| rc=1` | test selection |
| `justfile:282` (recipe `e2e-sound`) | `cargo test --locked --offline -p inkterm-app --bin inkterm -- --ignored --nocapture mech_key_path_reaches_the_real_device` | test selection |
| `scripts/test-run.sh:42`, `:43`, `:50` | `--workspace --lib --bin inkterm` (nextest run, nextest list, cargo test fallback) | test selection |
| `crates/inkterm-app/src/audit_b_tests.rs:4` | `` run one with `cargo test -p inkterm-app --bin inkterm audit_b_tests::bug_b_NNN -- --ignored`. `` | comment |
| `docs/specs/ci.md:131`, `:134-136`, `:441`, `:612`; `docs/TESTING.md:74` | 4 + 1 lines | living docs |
| `tests/tools/bench.sh:151,427`, `tests/tools/baseline.sh:53,55`, `tests/tools/latency-owner.sh:14` | `cargo build ... --bin inkterm` | build of the binary: **unchanged** |
| `scripts/ci/fixtures/fixture-nx-silent.sh` (15 lines), `fixture-silent-login.sh:3`, `fixture-silent-zdotdir.sh:3` | captured or synthetic logs | fixtures: **unchanged** (D-R2-13) |

`scripts/ci/run.sh`, `meta.sh` and `selftest.sh` contain no `--bin`, no `unittests` and no
`src/main.rs` pattern (grep, 0 hits): the driver's parsers do not depend on the target kind.

### 1.3 `arch_rules` today (verified)

`crates/inkterm-app/src/arch_rules.rs` (960 lines, `wc -l`; a `#[cfg(test)]` module of the bin):

- Dependency rules over `cargo metadata` for both Apple targets: name sets (`:107-155`), the rule
  table R-1..R-11 and R-F1..R-F3 (`:201-383`), R-12 membership in `check` (`:410-420`), the test
  `dependency_rules_hold` (`:560-591`), 8 synthetic tests in `mod sensitivity` (`:829-960`).
  Step 2 adds no crate and no cross-crate edge, so **none of these change** (D-R2-14).
- Test layout (step 1): `layout_violations` (`:664-718`) with R-T1..R-T4, the test
  `test_layout_holds` (`:744-754`), 4 synthetic tests in `mod layout_sensitivity` (`:756-827`).
  R-T3 (`:674`) exempts the bins `inkterm` and `esctest-harness`:
  `"bin" if t.test && t.name != "inkterm" && t.name != "esctest-harness" => {`.
  `clean_layout_has_no_violation` (`:780-789`) contains
  `target("a", "bin", "inkterm", true, false),` as an allowed target.
- 14 tests in total match the filter `arch_rules::` (sourced: step 1 D-R1-47, "running 14 tests").

### 1.4 Counts at BASE (sourced: step 1 D-R1-47, D-R1-57, D-R1-129)

BASE is the commit of step 1 Part D (P-1). Part D changes no test, so the Part A / C numbers hold:

| Selection | Executables | Tests listed | Ignored |
|---|---|---|---|
| `--workspace` | 18 (9 `it`, 8 libs, bin `inkterm`) | 1803 | 50 |
| `-p inkterm-app --features e2e-hooks` | 2 | 760 | 55 |
| `-p inkterm-app --features soak --bin inkterm` | 1 | 665 | 3 |
| unit selection `--workspace --lib --bin inkterm` | 9 | 1125 | 4 |

Stage keys: `test` passed=1758 failed=0 ignored=50 (cargo test); `test-unit` passed=1121 failed=0
ignored=4 `runner=nextest`. AC-0 re-captures all of them; a difference from this table is a gap.

### 1.5 Measurement tools that exist (verified)

- `tests/tools/timings.sh` (rows T1..T7, D-R0-3; fail-loud edits of step 1 Part D in the working
  tree). `:130` is `APP=crates/inkterm-app/src/main.rs`: the file the hot rows T3, T4 and T7
  touch. `:106` prints `$(git rev-parse --short HEAD)` (exactly one occurrence in the file).
- `tests/tools/baseline.sh` (`just baseline`, rows I1..I4, M1..M3, D-R0-4): builds the release
  binaries itself, isolates every app run (`env -i`, own `HOME` / `TMPDIR` under
  `target/baseline/run-<pid>`, hidden, ended by its own pid) and applies the load rule per run.
  Output line: `baseline: <row> value=<median><unit> min=<x> max=<y> runs=<n> load=... status=ok|not-verified`
  (`:12`, `:213-217`), units `%` and `MB`. Part A (4.9, D-R2-84) removes its load threshold and adds
  the key `load1=` after `runs=`.
- The hidden key-latency harness runs inside the `bench` stage; `scripts/ci/run.sh:702-711` copies
  it to the stage line as `latency-p50=<x>ms latency-p99=<x>ms latency-p999=<x>ms latency-n=<n>
  latency-lost=<n>` and adds `latency=not-verified` when the run was not valid.
- Step 0 baseline (`docs/PERF.md` "Refactor baseline (step 0, 2026-12-01)", `82634d8`):

  | Row | Median | Max |
  |---|---|---|
  | T1 / T2 / T3 / T4 / T5 / T6 / T7 | 73.19 / 31.87 / 0.50 / 0.98 / 0.67 / 1.36 / 1.43 s | - |
  | I1 | 0.00 % | 0.11 % |
  | I2 | 0.44 % | 0.56 % |
  | I3 | 2.11 % | 2.44 % |
  | I4 | 0.67 % | 1.27 % |
  | M1 | 579.00 MB | 581.0 MB |
  | M2 | 1858.00 MB | 1925.0 MB |
  | M3 | 20.30 MB | 21.46 MB |
  | key latency p50 / p99 / p99.9 | 16.61 / 26.19 / 31.07 ms (one run, n = 2000) | - |

- The step 1 timing driver `target/r1-ac9.sh` (D-R1-119) exists as a scratch file; step 2 does
  not depend on it: section 5.1 gives the full text of its own driver.

### 1.6 The load rule, quoted

Every timing and every runtime number of this spec is taken under D-R0-26 of
`docs/specs/refactor-step0.md` (section 8) **as amended by D-R0-26a** (2026-12-03, owner decision
relayed by the coordinator; `refactor-step0.md` 2.1 and section 8), both quoted verbatim and not
restated (D-R2-83):

> | D-R0-26 | Load threshold = the D261 rule: valid when the smaller 1-minute load sample is below `hw.logicalcpu / 2` (5.0 here); load and core count recorded with every number. The same threshold replaces the 2.0 threshold of the provisional session-server gates of D-SS-73 (coordinator ruling on former T-R0-2) | One load rule across benches; this machine rests at about 2-3. Coordinator addition (2026-12-01): a run is valid only if load1 < hw.logicalcpu/2 AND no agent or cargo/rustc process of ours is running (`pgrep -x cargo; pgrep rustc`, ignoring the measured app's own pid); load1 and the core count are recorded every round; a run above the limit is discarded, not counted |

> | D-R0-26a | **Coordinator ruling (owner decision, 2026-12-03), amends D-R0-26, D-R0-2 and D-R0-31 for new runs:** (1) No wait for load1. Every run starts immediately. load1 (field 2 of `sysctl -n vm.loadavg`) and the core count are still recorded for every run/round. (2) The guard stays: no other cargo/rustc of ours (pgrep check) runs during a measurement. If one runs, wait in 30 s samples, at most 20, and on exhaustion behave exactly as the old wait-exhausted rule. (3) A/B comparisons keep interleaved rounds and are judged on medians, as already specified. (4) An absolute-number gate (a comparison against fixed numbers or old baselines, not same-session A/B) does not block. It is reported with its loads and marked NOT VERIFIED. (5) Runs already made under D-R0-26 stay valid. | The background load on this Mac is permanent; a load threshold of `hw.logicalcpu / 2` can no longer be met, so waiting for it only stops every measurement. The no-concurrent-build guard keeps our own work from distorting a run; same-session interleaved A/B on medians cancels a steady background load |

How this spec applies D-R0-26a (D-R2-83): the drivers of 5.1 and 5.2 wait only for "no `cargo` /
`rustc`" (20 samples, 30 s apart) and still record load1 and the cores in every `SAMPLE` and
`START` line. Part A removes the tools' own load waits and the load threshold of `baseline.sh`
(4.9; D-R2-84, D-R2-85), and both copies of 5.1 and 5.2 run the fixed tools (4.10). After the
patch, `not-verified` never means load: it means only that the guard was violated (a `cargo` /
`rustc` / fuzz process ran, or the tool's own 120 s wait for none timed out), or, for the
latency line, a bad sample (no done line, counts that do not add up, more than 1 % lost).
Counting (D-R2-86): a `timings:` line counts only with `status=ok`; a `baseline:` line counts
only when its `value=` is a number and it says `status=ok`; a `stage bench PASS` line counts
with its `latency-*` keys only when it does not say `latency=not-verified`. `status=not-verified`,
`status=fail`, `value=na`, `latency=not-verified` and a bench stage that is not `PASS` never
count; a row left with fewer than 2 valid rounds on a side is `NOT-VERIFIED` and goes to the
extra round (5.1 item 4, 5.2 item 5). The step 0 baseline column of PERF.md is an absolute comparison and was already
informational (not a gate).

---

## 2. Goal

- `inkterm-app` = library target **`inkterm`** (`src/lib.rs`: the 51 modules and the entry point
  `run`) + binary target `inkterm` (`src/main.rs`: `fn main` that only calls `inkterm::run()`).
- The app's unit tests build as the library's test target; the binary is not a test target.
- Integration tests can name library items: one test (`lib_api`) proves it.
- Two new guards keep the shape: R-M1 (thin `main.rs`), R-M2 (the app's lib and bin targets).
- Measured: build timings against BASE in the same session, and idle CPU, per-pane memory and key
  latency of the tree against BASE, measured in the same session (D-R2-47).

## 3. Scope and non-goals

In scope: the crate root move, the two target tables of the app manifest, `arch_rules`, the
selections that name the app's unit-test target, one integration test, the living docs, the
load waits and the load threshold of `timings.sh`, `baseline.sh` and `bench.sh` (4.9), the
measurements.

Non-goals:

- **No runtime behaviour change.** No statement of the start-up sequence changes; no module body
  changes; log targets and `INKTERM_*` strings of the binary stay the same. Panic locations stay
  the same except in the code of the crate root (`render_ipc_dialog_flag` and the body of `run`):
  a panic there reports `src/lib.rs` and a line 4 or 8 higher (L1, L2 of 4.2) instead of
  `src/main.rs` (D-R2-63).
- **No module becomes `pub`** and no item is re-exported: the library's public API is exactly
  `pub fn run() -> ExitCode` (D-R2-4). Opening further items is the business of the step that
  needs them (steps 3 to 8).
- No new crate, no dependency or feature change, no `Cargo.lock` change, no profile change.
- No test moves, is renamed, changes its body or its `#[ignore]` state, except two lines of
  `arch_rules`: the assertion message of `test_layout_holds` (4.4 E6) and the one target line of
  `clean_layout_has_no_violation` (4.4 E7) (D-R2-17, D-R2-63).
- No change to `scripts/ci/run.sh`, its fixtures or golden, `.config/nextest.toml`,
  `.github/workflows/*`.
- No change to historical records (`docs/DEVIATIONS.md`, `docs/audit/*`, `docs/m*/`, finished
  feature specs, `docs/specs/refactor-step0.md`, `refactor-step1.md`, the "Refactor baseline" and
  "Refactor step 1" sections of `docs/PERF.md`, `SPEC.md`).
- Steps 3 and later (wakeup with `PaneId`, settings table, `Win` split, crate extraction).

---

## 4. Part A

### 4.1 `crates/inkterm-app/Cargo.toml` (D-R2-2, D-R2-3, D-R2-6)

The three lines of 1.1 (`[[bin]]`, `name = "inkterm"`, `path = "src/main.rs"`) are replaced by
exactly:

```toml
# Refactor step 2 (docs/specs/refactor-step2.md, D-R2-2, D-R2-3): the app code is a library and
# src/main.rs only calls `inkterm::run()`. The library is named `inkterm`, not the default
# `inkterm_app`, so module paths and the log targets stay `inkterm::...`.
[lib]
name = "inkterm"
path = "src/lib.rs"
doctest = false

# The unit tests live in the library; the binary has none (arch_rules R-T3).
[[bin]]
name = "inkterm"
path = "src/main.rs"
test = false
```

Nothing else in the manifest changes (`[features]`, `[dependencies]`, `[dev-dependencies]`,
`[lints]` stay). A library and a binary with the same name is Cargo's own default for a package
whose name has no hyphen; the outputs do not collide (`libinkterm.rlib` and `inkterm`) (sourced:
Cargo book, target auto-discovery; unverified for this workspace until AC-1).

How `tests/it` reaches the library (D-R2-7): Cargo links the package's library into every
integration test of the package under the library's name, so `tests/it/*.rs` writes
`inkterm::run` with no manifest change and no `extern crate`. `env!("CARGO_BIN_EXE_inkterm")`
keeps working (it is set for integration tests of a package with that binary).

### 4.2 `crates/inkterm-app/src/lib.rs` (D-R2-1, D-R2-4, D-R2-5)

1. `git mv crates/inkterm-app/src/main.rs crates/inkterm-app/src/lib.rs`.
2. Three edits in `lib.rs`; every other line stays byte-identical (the module list `:5-69` with
   its attributes and order, the `use` lines, `render_ipc_dialog_flag`, the body of the function).

   **L1** lines 1-3 (the `//!` header) become exactly these 7 lines:
   ```rust
   //! Inkterm application library: every module of the app and its entry point, [`run`].
   //!
   //! The `inkterm` binary (`src/main.rs`) only calls [`run`]. Command line:
   //! `inkterm [-e COMMAND ARGS...]`; see `inkterm --help`.
   //!
   //! The library target is named `inkterm`, not `inkterm_app`, so module paths and the `tracing`
   //! targets in the log stay `inkterm::...` (refactor step 2, `docs/specs/refactor-step2.md`).
   ```
   **L2** directly before the line
   `#[allow(clippy::too_many_lines, reason = "start-up sequence in one place")]` (old `:99`),
   these 4 lines are inserted:
   ```rust
   /// Runs the application: parses the command line, loads the configuration, claims the single
   /// instance and runs the event loop until the app quits. Returns the process exit code.
   /// Called only by `main` of the `inkterm` binary.
   #[must_use = "the exit code must be returned from `main`"]
   ```
   **L3** the line `fn main() -> ExitCode {` (old `:100`) becomes `pub fn run() -> ExitCode {`.

3. Module visibility: all 51 stay `mod` (private), in the order and with the attributes of
   `main.rs`. Exact list, in file order:
   `a11y`, `act`, `app`, `apple_events`, `arch_rules` (`#[cfg(test)]`), `audit_b_tests`
   (`#[cfg(test)]`), `carry`, `cli`, `close`, `config_bridge`, `convert`, `dock`, `export`, `fall`,
   `hotkey`, `hotkey_panel`, `image_e2e` (`#[cfg(test)]`), `instance`, `ipc` (`#[allow(dead_code,
   reason = "M4 glue: the client helpers and error variants are used by tests and the CLI")]`),
   `keys`, `lamp_pty` (`#[cfg(test)]`), `layout`, `logging`, `macos`, `mark`, `mark_pty`
   (`#[cfg(test)]`), `menu`, `menu_glue`, `notify`, `pane`, `paste`, `print`, `responder`,
   `search`, `secure_input`, `select`, `session_glue`, `settings`, `shell_inject_pty`
   (`#[cfg(test)]`), `shortcuts`, `sidebar_keys`, `sidebar_menu`, `sidebar_pty` (`#[cfg(test)]`),
   `sidebar_rename`, `soak` (`#[cfg(feature = "soak")]`), `sound`, `t_sec_app` (`#[cfg(test)]`),
   `tab_editor`, `ui_selftest` (`#[cfg(debug_assertions)]`), `wanderer`, `win`.
   No `pub mod`, no `pub(crate) mod`, no `pub use`. The only `pub` item of the crate root is `run`.

Result: `lib.rs` has 242 lines. Expected output of
`diff <(git show BASE:crates/inkterm-app/src/main.rs) crates/inkterm-app/src/lib.rs`, exactly:

```
1c1
< //! Inkterm binary (SPEC 11, M2: one window with one pane, skin of SPEC 3).
---
> //! Inkterm application library: every module of the app and its entry point, [`run`].
2a3
> //! The `inkterm` binary (`src/main.rs`) only calls [`run`]. Command line:
3a5,7
> //!
> //! The library target is named `inkterm`, not `inkterm_app`, so module paths and the `tracing`
> //! targets in the log stay `inkterm::...` (refactor step 2, `docs/specs/refactor-step2.md`).
98a103,106
> /// Runs the application: parses the command line, loads the configuration, claims the single
> /// instance and runs the event loop until the app quits. Returns the process exit code.
> /// Called only by `main` of the `inkterm` binary.
> #[must_use = "the exit code must be returned from `main`"]
100c108
< fn main() -> ExitCode {
---
> pub fn run() -> ExitCode {
```

Why `#[must_use = "..."]` with a message (D-R2-5): `clippy::must_use_candidate` (pedantic) asks
for the attribute on an exported function that returns a value; the form with a message is also
accepted when the return type itself is `#[must_use]` (`clippy::double_must_use` flags only the
empty form). If `just clippy` still reports any lint on `lib.rs` or `main.rs`, that is a gap: stop
and report the full diagnostic; no `#[allow]` is added by the developer.

### 4.3 `crates/inkterm-app/src/main.rs` (new; D-R2-8)

Exact content, 7 lines, mode 100644, ending with one newline:

```rust
//! Inkterm binary: only calls the library entry point, `inkterm::run` (`src/lib.rs`).
//!
//! This file stays this thin (`arch_rules` R-M1); application code belongs in the library.

fn main() -> std::process::ExitCode {
    inkterm::run()
}
```

No `use`, no `mod`, no attribute.

### 4.4 `crates/inkterm-app/src/arch_rules.rs` (D-R2-14..D-R2-19)

New rules:

- **R-M1** (thin main): after dropping blank lines and lines whose trimmed text starts with `//`,
  the trimmed lines of `crates/inkterm-app/src/main.rs` are exactly
  `fn main() -> std::process::ExitCode {`, `inkterm::run()`, `}`.
- **R-M2** (the app's targets): the member `inkterm-app` has a `lib` target named `inkterm` whose
  `src_path` ends in `src/lib.rs`, and a `bin` target named `inkterm` whose `src_path` ends in
  `src/main.rs`. The rule applies only when the target list contains the member `inkterm-app`.
- **R-T3 (changed)**: every `bin` target other than `esctest-harness` has `"test": false`. The bin
  `inkterm` loses its exemption.

R-1..R-12, R-F1..R-F3, R-T1, R-T2, R-T4 and their tests are unchanged. Edits (the code text is
normative in tokens, order and strings; where `cargo fmt` lays it out differently, the rustfmt
output is used, as step 1 D-R1-127):

- **E1** after the line `//! the rule table here in the same commit.` (`:6`) insert:
  ```rust
  //!
  //! The module also holds the test-layout guard (refactor step 1, R-T1..R-T4) and the guards of
  //! the app's own shape (refactor step 2: R-M1 thin `main.rs`, R-M2 lib and bin targets).
  ```
- **E2** after the line `const TYPES: &str = "inkterm-types";` (`:182`) insert:
  ```rust
  /// The application package (refactor step 2: library `inkterm` plus the thin binary `inkterm`).
  const APP: &str = "inkterm-app";
  ```
- **E3** `/// Violations of R-T1..R-T4, sorted.` (`:663`) becomes
  `/// Violations of R-T1..R-T4 and R-M2, sorted.`
- **E4** the match arm of `:674` becomes
  `"bin" if t.test && t.name != "esctest-harness" => {`.
- **E5** in `layout_violations`, directly before its final `out.sort();` (`:716`), insert:
  ```rust
  // R-M2 (refactor step 2): the app is the library `inkterm` plus the thin binary `inkterm`.
  if targets.iter().any(|t| t.member == APP) {
      let has = |kind: &str, file: &str| {
          targets.iter().any(|t| {
              t.member == APP
                  && t.kind == kind
                  && t.name == "inkterm"
                  && t.src_path.ends_with(file)
          })
      };
      if !has("lib", "src/lib.rs") {
          out.push("R-M2: inkterm-app has no lib target `inkterm` at src/lib.rs".to_string());
      }
      if !has("bin", "src/main.rs") {
          out.push("R-M2: inkterm-app has no bin target `inkterm` at src/main.rs".to_string());
      }
  }
  ```
- **E6** in `test_layout_holds`, the message line
  `"test layout violations (docs/specs/refactor-step1.md 4.5):\n{}",` becomes
  `"test layout violations (refactor-step1.md 4.5, refactor-step2.md 4.4):\n{}",`.
- **E7** in `layout_sensitivity::clean_layout_has_no_violation`, the line
  `target("a", "bin", "inkterm", true, false),` becomes
  `target("a", "bin", "inkterm", false, false),` (the one existing test line that changes: the
  bin `inkterm` is no longer an allowed test target).
- **E8** at the end of `mod layout_sensitivity`, after the test
  `the_same_module_stem_in_two_members_is_r_t4`, add:
  ```rust
  #[test]
  fn a_testing_inkterm_bin_is_r_t3() {
      let t = [target("a", "bin", "inkterm", true, false)];
      let v = layout_violations(&t, &[]);
      assert_eq!(v.len(), 1, "{v:?}");
      assert!(v[0].starts_with("R-T3: a bin `inkterm`"), "{v:?}");
  }

  #[test]
  fn the_app_lib_must_be_named_inkterm() {
      let at = |kind: &str, name: &str, file: &str| TargetInfo {
          member: "inkterm-app".to_string(),
          kind: kind.to_string(),
          name: name.to_string(),
          src_path: format!("/w/inkterm-app/src/{file}"),
          test: kind == "lib",
          doctest: false,
      };
      let good = [
          at("lib", "inkterm", "lib.rs"),
          at("bin", "inkterm", "main.rs"),
      ];
      assert!(layout_violations(&good, &[]).is_empty());
      let renamed = [
          at("lib", "inkterm_app", "lib.rs"),
          at("bin", "inkterm", "main.rs"),
      ];
      assert_eq!(
          layout_violations(&renamed, &[]),
          vec!["R-M2: inkterm-app has no lib target `inkterm` at src/lib.rs"]
      );
      let bin_only = [at("bin", "inkterm", "main.rs")];
      assert_eq!(
          layout_violations(&bin_only, &[]),
          vec!["R-M2: inkterm-app has no lib target `inkterm` at src/lib.rs"]
      );
  }
  ```
- **E9** directly after the closing `}` of `mod layout_sensitivity` (`:827`) and before
  `#[cfg(test)]` / `mod sensitivity {` (`:829-830`), insert (one blank line before and after):
  ```rust
  // ---- thin main (refactor step 2, `docs/specs/refactor-step2.md` 4.4) -------------------------

  /// The only code lines `src/main.rs` may hold; blank lines and `//` comment lines are ignored.
  const THIN_MAIN: &[&str] = &[
      "fn main() -> std::process::ExitCode {",
      "inkterm::run()",
      "}",
  ];

  /// Violations of R-M1 in the text of `src/main.rs`.
  fn thin_main_violations(src: &str) -> Vec<String> {
      let code: Vec<(usize, &str)> = src
          .lines()
          .enumerate()
          .map(|(i, l)| (i + 1, l.trim()))
          .filter(|(_, l)| !l.is_empty() && !l.starts_with("//"))
          .collect();
      let mut out = Vec::new();
      for (k, (n, line)) in code.iter().enumerate() {
          if THIN_MAIN.get(k) != Some(line) {
              out.push(format!(
                  "R-M1: src/main.rs line {n} is `{line}`; the thin main allows only `{}`",
                  THIN_MAIN.get(k).copied().unwrap_or("<nothing more>")
              ));
          }
      }
      if code.len() < THIN_MAIN.len() {
          out.push(format!(
              "R-M1: src/main.rs has {} code lines, the thin main has {}",
              code.len(),
              THIN_MAIN.len()
          ));
      }
      out
  }

  #[test]
  fn thin_main_holds() {
      let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/main.rs");
      let src = std::fs::read_to_string(&path).expect("src/main.rs is readable");
      let v = thin_main_violations(&src);
      assert!(
          v.is_empty(),
          "thin main violations (docs/specs/refactor-step2.md 4.4):\n{}",
          v.join("\n")
      );
  }

  #[cfg(test)]
  mod main_sensitivity {
      use super::*;

      const THIN: &str =
          "//! doc\n\nfn main() -> std::process::ExitCode {\n    inkterm::run()\n}\n";

      #[test]
      fn the_thin_main_has_no_violation() {
          assert!(thin_main_violations(THIN).is_empty());
      }

      #[test]
      fn a_mod_line_is_r_m1() {
          let src = format!("mod app;\n{THIN}");
          let v = thin_main_violations(&src);
          assert_eq!(v.len(), 4, "{v:?}");
          assert!(
              v[0].starts_with("R-M1: src/main.rs line 1 is `mod app;`"),
              "{v:?}"
          );
      }

      #[test]
      fn an_extra_statement_is_r_m1() {
          let src = THIN.replace(
              "    inkterm::run()\n",
              "    let code = inkterm::run();\n    code\n",
          );
          let v = thin_main_violations(&src);
          assert_eq!(v.len(), 3, "{v:?}");
          assert!(
              v[0].starts_with("R-M1: src/main.rs line 4 is `let code = inkterm::run();`"),
              "{v:?}"
          );
      }

      #[test]
      fn a_missing_call_is_r_m1() {
          let v = thin_main_violations("fn main() -> std::process::ExitCode {\n}\n");
          assert_eq!(v.len(), 2, "{v:?}");
          assert!(
              v[0].starts_with("R-M1: src/main.rs line 2 is `}`"),
              "{v:?}"
          );
          assert_eq!(v[1], "R-M1: src/main.rs has 2 code lines, the thin main has 3");
      }
  }
  ```

New tests, exactly 7, all in the library's unit-test target:
`arch_rules::thin_main_holds`, `arch_rules::main_sensitivity::the_thin_main_has_no_violation`,
`arch_rules::main_sensitivity::a_mod_line_is_r_m1`,
`arch_rules::main_sensitivity::an_extra_statement_is_r_m1`,
`arch_rules::main_sensitivity::a_missing_call_is_r_m1`,
`arch_rules::layout_sensitivity::a_testing_inkterm_bin_is_r_t3`,
`arch_rules::layout_sensitivity::the_app_lib_must_be_named_inkterm`. The filter `arch_rules::` then
matches 21 tests.

Expected failures (manual negative checks N1 and N2, AC-4; each restored and compared):

| # | Edit | Command | Expected |
|---|---|---|---|
| N1 | `printf 'const X: u8 = 0;\n' >> crates/inkterm-app/src/main.rs` | `cargo test --locked --offline -p inkterm-app --lib arch_rules::thin_main_holds` | `test result: FAILED. 0 passed; 1 failed`, and the line ``R-M1: src/main.rs line 8 is `const X: u8 = 0;`; the thin main allows only `<nothing more>` `` |
| N2 | `sed -i '' '/^\[\[bin\]\]$/,/^$/{/^test = false$/d;}' crates/inkterm-app/Cargo.toml` | `cargo test --locked --offline -p inkterm-app --lib arch_rules::test_layout_holds` | `test result: FAILED. 0 passed; 1 failed`, and the line ``R-T3: inkterm-app bin `inkterm` is a test target (set `test = false` on its [[bin]])`` |

Procedure (as step 1 D-R1-102; D-R2-58): the file is **always restored and compared with `cmp`
first**; only then is the output judged. Exact commands, run from the repository root in this
order (`target/r2-neg/` must not exist before N1; if it does, stop):

```bash
mkdir target/r2-neg
# N1
cp crates/inkterm-app/src/main.rs target/r2-neg/orig-1
printf 'const X: u8 = 0;\n' >> crates/inkterm-app/src/main.rs
cargo test --locked --offline -p inkterm-app --lib arch_rules::thin_main_holds > target/r2-neg/n1.txt 2>&1; echo "rc=$?" >> target/r2-neg/n1.txt
cp target/r2-neg/orig-1 crates/inkterm-app/src/main.rs; cmp target/r2-neg/orig-1 crates/inkterm-app/src/main.rs && echo N1-restored
grep -c 'test result: FAILED. 0 passed; 1 failed' target/r2-neg/n1.txt                                   # 1
grep -cF 'R-M1: src/main.rs line 8 is `const X: u8 = 0;`; the thin main allows only `<nothing more>`' target/r2-neg/n1.txt   # 1
# N2
cp crates/inkterm-app/Cargo.toml target/r2-neg/orig-2
sed -i '' '/^\[\[bin\]\]$/,/^$/{/^test = false$/d;}' crates/inkterm-app/Cargo.toml
diff target/r2-neg/orig-2 crates/inkterm-app/Cargo.toml | grep -c '^[<>]' > target/r2-neg/n2-lines.txt
if [ "$(cat target/r2-neg/n2-lines.txt)" = 1 ]; then
  cargo test --locked --offline -p inkterm-app --lib arch_rules::test_layout_holds > target/r2-neg/n2.txt 2>&1; echo "rc=$?" >> target/r2-neg/n2.txt
fi
cp target/r2-neg/orig-2 crates/inkterm-app/Cargo.toml; cmp target/r2-neg/orig-2 crates/inkterm-app/Cargo.toml && echo N2-restored
cat target/r2-neg/n2-lines.txt                                                                          # 1
grep -c 'test result: FAILED. 0 passed; 1 failed' target/r2-neg/n2.txt                                   # 1
grep -cF 'R-T3: inkterm-app bin `inkterm` is a test target (set `test = false` on its [[bin]])' target/r2-neg/n2.txt   # 1
```

Expected: `N1-restored`, `1`, `1`, `N2-restored`, `1`, `1`, `1`. Any other output (a missing
`N<n>-restored`, a count other than `1`, a missing `n2.txt`): the file has already been restored
by the commands above; the developer then stops and reports (14.3) with `cmp` output and the
`target/r2-neg/` files. If a `cmp` itself fails, he stops at once and changes nothing further.

### 4.5 `crates/inkterm-app/tests/it/` (D-R2-7)

New file `crates/inkterm-app/tests/it/lib_api.rs`, exact content, mode 100644:

```rust
//! The app library is reachable from the integration tests (refactor step 2,
//! `docs/specs/refactor-step2.md` 4.5): `inkterm-app` is the library `inkterm` plus a thin binary.
//!
//! The test only names `inkterm::run`; it never calls it. A call would start the application in
//! the test process, with the test's environment.

#[test]
fn the_lib_exports_run() {
    let run: fn() -> std::process::ExitCode = inkterm::run;
    assert_eq!(std::mem::size_of_val(&run), std::mem::size_of::<usize>());
}
```

`crates/inkterm-app/tests/it/main.rs`: the line `mod lib_api;` is inserted between
`mod lamp_e2e;` and `mod mark_cpu;` (sorted). The stem `lib_api` is used by no other crate
(R-T4; verified by grep). New test, exactly 1: `lib_api::the_lib_exports_run` (not ignored, no
feature gate).

### 4.6 Recipes and scripts (D-R2-9, D-R2-10)

| # | File and anchor | Change |
|---|---|---|
| 1 | `justfile:93`, recipe `test` | `--no-fail-fast --bin inkterm soak:: -- --nocapture` becomes `--no-fail-fast --lib soak:: -- --nocapture` (rest of the line unchanged) |
| 2 | `justfile:282`, recipe `e2e-sound` | `-p inkterm-app --bin inkterm -- --ignored` becomes `-p inkterm-app --lib -- --ignored` |
| 3 | `scripts/test-run.sh:42` | `cargo nextest run --workspace --lib --bin inkterm --locked` becomes `cargo nextest run --workspace --lib --locked` |
| 4 | `scripts/test-run.sh:43` | `ignored_count --workspace --lib --bin inkterm` becomes `ignored_count --workspace --lib` |
| 5 | `scripts/test-run.sh:50` | `--locked --offline --lib --bin inkterm --no-fail-fast` becomes `--locked --offline --lib --no-fail-fast` |
| 6 | `scripts/test-run.sh`, after line 3 (`# (docs/specs/refactor-step1.md 6.3 and 17.4, ...).`) | insert the line ``# Unit selection is `--workspace --lib`: every crate has a library since refactor step 2 (D-R2-9).`` |
| 7 | `tests/tools/timings.sh:130` | `APP=crates/inkterm-app/src/main.rs` becomes `APP=crates/inkterm-app/src/lib.rs`, with these two lines inserted directly above it: `# The app code is in lib.rs since refactor step 2 (D-R2-10): touching it rebuilds the library, the` / `# thin binary and the test targets, as touching main.rs did before.` |

Nothing else in these files changes: recipe comments, `clippy`, `single-pane-guard`, `net-guard`,
`run`, `bundle`, `dist`, `bench*`, `e2e-*` (they select `--test it` or build the binary by
`-p inkterm-app` / `--bin inkterm`, both still valid). `audit_a016` keeps passing: the `test:`
recipe body and the `cargo test` line of `scripts/test-run.sh` keep `--nocapture`.

### 4.7 Comment lines in `src/` (D-R2-11)

- `crates/inkterm-app/src/audit_b_tests.rs:4`: `--bin inkterm` becomes `--lib` (the line then
  reads `` //! behaviour; run one with `cargo test -p inkterm-app --lib audit_b_tests::bug_b_NNN -- --ignored`. ``).
- `crates/inkterm-app/src/layout/space.rs:2353`: `` their parent (`layout/mod.rs`, `main.rs`). ``
  becomes `` their parent (`layout/mod.rs`, `lib.rs`). ``

### 4.8 Living docs (D-R2-12)

Each item: the anchor occurs exactly once unless a count is given.

**`ARCHITECTURE.md`**

- A1, "### inkterm-app" (`:97-100`): the paragraph from `The binary and the only leaf:` to
  `GUI crates.` becomes:
  ```
  The application and the only leaf: a library target `inkterm` (`src/lib.rs`: every module and
  the entry point `run`) plus the binary `inkterm` whose `src/main.rs` only calls
  `inkterm::run()`. The library holds `App` and `UserEvent`, `Win` (one window: panes, tabs,
  sidebar, frame loop), menus, dock, Apple Events, IPC, settings window, hotkey panel, the
  bridge from config values to runtime options, and the test hooks. Its only public item is
  `run`. It is the only crate allowed to use `winit`, AppKit and the other GUI crates.
  ```
- A2, "## Invariants": directly after the bullet that ends `Guard: \`arch_rules\`
  (\`test_layout_holds\`).` (`:124-126`) insert the bullet:
  ```
  - **`inkterm-app` is the library `inkterm` plus a thin binary: `src/main.rs` holds only
    `fn main` calling `inkterm::run()`, and the library keeps the name `inkterm` (module paths
    and log targets stay `inkterm::...`).** Guard: `arch_rules` (`thin_main_holds`,
    `test_layout_holds`).
  ```

**`docs/MAP.md`**

- M1 (`:6`): after the line `Integration tests moved to \`tests/it/<file>.rs\` in refactor step 1;
  older documents cite \`tests/<file>.rs\`.` insert the line
  ``The app's start-up code moved from `crates/inkterm-app/src/main.rs` to `src/lib.rs` (`run`) in refactor step 2; older documents cite `main.rs`.``
- M2 (`:20`): `### inkterm-app (binary \`inkterm\`: windows, tabs, panes, menus, IPC, glue)`
  becomes ``### inkterm-app (library `inkterm` + thin binary `inkterm`: windows, tabs, panes, menus, IPC, glue)``.
- M3 (`:22`): the line starting `- crates/inkterm-app/src/main.rs (162) - entry;` is replaced by
  the two lines
  ``- crates/inkterm-app/src/lib.rs (242) - library root: the module list and `run` (logging, CLI, config load, single-instance, event loop start)``
  and
  ``- crates/inkterm-app/src/main.rs (7) - binary entry: only `inkterm::run()` (`arch_rules` R-M1)``.
- M4 (`:80`): after the line starting `- crates/inkterm-app/tests/it/hook_guard.rs - ` insert
  ``- crates/inkterm-app/tests/it/lib_api.rs - the library `inkterm` is reachable from the integration tests (`inkterm::run` named, never called)``.

**`docs/TESTING.md`**

- T1 (`:74`): `cargo test -p inkterm-app --bin inkterm ipc::tests --test-threads=16` becomes
  `cargo test -p inkterm-app --lib ipc::tests --test-threads=16`.
- T2 (`:136`): `The crate is a binary, so these are unit tests of the crate;` becomes
  ``They are unit tests of the app library (`--lib`);``.

**`CONTRIBUTING.md`**

- C1 (`:114`): ``  inkterm-app/      the `inkterm` binary: windows, tabs, splits, menus, IME, hotkey, session``
  becomes ``  inkterm-app/      the app library `inkterm` and the thin `inkterm` binary: windows, tabs, splits, menus, IME, hotkey, session``.
- C2 (`:123`): after the sentence
  ``The app's security tests are in `crates/inkterm-app/src/t_sec_app.rs`.`` append, on the same
  bullet (new line, two-space indent):
  ``  The app's unit tests are in its library target: `cargo test -p inkterm-app --lib <filter>`.``

**`docs/specs/ci.md`** (the `| \`<stage>\` |` cells of the stage tables do not change: `bug_b_026`)

- I1 (`:134-136`): the sentence from ``` `--workspace --lib --bin inkterm` is accepted although```
  through ``binaries (D-R1-31).`` is replaced; lines 134-136 are, before the edit, exactly:
  ```
  `touch crates/inkterm-app/src/ipc.rs` (the largest crate rebuilds). `--workspace --lib --bin inkterm` is accepted although
  `inkterm-app` has no library target (refactor step 1, S-R1a); `--bin inkterm` replaced
  `--bins`, which also links the four `test = false` binaries (D-R1-31).
  ```
  and after the edit exactly these three lines (D-R2-77; line 133 and line 137 are unchanged):
  ```
  `touch crates/inkterm-app/src/ipc.rs` (the largest crate rebuilds). `--workspace --lib` selects
  the unit tests of all nine crates: `inkterm-app` has a library target since refactor step 2
  (D-R2-9), and no binary is a test target (`arch_rules` R-T3).
  ```
- I2 (`:131`, after I1): both remaining occurrences of `--lib --bin inkterm` in the file become
  `--lib` (expected: 2 replacements, both in the `test-unit` row).
- I3 (`:441`): `` `inkterm-app::bin/inkterm x::y` `` becomes
  `` `inkterm-app x::y` (a library unit test) ``.
- I4 (`:612`): `cargo test -p inkterm-app --bin inkterm ipc::tests -- --test-threads=16` becomes
  `cargo test -p inkterm-app --lib ipc::tests -- --test-threads=16`.
- I5 (D251 row, `:873`): directly after the sentence ending `` `test` stays on cargo test (D-R1-59). ``
  append, in the same cell:
  `` Refactor step 2 (2026-12, D-R2-9): `test-unit` selects `--workspace --lib` and the soak line of `test` selects `--lib`; the app's unit tests are in its library. ``

Pre-check before editing (a different count is a gap): `grep -c -- '--bin inkterm'` prints
`docs/specs/ci.md:4`, `docs/TESTING.md:1`, and `0` for `ARCHITECTURE.md`, `CONTRIBUTING.md`,
`docs/MAP.md`. Post-check: `0` for all five, and `grep -c 'bin/inkterm' docs/specs/ci.md` prints
`0`.

Not edited (D-R2-12): `docs/specs/target-architecture.md` (it has no status column),
`docs/STACK.md`, and the records listed in section 3.

### 4.9 Measurement tools: no load wait, no load threshold (D-R2-84, D-R2-85, D-R2-86)

Load rule D-R0-26a (1.6) applied inside the tools, as one patch on five files. The patch is
written against the files of **BASE** (step 1 commit D, `refactor-step1.md` D-R1-111 included) and
was checked on 2026-12-03 against the index files of step 1 Part D, which are byte-identical to the five files of commit D
`1ddc5f0` (verified by `cmp`; it applies,
`bash -n` passes, the stub dry run below prints its expected output). It does not touch the `APP`
line of `timings.sh` or the lines next to it, so it applies before or after 4.6 row 7 (verified
both ways). Nothing else in `tests/tools` changes (`throughput.sh`, `latency-owner.sh` stay as
they are); `scripts/ci/run.sh` is not changed. `scripts/ci/selftest.sh` changes in one line only
because its check `:141` asserts the old load rule of `latency-summary.py`; without that line the
`ci-selftest` stage of AC-7 would fail (D-R2-86).

What the patch does, per file:

| File | Change |
|---|---|
| `tests/tools/baseline.sh` (D-R2-84) | Header comment `:8-12` restated for D-R0-26a. `quiet_now` (`:25-29`) loses its load condition: it is only "no `cargo` / `rustc` / fuzz process". In `measure` (`:172-208`) the load check `:196-200` (`if awk ... l < c / 2 ...; then ... fi`) is removed: every attempt that exits 0 and sees no `cargo` / `rustc` keeps its value, and its load1 before the run is appended to the new list `M_L1`. `print_row` (`:209-220`) prints the new key `load1=` (median of `M_L1`, 2 decimals, `na` when none) after `runs=`. M3 carries the load1 values of M1 and M2 (`:239`, `:248-249`). An attempt is still discarded when it fails or a `cargo` / `rustc` runs; the wait for that stays (up to 120 s, polling 5 s, at most 3 attempts per run) |
| `tests/tools/timings.sh` (D-R2-85) | Header comment `:5-8` restated. `quiet_now` (`:18-22`) loses its load condition. The validity check of `attempt` (`:58`, `... l < c / 2 ...; then ok=0; fi`) is removed. The 300 s wait before T2 (`:119-120`, `WAIT_S=300 attempt ...`) becomes a plain `attempt ...` with a comment. The `load=<b>,<a>` recording is unchanged |
| `tests/tools/bench.sh` (D-R2-85, D-R2-86) | Comment `:18` restated. The throughput wait `:172-180` (up to 60 s for `load < cores / 2`) is removed; `load_before` is sampled at once, `waited=0`, and the `bench-wait:` line is printed unchanged (`waited 0s`). The latency comment `:599-600` is restated and the latency wait condition `:614-615` keeps only "a `cargo` / `rustc` runs". The before / after load samples stay. `gap_status` (`:32`, the `PROVISIONAL` verdict of a frame gap under load) is a verdict, not a wait, and stays. Texts only (D-R2-86): the `lat_report` row `:129` says `NOT VERIFIED (cargo / rustc ran or bad sample; load b,a)` instead of `NOT VERIFIED (load b,a)`; the retry comment `:639` and the retry message `:642` name the same causes. `lat_report` keeps turning `status=ok` into `status=not-verified` when `LAT_BUSY=1` |
| `tests/tools/latency-summary.py` (D-R2-86) | Docstring `:9-11` and the comment `:97-98` restated; `:99` `ok = load is not None and min(load) < cores / 2.0 and done is not None` becomes `ok = done is not None`. The load and the cores are still printed (`load=<b>,<a> cores=<n>`); `--load` and `--cores` are still accepted. `not-verified` then comes only from a missing done line, counts that do not add up or more than 1 % lost, and, through `bench.sh`, from `LAT_BUSY` |
| `scripts/ci/selftest.sh` (D-R2-86) | `:141` (check `T-CI-1 latency e2e: load at half the cores -> not-verified`) becomes `T-CI-1 latency e2e: load at half the cores -> still ok (D-R0-26a, refactor step 2 D-R2-86)` and greps ` status=ok$` instead of ` status=not-verified$`; the other four latency checks `:137-140` are unchanged |

**D-R0-31 (the 300 s pause before T2) is a load wait, so it is removed.** Its rationale in
`docs/specs/refactor-step0.md:884` (verified by reading) is: "T1 drives load1 to about 31 and it
takes about 145 s to decay below 5.0; with 120 s T2 could never be verified". The pause exists
only to let load1 fall below the D-R0-26 threshold; it is not a fixed cool-down. `timings.sh`
keeps `wait_quiet "${WAIT_S:-120}"` before every attempt, which now waits only while a `cargo` /
`rustc` / fuzz process runs.

New `baseline:` row format (D-R2-84; the key `load1=` is new, every other key is unchanged):

```
baseline: <row> value=<median><unit> min=<x><unit> max=<y><unit> runs=<n> load1=<median load1 before the kept runs, 2 decimals, or na> load=<b>,<a>[/<b>,<a>...][;...] status=ok|not-verified
```

`value=na ... runs=0 load1=<...> ... status=not-verified` remains the row of a measurement in which
no attempt was kept (every attempt failed or saw a `cargo` / `rustc`). `status=not-verified`
with values means that at least one of the 5 runs kept no attempt. The rows and verdict commands
of 5.2 and `target/r2-tables.sh` read the keys by name (`value=`, `status=`, `load=`), so the
new key changes none of them (verified by reading 5.2 item 4 and 5.4: `$i ~ /^value=/`,
`$i ~ /^status=/`, `$i ~ /^load=/`; `load1=` matches none of them).

**Apply** (section 6 step 5), from the repository root, exact commands:

```bash
awk '/^<!-- r2-tools.patch begin -->$/ { f = 1; next } /^<!-- r2-tools.patch end -->$/ { f = 0 } f' docs/specs/refactor-step2.md | sed '1d;$d' > target/r2-tools.patch
git apply --check target/r2-tools.patch && git apply target/r2-tools.patch; echo "rc=$?"   # rc=0
for f in timings.sh baseline.sh bench.sh latency-summary.py; do test -x "tests/tools/$f" && echo "x $f"; done; test -x scripts/ci/selftest.sh && echo "x selftest.sh"   # x timings.sh, x baseline.sh, x bench.sh, x latency-summary.py, x selftest.sh
```

`git apply --check` failing (any output, `rc=1`) is a gap: stop and report; no file is edited
by hand. After 4.6 row 7 and this patch, `git diff --numstat -- scripts/ci/selftest.sh tests/tools`
prints exactly these five lines (tab-separated: added, deleted, path):

```
1	1	scripts/ci/selftest.sh
20	18	tests/tools/baseline.sh
8	15	tests/tools/bench.sh
7	7	tests/tools/latency-summary.py
12	12	tests/tools/timings.sh
```

(`timings.sh`: 9 added and 11 deleted lines by the patch plus 3 added and 1 deleted line by 4.6
row 7.)

The patch, exact text (taken by the `awk` command above; the fence lines are dropped by `sed`):

<!-- r2-tools.patch begin -->
```diff
diff --git a/scripts/ci/selftest.sh b/scripts/ci/selftest.sh
--- a/scripts/ci/selftest.sh
+++ b/scripts/ci/selftest.sh
@@ -138,7 +138,7 @@ check "T-CI-1 latency e2e: counts add up and load ok -> status=ok, lost=0" bash
 check "T-CI-1 latency e2e: missing done line -> lost=na, not-verified" bash -c "python3 -I '$REPO/tests/tools/latency-summary.py' --e2e '$LSD/samples.log' --load 1.0,1.0 --cores 10 | grep -q ' lost=na .* status=not-verified\$'"
 check "T-CI-1 latency e2e: done n - lost != samples -> not-verified" bash -c "python3 -I '$REPO/tests/tools/latency-summary.py' --e2e '$LSD/mismatch.log' --load 1.0,1.0 --cores 10 | grep -q ' status=not-verified\$'"
 check "T-CI-1 latency e2e: lost above 1 % -> not-verified" bash -c "python3 -I '$REPO/tests/tools/latency-summary.py' --e2e '$LSD/lost1.log' --load 1.0,1.0 --cores 10 | grep -q ' status=not-verified\$'"
-check "T-CI-1 latency e2e: load at half the cores -> not-verified" bash -c "python3 -I '$REPO/tests/tools/latency-summary.py' --e2e '$LSD/ok.log' --load 5.0,6.0 --cores 10 | grep -q ' status=not-verified\$'"
+check "T-CI-1 latency e2e: load at half the cores -> still ok (D-R0-26a, refactor step 2 D-R2-86)" bash -c "python3 -I '$REPO/tests/tools/latency-summary.py' --e2e '$LSD/ok.log' --load 5.0,6.0 --cores 10 | grep -q ' status=ok\$'"
 # CI_STRICT=1 turns the PROVISIONAL row into a FAIL.
 D1S="$OUT/t1s"
 mkdir -p "$D1S"
diff --git a/tests/tools/baseline.sh b/tests/tools/baseline.sh
--- a/tests/tools/baseline.sh
+++ b/tests/tools/baseline.sh
@@ -5,11 +5,12 @@
 # hidden, `--exit-after`), a background run is the app's own pid and is ended by `kill <pid>` (never
 # by name). The baseline rows never use the App Nap guard of the latency harness: they measure the
 # real behaviour, napping included (D-R0-28).
-# Load rule D-R0-2 / D-R0-26: a run is valid only when the smaller of the 1-minute load before and
-# after is below half the logical cores and no cargo / rustc / fuzz process runs (matched, not
-# killed); wait up to 120 s before an attempt, at most 3 attempts per run; an invalid attempt is
-# discarded, a run that never gets a valid attempt makes the row `not-verified`.
-# Output: `baseline: <row> value=<median><unit> min=<x> max=<y> runs=<n> load=<b>,<a>[;...] status=ok|not-verified`
+# Load rule D-R0-26a (refactor step 2, D-R2-84): no wait for the load and no load threshold; every
+# successful attempt keeps its value, and the 1-minute load before and after it is recorded. An
+# attempt is discarded only when it fails or a cargo / rustc / fuzz process runs (matched, not
+# killed; wait up to 120 s for none before an attempt, at most 3 attempts per run); a run that
+# never gets a kept attempt makes the row `not-verified`.
+# Output: `baseline: <row> value=<median><unit> min=<x> max=<y> runs=<n> load1=<median load1 before the kept runs> load=<b>,<a>[;...] status=ok|not-verified`
 set -uo pipefail
 
 root="$(cd "$(dirname "$0")/../.." && pwd)"
@@ -23,9 +24,7 @@ cores="$(/usr/sbin/sysctl -n hw.logicalcpu 2>/dev/null)"
 loadavg1() { /usr/sbin/sysctl -n vm.loadavg 2>/dev/null | awk '{ for (i = 1; i <= NF; i++) if ($i ~ /^[0-9]+([.][0-9]+)?$/) { print $i; exit } }'; }
 busy() { pgrep -x cargo >/dev/null 2>&1 || pgrep -x rustc >/dev/null 2>&1 || pgrep -f 'cargo-fuzz|libfuzzer' >/dev/null 2>&1; }
 quiet_now() {
-    local l
-    l="$(loadavg1)"
-    [[ -n "$l" && -n "$cores" ]] && awk -v l="$l" -v c="$cores" 'BEGIN { exit !(l + 0 < c / 2) }' && ! busy
+    ! busy
 }
 wait_quiet() {
     local w=0
@@ -176,6 +175,7 @@ measure() {
     M_VALUES=""
     M_IDX=""
     M_FRAMES=""
+    M_L1=""
     M_OK=1
     ALL_LOADS=""
     for RUN in 1 2 3 4 5; do
@@ -193,11 +193,10 @@ measure() {
             M_LOADS="${M_LOADS:+$M_LOADS/}${b:-na},${a:-na}"
             [[ "$rc" -eq 0 ]] || continue
             busy && continue
-            if awk -v b="${b:-}" -v a="${a:-}" -v c="${cores:-0}" 'BEGIN { l = (b + 0 < a + 0) ? b + 0 : a + 0; exit !(c > 0 && b != "" && a != "" && l < c / 2) }'; then
-                ok=1
-                M_VALUES="$M_VALUES $V"
-                M_FRAMES="$M_FRAMES ${FRAMES:-0}"
-            fi
+            ok=1
+            M_VALUES="$M_VALUES $V"
+            M_FRAMES="$M_FRAMES ${FRAMES:-0}"
+            M_L1="$M_L1 ${b:-na}"
         done
         [[ "$ok" == 1 ]] || M_OK=0
         # Per-run index (a run without a valid attempt keeps its slot as na): M3 pairs by run.
@@ -207,16 +206,18 @@ measure() {
     M_LOADS="$ALL_LOADS"
 }
 print_row() { # ROW UNIT [VALUES-OVERRIDE]
-    local vals="${3:-$M_VALUES}" st=ok
+    local vals="${3:-$M_VALUES}" st=ok l1
     [[ "$M_OK" == 1 ]] || st=not-verified
+    # shellcheck disable=SC2086
+    l1="$(printf '%s\n' $M_L1 | grep -E '^[0-9]+([.][0-9]+)?$' | med2)"
     if [[ -z "${vals// /}" ]]; then
-        printf 'baseline: %s value=na min=na max=na runs=0 load=%s status=not-verified\n' "$1" "$M_LOADS"
+        printf 'baseline: %s value=na min=na max=na runs=0 load1=%s load=%s status=not-verified\n' "$1" "${l1:-na}" "$M_LOADS"
         return
     fi
     # shellcheck disable=SC2086
-    printf 'baseline: %s value=%s%s min=%s%s max=%s%s runs=%s load=%s status=%s\n' "$1" \
+    printf 'baseline: %s value=%s%s min=%s%s max=%s%s runs=%s load1=%s load=%s status=%s\n' "$1" \
         "$(printf '%s\n' $vals | med2)" "$2" "$(printf '%s\n' $vals | sort -n | head -1)" "$2" \
-        "$(printf '%s\n' $vals | sort -n | tail -1)" "$2" "$(printf '%s\n' $vals | wc -l | tr -d ' ')" "$M_LOADS" "$st"
+        "$(printf '%s\n' $vals | sort -n | tail -1)" "$2" "$(printf '%s\n' $vals | wc -l | tr -d ' ')" "${l1:-na}" "$M_LOADS" "$st"
 }
 
 FRAMES=0
@@ -236,7 +237,7 @@ print_row I4 %
 
 # M1 and M2 per run; M3 = (M2 - M1) / 63 per run, median of the 5 per-run values.
 measure M1 MB mem_run idle idle
-m1_vals="$M_IDX"; m1_ok="$M_OK"; m1_loads="$M_LOADS"
+m1_vals="$M_IDX"; m1_ok="$M_OK"; m1_loads="$M_LOADS"; m1_l1="$M_L1"
 print_row M1 MB
 measure M2 MB mem_run bench64 bench64
 m2_vals="$M_IDX"; m2_ok="$M_OK"
@@ -246,5 +247,6 @@ m3_vals="$(paste -d' ' <(printf '%s\n' $m1_vals) <(printf '%s\n' $m2_vals) | awk
 M_LOADS="$M_LOADS"
 [[ "$m1_ok" == 1 && "$m2_ok" == 1 ]] && M_OK=1 || M_OK=0
 M_LOADS="$m1_loads | $M_LOADS"
+M_L1="$m1_l1 $M_L1"
 print_row M3 MB "$m3_vals"
 exit 0
diff --git a/tests/tools/bench.sh b/tests/tools/bench.sh
--- a/tests/tools/bench.sh
+++ b/tests/tools/bench.sh
@@ -15,7 +15,7 @@
 # While a fuzz run loads the machine (`cargo-fuzz` / libFuzzer processes) every row is marked
 # PROVISIONAL (the driver shows provisional=fuzz-load). The max frame gap row is load-gated
 # (D261): the 1-minute load average is sampled right before and right after the throughput
-# runs (after a bounded wait of at most 60 s for it to drop below half the logical cores); over
+# runs (taken at once, no wait for the load to drop: D-R0-26a, refactor step 2 D-R2-85); over
 # 100 ms the row is FAIL when the smaller sample is below half the cores, else PROVISIONAL
 # (never PASS; the driver's CI_STRICT=1 turns it into a FAIL).
 # The hidden key-latency row (key_to_gpu_done, INKTERM_LATENCY_E2E harness, docs/specs/refactor-step0.md)
@@ -126,7 +126,7 @@ lat_report() {
     if [[ -z "$LAT_LINE" ]]; then
         row "$name" "no result" "none yet (info)" INFO
     elif [[ "$LAT_LINE" == *"status=not-verified" ]]; then
-        row "$name" "NOT VERIFIED (load $lb,$la)" "none yet (info)" INFO
+        row "$name" "NOT VERIFIED (cargo / rustc ran or bad sample; load $lb,$la)" "none yet (info)" INFO
     else
         p50="$(sed -nE 's/.* p50_ms=([0-9.]+) .*/\1/p' <<<"$LAT_LINE")"
         p99="$(sed -nE 's/.* p99_ms=([0-9.]+) .*/\1/p' <<<"$LAT_LINE")"
@@ -169,15 +169,9 @@ frames_in_log() { grep -c ' frame=' "$log" 2>/dev/null || true; }
 # ---- Throughput: cat of a 100 MB mixed ASCII/UTF-8 file through the real PTY (3 runs, worst) ----
 min_mbs=""
 max_gap=""
-# D261: wait (at most 60 s, polling every 5 s) for the load to drop below half the cores, then
-# take the "before" sample.
+# D-R0-26a (refactor step 2, D-R2-85): no wait for the load; the "before" sample is taken at once.
 load_before="$(loadavg1)"
 waited=0
-while [[ "$waited" -lt 60 && -n "$load_before" && -n "$cores" ]] && awk -v l="$load_before" -v c="$cores" 'BEGIN { exit !(l >= c / 2) }'; do
-    sleep 5
-    waited=$((waited + 5))
-    load_before="$(loadavg1)"
-done
 echo "bench-wait: waited ${waited}s for the load to drop (loadavg ${load_before:-na}, cores ${cores:-na})"
 for i in 1 2 3; do
     # shellcheck disable=SC2086
@@ -596,8 +590,8 @@ fi
 # ---- Key latency, hidden harness (refactor step 0, B5): informational ----
 # The e2e-hooks binary above types 50 + 2000 letters into itself (INKTERM_LATENCY_E2E, hidden,
 # isolated: env -i, own HOME and TMPDIR, sound off) and the probe stamps key_to_gpu_done (the end of
-# the GPU work of the echo frame; not present, not photon). Load rule D261 / D-R0-26: wait up to
-# 120 s for load < cores / 2 and for no cargo / rustc process, sample the load before and after,
+# the GPU work of the echo frame; not present, not photon). Load rule D-R0-26a (D-R2-85): wait up to
+# 120 s only while a cargo / rustc process runs (no load wait), sample the load before and after,
 # at most 2 attempts. Always INFO: the row never changes the exit status. The app is ended by its
 # own pid.
 lat_busy() { pgrep -x cargo >/dev/null 2>&1 || pgrep -x rustc >/dev/null 2>&1; }
@@ -611,8 +605,7 @@ lat_attempt() { # K: sets LAT_LOG LAT_LB LAT_LA LAT_BUSY
     mkdir -p "$home/.config/inkterm" "$tmp"
     printf '[sound]\nenabled = false\n' >"$home/.config/inkterm/inkterm.toml"
     while [[ "$waited" -lt 120 ]]; do
-        l="$(loadavg1)"
-        if [[ -n "$l" && -n "$cores" ]] && awk -v l="$l" -v c="$cores" 'BEGIN { exit !(l + 0 < c / 2) }' && ! lat_busy; then break; fi
+        if ! lat_busy; then break; fi
         sleep 5
         waited=$((waited + 5))
     done
@@ -636,10 +629,10 @@ lat_attempt() { # K: sets LAT_LOG LAT_LB LAT_LA LAT_BUSY
 for lat_k in 1 2; do
     lat_attempt "$lat_k"
     lat_line_now="$(python3 -I "$root/tests/tools/latency-summary.py" --e2e "$LAT_LOG" --load "${LAT_LB:-na},${LAT_LA:-na}" --cores "${cores:-1}" 2>/dev/null)"
-    # Retry once only when the attempt was NOT VERIFIED (load, concurrent build or a bad sample).
+    # Retry once only when the attempt was NOT VERIFIED (concurrent build or a bad sample; D-R2-86).
     if [[ "$LAT_BUSY" != 1 && "$lat_line_now" == *"status=ok" ]]; then break; fi
     [[ -z "$lat_line_now" ]] && break
-    [[ "$lat_k" == 2 ]] || echo "bench: key latency attempt $lat_k not verified (load ${LAT_LB:-na},${LAT_LA:-na}); retrying"
+    [[ "$lat_k" == 2 ]] || echo "bench: key latency attempt $lat_k not verified (cargo / rustc ran or bad sample; load ${LAT_LB:-na},${LAT_LA:-na}); retrying"
 done
 lat_report "$LAT_LOG" "${LAT_LB:-na}" "${LAT_LA:-na}" "$LAT_BUSY"
 
diff --git a/tests/tools/latency-summary.py b/tests/tools/latency-summary.py
--- a/tests/tools/latency-summary.py
+++ b/tests/tools/latency-summary.py
@@ -6,10 +6,10 @@ ignored. Usage: latency-summary.py LOG [--budget-ms 8]. Exit 1 on FAIL or an emp
 Mode `--e2e LOG [--load B,A] [--attempt K] [--cores N]` summarises the hidden harness
 (docs/specs/refactor-step0.md, B4): it reads `key_e2e` and `latency_e2e_done` lines and prints one
 `bench-latency:` line (metric key_to_gpu_done, not present or photon). In that line n is the
-sample count (= the keys asked for minus lost). Status is not-verified when the load is missing or
-at or above half the cores, when the done line is missing (lost is then `na`), when done n - lost
-differs from the sample count, or when lost is more than 1% of done n (B-3). Exit 0 when the line
-was printed, 1 when there are no samples."""
+sample count (= the keys asked for minus lost). Status is not-verified when the done line is
+missing (lost is then `na`), when done n - lost differs from the sample count, or when lost is more
+than 1% of done n (B-3). The load is recorded, never judged (load rule D-R0-26a, refactor step 2
+D-R2-86). Exit 0 when the line was printed, 1 when there are no samples."""
 import math
 import subprocess
 import sys
@@ -94,9 +94,9 @@ def e2e_main(argv):
         print("latency: no key_e2e samples in the log", file=sys.stderr)
         return 1
     ms = lambda us: us / 1000.0  # noqa: E731
-    # An unmeasured load, a load at or above half the cores, a run without its done line (the app
-    # ended early), counts that do not add up, or more than 1% lost is never ok.
-    ok = load is not None and min(load) < cores / 2.0 and done is not None
+    # A run without its done line (the app ended early), counts that do not add up, or more than
+    # 1% lost is never ok. The load is recorded only (D-R0-26a, refactor step 2 D-R2-86).
+    ok = done is not None
     if done is not None:
         asked, lost = done
         ok = ok and asked - lost == len(gpu) and lost * 100 <= asked
diff --git a/tests/tools/timings.sh b/tests/tools/timings.sh
--- a/tests/tools/timings.sh
+++ b/tests/tools/timings.sh
@@ -2,10 +2,10 @@
 # `just timings` (refactor step 0, docs/specs/refactor-step0.md 2.2, D-R0-3): build timings of the
 # workspace in the dev profile, in a dedicated target dir (target/timings), so the owner's
 # target/debug is never cleaned. Rows T1..T7, one `timings:` line each; hot rows are the median of
-# 3 runs. Load rule D-R0-2 / D-R0-26: a run is valid only when the smaller of the 1-minute load
-# before and after is below half the logical cores and no other cargo / rustc / fuzz process runs
-# (the process list is matched, nothing is killed); the script waits up to 120 s before an
-# attempt and retries a not-verified run at most 3 times. Exit 0 always (it is a measurement), 2
+# 3 runs. Load rule D-R0-26a (refactor step 2, D-R2-85): no wait for the load; the 1-minute load
+# before and after every attempt is recorded (load=<b>,<a>). A run is valid only when no other
+# cargo / rustc / fuzz process runs (matched, nothing is killed); the script waits up to 120 s for
+# that before an attempt and retries a not-verified run at most 3 times. Exit 0 always (it is a measurement), 2
 # when a cargo command fails, the time file cannot be created or a row has no wall time (status=fail, refactor step 1, D-R1-111). bash 3.2 compatible.
 set -uo pipefail
 
@@ -16,11 +16,10 @@ cores="$(/usr/sbin/sysctl -n hw.logicalcpu 2>/dev/null)"
 loadavg1() { /usr/sbin/sysctl -n vm.loadavg 2>/dev/null | awk '{ for (i = 1; i <= NF; i++) if ($i ~ /^[0-9]+([.][0-9]+)?$/) { print $i; exit } }'; }
 busy() { pgrep -x cargo >/dev/null 2>&1 || pgrep -x rustc >/dev/null 2>&1 || pgrep -f 'cargo-fuzz|libfuzzer' >/dev/null 2>&1; }
 quiet_now() {
-    local l
-    l="$(loadavg1)"
-    [[ -n "$l" && -n "$cores" ]] && awk -v l="$l" -v c="$cores" 'BEGIN { exit !(l + 0 < c / 2) }' && ! busy
+    ! busy
 }
-# wait_quiet [SECONDS]: waits up to SECONDS (default 120, polling every 5 s) for a quiet machine;
+# wait_quiet [SECONDS]: waits up to SECONDS (default 120, polling every 5 s) until no other cargo /
+# rustc / fuzz process runs (no load condition, D-R0-26a);
 # returns 0 when quiet.
 wait_quiet() {
     local w=0 bound="${1:-120}"
@@ -55,7 +54,6 @@ attempt() {
     if [[ "$rc" -ne 0 ]]; then fail=1; fi
     A_S="$(awk '/^real/ { print $2 }' "$tf")"
     A_LOAD="${b:-na},${a:-na}"
-    if ! awk -v b="${b:-}" -v a="${a:-}" -v c="${cores:-0}" 'BEGIN { l = (b + 0 < a + 0) ? b + 0 : a + 0; exit !(c > 0 && b != "" && a != "" && l < c / 2) }'; then ok=0; fi
     A_OK=$ok
 }
 html() { ls -t "$TD"/cargo-timings/cargo-timing-*.html 2>/dev/null | head -1; }
@@ -116,8 +114,8 @@ while [[ "$n" -lt 3 ]]; do
     t1l="${t1l:+$t1l/}$A_LOAD"
     # Keep the last VALID attempt (the last one when none was valid).
     if [[ "$A_OK" == 1 || "$t1ok" != 1 ]]; then t1s="$A_S"; t1ok="$A_OK"; t1h="$(html)"; fi
-    # T1 drives the load up; before T2 the quiet wait is up to 300 s (D-R0-31).
-    WAIT_S=300 attempt cargo test --workspace --no-run "${CARGO_FLAGS[@]}" --target-dir "$TD"
+    # No load wait before T2: D-R0-31's 300 s wait was a load wait and is removed (D-R0-26a, D-R2-85).
+    attempt cargo test --workspace --no-run "${CARGO_FLAGS[@]}" --target-dir "$TD"
     t2l="${t2l:+$t2l/}$A_LOAD"
     if [[ "$A_OK" == 1 || "$t2ok" != 1 ]]; then t2s="$A_S"; t2ok="$A_OK"; t2h="$(html)"; fi
     [[ "$t1ok" == 1 && "$t2ok" == 1 ]] && break
```
<!-- r2-tools.patch end -->

**Stub dry run** (section 6 step 5, after the patch; D-R2-85). `target/r2-tools-dry.sh`, mode
755, exact text, taken from this spec the same way:

```bash
awk '/^<!-- r2-tools-dry.sh begin -->$/ { f = 1; next } /^<!-- r2-tools-dry.sh end -->$/ { f = 0 } f' docs/specs/refactor-step2.md | sed '1d;$d' > target/r2-tools-dry.sh
chmod 755 target/r2-tools-dry.sh && target/r2-tools-dry.sh
```

It runs no real `cargo`, starts no app and sleeps not at all: `cargo`, `pgrep`, `sleep` and
`/usr/sbin/sysctl` are stubs in a `mktemp -d /tmp/r2-tooldry.XXXXXX` directory that the script
removes on exit, and load1 is stubbed to 9.40 on 10 cores, so any remaining load wait or load
threshold would show. It is not a run session of AC-11 (no app, no build). It runs `timings.sh`
whole in a `git archive HEAD` copy with the working-tree `timings.sh` (twice: no `cargo` running,
then a stubbed running `cargo`), the `measure` and `print_row` functions of `baseline.sh` with a
fake measurement, the latency wait loop and `lat_report` of `bench.sh`, and `latency-summary.py`
through the five latency checks of `scripts/ci/selftest.sh` (`:128-141`).

<!-- r2-tools-dry.sh begin -->
```bash
#!/usr/bin/env bash
# Stub dry run of the tool edits of refactor step 2 (docs/specs/refactor-step2.md 4.9; D-R2-84,
# D-R2-85, D-R2-86): scratch, never committed. No real cargo, no app start, no real sleep; the load is
# stubbed to load1 9.40 on 10 cores (above cores / 2, so a load wait would show).
set -u
REPO="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO" || exit 2
D="$(mktemp -d /tmp/r2-tooldry.XXXXXX)" || exit 2
trap 'rm -rf "$D"' EXIT
mkdir -p "$D/stub" "$D/busy" "$D/w"
printf '#!/bin/bash\ncase "$2" in hw.logicalcpu) echo 10;; vm.loadavg) echo "{ 9.40 9.10 8.80 }";; esac\n' > "$D/stub/sysctl"
printf '#!/bin/bash\nexit 0\n' > "$D/stub/cargo"
printf '#!/bin/bash\nexit 1\n' > "$D/stub/pgrep"
printf '#!/bin/bash\necho SLEEP >&2\n' > "$D/stub/sleep"
printf '#!/bin/bash\n[ "$1 $2" = "-x cargo" ] && exit 0\nexit 1\n' > "$D/busy/pgrep"
chmod 755 "$D"/stub/* "$D"/busy/*
for f in timings.sh baseline.sh bench.sh; do bash -n "tests/tools/$f"; echo "dry bash-n $f rc=$?"; done
bash -n scripts/ci/selftest.sh; echo "dry bash-n selftest.sh rc=$?"
echo "dry c/2 $(grep -c 'c / 2' tests/tools/timings.sh) $(grep -c 'c / 2' tests/tools/baseline.sh) $(grep -c 'c / 2' tests/tools/bench.sh)"
echo "dry waits $(grep -c 'WAIT_S=300' tests/tools/timings.sh) $(grep -c '"\$waited" -lt 60' tests/tools/bench.sh)"
# 1. timings.sh, whole script, in a git archive copy of HEAD with the working-tree timings.sh
git archive HEAD | tar -x -C "$D/w"; mkdir -p "$D/w/target"
cp tests/tools/timings.sh "$D/w/tests/tools/timings.sh"
sed -i '' -e 's/\$(git rev-parse --short HEAD)/${TIMINGS_LABEL:?}/' -e "s|/usr/sbin/sysctl|$D/stub/sysctl|g" "$D/w/tests/tools/timings.sh"
PATH="$D/stub:$PATH" TIMINGS_LABEL=dry "$D/w/tests/tools/timings.sh" > "$D/t1.txt" 2> "$D/t1.err"; rc=$?
echo "dry timings quiet rc=$rc rows=$(grep -c '^timings: T[1-7] ' "$D/t1.txt") ok=$(grep -c '^timings: T[1-7] .* status=ok ' "$D/t1.txt") load940=$(grep -c '^timings: T[1-7] .* load=9.40,9.40' "$D/t1.txt") sleeps=$(grep -c SLEEP "$D/t1.err")"
PATH="$D/busy:$D/stub:$PATH" TIMINGS_LABEL=dry "$D/w/tests/tools/timings.sh" > "$D/t2.txt" 2> "$D/t2.err"; rc=$?
echo "dry timings busy rc=$rc rows=$(grep -c '^timings: T[1-7] ' "$D/t2.txt") not-verified=$(grep -c '^timings: T[1-7] .* status=not-verified ' "$D/t2.txt") sleeps=$(grep -c SLEEP "$D/t2.err")"
# 2. baseline.sh, its measure and print_row functions with a fake run (no app start)
{
  echo 'set -uo pipefail'
  sed -n '/^cores=/,/^med2() /p' tests/tools/baseline.sh
  sed -n '/^measure() {$/,/^}$/p' tests/tools/baseline.sh
  sed -n '/^print_row() {/,/^}$/p' tests/tools/baseline.sh
  cat <<'H'
k=0; fake() { k=$((k + 1)); V="0.$k"; [ "$k" = 2 ] && return 1; return 0; }
never() { return 1; }
measure I1 % fake; print_row I1 %
measure M1 MB fake; m1_vals="$M_IDX"; m1_loads="$M_LOADS"; m1_l1="$M_L1"; print_row M1 MB
measure M2 MB fake; m2_vals="$M_IDX"; print_row M2 MB
m3_vals="$(paste -d' ' <(printf '%s\n' $m1_vals) <(printf '%s\n' $m2_vals) | awk '$1 != "na" && $2 != "na" { printf "%.2f\n", ($2 - $1) / 63 }' | tr '\n' ' ')"
M_LOADS="$m1_loads | $M_LOADS"; M_L1="$m1_l1 $M_L1"; print_row M3 MB "$m3_vals"
measure I4 % never; print_row I4 %
H
} | sed "s|/usr/sbin/sysctl|$D/stub/sysctl|g" > "$D/b.sh"
PATH="$D/stub:$PATH" bash "$D/b.sh" 2> "$D/b.err" | sed -E 's/ load=[^ ]*( \| [^ ]*)? / load=<...> /'
echo "dry baseline sleeps=$(grep -c SLEEP "$D/b.err")"
# 3. bench.sh, the latency wait loop (the throughput wait is gone: "dry waits" above)
{
  echo 'sleep() { echo SLEEP >&2; }'
  echo 'lat_busy() { [ "$BUSY" = 1 ]; }'
  echo 'waited=0'
  sed -n '/^    while \[\[ "\$waited" -lt 120 \]\]; do$/,/^    done$/p' tests/tools/bench.sh
  echo 'echo "waited=$waited"'
} > "$D/l.sh"
echo "dry latency not-busy $(BUSY=0 bash "$D/l.sh" 2>/dev/null) busy $(BUSY=1 bash "$D/l.sh" 2>/dev/null)"
# 4. latency-summary.py through the latency block of scripts/ci/selftest.sh (5 checks), then at load1 9.40
{
  echo 'OUT="$1"; REPO="$2"; pass=0; fail=0'
  echo 'check() { shift; if "$@" >/dev/null 2>&1; then pass=$((pass + 1)); else fail=$((fail + 1)); fi; }'
  sed -n '/^# B4 \/ review: latency-summary.py --e2e status rules/,/^check "T-CI-1 latency e2e: load at half the cores/p' scripts/ci/selftest.sh
  echo 'echo "dry selftest-latency pass=$pass fail=$fail"'
} > "$D/s.sh"
bash "$D/s.sh" "$D" "$REPO"
echo "dry latency-summary load 9.40,9.40 $(python3 -I tests/tools/latency-summary.py --e2e "$D/lat-e2e/ok.log" --load 9.40,9.40 --cores 10 | sed -E 's/.* (status=[a-z-]+)$/\1/')"
# 5. bench.sh lat_report: not-verified only from BUSY
{
  echo 'root="$1"; cores=10; row() { :; }'
  sed -n '/^lat_report() {$/,/^}$/p' tests/tools/bench.sh
  echo 'lat_report "$2" 9.40 9.40 0; a="${LAT_LINE##* }"; lat_report "$2" 9.40 9.40 1; echo "dry lat_report not-busy $a busy ${LAT_LINE##* }"'
} > "$D/r.sh"
bash "$D/r.sh" "$REPO" "$D/lat-e2e/ok.log" | grep '^dry '
```
<!-- r2-tools-dry.sh end -->

Expected output, exactly these 18 lines (the `load=` field of the `baseline:` lines is masked to
`load=<...>` by the script itself):

```
dry bash-n timings.sh rc=0
dry bash-n baseline.sh rc=0
dry bash-n bench.sh rc=0
dry bash-n selftest.sh rc=0
dry c/2 0 0 1
dry waits 0 0
dry timings quiet rc=0 rows=7 ok=7 load940=7 sleeps=0
dry timings busy rc=0 rows=7 not-verified=7 sleeps=1224
baseline: I1 value=0.40% min=0.1% max=0.6% runs=5 load1=9.40 load=<...> status=ok
baseline: M1 value=0.70MB min=0.10MB max=0.9MB runs=5 load1=9.40 load=<...> status=ok
baseline: M2 value=0.14MB min=0.12MB max=0.16MB runs=5 load1=9.40 load=<...> status=ok
baseline: M3 value=-0.01MB min=-0.01MB max=0.00MB runs=5 load1=9.40 load=<...> status=ok
baseline: I4 value=na min=na max=na runs=0 load1=na load=<...> status=not-verified
dry baseline sleeps=0
dry latency not-busy waited=0 busy waited=120
dry selftest-latency pass=5 fail=0
dry latency-summary load 9.40,9.40 status=ok
dry lat_report not-busy status=ok busy status=not-verified
```

The lines say: the three files parse; one `c / 2` is left (`bench.sh` `gap_status`); the 300 s
and 60 s waits are gone; at load1 9.40 on 10 cores every timing row is `status=ok` with no sleep
(before the patch: `ok=0`, 1332 sleeps); a running `cargo` still makes every row `not-verified`
after the 120 s waits; `baseline.sh` keeps its values at load1 9.40 and prints `load1=` (before
the patch: `value=na`); the latency loop waits only while a `cargo` runs (before the patch: 120 s
also without one); the five latency checks of the patched `selftest.sh` pass, `latency-summary.py`
says `status=ok` at load1 9.40 on 10 cores and `lat_report` says `not-verified` only with BUSY=1
(before the patch: `fail=1` against the new check, `status=not-verified` in both cases). Any other output: stop and report. `ls -d /tmp/r2-tooldry.* 2>/dev/null | wc -l` prints
`0` afterwards (the script removed its directory).

### 4.10 The tools in the BASE copy (D-R2-84, D-R2-85)

Both sides of 5.1 and 5.2 measure with the same fixed tools, as step 1 D-R1-111 did for
`timings.sh`: 5.1 item 1 copies `baseline.sh`, `bench.sh` and `latency-summary.py` (D-R2-86) of
the tree copy into the BASE copy
and writes BASE's `timings.sh` as the tree's with the `APP` line and its two comment lines of
4.6 row 7 reverted, so BASE still touches `main.rs` (D-R2-10). The commands and their expected
output are in 5.1 item 1.

---

## 5. Part B: measurements

Runs on the tree at commit A, clean (`git status --short` shows only ` M .gitignore` and
`?? docs/specs/refactor-step1-progress.md`). All scratch files live under `target/`, are never
committed and are written by the developer exactly as given here.

### 5.1 Build timings: BASE against the tree (AC-9; D-R2-21..D-R2-26)

1. **Copies**, both by `git archive` outside the repository:
   ```bash
   B="$(mktemp -d /tmp/r2-base.XXXXXX)"; git archive "$(cat target/r2-base-artifacts/head.txt)" | tar -x -C "$B"; mkdir -p "$B/target"
   T="$(mktemp -d /tmp/r2-tree.XXXXXX)"; git archive HEAD | tar -x -C "$T"; mkdir -p "$T/target"
   cp "$T/tests/tools/baseline.sh" "$T/tests/tools/bench.sh" "$T/tests/tools/latency-summary.py" "$B/tests/tools/"
   sed -e '/^# The app code is in lib.rs since refactor step 2 (D-R2-10): touching it rebuilds the library, the$/d' -e '/^# thin binary and the test targets, as touching main.rs did before\.$/d' -e 's|^APP=crates/inkterm-app/src/lib.rs$|APP=crates/inkterm-app/src/main.rs|' "$T/tests/tools/timings.sh" > "$B/tests/tools/timings.sh"
   cmp "$B/tests/tools/baseline.sh" "$T/tests/tools/baseline.sh" && cmp "$B/tests/tools/bench.sh" "$T/tests/tools/bench.sh" && cmp "$B/tests/tools/latency-summary.py" "$T/tests/tools/latency-summary.py"; echo "rc=$?"   # rc=0
   diff "$B/tests/tools/timings.sh" "$T/tests/tools/timings.sh" | grep '^[<>]'   # the 4 lines below
   for f in timings.sh baseline.sh bench.sh latency-summary.py; do test -x "$B/tests/tools/$f" && echo "x $f"; done   # x timings.sh, x baseline.sh, x bench.sh, x latency-summary.py
   for d in "$B" "$T"; do sed -i '' 's/\$(git rev-parse --short HEAD)/${TIMINGS_LABEL:?}/' "$d/tests/tools/timings.sh"; grep -c 'TIMINGS_LABEL' "$d/tests/tools/timings.sh"; done   # 1 and 1
   grep -c '^APP=crates/inkterm-app/src/main.rs$' "$B/tests/tools/timings.sh"   # 1
   grep -c '^APP=crates/inkterm-app/src/lib.rs$' "$T/tests/tools/timings.sh"    # 1
   printf '%s\n%s\n' "$B" "$T" > target/r2-ac9-dirs.txt
   ```
   The `diff` line prints exactly these 4 lines (any other output: stop and report):
   ```
   < APP=crates/inkterm-app/src/main.rs
   > # The app code is in lib.rs since refactor step 2 (D-R2-10): touching it rebuilds the library, the
   > # thin binary and the test targets, as touching main.rs did before.
   > APP=crates/inkterm-app/src/lib.rs
   ```
   Both copies measure with the fixed tools of the tree (4.9, 4.10; D-R2-84, D-R2-85, as step 1
   D-R1-111 did for `timings.sh`): `baseline.sh`, `bench.sh` and `latency-summary.py` of BASE are
   the tree's files (`selftest.sh` is not run in the copies);
   BASE's `timings.sh` is the tree's with the `APP` line and its two comment lines of 4.6 row 7
   reverted, so BASE touches `main.rs` and the tree touches `lib.rs`, in both cases the file whose
   change rebuilds the whole app (D-R2-10). The redirect keeps the mode of BASE's file (755). No
   other file of a copy is edited, apart from the label patches of this item and of 5.2 item 1.
2. **Driver `target/r2-ac9.sh`**, mode 755, exact text:
   ```bash
   #!/usr/bin/env bash
   # AC-9 driver of refactor step 2 (docs/specs/refactor-step2.md 5.1): scratch, never committed.
   # Rounds are the arguments (default 1 2 3; 4 only after "DONE rounds 1 2 3").
   REPO="$(cd "$(dirname "$0")/.." && pwd)"
   cd "$REPO" || exit 2
   OUT=target/r2-ac9
   dirs=target/r2-ac9-dirs.txt
   B="$(sed -n 1p "$dirs")"; T="$(sed -n 2p "$dirs")"
   args="${*:-1 2 3}"
   if [ "$args" = "4" ]; then
     if [ ! -f "$OUT/progress.txt" ] || [ "$(tail -n 1 "$OUT/progress.txt")" != "DONE rounds 1 2 3" ] || [ -e "$OUT/base-r4.txt" ] || [ -e "$OUT/tree-r4.txt" ]; then
       echo "r2-ac9: STOP round 4 not allowed"; exit 3
     fi
   elif [ "$args" = "1 2 3" ]; then
     if [ -e "$OUT" ]; then echo "r2-ac9: STOP exists target/r2-ac9"; exit 3; fi
   else
     echo "usage: target/r2-ac9.sh [4]"; exit 2
   fi
   if [ -z "$B" ] || [ -z "$T" ] || [ ! -x "$B/tests/tools/timings.sh" ] || [ ! -x "$T/tests/tools/timings.sh" ]; then
     echo "r2-ac9: STOP copies not ready"; exit 3
   fi
   [ "$args" = "4" ] || mkdir "$OUT"
   P="$REPO/$OUT/progress.txt"
   export CARGO_HOME="$HOME/.cargo" RUSTUP_HOME="$HOME/.rustup"
   IH="$(mktemp -d /tmp/r2-home.XXXXXX)"; IT="$(mktemp -d /tmp/r2-tmp.XXXXXX)"
   echo "BEGIN $(date +%F) $(date +%T) rounds $args" >> "$P"
   echo "IH=$IH" >> "$P"; echo "IT=$IT" >> "$P"
   export HOME="$IH" TMPDIR="$IT"
   order_of() { case "$1" in 1|3) echo "base tree" ;; 2|4) echo "tree base" ;; esac; }
   cores="$(/usr/sbin/sysctl -n hw.logicalcpu)"
   for k in $args; do
     for p in $(order_of "$k"); do
       i=0; ok=0
       while [ "$i" -lt 20 ]; do
         i=$((i + 1))
         l="$(/usr/sbin/sysctl -n vm.loadavg | awk '{print $2}')"
         echo "SAMPLE $p r$k n=$i load1=$l cores=$cores $(date +%T)" >> "$P"
         if [ -z "$(pgrep -x cargo)" ] && [ -z "$(pgrep rustc)" ]; then ok=1; break; fi
         sleep 30
       done
       if [ "$ok" = 0 ]; then echo "WAIT-EXHAUSTED $p round $k $(date +%T): STOP" >> "$P"; echo "EXIT" >> "$P"; exit 3; fi
       echo "START $p round $k $(date +%T) load=$(/usr/sbin/sysctl -n vm.loadavg | awk '{print $2}') cores=$cores" >> "$P"
       if [ "$p" = base ]; then D="$B"; else D="$T"; fi
       TIMINGS_LABEL="$p-r$k" "$D/tests/tools/timings.sh" > "$REPO/$OUT/$p-r$k.txt" 2>&1
       rc=$?
       echo "END $p round $k rc=$rc $(date +%T)" >> "$P"
     done
   done
   echo "DONE rounds $args" >> "$P"
   exit 0
   ```
   Behaviour (the same as step 1 D-R1-119 with `base` in place of `head`): refuses to reuse
   `target/r2-ac9/`; real `CARGO_HOME` / `RUSTUP_HOME`, fresh `HOME` / `TMPDIR` outside any work
   tree, whose paths each invocation writes to `progress.txt` as `IH=<path>` and `IT=<path>`
   after a `BEGIN <YYYY-MM-DD> <HH:MM:SS> rounds <args>` line (D-R2-59, D-R2-61); the `load=`
   field of a `START` line is load1 only, field 2 of `sysctl -n vm.loadavg` (D-R2-61); rounds 1
   and 3 `base tree`, rounds 2 and 4 `tree base`; before each run up to 20 load
   samples 30 s apart (go when no `cargo` / `rustc` process runs; load1 is sampled and recorded but
   no longer gates the start, D-R0-26a, D-R2-83); an exhausted
   wait ends the driver with exit 3 (stop and report the `SAMPLE` lines); a non-zero `rc` of
   `timings.sh` is recorded and the rounds go on. Inside a run `timings.sh` applies its own
   per-run rule. Run it as `nohup target/r2-ac9.sh > target/r2-ac9.out 2>&1; echo "EXIT=$?" >> target/r2-ac9.out`
   (expected duration about 60 to 90 minutes; unverified).
3. **Rows.** After `DONE rounds 1 2 3`, exact command (prints 7 lines):
   ```bash
   for row in T1 T2 T3 T4 T5 T6 T7; do
     for side in base tree; do
       vals="$(grep -h "^timings: $row " target/r2-ac9/$side-r*.txt | grep ' status=ok ' | sed -E 's/.* wall_s=([0-9.]+) .*/\1/')"
       n="$(printf '%s\n' "$vals" | grep -c .)"
       if [ "$n" -ge 2 ]; then m="$(printf '%s\n' "$vals" | sort -n | awk '{a[NR]=$1} END { if (NR % 2) print a[(NR+1)/2]; else printf "%.2f\n", (a[NR/2] + a[NR/2+1]) / 2 }')"; else m="-"; fi
       if [ "$side" = base ]; then bm="$m"; bn="$n"; else tm="$m"; tn="$n"; fi
     done
     awk -v r="$row" -v b="$bm" -v t="$tm" -v bn="$bn" -v tn="$tn" 'BEGIN {
       if (b == "-" || t == "-") { printf "ac9: %s base=%s tree=%s change_pct=- change_s=- rounds=%s/%s status=NOT-VERIFIED\n", r, b, t, bn, tn; exit }
       p = (t - b) / b * 100; s = "ok"
       if (p > 10 + 1e-9) s = (r == "T1" || r == "T2") ? "REGRESSION" : "REVIEW"
       printf "ac9: %s base=%s tree=%s change_pct=%+.1f change_s=%+.2f rounds=%s/%s status=%s\n", r, b, t, p, t - b, bn, tn, s }'
   done | tee target/r2-ac9/rows.txt
   ```
   A round's value counts only when its line has `status=ok` (D-R2-86: after 4.9 a
   `not-verified` line is a guard violation, never load; `not-verified` and `status=fail` never
   count). The median is that of `timings.sh`
   (3 values: the middle one; 2 or 4: the mean of the two middle values, 2 decimals). A row with
   fewer than 2 valid rounds on either side is `NOT-VERIFIED`. The `+10 %` test is
   `p > 10 + 1e-9`, so a change of exactly +10.0 % is `ok` (D-R2-54).
4. **Round 4.** If any line of `rows.txt` says `NOT-VERIFIED`, run `target/r2-ac9.sh 4` once and
   run the command of item 3 again (it then reads rounds 1 to 4). A row still `NOT-VERIFIED` is
   recorded as such.
5. **Judgement (D-R2-25).** `ok`: change at most +10.0 %. `REGRESSION` (T1, T2 above +10 %),
   `REVIEW` (T3..T7 above +10 %) and `NOT-VERIFIED`: **the developer stops before commit B and
   reports `rows.txt` and `progress.txt` to the coordinator.** He does not re-run, does not edit
   code and does not judge the row. The coordinator's ruling text goes under the PERF.md table
   (5.3). Background for the coordinator, not a threshold: the hot rows are expected to rise by
   one extra `rustc` invocation and one `rlib` write (T3..T7), and T7 additionally because Cargo
   passes the library to the integration test `it` with `--extern inkterm=<libinkterm rlib>`, so
   every change of the library rebuilds and relinks `it` whether or not a test names it
   (D-R2-66); T1 and T2 are not expected to move (unverified).
   A stop here is a full stop under 14.3: 5.2 does not start until the coordinator says so
   (D-R2-71).
6. **The copies stay** for 5.2, which measures the same two copies. They and the `IH=` / `IT=`
   directories are removed only by the owner (D-R2-44, D-R2-59); 5.2 item 7 gives the command
   the developer reports. No copy is used for anything else.

### 5.2 Runtime: BASE against the tree, same session (AC-12; D-R2-27..D-R2-30, D-R2-47)

The release binary is now built from a library plus a thin binary instead of one bin crate. The
check measures idle CPU, per-pane memory and key latency of BASE and of the tree in the same
session, interleaved, under D-R0-26a (1.6, D-R2-83), and compares the tree with the **BASE medians** (coordinator
ruling D-R2-47; copy and driver rules as step 1 D-R1-107, D-R1-108, D-R1-119). The step 0
baseline (1.5) is shown in PERF.md for information only; it is not a gate.

1. **Copies.** The two `git archive` copies of 5.1 (`target/r2-ac9-dirs.txt`: line 1 BASE, line 2
   tree), each with its own `target/`. Run 5.2 only after 5.1 ended (`rows.txt` exists). One more
   label patch in each copy (the copies have no `.git`), exact commands:
   ```bash
   B="$(sed -n 1p target/r2-ac9-dirs.txt)"; T="$(sed -n 2p target/r2-ac9-dirs.txt)"
   for d in "$B" "$T"; do sed -i '' 's/\$(git rev-parse --short HEAD)/${RT_LABEL:?}/' "$d/tests/tools/baseline.sh"; grep -c 'RT_LABEL' "$d/tests/tools/baseline.sh"; done   # 1 and 1
   ```
   The copies already hold the fixed tools of 4.9 (5.1 item 1, D-R2-84); no other file of a copy
   is edited. `scripts/ci/run.sh` needs no patch: without a repository it
   prints `sha=unknown dirty=1` in its header line (`scripts/ci/run.sh:336-337`, verified by
   reading).
2. **Rows and limits (D-R2-28, D-R2-55).** `B` = the BASE value of the row, `t` = the tree value;
   each is the median over **that side's own** valid rounds only (2 values: their mean; 3: the
   middle one; 2 decimals). A round value is the row's own median as the tool prints it. The limit
   is rounded to 2 decimals before `t` is compared with it (D-R2-65).

   | Rows | Round value comes from | Valid when | Pass (`ok`) when |
   |---|---|---|---|
   | I1, I2, I3, I4 (idle CPU, %) | `value=` of the `baseline: <row>` line of `baseline-<side>-r<k>.txt` | that line has a numeric `value=` and says `status=ok` (D-R2-86) | `t <= max(B x 1.10, B + 0.50)` |
   | M1, M2, M3 (footprint, MB) | same | same | `t <= B x 1.05` |
   | latency-p50, latency-p99 (ms) | the key on the `stage bench` line of `bench-<side>-r<k>-last.txt` | the stage is `PASS`, the line has the key and it does not say `latency=not-verified` (D-R2-86) | `t <= B x 1.15` |
   | latency-p999 (ms) | same | same | `t <= B x 1.25` |

   A row with fewer than 2 valid rounds on either side is `NOT-VERIFIED` and goes to round 3
   (item 5) (D-R2-55); a tree value above the limit is `REGRESSION`.
3. **Driver `target/r2-rt.sh`**, mode 755, exact text:
   ```bash
   #!/usr/bin/env bash
   # Runtime driver of refactor step 2 (docs/specs/refactor-step2.md 5.2): scratch, never committed.
   # Rounds are the arguments (default 1 2; 3 only after "DONE rounds 1 2").
   REPO="$(cd "$(dirname "$0")/.." && pwd)"
   cd "$REPO" || exit 2
   OUT=target/r2-rt
   dirs=target/r2-ac9-dirs.txt
   B="$(sed -n 1p "$dirs")"; T="$(sed -n 2p "$dirs")"
   args="${*:-1 2}"
   if [ "$args" = "3" ]; then
     if [ ! -f "$OUT/progress.txt" ] || [ "$(tail -n 1 "$OUT/progress.txt")" != "DONE rounds 1 2" ] || ls "$OUT"/*-r3* >/dev/null 2>&1; then
       echo "r2-rt: STOP round 3 not allowed"; exit 3
     fi
   elif [ "$args" = "1 2" ]; then
     if [ -e "$OUT" ]; then echo "r2-rt: STOP exists target/r2-rt"; exit 3; fi
   else
     echo "usage: target/r2-rt.sh [3]"; exit 2
   fi
   for d in "$B" "$T"; do
     if [ -z "$d" ] || [ ! -x "$d/tests/tools/baseline.sh" ] || [ ! -x "$d/scripts/ci/run.sh" ] || [ "$(grep -c 'RT_LABEL' "$d/tests/tools/baseline.sh")" != 1 ]; then
       echo "r2-rt: STOP copies not ready"; exit 3
     fi
   done
   [ "$args" = "3" ] || mkdir "$OUT"
   P="$REPO/$OUT/progress.txt"
   order_of() { case "$1" in 1|3) echo "base tree" ;; 2) echo "tree base" ;; esac; }
   dir_of() { if [ "$1" = base ]; then echo "$B"; else echo "$T"; fi; }
   cores="$(/usr/sbin/sysctl -n hw.logicalcpu)"
   wait_quiet() { # ID...
     local i=0 l
     while [ "$i" -lt 20 ]; do
       i=$((i + 1))
       l="$(/usr/sbin/sysctl -n vm.loadavg | awk '{print $2}')"
       echo "SAMPLE $* n=$i load1=$l cores=$cores $(date +%T)" >> "$P"
       if [ -z "$(pgrep -x cargo)" ] && [ -z "$(pgrep rustc)" ]; then return 0; fi
       sleep 30
     done
     echo "WAIT-EXHAUSTED $* $(date +%T): STOP" >> "$P"; echo "EXIT" >> "$P"
     return 1
   }
   if [ "$args" = "1 2" ]; then
     for p in base tree; do
       D="$(dir_of "$p")"
       echo "BUILD $p $(date +%T)" >> "$P"
       if ! ( cd "$D" && cargo build --release --locked --offline -q -p inkterm-app -p inkterm-term --bin inkterm --bin echo-loop \
              && cargo build --release --locked --offline -q -p inkterm-app --features e2e-hooks --bin inkterm --target-dir "$D/target/bench-e2e" ) > "$REPO/$OUT/build-$p.out" 2>&1; then
         echo "BUILD-FAILED $p $(date +%T): STOP" >> "$P"; echo "EXIT" >> "$P"; exit 3
       fi
     done
   fi
   for k in $args; do
     for part in bench baseline; do
       for p in $(order_of "$k"); do
         D="$(dir_of "$p")"
         wait_quiet "$part" "$p" "r$k" || exit 3
         echo "START $part $p round $k $(date +%T) load=$(/usr/sbin/sysctl -n vm.loadavg | awk '{print $2}') cores=$cores" >> "$P"
         if [ "$part" = bench ]; then
           rm -f "$D/target/ci/last.txt"
           ( cd "$D" && just ci full bench ) > "$REPO/$OUT/bench-$p-r$k.out" 2>&1; rc=$?
           [ -f "$D/target/ci/last.txt" ] && cp "$D/target/ci/last.txt" "$REPO/$OUT/bench-$p-r$k-last.txt"
         else
           RT_LABEL="$p-r$k" "$D/tests/tools/baseline.sh" > "$REPO/$OUT/baseline-$p-r$k.txt" 2>&1; rc=$?
         fi
         echo "END $part $p round $k rc=$rc $(date +%T)" >> "$P"
       done
     done
   done
   echo "DONE rounds $args" >> "$P"
   exit 0
   ```
   Behaviour: refuses to reuse `target/r2-rt/`; first builds the release binaries of both copies
   (the two `cargo build` lines of `tests/tools/baseline.sh:53,55`, so no measured run starts
   with a build); round 1 (and 3) in the order `base tree`, round 2 `tree base`; in every round
   first the `bench` part of both sides, then the `baseline` part of both sides; before each run
   the wait rule of 5.1 (no `cargo` / `rustc`; 20 samples, 30 s apart; load1 recorded, not gating);
   an exhausted wait or a failed build ends the
   driver with exit 3 (stop and report). The `load=` field of a `START` line is load1 only
   (D-R2-61). The driver runs with the developer's real `HOME` / `TMPDIR`, as the `just ci` runs
   of AC-7 do; this is a deliberate exception to step 1 D-R1-108 item 2, explained in D-R2-27
   (D-R2-64). It creates no `/tmp/r2-*` directory. Run it as
   `nohup target/r2-rt.sh > target/r2-rt.out 2>&1; echo "EXIT=$?" >> target/r2-rt.out` (expected
   duration about 3 hours for rounds 1 and 2; unverified).

   Output files in `target/r2-rt/`: `progress.txt`; `build-<side>.out`; per round `k` and side
   (`base`, `tree`): `bench-<side>-r<k>.out`, `bench-<side>-r<k>-last.txt`,
   `baseline-<side>-r<k>.txt`; `verdict.txt` (item 4).
4. **Verdict**, exact command after `DONE rounds 1 2` (prints 10 `rt:` lines and one
   `rt: bench-not-pass=` line):
   ```bash
   val() { # SIDE ROW: the valid round values, one per line
     local f
     case "$2" in
       latency-*) for f in target/r2-rt/bench-"$1"-r*-last.txt; do [ -f "$f" ] || continue
           awk -v k="$2" '$1 == "stage" && $2 == "bench" && $3 == "PASS" { v = ""; nv = 0
             for (i = 4; i <= NF; i++) { split($i, kv, "="); if (kv[1] == k) { v = kv[2]; sub(/ms$/, "", v) }; if ($i == "latency=not-verified") nv = 1 }
             if (v != "" && !nv) print v }' "$f"; done ;;
       *) for f in target/r2-rt/baseline-"$1"-r*.txt; do [ -f "$f" ] || continue
           awk -v r="$2" '$1 == "baseline:" && $2 == r { v = ""; st = ""
             for (i = 3; i <= NF; i++) { if ($i ~ /^value=/) v = substr($i, 7); if ($i ~ /^status=/) st = substr($i, 8) }
             sub(/(%|MB)$/, "", v); if (st == "ok" && v != "" && v != "na") print v }' "$f"; done ;;
     esac
   }
   med() { grep . | sort -n | awk '{a[NR]=$1} END { if (!NR) print "-"; else if (NR % 2) printf "%.2f\n", a[(NR+1)/2]; else printf "%.2f\n", (a[NR/2] + a[NR/2+1]) / 2 }'; }
   {
     for row in I1 I2 I3 I4 M1 M2 M3 latency-p50 latency-p99 latency-p999; do
       b="$(val base "$row")"; t="$(val tree "$row")"
       awk -v r="$row" -v b="$(printf '%s\n' "$b" | med)" -v t="$(printf '%s\n' "$t" | med)" \
           -v bn="$(printf '%s\n' "$b" | grep -c .)" -v tn="$(printf '%s\n' "$t" | grep -c .)" 'BEGIN {
         if (b == "-" || t == "-" || bn + 0 < 2 || tn + 0 < 2) { printf "rt: %s base=%s tree=%s limit=- rounds=%s/%s status=NOT-VERIFIED\n", r, b, t, bn, tn; exit }
         if (r ~ /^I/) { lim = b * 1.10; if (b + 0.50 > lim) lim = b + 0.50 }
         else if (r ~ /^M/) lim = b * 1.05
         else if (r == "latency-p999") lim = b * 1.25
         else lim = b * 1.15
         lim = sprintf("%.2f", lim) + 0
         printf "rt: %s base=%s tree=%s limit=%.2f rounds=%s/%s status=%s\n", r, b, t, lim, bn, tn, (t + 0 <= lim) ? "ok" : "REGRESSION" }'
     done
     echo "rt: bench-not-pass=$(cat target/r2-rt/bench-*-last.txt 2>/dev/null | grep '^stage bench ' | grep -vc '^stage bench PASS ')"
   } | tee target/r2-rt/verdict.txt
   ```
5. **Round 3 (D-R2-29).** Only if a line of `verdict.txt` says `NOT-VERIFIED`: run
   `target/r2-rt.sh 3` once (both parts, both sides) and run the verdict command again (it then
   reads rounds 1 to 3). There is no other re-run.
6. **Stop conditions.** Any `REGRESSION`; any row still `NOT-VERIFIED` after round 3;
   `rt: bench-not-pass=` other than `0`; fewer than the expected `bench-*-last.txt` files (4 after
   rounds 1 and 2, 6 after round 3); a driver exit other than 0; an `END ... rc=` other than 0:
   **the developer stops before commit B and reports `verdict.txt`, `progress.txt` and the output
   files to the coordinator.** He does not re-run, does not edit code and does not judge the row.
   The coordinator's ruling text goes under the PERF.md runtime table (5.3).
7. **Cleanup** (D-R2-44 wins, D-R2-59): the developer removes nothing under `/tmp`. After
   `verdict.txt` is final, or after a stop, **the developer reports the exact rm command**: the
   one line this command prints (also printed in section 12.5 by `target/r2-tables.sh record`):
   ```bash
   printf 'rm -rf --'; { sed -n '1,2p' target/r2-ac9-dirs.txt; grep -E '^I[HT]=' target/r2-ac9/progress.txt | cut -d= -f2-; } | while read -r p; do printf ' %s' "$p"; done; echo
   ```
   Expected: `rm -rf -- /tmp/r2-base.<x> /tmp/r2-tree.<x> /tmp/r2-home.<x> /tmp/r2-tmp.<x>`, plus
   one more `/tmp/r2-home.<x> /tmp/r2-tmp.<x>` pair if round 4 ran. The owner runs it.

### 5.3 `docs/PERF.md` (D-R2-31)

One section appended after the last line of the file; nothing above it is edited. The section is
**exactly the output of `target/r2-tables.sh perf`** (5.4). In step 12, in this order (D-R2-80):
first the 7.3 command that writes the files,
`target/r2-tables.sh perf > target/r2-perf.md && target/r2-tables.sh record > target/r2-record.md; echo "rc=$?"`,
which must print `rc=0`; then the append, `cat target/r2-perf.md >> docs/PERF.md`. When the script
exits 3 (it prints `r2-tables: STOP ...` on stderr when an input file or a ruling is missing, or
any command fails), nothing is appended and the developer stops and reports. The form it produces (D-R2-31,
D-R2-61, D-R2-67):

```
## Refactor step 2 (inkterm-app lib.rs and thin main.rs, <YYYY-MM-DD of 5.1>)

Machine: <sysctl -n machdep.cpu.brand_string>, macOS <sw_vers -productVersion>, <rustc -V>, cores <hw.logicalcpu>. BASE `<short sha of BASE>` vs tree `<short sha of commit A>` (both `git archive` copies). Load rule D-R0-26a (docs/specs/refactor-step0.md 2.1): no wait for load, load1 recorded per run.
Targets: `inkterm-app` is the library `inkterm` (`src/lib.rs`, every module, entry point `run`) plus the binary `inkterm` (`src/main.rs`, 3 code lines). Test executables 18 (9 `it`, 9 libraries); tests 1803 / 50 ignored at BASE, 1811 / 50 in the tree (+7 `arch_rules`, +1 `lib_api`).
The hot rows T3, T4 and T7 touch `crates/inkterm-app/src/main.rs` at BASE and `crates/inkterm-app/src/lib.rs` in the tree: in both the file whose change rebuilds the whole app.

### Build timings, 3 alternating rounds, medians
| Row | BASE median s | Tree median s | Change % | Change s | Gate | Valid rounds (BASE / tree) | Loads BASE | Loads tree | Step 0 baseline s | Status |
|---|---|---|---|---|---|---|---|---|---|---|

### Runtime, BASE vs tree, same session, 2 alternating rounds, medians
| Row | BASE median | Tree median | Limit | Valid rounds (BASE / tree) | Step 0 baseline | Status |
|---|---|---|---|---|---|---|
```

What the script fills (normative; the script text of 5.4 implements it):

- Heading date: the 5.1 start date, field 2 of the first `BEGIN` line of
  `target/r2-ac9/progress.txt` (`YYYY-MM-DD`) (D-R2-61). Machine line: the commands named in it;
  BASE = `git rev-parse --short` of `head.txt`, tree = `git rev-parse --short HEAD` (HEAD must be
  commit A: its subject is checked).
- Build table: rows T1..T7 in order; the number cells are the `base=`, `tree=`, `change_pct=`,
  `change_s=` and `rounds=` fields of `target/r2-ac9/rows.txt` (`rounds=3/3` becomes `3 / 3`);
  `Gate` is `<= +10 %` for T1 and T2 and `<= +10 %, else coordinator review` for T3..T7;
  `Loads` are the `load=` fields of the row's `timings:` lines of rounds 1 to 4 in round order
  (rounds that did not run are left out), separated by ` \| ` (an escaped pipe, so the cell stays
  one cell); `Step 0 baseline s` is 73.19, 31.87, 0.50, 0.98, 0.67, 1.36, 1.43; `Status` is `ok`,
  `REGRESSION`, `REVIEW` or `NOT VERIFIED`. On `NOT VERIFIED` the four cells `BASE median s`,
  `Tree median s`, `Change %` and `Change s` are `-` (D-R2-61). The heading says
  `4 alternating rounds` when `base-r4.txt` or `tree-r4.txt` exists, else `3`.
- Runtime table: the 10 rows of `target/r2-rt/verdict.txt` in order; `BASE median`,
  `Tree median`, `Limit` and `Valid rounds` are its `base=`, `tree=`, `limit=` and `rounds=`
  fields, the first three followed by a space and the row's unit (`%` for I rows, `MB` for M
  rows, `ms` for latency rows); `Step 0 baseline` is the row's median of 1.5 (0.00 %, 0.44 %,
  2.11 %, 0.67 %, 579.00 MB, 1858.00 MB, 20.30 MB, 16.61 ms, 26.19 ms, 31.07 ms; informational,
  not a gate); `Status` is `ok`, `REGRESSION` or `NOT VERIFIED`. On `NOT VERIFIED` the three
  cells `BASE median`, `Tree median` and `Limit` are `-` (D-R2-61). The heading says
  `3 alternating rounds` when a `target/r2-rt/*-r3*` file exists, else `2`.
- Rulings: for every row whose status is not `ok` (and for `bench-not-pass` other than `0`), one
  line after the table, preceded by a blank line, exact form
  `Coordinator ruling <YYYY-MM-DD> on <row>: <text>`, taken from `target/r2-rulings.txt`
  (D-R2-67). That file is written by the developer only from the coordinator's ruling messages,
  one line per ruling, four tab-separated fields: `build` or `rt`, the row (`T1`..`T7`, `I1`..`I4`,
  `M1`..`M3`, `latency-p50`, `latency-p99`, `latency-p999`, `bench-not-pass`), the date the
  coordinator's message states (if it states none: the date the developer received it,
  `date +%F`), and the coordinator's text verbatim on one line. The coordinator always sends a
  ruling as a single line; if a ruling's text contains a newline or a tab, the developer stops
  and asks the coordinator; he never joins, splits or edits the text (D-R2-78). A non-`ok` row
  without its line: the script stops (exit 3).
- Under the runtime table, after a blank line, one line: `loads: ` followed by the `load=`
  fields (load1 only, D-R2-61) of the `START` lines of `target/r2-rt/progress.txt` in file
  order, separated by ` | `.

### 5.4 Record generator `target/r2-tables.sh` (D-R2-56, D-R2-67)

Scratch, mode 755, never committed, exact text. `perf` prints the PERF.md section of 5.3;
`record` prints the section 12 record. It runs under `set -Eeuo pipefail` with an `ERR` trap:
every input file (the 5.1 / 5.2 outputs, `head.txt`, `r2-ac9-dirs.txt`, and the `list-*`,
`ign-*` and `ci-*-last.txt` files of both artifact directories) is checked first, and any
missing input or failed command ends it with exit 3 and a `r2-tables: STOP ...` line on stderr
(D-R2-79). It reads only `target/` files and runs `git log`,
`git rev-parse`, `sysctl`, `sw_vers` and `rustc -V`; it starts no build and no app.

```bash
#!/usr/bin/env bash
# Record generator of refactor step 2 (docs/specs/refactor-step2.md 5.4): scratch, never committed.
# usage: target/r2-tables.sh perf|record   Prints the PERF.md section (perf) or the section 12
# record (record) to stdout, from the files of 5.1, 5.2, AC-0, AC-2 and target/r2-rulings.txt.
set -Eeuo pipefail
trap 'echo "r2-tables: STOP command failed at line $LINENO" >&2; exit 3' ERR
cd "$(dirname "$0")/.." || exit 2
mode="${1:-}"
case "$mode" in perf|record) ;; *) echo "usage: target/r2-tables.sh perf|record"; exit 2 ;; esac
A=target/r2-ac9; R=target/r2-rt; BA=target/r2-base-artifacts; TA=target/r2-tree-artifacts
RUL=target/r2-rulings.txt
stop() { echo "r2-tables: STOP $*" >&2; exit 3; }
ins=""
for d in "$BA" "$TA"; do for n in default e2e soak; do ins="$ins $d/list-$n.txt $d/ign-$n.txt"; done; ins="$ins $d/ci-fast-last.txt $d/ci-full-last.txt"; done
for f in "$A/rows.txt" "$A/progress.txt" "$R/verdict.txt" "$R/progress.txt" "$BA/head.txt" target/r2-ac9-dirs.txt $ins; do
    [ -f "$f" ] || stop "missing $f"
done
[ "$(grep -c '^ac9: ' "$A/rows.txt")" = 7 ] || stop "rows.txt has not 7 ac9: lines"
[ "$(grep -cE '^rt: (I|M|latency-)' "$R/verdict.txt")" = 10 ] || stop "verdict.txt has not 10 row lines"
[ "$(git log -1 --format=%s)" = "refactor: step 2 part A, inkterm-app lib.rs and thin main.rs" ] || stop "HEAD is not commit A"
fld() { printf '%s\n' "$1" | tr ' ' '\n' | sed -n "s/^$2=//p" | head -n 1; }
ruling() { # TABLE ROW: the ruling line, or nothing
    [ -f "$RUL" ] || return 0
    awk -F '\t' -v t="$1" -v r="$2" '$1 == t && $2 == r { printf "Coordinator ruling %s on %s: %s\n", $3, r, $4; exit }' "$RUL"
}
while read -r line; do
    row="$(printf '%s\n' "$line" | awk '{ print $2 }')"
    [ "$(fld "$line" status)" = ok ] || [ -n "$(ruling build "$row")" ] || stop "no ruling for build row $row in $RUL"
done < <(grep '^ac9: ' "$A/rows.txt")
while read -r line; do
    row="$(printf '%s\n' "$line" | awk '{ print $2 }')"
    [ "$(fld "$line" status)" = ok ] || [ -n "$(ruling rt "$row")" ] || stop "no ruling for runtime row $row in $RUL"
done < <(grep -E '^rt: (I|M|latency-)' "$R/verdict.txt")
bnp="$(sed -n 's/^rt: bench-not-pass=//p' "$R/verdict.txt")"
[ "$bnp" = 0 ] || [ -n "$(ruling rt bench-not-pass)" ] || stop "no ruling for bench-not-pass=$bnp in $RUL"
nb=3; { [ -e "$A/base-r4.txt" ] || [ -e "$A/tree-r4.txt" ]; } && nb=4
nr=2; ls "$R"/*-r3* >/dev/null 2>&1 && nr=3
base_full="$(cat "$BA/head.txt")"; base_short="$(git rev-parse --short "$base_full")"
a_full="$(git rev-parse HEAD)"; a_short="$(git rev-parse --short HEAD)"
step0() { case "$1" in T1) echo 73.19 ;; T2) echo 31.87 ;; T3) echo 0.50 ;; T4) echo 0.98 ;; T5) echo 0.67 ;; T6) echo 1.36 ;; T7) echo 1.43 ;;
    I1) echo "0.00 %" ;; I2) echo "0.44 %" ;; I3) echo "2.11 %" ;; I4) echo "0.67 %" ;; M1) echo "579.00 MB" ;; M2) echo "1858.00 MB" ;; M3) echo "20.30 MB" ;;
    latency-p50) echo "16.61 ms" ;; latency-p99) echo "26.19 ms" ;; latency-p999) echo "31.07 ms" ;; esac; }
unit() { case "$1" in I*) echo " %" ;; M*) echo " MB" ;; *) echo " ms" ;; esac; }
nvtext() { if [ "$1" = NOT-VERIFIED ]; then echo "NOT VERIFIED"; else echo "$1"; fi; }
build_rounds() { # SIDE ROW: "| r1 | r2 | r3 | r4" cells (wall_s if status ok, nv if not, - if no file; D-R2-86)
    local k f l
    for k in 1 2 3 4; do
        f="$A/$1-r$k.txt"
        if [ ! -f "$f" ]; then printf ' - |'; continue; fi
        l="$(grep -m1 "^timings: $2 " "$f" || true)"
        if [ -n "$l" ] && [ "$(fld "$l" status)" = ok ]; then printf ' %s |' "$(fld "$l" wall_s)"; else printf ' nv |'; fi
    done
}
build_loads() { # SIDE ROW: the load= fields of the row's lines, round order, " \| " separated
    local k f l out=""
    for k in 1 2 3 4; do
        f="$A/$1-r$k.txt"; [ -f "$f" ] || continue
        l="$(grep -m1 "^timings: $2 " "$f" || true)"; [ -n "$l" ] || continue
        out="${out:+$out \| }$(fld "$l" load)"
    done
    echo "${out:--}"
}
rt_round() { # SIDE ROW K: the valid round value, nv, or - (no file)
    local f
    case "$2" in
        latency-*) f="$R/bench-$1-r$3-last.txt"; [ -f "$f" ] || { echo "-"; return; }
            awk -v k="$2" 'BEGIN { o = "nv" } $1 == "stage" && $2 == "bench" && $3 == "PASS" { v = ""; nv = 0
                for (i = 4; i <= NF; i++) { split($i, kv, "="); if (kv[1] == k) { v = kv[2]; sub(/ms$/, "", v) }; if ($i == "latency=not-verified") nv = 1 }
                if (v != "" && !nv) o = v } END { print o }' "$f" ;;
        *) f="$R/baseline-$1-r$3.txt"; [ -f "$f" ] || { echo "-"; return; }
            awk -v r="$2" 'BEGIN { o = "nv" } $1 == "baseline:" && $2 == r { v = ""; st = ""
                for (i = 3; i <= NF; i++) { if ($i ~ /^value=/) v = substr($i, 7); if ($i ~ /^status=/) st = substr($i, 8) }
                sub(/(%|MB)$/, "", v); if (st == "ok" && v != "" && v != "na") o = v } END { print o }' "$f" ;;
    esac
}
start_loads() { awk '$1 == "START" { for (i = 1; i <= NF; i++) if ($i ~ /^load=/) print substr($i, 6) }' "$1"; }
loads_summary() { # PROGRESS: "load1 at START <min>-<max>, cores=<n>, runs <n>"
    local n mn mx c
    n="$(start_loads "$1" | grep -c . || true)"
    mn="$(start_loads "$1" | sort -n | head -n 1)"; mx="$(start_loads "$1" | sort -n | tail -n 1)"
    c="$(awk '$1 == "START" { for (i = 1; i <= NF; i++) if ($i ~ /^cores=/) { print substr($i, 7); exit } }' "$1")"
    echo "load1 at START ${mn:--}-${mx:--}, cores=${c:--}, runs $n"
}
if [ "$mode" = perf ]; then
    d="$(awk '$1 == "BEGIN" { print $2; exit }' "$A/progress.txt")"; [ -n "$d" ] || stop "no BEGIN line in $A/progress.txt"
    echo ""
    echo "## Refactor step 2 (inkterm-app lib.rs and thin main.rs, $d)"
    echo ""
    echo "Machine: $(/usr/sbin/sysctl -n machdep.cpu.brand_string), macOS $(sw_vers -productVersion), $(rustc -V), cores $(/usr/sbin/sysctl -n hw.logicalcpu). BASE \`$base_short\` vs tree \`$a_short\` (both \`git archive\` copies). Load rule D-R0-26a (docs/specs/refactor-step0.md 2.1): no wait for load, load1 recorded per run."
    echo "Targets: \`inkterm-app\` is the library \`inkterm\` (\`src/lib.rs\`, every module, entry point \`run\`) plus the binary \`inkterm\` (\`src/main.rs\`, 3 code lines). Test executables 18 (9 \`it\`, 9 libraries); tests 1803 / 50 ignored at BASE, 1811 / 50 in the tree (+7 \`arch_rules\`, +1 \`lib_api\`)."
    echo "The hot rows T3, T4 and T7 touch \`crates/inkterm-app/src/main.rs\` at BASE and \`crates/inkterm-app/src/lib.rs\` in the tree: in both the file whose change rebuilds the whole app."
    echo ""
    echo "### Build timings, $nb alternating rounds, medians"
    echo "| Row | BASE median s | Tree median s | Change % | Change s | Gate | Valid rounds (BASE / tree) | Loads BASE | Loads tree | Step 0 baseline s | Status |"
    echo "|---|---|---|---|---|---|---|---|---|---|---|"
    rul=""
    while read -r line; do
        row="$(printf '%s\n' "$line" | awk '{ print $2 }')"; st="$(fld "$line" status)"
        if [ "$row" = T1 ] || [ "$row" = T2 ]; then g="<= +10 %"; else g="<= +10 %, else coordinator review"; fi
        rn="$(fld "$line" rounds)"
        if [ "$st" = NOT-VERIFIED ]; then c="- | - | - | -"; else c="$(fld "$line" base) | $(fld "$line" tree) | $(fld "$line" change_pct) | $(fld "$line" change_s)"; fi
        echo "| $row | $c | $g | ${rn%/*} / ${rn#*/} | $(build_loads base "$row") | $(build_loads tree "$row") | $(step0 "$row") | $(nvtext "$st") |"
        [ "$st" = ok ] || rul="$rul$(ruling build "$row")"$'\n'
    done < <(grep '^ac9: ' "$A/rows.txt")
    if [ -n "$rul" ]; then printf '%s\n' "$rul" | while read -r l; do if [ -n "$l" ]; then echo ""; echo "$l"; fi; done; fi
    echo ""
    echo "### Runtime, BASE vs tree, same session, $nr alternating rounds, medians"
    echo "| Row | BASE median | Tree median | Limit | Valid rounds (BASE / tree) | Step 0 baseline | Status |"
    echo "|---|---|---|---|---|---|---|"
    rul=""
    while read -r line; do
        row="$(printf '%s\n' "$line" | awk '{ print $2 }')"; st="$(fld "$line" status)"; u="$(unit "$row")"
        rn="$(fld "$line" rounds)"
        if [ "$st" = NOT-VERIFIED ]; then c="- | - | -"; else c="$(fld "$line" base)$u | $(fld "$line" tree)$u | $(fld "$line" limit)$u"; fi
        echo "| $row | $c | ${rn%/*} / ${rn#*/} | $(step0 "$row") | $(nvtext "$st") |"
        [ "$st" = ok ] || rul="$rul$(ruling rt "$row")"$'\n'
    done < <(grep -E '^rt: (I|M|latency-)' "$R/verdict.txt")
    [ "$bnp" = 0 ] || rul="$rul$(ruling rt bench-not-pass)"$'\n'
    if [ -n "$rul" ]; then printf '%s\n' "$rul" | while read -r l; do if [ -n "$l" ]; then echo ""; echo "$l"; fi; done; fi
    echo ""
    echo "loads: $(start_loads "$R/progress.txt" | paste -s -d '|' - | sed 's/|/ | /g')"
    exit 0
fi
echo "### 12.1 BASE and Part A"
echo ""
echo "BASE \`$base_short\` (\`$base_full\`); commit A \`$a_short\` (\`$a_full\`)."
echo ""
echo "| Build | BASE tests | BASE ignored | Tree tests | Tree ignored |"
echo "|---|---|---|---|---|"
for n in default e2e soak; do
    echo "| $n | $(wc -l < "$BA/list-$n.txt" | tr -d ' ') | $(wc -l < "$BA/ign-$n.txt" | tr -d ' ') | $(wc -l < "$TA/list-$n.txt" | tr -d ' ') | $(wc -l < "$TA/ign-$n.txt" | tr -d ' ') |"
done
echo ""
echo '```text'
for f in "$BA/ci-fast-last.txt" "$BA/ci-full-last.txt" "$TA/ci-fast-last.txt" "$TA/ci-full-last.txt"; do
    grep -E '^stage (test|test-unit) ' "$f" | sed "s|^|$(basename "$(dirname "$f")")/$(basename "$f"): |"
done
echo '```'
echo ""
echo "### 12.2 AC-9 build timings record"
echo ""
echo "| Row | BASE r1 | BASE r2 | BASE r3 | BASE r4 | BASE median | Tree r1 | Tree r2 | Tree r3 | Tree r4 | Tree median | Change % | Status |"
echo "|---|---|---|---|---|---|---|---|---|---|---|---|---|"
bad=""
while read -r line; do
    row="$(printf '%s\n' "$line" | awk '{ print $2 }')"; st="$(fld "$line" status)"
    [ "$st" = ok ] || bad="${bad:+$bad }$row"
    echo "| $row |$(build_rounds base "$row") $(fld "$line" base) |$(build_rounds tree "$row") $(fld "$line" tree) | $(fld "$line" change_pct) | $(nvtext "$st") |"
done < <(grep '^ac9: ' "$A/rows.txt")
echo ""
echo "loads: $(loads_summary "$A/progress.txt")"
echo ""
if [ -z "$bad" ]; then
    echo "Decision: AC-9 PASS (\"\`target/r2-ac9/rows.txt\` has 7 \`ac9:\` lines; every line is \`status=ok\`, or the coordinator's ruling for that row is recorded under the PERF.md table\")"
else
    echo "Decision: AC-9 RULING (rows not ok: $bad; the coordinator rulings are in 12.4 and under the PERF.md table)"
fi
echo ""
echo "### 12.3 AC-12 runtime record"
echo ""
echo "| Row | BASE r1 | BASE r2 | BASE r3 | BASE median | Tree r1 | Tree r2 | Tree r3 | Tree median | Limit | Status |"
echo "|---|---|---|---|---|---|---|---|---|---|---|"
bad=""
while read -r line; do
    row="$(printf '%s\n' "$line" | awk '{ print $2 }')"; st="$(fld "$line" status)"
    [ "$st" = ok ] || bad="${bad:+$bad }$row"
    echo "| $row | $(rt_round base "$row" 1) | $(rt_round base "$row" 2) | $(rt_round base "$row" 3) | $(fld "$line" base) | $(rt_round tree "$row" 1) | $(rt_round tree "$row" 2) | $(rt_round tree "$row" 3) | $(fld "$line" tree) | $(fld "$line" limit) | $(nvtext "$st") |"
done < <(grep -E '^rt: (I|M|latency-)' "$R/verdict.txt")
[ "$bnp" = 0 ] || bad="${bad:+$bad }bench-not-pass=$bnp"
echo ""
echo "bench-not-pass: $bnp"
echo ""
echo "loads: $(loads_summary "$R/progress.txt")"
echo ""
if [ -z "$bad" ]; then
    echo "Decision: AC-12 PASS (\"\`target/r2-rt/verdict.txt\` has 10 \`rt: <row>\` lines and the line \`rt: bench-not-pass=0\`; every row line is \`status=ok\`, or the coordinator's ruling for that row is recorded under the PERF.md runtime table\")"
else
    echo "Decision: AC-12 RULING (not ok: $bad; the coordinator rulings are in 12.4 and under the PERF.md runtime table)"
fi
echo ""
echo "### 12.4 Coordinator rulings"
echo ""
if [ -f "$RUL" ] && [ -s "$RUL" ]; then
    awk -F '\t' '{ printf "- Coordinator ruling %s on %s %s: %s\n", $3, $1, $2, $4 }' "$RUL"
else
    echo "None."
fi
echo ""
echo "### 12.5 Scratch paths for the owner (D-R2-44, D-R2-59)"
echo ""
echo '```bash'
printf 'rm -rf --'
{ sed -n '1,2p' target/r2-ac9-dirs.txt; grep -E '^I[HT]=' "$A/progress.txt" | cut -d= -f2-; } | while read -r p; do printf ' %s' "$p"; done
echo ""
echo '```'
exit 0
```

Synthetic dry run of this text (2026-12-03, stub copies and stub `sysctl` / `pgrep` / `cargo` /
`just` in a scratch git repository, both drivers of 5.1 and 5.2 and both commands of 5.1 item 3
and 5.2 item 4 run first): `bash -n` passes; usage exit 2; a non-`ok` row without a ruling
prints `r2-tables: STOP no ruling for build row T3 in target/r2-rulings.txt` and exits 3; with
rulings, `perf` and `record` exit 0 and print the forms above (verified on synthetic data only;
the real run is unverified until step 12).

---

## 6. Order of steps

Preconditions (any that fails: stop and report):

- **P-1** `git log -1 --format=%s` prints `docs: step 1 part D, measurements and docs`. That
  commit is **BASE**.
- **P-2** `git status --short` prints exactly ` M .gitignore`,
  `?? docs/specs/refactor-step1-progress.md` and `?? docs/specs/refactor-step2.md`.
- **P-3** `git worktree list | wc -l` prints `1`; `cargo nextest --version | head -1` prints
  `cargo-nextest 0.9.152`.
- **P-4** the anchors of 4.1, 4.4, 4.6, 4.7 and 4.8 are found as stated (the pre-check of 4.8
  included), and the first command of the 4.9 **Apply** block (the `awk ... > target/r2-tools.patch`
  line) followed by `git apply --check target/r2-tools.patch; echo "rc=$?"` prints `rc=0`.
- **P-5** `git config --get core.hooksPath; ls .git/hooks | grep -v '\.sample$'` prints nothing
  (any output: STOP). Verified 2026-12-03: no `core.hooksPath` is set and `.git/hooks` holds only
  `*.sample` files, so the commits of section 8 trigger no hook (D-R2-81).

Steps:

| # | Step | Done when |
|---|---|---|
| 1 | Live-app listing (14.1) into `target/r2-liveapp-before.txt` | file written |
| 2 | AC-0: write `target/r2-list.sh` (7.1), capture BASE (7.3 lines under `# AC-0`) | the six listings, the release binary, both `last.txt` copies exist; numbers equal 1.4 |
| 2a | Live-app listing `after-1` (14.1, AC-11) | `cmp` exits 0 |
| 3 | 4.1 manifest, 4.2 `git mv` + L1..L3, 4.3 `main.rs` | `cargo check -p inkterm-app --all-targets --locked --offline` exits 0 |
| 4 | 4.4 `arch_rules` E1..E9; 4.5 `lib_api.rs` and the `mod` line | AC-4 positive command passes with 21 tests |
| 5 | 4.6 recipes and scripts; 4.7 comment lines; 4.9 tool patch, then its stub dry run | the greps of AC-5; the outputs of the 4.9 **Apply** block, its `git diff --numstat` lines and the 18 dry-run lines (7.3 lines under `# Part A, step 5`, AC-13) |
| 6 | 4.8 docs | the post-check of 4.8 |
| 7 | `cargo fmt --all`, then `just fmt-check` | exit 0; the AC-10 path listing prints exactly the 23 lines of AC-10, where ` M .gitignore` and `?? docs/specs/refactor-step1-progress.md` are explicitly allowed and are never staged (D-R2-74) |
| 8 | AC-1, AC-2, AC-3, AC-4 (with N1, N2 of 4.4), AC-5, AC-6, AC-8: the 7.3 lines under `# Part A, step 8`, in their order; this is the only full `just ci fast` run of Part A (D-R2-60) | each prints its expected output |
| 8a | Live-app listing `after-2` | `cmp` exits 0 |
| 9 | AC-7 (`just ci full` plus the stage comparison; `just ci fast` is not run again, AC-7 reads the step 8 copy), AC-10, AC-11: the 7.3 lines under `# Part A, step 9` | as stated |
| 9a | Live-app listing `after-3` | `cmp` exits 0 |
| 10 | Hand-off of Part A (outputs of the verification block), independent review of the diff against this spec; after the review PASS, commit A (8.1) (D-R2-50) | commit exists, `git status --short` as P-2 without the spec line |
| 11 | 5.1 items 1 and 2: copies, `target/r2-ac9.sh` (rounds 1 2 3) | driver exit 0 (`EXIT=0` in `target/r2-ac9.out`) |
| 11a | Live-app listing `after-4` | `cmp` exits 0 |
| 11b | 5.1 items 3 and 4: rows; `target/r2-ac9.sh 4` only if a row is `NOT-VERIFIED`, then rows again | `rows.txt` exists; a stop of item 5 handled by a report |
| 11c | Only if round 4 ran: live-app listing `after-5` | `cmp` exits 0 |
| 11d | 5.2 items 1 and 3: label patch, `target/r2-rt.sh` (rounds 1 2) | driver exit 0 (`EXIT=0` in `target/r2-rt.out`) |
| 11e | Live-app listing `after-6` | `cmp` exits 0 |
| 11f | 5.2 items 4 and 5: verdict; `target/r2-rt.sh 3` only if a row is `NOT-VERIFIED`, then the verdict again | `verdict.txt` exists; a stop of item 6 handled by a report |
| 11g | Only if round 3 ran: live-app listing `after-7` | `cmp` exits 0 |
| 11h | 5.2 item 7: report the rm command for the owner | the command line is in the hand-off |
| 12 | 5.4 write `target/r2-tables.sh`; `target/r2-rulings.txt` if a row is not `ok`; 5.3 PERF.md; section 12 of this spec; AC-9, AC-10, AC-12 | as stated |
| 13 | Hand-off of Part B, independent review; after the review PASS, commit B (8.2) (D-R2-50) | commit exists |

Steps 3 to 6 are one working-tree change set; nothing is committed between them. A live-app
listing step is never skipped and never renumbered: `after-5` and `after-7` exist only when
their round ran, the other numbers stay as listed (D-R2-57).

---

## 7. Acceptance criteria

All cargo commands carry `--locked --offline`. "BASE" is the commit of P-1; its sha is in
`target/r2-base-artifacts/head.txt`.

### 7.1 The listing script `target/r2-list.sh` (D-R2-20)

Scratch, mode 755, never committed, exact text:

```bash
#!/usr/bin/env bash
# usage: target/r2-list.sh <outdir> <bin|lib>   (docs/specs/refactor-step2.md 7.1; scratch)
# Writes list-<name>.txt / ign-<name>.txt for the builds default, e2e and soak: one line
# "<package> <test>" per test of every test executable, sorted. <bin|lib>: the target that holds
# the app's unit tests in the soak build (bin at BASE, lib in the tree).
set -uo pipefail
cd "$(dirname "$0")/.." || exit 2
out="${1:-}"; sel="${2:-}"
case "$sel" in
    bin) soak_sel="--bin inkterm" ;;
    lib) soak_sel="--lib" ;;
    *) echo "usage: target/r2-list.sh <outdir> <bin|lib>"; exit 2 ;;
esac
[ -n "$out" ] || { echo "usage: target/r2-list.sh <outdir> <bin|lib>"; exit 2; }
if ls "$out"/list-*.txt "$out"/ign-*.txt >/dev/null 2>&1; then echo "r2-list: STOP listings exist in $out"; exit 3; fi
mkdir -p "$out"
rc=0
run() { # NAME CARGO-SELECTION...
    local name="$1"; shift
    local json
    json="$(cargo test "$@" --no-run --locked --offline --message-format=json 2>/dev/null)" || { echo "r2-list: build failed $name"; return 1; }
    : > "$out/list-$name.txt"; : > "$out/ign-$name.txt"
    printf '%s\n' "$json" | python3 -I -c '
import sys, json
for l in sys.stdin:
    try: m = json.loads(l)
    except Exception: continue
    if m.get("reason") == "compiler-artifact" and m.get("profile", {}).get("test") and m.get("executable"):
        pid = m["package_id"]
        base, _, frag = pid.partition("#")
        pkg = frag.split("@")[0] if frag and not frag[0].isdigit() else base.rstrip("/").split("/")[-1]
        print(m["executable"] + "\t" + pkg)
' | while IFS=$'\t' read -r exe pkg; do
        "$exe" --list --format terse 2>/dev/null | grep ': test$' | sed 's/: test$//' | sed "s|^|$pkg |" >> "$out/list-$name.txt"
        "$exe" --list --format terse --ignored 2>/dev/null | grep ': test$' | sed 's/: test$//' | sed "s|^|$pkg |" >> "$out/ign-$name.txt"
    done
    sort -o "$out/list-$name.txt" "$out/list-$name.txt"; sort -o "$out/ign-$name.txt" "$out/ign-$name.txt"
    echo "$name tests=$(wc -l < "$out/list-$name.txt" | tr -d ' ') ignored=$(wc -l < "$out/ign-$name.txt" | tr -d ' ')"
}
run default --workspace || rc=1
run e2e -p inkterm-app --features e2e-hooks || rc=1
# shellcheck disable=SC2086
run soak -p inkterm-app --features soak $soak_sel || rc=1
exit "$rc"
```

`--list` only enumerates tests; no test body runs and no app starts.

### 7.2 Criteria

- **AC-0 BASE capture (before the first edit; P-1..P-5 hold).** Into
  `target/r2-base-artifacts/` (the directory must not exist; if it does, stop):
  `head.txt` (`git rev-parse HEAD`); the six listings of `target/r2-list.sh
  target/r2-base-artifacts bin`, whose output is exactly `default tests=1803 ignored=50`,
  `e2e tests=760 ignored=55`, `soak tests=665 ignored=3`; `inkterm-release` (copy of
  `target/release/inkterm` after `cargo build --release --locked --offline -q -p inkterm-app --bin
  inkterm`); `ci-fast-last.txt` and `ci-full-last.txt` (copies of `target/ci/last.txt` after
  `just ci fast` and `just ci full`). Expected stage lines: `stage test-unit PASS t=<n>s
  passed=1121 failed=0 ignored=4 runner=nextest`, `stage test PASS t=<n>s passed=1758 failed=0
  ignored=50`. Any other number, or a `ci full` stage that is FAIL other than `bench-wanderer`:
  stop and report (BASE is not what this spec assumes).
- **AC-1 Targets and executables.**
  `cargo test --workspace --no-run 2>&1 | grep -c Executable` prints **18**;
  `cargo test --workspace --lib --no-run 2>&1 | grep -c Executable` prints **9**;
  `cargo test -p inkterm-app --features e2e-hooks --no-run 2>&1 | grep -c Executable` prints **2**;
  `cargo test -p inkterm-app --no-run 2>&1 | grep -c 'Executable unittests src/lib.rs (target/debug/deps/inkterm-'`
  prints **1** and `... | grep -c 'unittests src/main.rs'` prints **0**. The metadata command of
  the verification block prints exactly:
  ```
  bin inkterm src/main.rs test=False doctest=False
  lib inkterm src/lib.rs test=True doctest=False
  test it tests/it/main.rs test=True doctest=False
  ```
  Each of these cargo commands prints no `warning:` line (`grep -c '^warning' ` prints `0`).
- **AC-2 Same tests plus exactly eight.** `target/r2-list.sh target/r2-tree-artifacts lib` prints
  `default tests=1811 ignored=50`, `e2e tests=768 ignored=55`, `soak tests=672 ignored=3`. For
  `default` and `e2e`, `diff target/r2-base-artifacts/list-<n>.txt
  target/r2-tree-artifacts/list-<n>.txt | grep '^[<>]' | sort` prints exactly these 8 lines; for
  `soak` the first 7 of them; no `<` line anywhere:
  ```
  > inkterm-app arch_rules::layout_sensitivity::a_testing_inkterm_bin_is_r_t3
  > inkterm-app arch_rules::layout_sensitivity::the_app_lib_must_be_named_inkterm
  > inkterm-app arch_rules::main_sensitivity::a_missing_call_is_r_m1
  > inkterm-app arch_rules::main_sensitivity::a_mod_line_is_r_m1
  > inkterm-app arch_rules::main_sensitivity::an_extra_statement_is_r_m1
  > inkterm-app arch_rules::main_sensitivity::the_thin_main_has_no_violation
  > inkterm-app arch_rules::thin_main_holds
  > inkterm-app lib_api::the_lib_exports_run
  ```
  The three `ign-<n>.txt` pairs are identical (`cmp` exits 0).
  `cargo test --workspace -- --list 2>&1 | grep -c 'Doc-tests'` prints `0`.
- **AC-3 The move is exact.** The `diff` of 4.2 prints exactly the text shown there
  (`... | grep -c '^<'` prints `2`, `... | grep -c '^>'` prints `10`);
  `wc -l < crates/inkterm-app/src/lib.rs` prints `242`; `crates/inkterm-app/src/main.rs` equals
  the 7 lines of 4.3 byte for byte (`wc -l` prints `7`, `wc -c` prints `243`);
  `grep -cE '^(pub |pub\(crate\) )?mod ' crates/inkterm-app/src/lib.rs` prints `51` and
  `grep -cE '^pub ' crates/inkterm-app/src/lib.rs` prints `1` (the line `pub fn run() -> ExitCode {`).
- **AC-4 Guards.** `cargo test -p inkterm-app --lib arch_rules::` prints `running 21 tests` and
  `test result: ok. 21 passed; 0 failed; 0 ignored`. N1 and N2 of 4.4 fail with the stated lines
  and are restored (`cmp` exits 0 twice). `cargo test -p inkterm-app --test it lib_api::` prints
  `test result: ok. 1 passed; 0 failed; 0 ignored`.
- **AC-5 Selections.** `grep -c -- '--bin inkterm' justfile scripts/test-run.sh` prints
  `justfile:0` and `scripts/test-run.sh:0`; `grep -cE -- '--workspace --lib( |$)' scripts/test-run.sh`
  prints `2` (the `nextest run` and `ignored_count` lines; D-R2-53) and
  `grep -c -- '--offline --lib --no-fail-fast' scripts/test-run.sh` prints `1`.
  `cargo test -p inkterm-app --lib -- --list --format terse --ignored mech_key_path_reaches_the_real_device | grep -c ': test$'`
  prints `1` (the `e2e-sound` selection);
  `cargo test -p inkterm-app --features soak --lib -- --list --format terse soak:: | grep -c ': test$'`
  prints `5` (the soak line of `just test`).
  `grep -c '^APP=crates/inkterm-app/src/lib.rs$' tests/tools/timings.sh` prints `1`.
- **AC-6 Unit runner.** `cargo nextest list --workspace --lib --run-ignored all --message-format
  oneline | grep -c .` prints `1132`; with `--run-ignored only`: `4`; the first listing contains
  no `bin/inkterm` (`grep -c 'bin/inkterm'` prints `0`). The one `just ci fast` run of step 8
  (copied to `target/r2-tree-artifacts/ci-fast-last.txt`, D-R2-60) gives
  `stage test-unit PASS t=<n>s passed=1128 failed=0 ignored=4 runner=nextest`. With the forced
  fallback of step 1 D-R1-56 (`mkdir -p target/no-nextest && for t in cargo rustc rustdoc
  cargo-clippy clippy-driver rustfmt cargo-fmt just cargo-deny node; do ln -sf
  "/opt/homebrew/bin/$t" "target/no-nextest/$t"; done`),
  `CI_PATH="$PWD/target/no-nextest:/usr/bin:/bin:/usr/sbin" just ci fast test-unit` gives
  `stage test-unit PASS t=<n>s passed=1128 failed=0 ignored=4 runner=cargo-test` (this
  stage-limited fallback run is AC-6's own check, not a second gate run; its `last.txt` is copied
  to `target/r2-tree-artifacts/ci-fallback-last.txt`).
- **AC-7 CI gates (D-R2-60).** `just ci fast` is **not** run again for AC-7: AC-7 reads
  `target/r2-tree-artifacts/ci-fast-last.txt`, the copy of the step 8 run, and every `stage`
  line in it is `PASS` (3 stages). `just ci full` runs once, in step 9, and is copied to
  `target/r2-tree-artifacts/ci-full-last.txt`; every stage has the status it has in
  `target/r2-base-artifacts/ci-full-last.txt`: the command
  `diff <(awk '$1 == "stage" { print $2, $3 }' target/r2-base-artifacts/ci-full-last.txt) <(awk '$1 == "stage" { print $2, $3 }' target/r2-tree-artifacts/ci-full-last.txt)`
  prints nothing, or only lines whose stage name is `bench-wanderer` (`< bench-wanderer ...` /
  `> bench-wanderer ...`, plus their `<n>c<n>` hunk line); `bench-wanderer` is red by design, step
  0 DoD. Expected keys: `test` passed=1766 failed=0
  ignored=50; `wanderer-hook-guard` passed=12 failed=0 ignored=0; `e2e-sound` passed=1 failed=0
  ignored=0; `clippy` errors=0; `fmt-check` and `ci-selftest` PASS. If any other stage's status
  differs from BASE's, the developer **stops** and reports the stage line and its `fail` lines; no
  fix, no re-run to get a pass.
- **AC-8 Release behaviour unchanged.** After `cargo build --release -q -p inkterm-app --bin
  inkterm`: the `INKTERM_` strings diff against `target/r2-base-artifacts/inkterm-release` is
  empty (command in the block); `strings -a target/release/inkterm | grep -c inkterm_app` prints
  `0` (the library did not take the default name); `cargo test --release -p inkterm-app --test it
  hook_guard::` and `cargo test -p inkterm-app --features e2e-hooks --test it hook_guard::` pass
  (12 tests each). `git diff BASE --stat -- Cargo.toml Cargo.lock` is empty.
- **AC-9 Build timings (Part B).** `target/r2-ac9/rows.txt` has 7 `ac9:` lines; every line is
  `status=ok`, or the coordinator's ruling for that row is recorded under the PERF.md table
  (5.1 item 5, 5.3).
- **AC-10 Hygiene (D-R2-68).** Before commit A (before its `git add`), the path listing
  `git status --short --untracked-files=all | sed -E 's/^.. //; s/.* -> //' | LC_ALL=C sort -u`
  prints exactly these 23 lines (the 21 paths of the Part A row of section 0 plus `.gitignore` and
  the progress note; the status letters are not compared):
  ```
  .gitignore
  ARCHITECTURE.md
  CONTRIBUTING.md
  crates/inkterm-app/Cargo.toml
  crates/inkterm-app/src/arch_rules.rs
  crates/inkterm-app/src/audit_b_tests.rs
  crates/inkterm-app/src/layout/space.rs
  crates/inkterm-app/src/lib.rs
  crates/inkterm-app/src/main.rs
  crates/inkterm-app/tests/it/lib_api.rs
  crates/inkterm-app/tests/it/main.rs
  docs/MAP.md
  docs/TESTING.md
  docs/specs/ci.md
  docs/specs/refactor-step1-progress.md
  docs/specs/refactor-step2.md
  justfile
  scripts/ci/selftest.sh
  scripts/test-run.sh
  tests/tools/baseline.sh
  tests/tools/bench.sh
  tests/tools/latency-summary.py
  tests/tools/timings.sh
  ```
  Before commit B, `git status --short` prints exactly ` M .gitignore`, ` M docs/PERF.md`,
  ` M docs/specs/refactor-step2.md`, `?? docs/specs/refactor-step1-progress.md` (in git's
  order). `find crates -name '*.snap.new'` prints
  nothing; `git worktree list | wc -l` prints `1`.
  The crates check runs **once, after commit A, in step 10** (D-R2-75):
  `git diff "$BASE" HEAD --name-only -- crates` (with `BASE="$(cat target/r2-base-artifacts/head.txt)"`)
  prints exactly these 8 lines:
  ```
  crates/inkterm-app/Cargo.toml
  crates/inkterm-app/src/arch_rules.rs
  crates/inkterm-app/src/audit_b_tests.rs
  crates/inkterm-app/src/layout/space.rs
  crates/inkterm-app/src/lib.rs
  crates/inkterm-app/src/main.rs
  crates/inkterm-app/tests/it/lib_api.rs
  crates/inkterm-app/tests/it/main.rs
  ```
- **AC-11 Live app untouched (D-R2-57, D-R2-66).** A **run session** is each driver run
  (`target/r2-ac9.sh` rounds 1 2 3, its round 4, `target/r2-rt.sh` rounds 1 2, its round 3) and
  each gate block (the 7.3 lines under `# AC-0`, under `# Part A, step 8` and under
  `# Part A, step 9`). After each run session the listing of 14.1 is written to
  `target/r2-liveapp-after-<n>.txt`, numbered in the order of section 6: `after-1` (step 2a, after
  AC-0), `after-2` (8a), `after-3` (9a), `after-4` (11a, timing rounds 1 to 3), `after-5` (11c,
  timing round 4, only if it ran), `after-6` (11e, runtime rounds 1 and 2), `after-7` (11g,
  runtime round 3, only if it ran). Each is identical to `target/r2-liveapp-before.txt`:
  `cmp target/r2-liveapp-before.txt target/r2-liveapp-after-<n>.txt` exits 0. The listing names
  the live app's directory explicitly, `$(getconf DARWIN_USER_TEMP_DIR)inkterm-$(id -u)/`, never
  `$TMPDIR`.
- **AC-12 Runtime (Part B).** `target/r2-rt/verdict.txt` has 10 `rt: <row>` lines and the line
  `rt: bench-not-pass=0`; every row line is `status=ok`, or the coordinator's ruling for that row
  is recorded under the PERF.md runtime table (5.2 item 6, 5.3).
- **AC-13 Tools under D-R0-26a (D-R2-84, D-R2-85, D-R2-86).** In step 5, the 4.9 **Apply** block
  prints `rc=0` and the five `x ...` lines; `git diff --numstat -- scripts/ci/selftest.sh tests/tools`
  prints the five lines of 4.9; `target/r2-tools-dry.sh` prints exactly the 18 lines of 4.9 and
  `ls -d /tmp/r2-tooldry.* 2>/dev/null | wc -l` prints `0`. In step 10, after commit A,
  `git diff --numstat "$BASE" HEAD -- scripts/ci/selftest.sh tests/tools` prints the same five lines. In 5.1 item 1 the
  copy commands print their expected output.

### 7.3 Verification block (copy into the hand-off with outputs)

```bash
# AC-0, before the first edit
mkdir target/r2-base-artifacts && git rev-parse HEAD > target/r2-base-artifacts/head.txt
target/r2-list.sh target/r2-base-artifacts bin      # 1803/50, 760/55, 665/3
cargo build --release --locked --offline -q -p inkterm-app --bin inkterm && cp target/release/inkterm target/r2-base-artifacts/inkterm-release
just ci fast; cp target/ci/last.txt target/r2-base-artifacts/ci-fast-last.txt
just ci full; cp target/ci/last.txt target/r2-base-artifacts/ci-full-last.txt
# then step 2a: live-app listing after-1 (14.1)
# Part A, step 5 (4.9, AC-13), after the 4.6 / 4.7 edits and the 4.9 Apply block
git diff --numstat -- scripts/ci/selftest.sh tests/tools                     # the five lines of 4.9
target/r2-tools-dry.sh; ls -d /tmp/r2-tooldry.* 2>/dev/null | wc -l            # the 18 lines of 4.9, then 0
# Part A, step 8 (one gate block; the N1 / N2 commands of 4.4 run between the arch_rules and lib_api lines)
BASE="$(cat target/r2-base-artifacts/head.txt)"
cargo test --workspace --no-run --locked --offline 2>&1 | grep -c Executable                              # 18
cargo test --workspace --lib --no-run --locked --offline 2>&1 | grep -c Executable                        # 9
cargo test -p inkterm-app --features e2e-hooks --no-run --locked --offline 2>&1 | grep -c Executable      # 2
cargo test -p inkterm-app --no-run --locked --offline 2>&1 | grep -c 'Executable unittests src/lib.rs (target/debug/deps/inkterm-'   # 1
cargo test -p inkterm-app --no-run --locked --offline 2>&1 | grep -c 'unittests src/main.rs'               # 0
for sel in "--workspace" "--workspace --lib" "-p inkterm-app --features e2e-hooks" "-p inkterm-app"; do cargo test $sel --no-run --locked --offline 2>&1 | grep -c '^warning'; done   # 0 0 0 0 (AC-1, D-R2-43)
cargo metadata --format-version 1 --offline --locked --no-deps | python3 -I -c '
import json, sys
for p in json.load(sys.stdin)["packages"]:
    if p["name"] == "inkterm-app":
        for t in sorted(p["targets"], key=lambda t: t["kind"][0]):
            print(t["kind"][0], t["name"], t["src_path"].split("/crates/inkterm-app/")[-1], "test=%s" % t["test"], "doctest=%s" % t["doctest"])'
target/r2-list.sh target/r2-tree-artifacts lib      # 1811/50, 768/55, 672/3
for n in default e2e soak; do diff target/r2-base-artifacts/list-$n.txt target/r2-tree-artifacts/list-$n.txt | grep '^[<>]' | sort; cmp target/r2-base-artifacts/ign-$n.txt target/r2-tree-artifacts/ign-$n.txt && echo "ign-$n same"; done
cargo test --workspace --locked --offline -- --list 2>&1 | grep -c 'Doc-tests'                              # 0
diff <(git show "$BASE":crates/inkterm-app/src/main.rs) crates/inkterm-app/src/lib.rs                      # the text of 4.2
diff <(git show "$BASE":crates/inkterm-app/src/main.rs) crates/inkterm-app/src/lib.rs | grep -c '^<'; diff <(git show "$BASE":crates/inkterm-app/src/main.rs) crates/inkterm-app/src/lib.rs | grep -c '^>'   # 2, 10
wc -l < crates/inkterm-app/src/lib.rs; wc -l < crates/inkterm-app/src/main.rs; wc -c < crates/inkterm-app/src/main.rs   # 242, 7, 243
grep -cE '^(pub |pub\(crate\) )?mod ' crates/inkterm-app/src/lib.rs; grep -cE '^pub ' crates/inkterm-app/src/lib.rs   # 51, 1
cargo test --locked --offline -p inkterm-app --lib arch_rules::                                             # 21 passed
cargo test --locked --offline -p inkterm-app --test it lib_api::                                            # 1 passed
grep -c -- '--bin inkterm' justfile scripts/test-run.sh ARCHITECTURE.md CONTRIBUTING.md docs/MAP.md docs/TESTING.md docs/specs/ci.md   # all 0
grep -cE -- '--workspace --lib( |$)' scripts/test-run.sh; grep -c -- '--offline --lib --no-fail-fast' scripts/test-run.sh; grep -c '^APP=crates/inkterm-app/src/lib.rs$' tests/tools/timings.sh   # 2, 1, 1
cargo test --locked --offline -p inkterm-app --lib -- --list --format terse --ignored mech_key_path_reaches_the_real_device | grep -c ': test$'   # 1
cargo test --locked --offline -p inkterm-app --features soak --lib -- --list --format terse soak:: | grep -c ': test$'                            # 5
cargo nextest list --workspace --lib --locked --offline --run-ignored all --message-format oneline | grep -c .                                      # 1132
cargo nextest list --workspace --lib --locked --offline --run-ignored all --message-format oneline | grep -c 'bin/inkterm'                          # 0
cargo nextest list --workspace --lib --locked --offline --run-ignored only --message-format oneline | grep -c .                                     # 4
cargo build --release --locked --offline -q -p inkterm-app --bin inkterm
diff <(strings target/r2-base-artifacts/inkterm-release | grep -o 'INKTERM_[A-Z0-9_]*' | sort -u) \
     <(strings target/release/inkterm | grep -o 'INKTERM_[A-Z0-9_]*' | sort -u) && echo AC-8-ok
strings -a target/release/inkterm | grep -c inkterm_app                                                     # 0
cargo test --release --locked --offline -p inkterm-app --test it hook_guard::                               # 12 passed
cargo test --locked --offline -p inkterm-app --features e2e-hooks --test it hook_guard::                    # 12 passed
git diff "$BASE" --stat -- Cargo.toml Cargo.lock                                                            # empty
just ci fast; cp target/ci/last.txt target/r2-tree-artifacts/ci-fast-last.txt; grep '^stage ' target/r2-tree-artifacts/ci-fast-last.txt   # 3 stages PASS, test-unit passed=1128
mkdir -p target/no-nextest && for t in cargo rustc rustdoc cargo-clippy clippy-driver rustfmt cargo-fmt just cargo-deny node; do ln -sf "/opt/homebrew/bin/$t" "target/no-nextest/$t"; done
CI_PATH="$PWD/target/no-nextest:/usr/bin:/bin:/usr/sbin" just ci fast test-unit; cp target/ci/last.txt target/r2-tree-artifacts/ci-fallback-last.txt; grep '^stage test-unit ' target/r2-tree-artifacts/ci-fallback-last.txt   # runner=cargo-test
# then step 8a: live-app listing after-2 (14.1)
# Part A, step 9 (one gate block; just ci fast is not run again, D-R2-60)
just ci full; cp target/ci/last.txt target/r2-tree-artifacts/ci-full-last.txt; cat target/r2-tree-artifacts/ci-full-last.txt
diff <(awk '$1 == "stage" { print $2, $3 }' target/r2-base-artifacts/ci-full-last.txt) <(awk '$1 == "stage" { print $2, $3 }' target/r2-tree-artifacts/ci-full-last.txt)   # nothing, or bench-wanderer only
git status --short --untracked-files=all | sed -E 's/^.. //; s/.* -> //' | LC_ALL=C sort -u; find crates -name '*.snap.new'; git worktree list | wc -l   # AC-10: the 23 paths, nothing, 1
# then step 9a: live-app listing after-3 (14.1)
# Part A, step 10, after commit A (D-R2-75, D-R2-82)
BASE="$(cat target/r2-base-artifacts/head.txt)"; git diff "$BASE" HEAD --name-only -- crates                                                                 # the 8 paths of AC-10
git diff --numstat "$BASE" HEAD -- scripts/ci/selftest.sh tests/tools                                                                                         # AC-13: the five lines of 4.9
# Part B: 5.1 items 1-4 (after-4, after-5), 5.2 items 1 and 3-5 (after-6, after-7), then
cat target/r2-ac9/rows.txt target/r2-rt/verdict.txt
target/r2-tables.sh perf > target/r2-perf.md && target/r2-tables.sh record > target/r2-record.md; echo "rc=$?"   # rc=0 (5.3, 12)
cat target/r2-perf.md >> docs/PERF.md                                                                        # only after rc=0 (5.3, D-R2-80)
```

The bare `cargo test` commands of this block and of N1 / N2 (4.4) are the only ones allowed
outside `just ci` (14.1): they list tests, read files or run `arch_rules`, `lib_api` and
`hook_guard`, none of which starts the app.

---

## 8. Commits (D-R2-34, D-R2-35)

Two commits, local only: no push, no trailer of any kind, no `.gitignore`, never
`docs/specs/refactor-step1-progress.md`. Each lands after its acceptance criteria are met and the
independent review of its diff against this spec says PASS. The owner has already approved both
commits on those terms ("local commits after review PASS, no push, no trailer"; D-R2-50); there
is no other approval gate.

### 8.1 Commit A

Files, exactly (21 paths): `crates/inkterm-app/Cargo.toml`, `crates/inkterm-app/src/lib.rs`,
`crates/inkterm-app/src/main.rs`, `crates/inkterm-app/src/arch_rules.rs`,
`crates/inkterm-app/src/audit_b_tests.rs`, `crates/inkterm-app/src/layout/space.rs`,
`crates/inkterm-app/tests/it/lib_api.rs`, `crates/inkterm-app/tests/it/main.rs`, `justfile`,
`scripts/ci/selftest.sh`, `scripts/test-run.sh`, `tests/tools/baseline.sh`, `tests/tools/bench.sh`, `tests/tools/latency-summary.py`, `tests/tools/timings.sh`, `ARCHITECTURE.md`, `docs/MAP.md`,
`docs/TESTING.md`, `CONTRIBUTING.md`, `docs/specs/ci.md`, `docs/specs/refactor-step2.md`.
Never staged in either commit: `.gitignore`, anything under `target/`,
`docs/specs/refactor-step1-progress.md` (D-R2-62). No `git add -A`, `git add .` or `git commit -a`.

Exact commands, after the review PASS (D-R2-62):

```bash
git add -- crates/inkterm-app/Cargo.toml crates/inkterm-app/src/lib.rs crates/inkterm-app/src/main.rs crates/inkterm-app/src/arch_rules.rs crates/inkterm-app/src/audit_b_tests.rs crates/inkterm-app/src/layout/space.rs crates/inkterm-app/tests/it/lib_api.rs crates/inkterm-app/tests/it/main.rs justfile scripts/ci/selftest.sh scripts/test-run.sh tests/tools/baseline.sh tests/tools/bench.sh tests/tools/latency-summary.py tests/tools/timings.sh ARCHITECTURE.md docs/MAP.md docs/TESTING.md CONTRIBUTING.md docs/specs/ci.md docs/specs/refactor-step2.md
git diff --cached --name-only | LC_ALL=C sort
```

The second command prints exactly these 21 lines; any other output: stop and report, nothing is
committed:

```
ARCHITECTURE.md
CONTRIBUTING.md
crates/inkterm-app/Cargo.toml
crates/inkterm-app/src/arch_rules.rs
crates/inkterm-app/src/audit_b_tests.rs
crates/inkterm-app/src/layout/space.rs
crates/inkterm-app/src/lib.rs
crates/inkterm-app/src/main.rs
crates/inkterm-app/tests/it/lib_api.rs
crates/inkterm-app/tests/it/main.rs
docs/MAP.md
docs/TESTING.md
docs/specs/ci.md
docs/specs/refactor-step2.md
justfile
scripts/ci/selftest.sh
scripts/test-run.sh
tests/tools/baseline.sh
tests/tools/bench.sh
tests/tools/latency-summary.py
tests/tools/timings.sh
```

Then, exactly (subject, blank line, body; no trailer):

```bash
git commit -F - <<'EOF'
refactor: step 2 part A, inkterm-app lib.rs and thin main.rs

Move the crate root of inkterm-app from the binary into a library target
named inkterm (src/lib.rs, entry point run()); src/main.rs only calls
inkterm::run(). The module list, its attributes and the start-up
sequence are unchanged, every module stays private, and the library
keeps the name inkterm so module paths and log targets stay inkterm::.

The app's unit tests build as the library's test target and the binary
is test = false. just test, just test-unit and e2e-sound select --lib
instead of --bin inkterm; timings.sh touches lib.rs for its hot rows.

arch_rules gains R-M1 (thin main) and R-M2 (lib and bin targets of the
app); R-T3 no longer exempts the inkterm binary. tests/it gains lib_api:
the library is reachable from the integration tests. Living docs updated.

The measurement tools follow load rule D-R0-26a: timings.sh and bench.sh
no longer wait for the load (the 300 s wait before T2 is gone), and
baseline.sh keeps every value and prints the median load1 on its rows.
latency-summary.py no longer judges the load; the ci selftest check of
that rule now expects status=ok.

Spec: docs/specs/refactor-step2.md (decisions D-R2-1..D-R2-86). Tests:
the BASE listing plus 8 new tests; the release binary carries the same
INKTERM_ strings.
EOF
git log -1 --format=%s    # refactor: step 2 part A, inkterm-app lib.rs and thin main.rs
git status --short        # the three lines of P-2 without ?? docs/specs/refactor-step2.md
```

### 8.2 Commit B

Files, exactly: `docs/PERF.md`, `docs/specs/refactor-step2.md`. Exact commands, after the review
PASS:

```bash
git add -- docs/PERF.md docs/specs/refactor-step2.md
git diff --cached --name-only | LC_ALL=C sort
```

The second command prints exactly `docs/PERF.md` and `docs/specs/refactor-step2.md` (two lines);
any other output: stop and report. Then, exactly:

```bash
git commit -F - <<'EOF'
docs: step 2 part B, measurements

Build timings (T1-T7) of the tree against BASE, same session, 3 alternating rounds under D-R0-26a, in docs/PERF.md; T3-T5 accepted by coordinator ruling.
Runtime rows (idle CPU, memory, key latency) are NOT VERIFIED: baseline.sh hung in BASE and no BASE bench stage passed; informational all-run medians recorded.
Spec: docs/specs/refactor-step2.md D-R2-21..31, D-R2-47, D-R2-54..56, D-R2-59, D-R2-61, D-R2-64, D-R2-65, D-R2-67, D-R2-83..92, section 12.
EOF
git log -1 --format=%s    # docs: step 2 part B, measurements
git status --short        # exactly " M .gitignore" and "?? docs/specs/refactor-step1-progress.md"
```

---

## 9. Decisions

| # | Decision | Reason |
|---|---|---|
| D-R2-1 | `src/lib.rs` is made by `git mv src/main.rs src/lib.rs` plus the edits L1..L3; a new `src/main.rs` is written. No claim is made about how git displays the pair (rename detection is not an acceptance item) | The module list and the start-up code keep their blame through `git blame -C`; the content check is the exact `diff` of AC-3 |
| D-R2-2 | `[lib]` table with `name`, `path`, `doctest = false`; `[[bin]]` keeps its name and path and gains `test = false` | R-T2 (no doctests) covers the new library; the binary has no test left, and a test target with 0 tests links an empty executable (step 1 D-R1-7) |
| D-R2-3 | The library target is named **`inkterm`**, not the default `inkterm_app` | The bin's crate name is `inkterm` today; keeping it keeps every module path, so `tracing` targets in the log, libtest subjects (`inkterm::...`) and the ci examples stay as they are. With `inkterm_app` the log lines of the shipped app would change, which the step's "no runtime change" rule forbids |
| D-R2-4 | Every module stays private; the library's public API is exactly `pub fn run() -> ExitCode` | Private modules keep `dead_code` analysis and the pedantic lints for exported items exactly as in the bin crate; `pub mod` would export hundreds of items (`must_use_candidate`, `missing_errors_doc`, `missing_panics_doc` under `-D warnings`) and hide dead code. A later step opens what its tests need (confirmed by the coordinator, D-R2-45) |
| D-R2-5 | `run` carries `#[must_use = "the exit code must be returned from \`main\`"]` and keeps the `too_many_lines` allow; any further clippy finding is a gap, not a developer `#[allow]` | Closes `must_use_candidate` without depending on whether `ExitCode` is itself `#[must_use]` |
| D-R2-6 | No `doc = false`, no `autobins`, no `[[test]]` table, no other manifest key | `cargo doc` is not part of any gate; smallest manifest change |
| D-R2-7 | `tests/it` reaches the library through Cargo's automatic link (`inkterm::...`); one test, `lib_api::the_lib_exports_run`, names `inkterm::run` and never calls it | Makes the step's stated gain ("tests can call app code") checkable; calling `run` would start the app inside the test process |
| D-R2-8 | `src/main.rs` is exactly the 7 lines of 4.3; `fn main() -> std::process::ExitCode` with the full path and no `use` | Three code lines that R-M1 can compare literally |
| D-R2-9 | The app's unit tests are selected with `--lib`: `scripts/test-run.sh` uses `--workspace --lib`, the soak line of `just test` and `e2e-sound` use `-p inkterm-app --lib` | Every crate has a library now and no binary is a test target, so `--bin inkterm` would select nothing |
| D-R2-10 | `tests/tools/timings.sh` touches `crates/inkterm-app/src/lib.rs` for T3, T4, T7; in the measurement each copy keeps its own script (amended by D-R2-84: BASE's script is the tree's with the `APP` line and its two comment lines reverted, 5.1 item 1) | The rows mean "the app's code changed"; touching the 7-line `main.rs` would rebuild only the thin binary and make the rows meaningless |
| D-R2-11 | Two comment lines in `src/` are corrected (`audit_b_tests.rs:4`, `layout/space.rs:2353`) | They would name a selection that matches nothing and a file that no longer gates the modules |
| D-R2-12 | Living docs are updated in commit A (ARCHITECTURE, MAP, TESTING, CONTRIBUTING, ci.md); records keep `main.rs` and `--bin inkterm`, with one pointer line in MAP.md | As step 1 D-R1-19; each commit leaves the docs true |
| D-R2-13 | The ci fixtures and `last.golden` are not touched, including the captured `inkterm-app::bin/inkterm` lines of `fixture-nx-silent.sh` and the `Running unittests src/main.rs` lines of two fixtures | They are frozen inputs of the parser tests; the parser does not depend on the target kind (1.2) |
| D-R2-14 | The dependency rules R-1..R-12 and R-F1..R-F3 and their 9 tests are unchanged | Step 2 adds no crate and no cross-crate edge |
| D-R2-15 | R-M1: `main.rs` minus blank and `//` lines equals the three lines of `THIN_MAIN`, compared after `trim` | An exact-content guard cannot be argued with; a real need for more code in `main.rs` is a spec change |
| D-R2-16 | R-M2: the app has the lib `inkterm` at `src/lib.rs` and the bin `inkterm` at `src/main.rs`; checked inside `layout_violations` from `cargo metadata --no-deps` | Guards D-R2-3: renaming the library would silently change the log targets |
| D-R2-17 | R-T3 loses the `inkterm` exemption; `clean_layout_has_no_violation` changes one line (E7) and `test_layout_holds` changes its assertion message (E6). These two are the only existing test lines that change in step 2 (corrected by D-R2-63) | The exemption existed because the bin held the unit tests; the message names both specs that define the layout |
| D-R2-18 | Seven new unit tests and one new integration test, named in 4.4 and 4.5; no other test is added | Each new rule has a real-input test and synthetic sensitivity tests (D-R0-22, D-R1-8) |
| D-R2-19 | Manual negatives N1 (R-M1) and N2 (R-T3) with backup, `cmp` and restore; R-M2 has only its synthetic test | A manual R-M2 negative would rename the crate and force a full rebuild for no extra evidence |
| D-R2-20 | AC-2 compares `<package> <test>` listings made by `target/r2-list.sh` (text in 7.1) for the builds default, e2e-hooks and soak | The package-based line is the same whether a test sits in the bin or the lib, so "same tests" is a plain `diff` |
| D-R2-21 | Timings: BASE and the tree are both `git archive` copies outside the repository; no `git worktree` | As step 1 D-R1-25; the tree is measured at commit A, so no untracked file is in the copy |
| D-R2-22 | Timings driver `target/r2-ac9.sh` with the text of 5.1; rounds 1 and 3 `base tree`, 2 and 4 `tree base` | Same behaviour as step 1's reviewed driver (D-R1-119); alternation cancels drift |
| D-R2-23 | Wait rule before every run: up to 20 samples 30 s apart, go at `load1 < cores / 2` with no `cargo` / `rustc`; exhausted wait = exit 3 and a report (amended by D-R2-83: the load condition is removed) | D-R0-26 with the coordinator addition; as step 1 D-R1-59 step 5 |
| D-R2-24 | A round counts only with `status=ok` (amended by D-R2-83: also `status=not-verified`; reverted by D-R2-86: only `status=ok`); median by the `timings.sh` formula; fewer than 2 valid rounds = `NOT-VERIFIED`; one round 4 at most | As step 1 D-R1-63, D-R1-100 |
| D-R2-25 | Timing judgement: `ok` up to +10.0 %; above it `REGRESSION` (T1, T2) or `REVIEW` (T3..T7); every non-`ok` row stops the developer and goes to the coordinator, whose ruling is recorded verbatim in PERF.md | The developer never judges a number; the hot rows are expected to move for a structural reason (confirmed by the coordinator, D-R2-46) |
| D-R2-26 | The PERF.md table also shows the step 0 baseline seconds per row (informational) | The orchestrating plan compares every step with step 0 |
| D-R2-27 | Runtime driver `target/r2-rt.sh` with the text of 5.2: per round and side the `bench` stage through `just ci full bench` and then `tests/tools/baseline.sh`, run inside the two `git archive` copies of 5.1, each after the wait rule; release binaries of both copies built before round 1. **The driver runs with the developer's real `HOME` / `TMPDIR`: a deliberate exception to step 1 D-R1-108 item 2 (D-R2-64)** | Both tools already isolate every app run and apply D-R0-26 per run; no new measuring code; the copies and the wait rule are those of step 1 D-R1-107, D-R1-108, D-R1-119. Why the exception is safe: D-R1-108 item 2 isolates the environment because the step 1 driver ran `timings.sh`, whose cargo and test processes would otherwise see the real `HOME` / `TMPDIR`. `r2-rt.sh` starts no app itself: `scripts/ci/run.sh` runs every stage under `env -i` with its own `HOME` / `TMPDIR` (`scripts/ci/run.sh:443-462`, verified by reading) and `baseline.sh` starts every app with `env -i` and its own `HOME` / `TMPDIR` (`tests/tools/baseline.sh:71`, verified by reading). What runs with the real environment is only `cargo build` (no app start) and the two tools' own shells; no measured app can reach the owner's instance through the real `TMPDIR` |
| D-R2-28 | Runtime pass limits are relative to the BASE median of the same session: idle CPU `t <= max(B x 1.10, B + 0.50)`, memory `t <= B x 1.05`, latency p50 / p99 `t <= B x 1.15`, p99.9 `t <= B x 1.25` | Coordinator ruling D-R2-47: the margins derived in draft 1 become the limits against BASE; the floor is 0.50 percentage points (D-R2-51) because the step 0 I4 runs spread from 0.30 to 1.27 % |
| D-R2-29 | Runtime rounds: 1 (`base tree`) and 2 (`tree base`); a row's value per side is the median of its valid rounds; one round 3 only when a row is `NOT-VERIFIED`; `REGRESSION`, a row still `NOT-VERIFIED`, or a bench stage that is not PASS stops the developer and goes to the coordinator | Alternation cancels drift; no re-running to get a pass (step 1 CP7); the developer never judges a number |
| D-R2-30 | The step 0 baseline is shown in PERF.md per row for information and is not a gate (replaces draft 1's "tree only against step 0") | Coordinator ruling D-R2-47; a same-session pair removes machine and day drift from the comparison |
| D-R2-31 | PERF.md gets one appended section in the form of 5.3; nothing above it is edited | As step 0 D-R0-5 and step 1 D-R1-88 |
| D-R2-32 | BASE is the step 1 Part D commit, identified by its subject (P-1) and recorded in `head.txt` | The spec was written before that commit existed; the subject is fixed by step 1 D-R1-94 |
| D-R2-33 | Order: AC-0, Part A (one change set), commit A, Part B, commit B | BASE evidence before the first edit; measurements on a committed tree |
| D-R2-34 | Two commits with the subjects, bodies and file lists of section 8; local only, no trailer; each is made after its review PASS (D-R2-50) | Owner rule; small commits per step |
| D-R2-35 | This spec is committed with commit A; section 12 and any amendment ride with commit B | As step 1 D-R1-49 |
| D-R2-36 | Code bodies in this spec are normative in content; where `cargo fmt` lays a body out differently, the rustfmt output is used without a ruling | As step 1 D-R1-127 |
| D-R2-37 | `cargo fmt --all` is run once after the edits (step 7); if it changes any line of `lib.rs` other than those of L1..L3, that is a gap | `main.rs` passed `fmt-check` as it was; a wider reformat would break AC-3 |
| D-R2-38 | No `git worktree`; no stash; scratch files only under `target/`, copies only in fresh `mktemp -d /tmp/r2-*` directories, removed only by the owner with the exact command of 5.2 item 7 (D-R2-59) | As step 1 D-R1-25, D-R1-50 |
| D-R2-39 | Bare `cargo test` runs are limited to the commands of 7.3 and N1 / N2 of 4.4; every run that executes app tests goes through `just ci` | A test binary started with the real `TMPDIR` could reach the owner's running instance through the single-instance socket (14.1) |
| D-R2-40 | `docs/specs/target-architecture.md`, `docs/STACK.md` and `.github/workflows/*` are not edited | No status column, no tool change, hosted CI calls the same recipes |
| D-R2-41 | The lib's crate-level header says why the library is named `inkterm` | The next reader would otherwise "fix" the name |
| D-R2-42 | Expected numbers after Part A: listed 1811 / 768 / 672 (ignored 50 / 55 / 3), unit selection 1132 (4 ignored), `test` passed=1766, `test-unit` passed=1128 | BASE figures of 1.4 plus 7 unit tests and 1 integration test |
| D-R2-43 | A cargo `warning:` line in the AC-1 commands is a gap (stop and report) | The same-name lib and bin pair is expected to be silent; a warning would be a fact this spec did not foresee |
| D-R2-44 | Stale scratch directories (`target/r2-ac9`, `target/r2-rt`, `target/r2-base-artifacts`, `/tmp/r2-*`) left by a stop are removed only by the owner; the developer reports the exact `rm -rf -- <path>` and does not re-run the driver until it is gone | As step 1 D-R1-123, D-R1-126 |
| D-R2-45 | **Coordinator ruling (2026-12-03) on Q-R2-1:** the library's public surface is `pub fn run() -> ExitCode` only | Default accepted (D-R2-4) |
| D-R2-46 | **Coordinator ruling on Q-R2-2:** any hot build row (T3..T7) more than +10 % over BASE means the developer stops and the coordinator rules per row; `lib_api` stays | Default accepted (D-R2-25, D-R2-7) |
| D-R2-47 | **Coordinator ruling on Q-R2-3:** the runtime check is a same-session series: BASE (step 1 commit D) and the tree are measured interleaved under D-R0-26 with the copy and driver rules of step 1 AC-9 (D-R1-107, D-R1-108, D-R1-119); the pass limits are relative to the BASE medians | Replaces the fixed limits against the step 0 baseline of draft 1; realised in 5.2, D-R2-27..D-R2-30, AC-12 |
| D-R2-48 | **Coordinator ruling on Q-R2-4:** the facts that need a build (section 10) are closed by AC-0 and AC-1 before any commit; a miss means STOP | Accepted as written |
| D-R2-49 | **Coordinator ruling on Q-R2-5:** BASE is the step 1 commit D and step 2 starts only after that commit exists; P-1..P-4 stay as written | Accepted as written |
| D-R2-50 | **Approval (owner, relayed by the coordinator):** the two step 2 commits are approved in advance as "local commits after review PASS, no push, no trailer"; each commit is made after its review PASS and there is no other approval gate | Replaces the per-commit owner approval of draft 1 |
| D-R2-51 | **Coordinator ruling (2026-12-03):** the idle-CPU limit is `t <= max(B x 1.10, B + 0.50)` (percentage points); memory and latency limits stay | The step 0 I4 spread was 0.30 to 1.27 %; a 0.10-point floor would stop on noise |
| D-R2-52 | **Coordinator ruling (2026-12-03):** a rollback `git revert` is a new commit and needs a fresh owner approval relayed by the coordinator; the developer only proposes the exact command | The advance approval of D-R2-50 covers the two commits of section 8 only |
| D-R2-53 | **Coordinator ruling (spec review, 2026-12-03):** AC-5 counts the lines of `scripts/test-run.sh` that contain `--workspace --lib` followed by a space or the end of the line (the extended-regex `grep -cE` of AC-5), expected `2` | The old pattern `'--workspace --lib '` misses the `ignored_count` line, which ends in `--lib`; the inserted comment line has a backtick after `--lib` and is not counted |
| D-R2-54 | **Coordinator ruling:** the 5.1 rows awk tests `p > 10 + 1e-9` | Matches the `ok` text "change at most +10.0 %"; a change of exactly +10 % is not turned into a regression by floating-point error |
| D-R2-55 | **Coordinator ruling:** a runtime row needs at least 2 valid rounds per side, else it is `NOT-VERIFIED` and goes to round 3; each side's median uses only its own valid rounds | One valid round is not a median; same rule as the build rows (D-R2-24) |
| D-R2-56 | **Coordinator ruling:** section 12 has an exact record format (as step 1 D-R1-132): the tables, one `loads:` line and one `Decision:` line per measurement, produced by `target/r2-tables.sh record` (5.4) and inserted by the awk command of section 12; the "progress.txt summary line" is removed; the 7.3 outputs stay in the Part A hand-off | The developer copies numbers by script, never by hand, and chooses no layout |
| D-R2-57 | **Coordinator ruling:** a run session (AC-11) is each driver run (`r2-ac9.sh`, `r2-rt.sh`, including round 4 / round 3) plus each gate block of 7.3 (`# AC-0`, `# Part A, step 8`, `# Part A, step 9`); the after-listings are `after-1`..`after-7` in section 6 step order, each its own step (2a, 8a, 9a, 11a, 11c, 11e, 11g) | "After each run session" named no sessions and no file names |
| D-R2-58 | **Coordinator ruling:** N1 / N2 always restore the file and check it with `cmp` first; only then is the output judged, and an unexpected output is a STOP (14.3); 4.4 gives the exact commands | The draft let "restore and stop" and "stop" disagree; a stop must never leave an edited `main.rs` or `Cargo.toml` behind |
| D-R2-59 | **Coordinator ruling:** the drivers write `IH=<path>` and `IT=<path>` to their `progress.txt`; leftover `/tmp/r2-*` paths are removed only by the owner (D-R2-44 wins); 5.2 item 7 becomes "the developer reports the exact rm command". Applied: `r2-ac9.sh` writes both lines per invocation; `r2-rt.sh` makes no `/tmp/r2-*` directory (D-R2-64) and writes none (D-R2-72) | The draft let the developer `rm -rf` paths that D-R2-44 reserves for the owner, and the `/tmp/r2-home.*` / `/tmp/r2-tmp.*` names were not recorded anywhere |
| D-R2-60 | **Coordinator ruling:** `just ci fast` runs once, in step 8, and is copied to `target/r2-tree-artifacts/ci-fast-last.txt`; AC-7 reads that copy; step 9 runs only `just ci full`; the 7.3 block is split into the step 8 and step 9 gate blocks. The AC-6 forced fallback (`just ci fast test-unit`) is AC-6's own check and is copied to `ci-fallback-last.txt` | The draft ran `just ci fast` twice (AC-6 in step 8, AC-7 in step 9) and the 7.3 block in yet another order |
| D-R2-61 | **Coordinator ruling:** the PERF.md date is the 5.1 start date (`YYYY-MM-DD`, from the driver's first `BEGIN` line); on `NOT VERIFIED` the median, change and limit cells are `-` and the Status cell says `NOT VERIFIED` (D-R2-73); the `load=` field of the drivers' `START` lines is load1 only, field 2 of `sysctl -n vm.loadavg` | The draft left the date source open and wrote the whole `{ a b c }` load string (with spaces) into a `key=value` line |
| D-R2-62 | **Coordinator ruling:** section 8 gives the exact `git add -- <paths>` (every path listed), the exact `git commit -F -` heredoc and the expected `git diff --cached --name-only` listing for both commits; `.gitignore`, `target/` and the progress note are never staged | The developer chooses neither the staging nor the message layout |
| D-R2-63 | **Coordinator ruling:** `arch_rules.rs` has 960 lines; E6 also changes a line inside `test_layout_holds` (3, D-R2-17 corrected); panic locations in the crate-root code move to `src/lib.rs` (3 reworded) | Facts corrected; the non-goals must not claim what the move cannot keep |
| D-R2-64 | **Coordinator ruling:** D-R2-27 states that `r2-rt.sh` runs with the real `HOME` / `TMPDIR` as a deliberate exception to D-R1-108 item 2, and why it is safe | `run.sh` and `baseline.sh` start every app with `env -i` and their own `HOME` / `TMPDIR`; the driver starts no app |
| D-R2-65 | **Coordinator ruling:** the verdict awk rounds `lim` to 2 decimals before comparing (`lim = sprintf("%.2f", lim) + 0`; `t + 0 <= lim`) | The printed limit and the compared limit are the same number; the old `+ 0.000001` tolerance is gone |
| D-R2-66 | **Coordinator ruling:** the T7 cause text says that Cargo passes the library to `it` with `--extern`, so any library change rebuilds and relinks `it` (5.1 item 5, 10, 11); the AC-11 / 14.1 listing names the live app's directory as `$(getconf DARWIN_USER_TEMP_DIR)inkterm-$(id -u)/`, never `$TMPDIR` | The old text blamed `lib_api`; `$TMPDIR` may differ in the developer's shell from the live app's directory |
| D-R2-67 | **Sweep (draft 3):** PERF.md section (5.3) and the section 12 record are the outputs of `target/r2-tables.sh` (exact text 5.4); coordinator rulings reach both only through `target/r2-rulings.txt` (tab-separated: `build` or `rt`, row, date, verbatim text); a non-`ok` row without its ruling stops the script (exit 3); the PERF.md `Loads` cells separate rounds with an escaped pipe (backslash, pipe) | The draft left cell formats, heading counts, ruling placement and date open; a bare pipe inside a cell would split the Markdown table |
| D-R2-68 | **Sweep:** AC-10 before commit A compares a path listing (the `git status --short --untracked-files=all` pipeline of AC-10, 19 exact lines; 21 since D-R2-84, 23 since D-R2-86), not status letters | How git shows the `git mv` plus the new `main.rs` (`R`, `RM`, `D` + `A`, `??`) was not predictable without a run; the paths are |
| D-R2-69 | **Sweep:** the 7.3 block carries a command for every count an AC names: AC-1 `unittests src/main.rs` and the four `^warning` counts, AC-3 `<` / `>` counts, AC-5 greps, AC-6 `bin/inkterm` count | The draft named expected values with no command to produce them |
| D-R2-70 | **Sweep:** AC-7 "same status as BASE" is the exact `diff` of the `stage <name> <status>` pairs of the two `ci-full-last.txt` copies; empty, or `bench-wanderer` lines only | The comparison method was open |
| D-R2-71 | **Coordinator ruling (2026-12-03) on O-1:** a 5.1 stop (`REGRESSION`, `REVIEW` or `NOT-VERIFIED` row) is a full stop under 14.3; 5.2 does not start until the coordinator says so | Default of draft 3 accepted; no measurement runs on a tree that may be rolled back |
| D-R2-72 | **Coordinator ruling on O-2:** only `r2-ac9.sh` writes `IH=` / `IT=` lines; `r2-rt.sh` makes no `/tmp/r2-*` directory and writes none | Default of draft 3 accepted; consistent with D-R2-59 and D-R2-64 |
| D-R2-73 | **Coordinator ruling on O-3:** on `NOT VERIFIED` the median, change (build) and limit (runtime) cells are `-` and the Status cell says `NOT VERIFIED` | Default of draft 3 accepted; reading of D-R2-61 confirmed |
| D-R2-74 | **Coordinator ruling (re-review, 2026-12-03):** step 7 is done when the AC-10 path listing prints exactly its 19 lines (21 since D-R2-84, 23 since D-R2-86); ` M .gitignore` and `?? docs/specs/refactor-step1-progress.md` are explicitly allowed there and never staged | `git diff --stat` cannot show untracked files and said nothing about the two allowed paths |
| D-R2-75 | **Coordinator ruling:** the AC-10 crates check runs once, after commit A, in step 10, as `git diff "$BASE" HEAD --name-only -- crates` with the 8-line expected listing; it is in the 7.3 block | The draft allowed two moments (`git add -N` or after commit A) |
| D-R2-76 | **Coordinator ruling:** the live-app listing uses `pgrep -l -x inkterm` everywhere | One spelling of the command |
| D-R2-77 | **Coordinator ruling:** ci.md I1 gives the exact text of lines 134-136 before and after the edit | The developer does not rewrap the paragraph |
| D-R2-78 | **Coordinator ruling:** the coordinator always sends a ruling as a single line; a ruling with a newline or a tab makes the developer stop and ask; he never joins or edits it | `target/r2-rulings.txt` is tab-separated, one line per ruling |
| D-R2-79 | **Coordinator ruling:** `target/r2-tables.sh` also checks the `list-*`, `ign-*` and `ci-*-last.txt` files of both artifact directories and runs under `set -Eeuo pipefail` with an `ERR` trap, so any missing input or failed command is exit 3; STOP lines go to stderr | A missing listing would otherwise print a wrong count into the record |
| D-R2-80 | **Coordinator ruling:** in step 12 the 7.3 command that writes `target/r2-perf.md` and `target/r2-record.md` runs first, then `cat target/r2-perf.md >> docs/PERF.md`; 5.3 and 7.3 state both in this order | 5.3 and 7.3 gave two different command lines |
| D-R2-81 | **Coordinator ruling (info):** verified that no `core.hooksPath` is set and no git hook is installed, so the commits trigger nothing; precondition P-5 re-checks it (empty output, else STOP) | A hook would run code the spec does not list |
| D-R2-82 | **Coordinator ruling (2026-12-03):** the step 10 line of 7.3 sets `BASE="$(cat target/r2-base-artifacts/head.txt)";` before `git diff "$BASE" HEAD --name-only -- crates` | Step 10 runs in a later shell than the step 8 block; an unset `BASE` would diff against nothing |
| D-R2-83 | **Coordinator ruling D-R0-26a applied (owner decision, 2026-12-03):** the drivers of 5.1 and 5.2 no longer wait for load1; they wait only while a `cargo` / `rustc` process runs (20 samples, 30 s apart, exhausted = the old `WAIT-EXHAUSTED` stop) and still record load1 and the cores in every `SAMPLE` / `START` line. The rows, verdict and record commands count a round whose tool line carries a value with `status=ok` or `status=not-verified` (`timings`, `baseline`) or a `stage bench PASS` line with the key, whatever its `latency=not-verified` flag; `status=fail`, `value=na` and a non-`PASS` bench stage never count. 1.6 quotes D-R0-26a; the PERF.md machine line names it. `tests/tools/*` is not changed (section 17, O-4, O-5; amended by D-R2-84 and D-R2-85: Part A fixes the three tools, 4.9; the counting is narrowed by D-R2-86: only guard-clean `status=ok` lines and latency keys without `latency=not-verified` count) | The background load on this Mac is permanent; same-session interleaved A/B on medians cancels it, a threshold no longer can be met |
| D-R2-84 | **Coordinator ruling on O-4 (2026-12-03):** step 2 Part A edits `tests/tools/baseline.sh`: the load check of `measure` (`:196-200`) is removed, so every attempt that exits 0 without a running `cargo` / `rustc` keeps its value; the row prints the median load1 before the kept runs as the new key `load1=` after `runs=` (4.9). The fixed `baseline.sh` (and `bench.sh`, D-R2-85) of the tree copy is copied into the BASE copy before 5.1 and 5.2 run, and BASE's `timings.sh` is the tree's with the 4.6 row 7 lines reverted, as step 1 D-R1-111 did for `timings.sh` (5.1 item 1, 4.10). The three tools are in the section 0 Part A row, in AC-10 (21 lines; 23 since D-R2-86) and in commit A (19 paths; 21 since D-R2-86); AC-13 checks them | Under the permanent background load every I and M row printed `value=na`, so 5.2 could produce no runtime number; both sides must measure with the same script |
| D-R2-85 | **Coordinator ruling on O-5 (2026-12-03):** in the same Part A patch (4.9) `timings.sh` and `bench.sh` lose their internal load waits: `quiet_now` and the attempt validity of `timings.sh` no longer test the load, the 300 s wait before T2 (D-R0-31) is removed, the 60 s throughput wait and the load part of the latency wait of `bench.sh` are removed; the 120 s wait while a `cargo` / `rustc` runs and every load1 recording stay. D-R0-31 was read in `docs/specs/refactor-step0.md:884`: its rationale is load decay after T1 ("about 145 s to decay below 5.0"), a load wait, so it is removed, not kept as a cool-down. Same copy-into-BASE rule as D-R2-84. A stub dry run (`target/r2-tools-dry.sh`, 4.9, 14 exact lines; 18 since D-R2-86) checks the patch without cargo, app or sleep | D-R0-26a removes every load wait for new runs; waits that can never end under the permanent load only lengthen each run by minutes and change no value |
| D-R2-86 | **Coordinator ruling (delta review, 2026-12-03):** after the 4.9 patch `not-verified` means only a guard violation (a `cargo` / `rustc` / fuzz process ran, or the tool's 120 s wait for none timed out), never load. Timings: the rows command of 5.1 item 3 and `build_rounds` of 5.4 count only `status=ok` lines; a row with fewer than 2 valid rounds on a side is `NOT-VERIFIED` and goes to round 4 (D-R2-24). Runtime: the 5.2 table, the verdict command and `rt_round` count a `baseline:` value only with `status=ok` and a latency key only from a `stage bench PASS` line without `latency=not-verified`. The 4.9 patch also changes `tests/tools/latency-summary.py` (`ok = done is not None`: no load condition) and the texts of `lat_report`, so `latency=not-verified` comes only from `LAT_BUSY` or a bad sample (no done line, mismatch, more than 1 % lost). Spec writer's addition, forced by the ruling: `scripts/ci/selftest.sh:141` asserted the old load rule and is changed to expect `status=ok` (otherwise `ci-selftest` fails in AC-7). `latency-summary.py` is copied into the BASE copy (4.10, 5.1 item 1). Part A row, AC-10 (23 lines), commit A (21 paths), AC-13 (five numstat lines, 18 dry-run lines) updated. The coordinator confirmed (2026-12-03) both the `selftest.sh:141` change (21 paths, 23 lines) and that a bad-sample `latency=not-verified` stays excluded alongside `LAT_BUSY` | Counting a `not-verified` line counted runs that violated the no-concurrent-build guard of D-R0-26a (2), the very condition the guard exists to exclude |
| D-R2-87 | **Coordinator ruling (2026-12-03):** AC-3 PASS - the file content equals the 4.2 L1/L2/L3 text, so the observed diff (hunks 1c1, 2a3, 3a5,7, 98a103,106, 100c108; 2 `<` and 10 `>` lines) is the expected output; the 4.2/AC-3 expected hunk text and counts are replaced with exactly these | `diff` keeps the common `//!` lines; the content was never in doubt, only the printed hunk layout |
| D-R2-88 | **Coordinator ruling (2026-12-04):** baseline base r1 is hung in M2 (BASE app pid 20996 from /tmp/r2-base.T3g4u4, running 1h44m with about 70 `sleep 600` children, file unchanged since 20:13), so kill by pid exactly `kill 69001 69000 2287 20996` (verify each pid's command first, never touch pid 14706), then confirm with `pgrep -fl r2-base; pgrep -fl r2-tree` that nothing of ours remains; replace the 5.2 series with a bench-only series: run `just ci full bench` in the BASE and tree copies, interleaved base,tree / tree,base / base,tree (3 rounds, same isolation and D-R0-26a guard as r2-rt.sh, outputs target/r2-rt2/bench-<side>-r<k>-last.txt plus progress.txt), judge memory and latency with the existing 5.2 verdict limits on the valid rounds only, and mark the baseline.sh rows I1..M3 NOT VERIFIED with reason "baseline.sh M2 hang in BASE (D-R2-88)"; record D-R2-88 with this text in spec section 9 and bump the header, then take after-6 and report the verdict before step 12 | `baseline.sh` cannot finish in the BASE copy; the bench stage carries the same memory and latency keys |
| D-R2-89 | **Coordinator ruling (2026-12-04):** the bench timeouts hit BASE and tree alike since about 20:00 (likely the display asleep or the screen locked overnight; this is machine state, not lib/bin), so first run `pgrep -fl r2-rt2`, verify each pid's command, kill only those pids (never 14706), and confirm nothing of ours remains; keep target/r2-rt2/ as evidence; record D-R2-89 with this text in spec section 9 and bump the header; then STOP and wait - the bench-only series is re-run from scratch into target/r2-rt3/ when the coordinator sends "rerun bench" (after the owner confirms the Mac is awake and in use), and no verdict, step 12 or staging happens before that | The 1800 s timeouts are not a measurement of the code |
| D-R2-90 | **Coordinator ruling (2026-12-04), option (a):** every runtime row is NOT VERIFIED because BASE had 0 valid rounds (each BASE stage failed on a noisy frame row the tree passed, not on memory); write one ruling line per runtime row into target/r2-rulings.txt with text "NOT VERIFIED (D-R2-90): BASE stage FAIL on noisy frame rows in all 3 runs; informational all-run medians BASE/tree = <base>/<tree>, within the 5.2 limits; no lib/bin effect" using the all-run medians mem 146.0/146.0 MB, p50 18.18/18.52 ms, p99 24.43/24.45 ms, p99.9 29.11/33.36 ms, and a note that the earlier 164 MB tree reading did not reproduce (146.0 MB in 3/3 tree runs); the reading of memory from the bench mem= key is confirmed; record D-R2-90 with this text in spec section 9, bump the header, then run step 12 and stage commit B, and stop for review | BASE could not produce a PASS stage in the three bench-only runs |
| D-R2-91 | **Coordinator ruling (2026-12-04):** the generated runtime text must describe the series that was actually judged, so hand-edit both the docs/PERF.md runtime section and spec section 12 so that: the heading says "bench-only series, 3 alternating rounds, target/r2-rt3 (D-R2-88..90)"; the loads line takes the six START load1 values of target/r2-rt3/progress.txt in run order; the mem and latency rows' round cells take the rt3 per-run values on both sides (BASE cells suffixed " (stage FAIL)"); the I1..M3 round cells are `-` with NOT VERIFIED (D-R2-88); bench-not-pass counts only rt3 (=3) and the r2-rt tree r1 FAIL is mentioned once as superseded; verdict.txt is described as hand-written per D-R2-90; change nothing else; record D-R2-91 with this text in section 9, bump the header to D-R2-1..91, change the 8.2 commit body's "D-R2-83..86" to "D-R2-83..91", re-stage both files | The generated text described the killed first series |
| D-R2-92 | **Coordinator ruling (2026-12-04, review FAIL fixes):** (1) section 5.4 is restored exactly to its commit A text; (2) section 12.3 is replaced with the corrected rt3 text, naming target/r2-rt3/verdict.txt as hand-written per D-R2-90; (3) PERF.md labels the loads line by side in run order and gets a separate row "mem (bench, one pane 10k)" (BASE/tree medians `-`, valid rounds 0 / 3, NOT VERIFIED) with the bench mem sentence moved from the M1 ruling to a ruling on that row; (4) in the T3-T5 rulings "load1 up to 29.6" becomes "load1 up to 43.8" (rulings file, PERF, 12.4); (5) the 8.2 commit body is the three lines D-R2-92 gives | The first hand edit (D-R2-91) matched the `echo` lines of 5.4 instead of the real 12.3 |

---

## 10. Unverified statements (collected)

Nothing was built or run for this spec; each of these is settled by the acceptance item named.

- Cargo accepts a `[lib]` and a `[[bin]]` both named `inkterm` in one package without a warning
  and without an output collision (AC-1, D-R2-43).
- `clippy` (pedantic, `-D warnings`, three feature sets) reports nothing new for `lib.rs` and
  `main.rs` with the text of 4.2 and 4.3 (AC-7 stage `clippy`).
- Moving the crate root changes no `dead_code` result (private modules, one exported function)
  (AC-7).
- The numbers of 1.4 at BASE (AC-0) and of D-R2-42 in the tree (AC-2, AC-6, AC-7).
- `cargo nextest` selects the library's unit tests with `--workspace --lib` and lists none under
  a `bin/` id (AC-6).
- The exact hunk headers of the `diff` in 4.2 (AC-3 also counts the `<` and `>` lines).
- `wc -c` of `main.rs` is 243 (computed from the text of 4.3; AC-3).
- The durations given for the drivers. After 4.9 the tools wait only while a `cargo` / `rustc`
  runs (D-R2-85); the former item "the machine reaches `load1 < cores / 2` within the waits" is
  void under D-R0-26a.
- The tool patch of 4.9 was checked only by `git apply` on a scratch repository built from the
  index of step 1 Part D (identical in these five files to commit D `1ddc5f0`, 2026-12-03), `bash -n` and the stub dry run (no real `cargo`, no app, `measure` and
  `print_row` of `baseline.sh`, the latency loop and `lat_report` of `bench.sh` run as extracted
  functions, the five latency checks of `selftest.sh` run alone); the first real runs of the fixed
  `baseline.sh`, `bench.sh` and `latency-summary.py` are 5.2 (and the `bench` and `ci-selftest`
  stages of AC-7). The rows, verdict and `r2-tables.sh` counting of D-R2-86 was dry-run on
  synthetic round files with one busy round (5.4 stub run, scratch), not on real runs. If step 1 commit D changes the five files after 2026-12-03, `git apply --check` fails
  (P-4: stop and report).
- That the hot rows T3..T7 rise and T1, T2 do not (5.1 item 5); that the runtime rows stay under
  their limits (5.2).
- That `just ci full bench` and `tests/tools/baseline.sh` run in a `git archive` copy (no
  `.git`) with only the tool copies of 5.1 item 1 and the label patch of 5.2 item 1; a failure there is a stop (5.2 item 6), not
  something the developer repairs.
- That the idle-CPU rows, whose step 0 runs spread widely (I4 0.30 to 1.27 %), stay inside
  `max(B x 1.10, B + 0.50)` between two same-session series (floor set by D-R2-51); a miss is a coordinator ruling.
- What the library adds to T7: Cargo passes the library to `it` with `--extern inkterm=<rlib>`,
  so every change of the library rebuilds and relinks `it`, with or without `lib_api` (D-R2-66);
  the size of that cost is measured in 5.1.
- That `git diff --cached --name-only` lists both `src/lib.rs` and `src/main.rs` for commit A
  (`main.rs` is modified, not deleted, so no rename pair hides a path) (8.1; a different listing
  is a stop).
- `target/r2-tables.sh` (5.4) and the changed drivers, rows and verdict commands of 5.1 and 5.2
  were checked only by `bash -n` and a synthetic dry run on stub files (5.4); the real run is
  step 12.

## 11. Risks

| Risk | Effect | Mitigation |
|---|---|---|
| A test run outside `just ci` starts the app with the real `HOME` / `TMPDIR` | It could forward a request to, or disturb, the owner's running Inkterm (pid 14706) | D-R2-39: only the listed bare commands; `lib_api` never calls `run`; AC-11 before / after every run session |
| The library takes the default name `inkterm_app` (now or by a later edit) | Log targets and libtest subjects change | D-R2-3, R-M2 with its sensitivity test, AC-8 `grep -c inkterm_app` |
| `main.rs` grows again | Code that tests cannot reach | R-M1 (`thin_main_holds`) in `just ci fast` |
| A selection still says `--bin inkterm` | It runs 0 tests; with cargo test it passes silently | The greps of AC-5 and of 4.8; AC-6 and AC-7 compare counts with BASE + 8 |
| Clippy reports exported-item lints on `run` | `clippy` stage red | D-R2-5; any other finding stops the developer |
| Every edit of the library now also rebuilds and relinks `it` (Cargo passes the library to `it` through `--extern`, D-R2-66) | Hot test builds (T7) get slower | Measured in 5.1; judged by the coordinator (D-R2-25, D-R2-46) |
| One more crate boundary (library + binary) | T3, T4, T6 rise by one `rustc` start and an `rlib` write | Same |
| The release binary is laid out differently | Idle CPU, memory or latency shift | 5.2: same-session BASE and tree series with limits relative to BASE; `bench` and `bench-*` stages of AC-7 keep their budgets |
| BASE differs from what the spec assumed (Part D of step 1 was still open) | Anchors or numbers do not match | P-1..P-4 and AC-0 stop the work before the first edit |
| Load-sensitive rows (permanent background load, D-R0-26a) | A valid change looks like a regression, or the reverse | Same-session interleaved rounds judged on medians, load1 recorded for every run, no concurrent cargo / rustc, one retry only for NOT-VERIFIED (D-R2-83) |
| Scratch copies under `/tmp` | Disk use (two copies with their own `target/timings`) | Removed only by the owner, with the exact command of 5.2 item 7 / 12.5 (D-R2-44, D-R2-59) |

## 12. Results

Record format (D-R2-56, as step 1 D-R1-132): filled in step 12 by the developer with **exactly
the output of `target/r2-tables.sh record`** (5.4), nothing typed by hand. It has five
subsections: 12.1 BASE and commit A shas, a table `Build | BASE tests | BASE ignored | Tree tests
| Tree ignored` (rows default, e2e, soak, counted from the AC-0 and AC-2 listings) and the
`stage test` / `stage test-unit` lines of the four `ci-*-last.txt` copies; 12.2 the AC-9 table
`Row | BASE r1 | BASE r2 | BASE r3 | BASE r4 | BASE median | Tree r1 | Tree r2 | Tree r3 | Tree r4 |
Tree median | Change % | Status` (a round cell is the `wall_s=` value of a `status=ok` line (D-R2-86), `nv`
for a run whose line is missing or not `ok`, `-` for a round that did not run; medians, change and
status from `rows.txt`), then one line `loads: load1 at START <min>-<max>, cores=<n>, runs <n>`
(over the `START` lines of `target/r2-ac9/progress.txt`), then one line
`Decision: AC-9 PASS (<the AC-9 criterion, quoted>)` when every row is `ok`, else
`Decision: AC-9 RULING (rows not ok: <rows>; ...)`; 12.3 the same for AC-12 (`Row | BASE r1 |
BASE r2 | BASE r3 | BASE median | Tree r1 | Tree r2 | Tree r3 | Tree median | Limit | Status`, a
line `bench-not-pass: <n>`, the `loads:` line over `target/r2-rt/progress.txt`, the `Decision:
AC-12 ...` line); 12.4 every line of `target/r2-rulings.txt` as
`- Coordinator ruling <date> on <build|rt> <row>: <text>`, or `None.`; 12.5 the rm command line for
the owner (5.2 item 7). There is no "progress.txt summary line"; the outputs of the verification
block stay in the Part A hand-off (15) and are not copied here.

Insertion, exact (after `target/r2-tables.sh record > target/r2-record.md` exited 0): the record
goes directly before the line `## 13. Rollback`, followed by one blank line:

```bash
awk -v f=target/r2-record.md '/^## 13\. Rollback$/ { while ((getline l < f) > 0) print l; print "" } { print }' docs/specs/refactor-step2.md > target/r2-spec.new && mv target/r2-spec.new docs/specs/refactor-step2.md
grep -c '^### 12\.[1-5] ' docs/specs/refactor-step2.md    # 5
```

### 12.1 BASE and Part A

BASE `1ddc5f0` (`1ddc5f07c0a42a2be384401920a0653dbaff09b1`); commit A `6e23b60` (`6e23b605499f0dca398884761a0bf0747cb936a7`).

| Build | BASE tests | BASE ignored | Tree tests | Tree ignored |
|---|---|---|---|---|
| default | 1803 | 50 | 1811 | 50 |
| e2e | 760 | 55 | 768 | 55 |
| soak | 665 | 3 | 672 | 3 |

```text
r2-base-artifacts/ci-fast-last.txt: stage test-unit PASS t=29s passed=1121 failed=0 ignored=4 runner=nextest
r2-base-artifacts/ci-full-last.txt: stage test PASS t=77s passed=1758 failed=0 ignored=50
r2-tree-artifacts/ci-fast-last.txt: stage test-unit PASS t=29s passed=1128 failed=0 ignored=4 runner=nextest
r2-tree-artifacts/ci-full-last.txt: stage test PASS t=130s passed=1766 failed=0 ignored=50
```

### 12.2 AC-9 build timings record

| Row | BASE r1 | BASE r2 | BASE r3 | BASE r4 | BASE median | Tree r1 | Tree r2 | Tree r3 | Tree r4 | Tree median | Change % | Status |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| T1 | 85.76 | 84.88 | 79.88 | - | 84.88 | 85.48 | 83.86 | 76.27 | - | 83.86 | -1.2 | ok |
| T2 | 28.98 | 30.63 | 30.35 | - | 30.35 | 33.76 | 29.85 | 29.80 | - | 29.85 | -1.6 | ok |
| T3 | 0.52 | 0.54 | 0.53 | - | 0.53 | 0.70 | 0.62 | 0.59 | - | 0.62 | +17.0 | REVIEW |
| T4 | 1.22 | 1.01 | 1.03 | - | 1.03 | 1.24 | 1.26 | 1.15 | - | 1.24 | +20.4 | REVIEW |
| T5 | 0.76 | 0.67 | 0.67 | - | 0.67 | 0.84 | 0.74 | 0.75 | - | 0.75 | +11.9 | REVIEW |
| T6 | 1.61 | 1.51 | 1.45 | - | 1.51 | 1.62 | 1.55 | 1.42 | - | 1.55 | +2.6 | ok |
| T7 | 1.54 | 1.44 | 1.45 | - | 1.45 | 1.96 | 1.59 | 1.56 | - | 1.59 | +9.7 | ok |

loads: load1 at START 3.17-29.63, cores=10, runs 6

Decision: AC-9 RULING (rows not ok: T3 T4 T5; the coordinator rulings are in 12.4 and under the PERF.md table)

### 12.3 AC-12 runtime record

Bench-only series, 3 alternating rounds, `target/r2-rt3` (D-R2-88..90, D-R2-91). `target/r2-rt3/verdict.txt` is hand-written per D-R2-90 (every row NOT-VERIFIED). BASE cells are suffixed " (stage FAIL)": no BASE stage was PASS, so no BASE round is valid.

| Row | BASE r1 | BASE r2 | BASE r3 | BASE median | Tree r1 | Tree r2 | Tree r3 | Tree median | Limit | Status |
|---|---|---|---|---|---|---|---|---|---|---|
| I1 | - | - | - | - | - | - | - | - | - | NOT VERIFIED (D-R2-88) |
| I2 | - | - | - | - | - | - | - | - | - | NOT VERIFIED (D-R2-88) |
| I3 | - | - | - | - | - | - | - | - | - | NOT VERIFIED (D-R2-88) |
| I4 | - | - | - | - | - | - | - | - | - | NOT VERIFIED (D-R2-88) |
| M1 | - | - | - | - | - | - | - | - | - | NOT VERIFIED (D-R2-88) |
| M2 | - | - | - | - | - | - | - | - | - | NOT VERIFIED (D-R2-88) |
| M3 | - | - | - | - | - | - | - | - | - | NOT VERIFIED (D-R2-88) |
| mem (bench `mem=`, MB) | 125.0 (stage FAIL) | 146.0 (stage FAIL) | 146.0 (stage FAIL) | - | 146.0 | 146.0 | 146.0 | - | - | NOT VERIFIED |
| latency-p50 | 18.18 (stage FAIL) | 17.91 (stage FAIL) | 18.41 (stage FAIL) | - | 15.66 | 19.11 | 18.52 | - | - | NOT VERIFIED |
| latency-p99 | 25.39 (stage FAIL) | 23.98 (stage FAIL) | 24.43 (stage FAIL) | - | 26.57 | 24.45 | 23.55 | - | - | NOT VERIFIED |
| latency-p999 | 31.36 (stage FAIL) | 26.70 (stage FAIL) | 29.11 (stage FAIL) | - | 33.36 | 44.70 | 23.78 | - | - | NOT VERIFIED |

bench-not-pass: 3 (base r1, r2, r3 of `target/r2-rt3`; the tree r1 FAIL of the superseded series `target/r2-rt` is not counted)

loads: load1 at START 2.76-6.05, cores=10, runs 6

Decision: AC-12 RULING (not ok: I1 I2 I3 I4 M1 M2 M3 latency-p50 latency-p99 latency-p999 bench-not-pass=3; the coordinator rulings are in 12.4 and under the PERF.md runtime table)

### 12.4 Coordinator rulings

- Coordinator ruling 2026-12-03 on build T3: T3 accepted: +0.09 s is the expected cost of the lib/bin split (an extra bin link after a lib.rs touch, as 9/Q-R2-2 foresaw), within run noise at load1 up to 43.8; not a regression.
- Coordinator ruling 2026-12-03 on build T4: T4 accepted: +0.21 s is the expected cost of the lib/bin split (an extra bin link after a lib.rs touch, as 9/Q-R2-2 foresaw), within run noise at load1 up to 43.8; not a regression.
- Coordinator ruling 2026-12-03 on build T5: T5 accepted: +0.08 s is the expected cost of the lib/bin split (an extra bin link after a lib.rs touch, as 9/Q-R2-2 foresaw), within run noise at load1 up to 43.8; not a regression.
- Coordinator ruling 2026-12-04 on rt I1: NOT VERIFIED (D-R2-88): baseline.sh M2 hang in BASE (D-R2-88)
- Coordinator ruling 2026-12-04 on rt I2: NOT VERIFIED (D-R2-88): baseline.sh M2 hang in BASE (D-R2-88)
- Coordinator ruling 2026-12-04 on rt I3: NOT VERIFIED (D-R2-88): baseline.sh M2 hang in BASE (D-R2-88)
- Coordinator ruling 2026-12-04 on rt I4: NOT VERIFIED (D-R2-88): baseline.sh M2 hang in BASE (D-R2-88)
- Coordinator ruling 2026-12-04 on rt M2: NOT VERIFIED (D-R2-88): baseline.sh M2 hang in BASE (D-R2-88)
- Coordinator ruling 2026-12-04 on rt M3: NOT VERIFIED (D-R2-88): baseline.sh M2 hang in BASE (D-R2-88)
- Coordinator ruling 2026-12-04 on rt mem (bench, one pane 10k): NOT VERIFIED (D-R2-90): BASE stage FAIL on noisy frame rows in all 3 runs; informational all-run medians BASE/tree = 146.0/146.0 MB, within the 5.2 limits; no lib/bin effect. Earlier 164 MB tree reading did not reproduce (146.0 MB in 3/3 tree runs).
- Coordinator ruling 2026-12-04 on rt M1: NOT VERIFIED (D-R2-88): baseline.sh M2 hang in BASE (D-R2-88)
- Coordinator ruling 2026-12-04 on rt latency-p50: NOT VERIFIED (D-R2-90): BASE stage FAIL on noisy frame rows in all 3 runs; informational all-run medians BASE/tree = 18.18/18.52 ms, within the 5.2 limits; no lib/bin effect
- Coordinator ruling 2026-12-04 on rt latency-p99: NOT VERIFIED (D-R2-90): BASE stage FAIL on noisy frame rows in all 3 runs; informational all-run medians BASE/tree = 24.43/24.45 ms, within the 5.2 limits; no lib/bin effect
- Coordinator ruling 2026-12-04 on rt latency-p999: NOT VERIFIED (D-R2-90): BASE stage FAIL on noisy frame rows in all 3 runs; informational all-run medians BASE/tree = 29.11/33.36 ms, within the 5.2 limits; no lib/bin effect
- Coordinator ruling 2026-12-04 on rt bench-not-pass: 3 bench stages of target/r2-rt3 are not PASS: base r1, r2, r3 (noisy frame rows); see D-R2-88, D-R2-89, D-R2-90. The tree r1 FAIL of the superseded series target/r2-rt (memory row, did not reproduce) is not counted

### 12.5 Scratch paths for the owner (D-R2-44, D-R2-59)

```bash
rm -rf -- /tmp/r2-base.T3g4u4 /tmp/r2-tree.C9Qaqz /tmp/r2-home.CuJs6r /tmp/r2-tmp.yXXGLD
```

## 13. Rollback

Each part is one commit and there is no data or state migration; the shipped app
(`/Applications/Inkterm.app`) is not built or replaced by any step.

- **Triggers:** an unexplained AC-2 difference; a ci stage whose status differs from BASE's
  (AC-7); a non-empty AC-8 diff or a non-zero `inkterm_app` count; a `REGRESSION` or a `REVIEW`
  row the coordinator does not accept; a runtime `REGRESSION` the coordinator does not accept.
- **Before commit A:** `git restore --staged --worktree -- <the tracked paths of section 0>` is
  **not** run by the developer on his own; he reports and the coordinator decides. (The working
  tree then holds only this step's edits, so the coordinator's command is
  `git mv crates/inkterm-app/src/lib.rs crates/inkterm-app/src/main.rs` after removing the new
  `main.rs`, then `git checkout BASE -- .` limited to the Part A paths.)
- **After commit A, before commit B:** `git revert <commit A>`. A revert is a new commit that the
  advance approval of D-R2-50 does not cover (D-R2-52): the developer only proposes the exact
  command in his report; it is run after a fresh owner approval relayed by the coordinator.
  About 2 minutes plus one rebuild.
- **After commit B:** revert B, then A, in that order.
- **Verify the rollback:** `cargo test -p inkterm-app --no-run --locked --offline 2>&1 | grep -c
  'unittests src/main.rs'` prints `1`; `just ci fast` gives `stage test-unit PASS ... passed=1121
  failed=0 ignored=4 runner=nextest`; `git diff BASE --stat -- crates justfile scripts tests`
  is empty.

## 14. Constraints for the implementer

### 14.1 The live app

- `/Applications/Inkterm.app` (pid 14706 at the time of writing), its config
  (`~/.config/inkterm/`), state, logs and `$(getconf DARWIN_USER_TEMP_DIR)inkterm-<uid>/` are hands-off: not written, not
  signalled, not read beyond the metadata listing below. Step 0 section 6 applies unchanged.
- Listing (before the first step and after every run session, numbered as AC-11 and section 6
  say; metadata only; the live app's directory is named explicitly, never through `$TMPDIR`,
  D-R2-66):
  `{ pgrep -l -x inkterm; ls -l "$(getconf DARWIN_USER_TEMP_DIR)inkterm-$(id -u)/" 2>/dev/null; } > target/r2-liveapp-<before|after-n>.txt`,
  then for an `after-n` file `cmp target/r2-liveapp-before.txt target/r2-liveapp-after-<n>.txt`.
  It is taken when no test of ours runs. A difference from the `before` file: stop and report;
  nothing is "fixed".
- No `pkill`, `killall` or `kill` by name; only `kill <pid>` of a process a script of ours
  started (the existing tools do this themselves).
- Not run in step 2: `cargo run`, `just run`, `just bundle`, `just dist`, `just bench` (bare),
  `just soak`, `just latency-owner`, any `inkterm` binary by hand.
- App tests run only through `just ci` (isolated `HOME` / `TMPDIR`); the bare commands of 7.3
  start no app (D-R2-39).

### 14.2 Repository rules

- Only the two commits of section 8, each after its review PASS (D-R2-50); no other commit, no
  push, no stash; never `git worktree`; never `--no-verify`.
- No new crate or dependency; `Cargo.lock` byte-identical; no tool install.
- Only the files of section 0 are written in the repository; scratch files only under `target/`.
- Timings and runtime numbers only under D-R0-26 as amended by D-R0-26a (1.6, D-R2-83); a number taken outside it is never
  reported as a result.

### 14.3 STOP rule

The developer stops, changes nothing further and reports to the coordinator (what was run, the
exact output, the state of the tree) when:

- a precondition P-1..P-5 fails, or an anchor is not found exactly as stated;
- a command of this spec prints something other than its expected output (a count, a line, an
  exit status), and the spec names no next action for that case;
- the compiler, `clippy` or `rustfmt` asks for a change this spec does not contain (a path fix, an
  `#[allow]`, a visibility change, a reformat outside L1..L3);
- a driver ends with exit 2 or 3, or a stop condition of 5.1 or 5.2 holds;
- anything requires a choice between two ways of doing it.

A stop is never resolved by the developer's own judgement, by a re-run "to see", or by editing a
file outside section 0.

## 15. Definition of done

- AC-0..AC-13 met; the outputs of 7.3, `rows.txt` and `verdict.txt` are in the hand-offs;
  section 12 filled.
- `docs/PERF.md` "Refactor step 2" appended; every row that is not `ok` carries the coordinator's
  ruling.
- Independent review of each commit's diff against this spec says PASS; two commits as in
  section 8.
- The live-app listing is identical before and after (AC-11).

---

## 16. Coordinator rulings on the open items of draft 1 (all closed)

| Item of draft 1 | Ruling | Recorded as | Text that carries it |
|---|---|---|---|
| Q-R2-1 public surface of the library | `pub fn run() -> ExitCode` only | D-R2-45 | 4.2, AC-3, D-R2-4 |
| Q-R2-2 hot build rows | above +10 % over BASE the developer stops, the coordinator rules per row; `lib_api` stays | D-R2-46 | 5.1 item 5, AC-9, D-R2-25 |
| Q-R2-3 runtime reference | same-session BASE and tree series, limits relative to the BASE medians | D-R2-47 | 5.2, 5.3, AC-12, D-R2-27..D-R2-30 |
| Q-R2-4 facts that need a build | closed by AC-0 and AC-1 before any commit; a miss is a STOP | D-R2-48 | section 10, 14.3 |
| Q-R2-5 step 1 not finished | BASE is step 1 commit D; step 2 starts only after it exists | D-R2-49 | P-1..P-4 |
| Approval of the commits | approved in advance: local commits after review PASS, no push, no trailer | D-R2-50 | section 6 steps 10 and 13, section 8 |
| Idle-CPU limit (raised in the draft 2 report) | `t <= max(B x 1.10, B + 0.50)` | D-R2-51 | 5.2 item 2 and item 4, D-R2-28 |
| Approval of a rollback revert (raised in the draft 2 report) | fresh owner approval; the developer only proposes the command | D-R2-52 | section 13 |

The spec review of draft 2 was ruled by the coordinator as D-R2-53..D-R2-66 (section 9); the sweep
of draft 3 added D-R2-67..D-R2-70; its open items were ruled as D-R2-71..D-R2-73 (section 17); the re-review rulings are
D-R2-74..D-R2-82; D-R2-83 applies D-R0-26a, and D-R2-84, D-R2-85 rule O-4 and O-5 (section 17).

## 17. Open for coordinator (after draft 3)

The coordinator accepted the three defaults of draft 3 (O-1, O-2, O-3) as D-R2-71, D-R2-72 and
D-R2-73 (section 9). The two items opened by D-R0-26a are ruled (2026-12-03): O-4
(`baseline.sh` drops every value above the load threshold) as D-R2-84, O-5 (the internal load
waits of `timings.sh` and `bench.sh`, D-R0-31 included) as D-R2-85; both are applied in 4.9, 4.10
and 5.1 item 1. The delta review ruling D-R2-86 then narrowed the counting to guard-clean runs.

Nothing is open.
