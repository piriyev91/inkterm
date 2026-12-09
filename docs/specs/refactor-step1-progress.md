# Refactor step 1: progress note (2026-12-01, stopped by owner instruction; uncommitted)

## Done

- Spec nits 1-3 applied to `docs/specs/refactor-step1.md` (untracked): `--run-ignored only` (was
  `ignored-only`, everywhere); `test-ignored:` lines skipped and `rc=1` when `cargo nextest list`
  fails; 4.6 per-filter loop checks cargo's exit separately ("build or list failed"); ci.md note
  that a `common` failure shows `it::common::...` (to be written in Part D).
- AC-0 (HEAD a4d8d4f capture) DONE, all items: `target/r1-head-artifacts/` (copy:
  `~/.local/share/inkterm-refactor/r1-head-artifacts/`, `diff -r` clean): head.txt, list/ign for
  default (1798/50), e2e (755/55), soak (660/3), recipes.txt, inkterm-release, ci-fast-last.txt
  (test-unit passed=1116 ignored=4), ci-full-last.txt (PASS, test passed=1753 ignored=50 t=146s;
  the `ci full` had finished before the stop message arrived), liveapp-before.txt.
- Part A implemented in the working tree (NOT committed, git mv staged in the real index):
  layout, manifests, `arch_rules` R-T1..R-T4 + 4 sensitivity tests, justfile/bench.sh/images.sh
  filters, docs of 4.7. Verified: AC-1 (18 / 2), AC-2 (listings identical before the arch_rules
  tests), AC-3 (t_ref 18 + vttest 2 pass, 73 snapshot bodies identical), AC-4 (negatives), AC-5
  (all counts), AC-8 (release binary byte-identical), AC-11 (`test` stage passed=1758 x3), clippy,
  fmt-check, `ci fast` PASS, `ci full` PASS (`target/r1-a-ci-full.txt`). passed 1758 = 1753 + 5 new
  arch_rules tests.
- Patch of Part A: `target/step1-part-A.patch`, `.files`, `.added` (made by `target/r1-mkpatch.sh A`
  from a temp index; applies clean to HEAD; excludes .gitignore and the spec).

## Spec defects found (no decision needed, intent clear)

- 4.2: 15 `mod common;` lines exist, not 10; 7 resulting `use crate::common;` were unused and removed.
- AC-1 `find ... -path '*/tests/*.rs'` also matches `crates/inkterm-term/src/tests/*.rs` (9 files);
  use `-not -path '*/src/*'`.
- 4.6 row 19: cargo accepts one positional filter before `--`; used `-- t_img:: t_img_core::`.
- Doc sentence "cargo test --workspace --doc runs no doctest": explicit --doc still prints 8 "running 0
  tests"; plain `cargo test` shows 0 Doc-tests.
- S-R1e answered: `--lib --bins` still builds echo-loop, gen-sounds, trim-sounds, inkterm-mux as test
  executables, so D-R1-31 applies (`--lib --bin inkterm`); draft in `target/r1-draft/`.
- Stale `tests/<file>.rs` doc comments remain in `crates/*/src` (spec forbids src edits).

## S-R2 (stopped, nothing recorded)

Started at 17:56 (ambient load 4.6-5.0, then 26 when T1 began), killed by pid after the stop message.
No valid row. The /tmp copy dir `/tmp/r1-s2.4qVQjm` still exists (rm -rf was blocked by the
safety check; the owner removes it: `rm -rf /tmp/r1-s2.4qVQjm`). Machine rests at load ~5, so rows
may be NOT VERIFIED; close Chrome etc. before the run.

## Next action (tomorrow)

1. `cd ~/Documents/inkterm && git status --short` (expect Part A files + .gitignore + spec).
2. Owner/coordinator: review Part A diff (`target/step1-part-A.patch`) and commit it (no trailer).
3. Quiet machine (`uptime` load1 < 5, no cargo/rustc), then S-R2: `rm -rf /tmp/r1-s2.4qVQjm`; rebuild
   copies per spec 5.2 (scripts: `target/r1-s2-run.sh`, dir in `target/r1-s2-dir.txt`; recreate
   with the mktemp/rsync/sed steps of 5.2), run, decide Part B.
4. Part C: S-R1a-d (nextest), install `target/r1-draft/.config/nextest.toml` and
   `target/r1-draft/test-run.sh` (draft only), run.sh nextest parser, fixtures, `audit_a016`.
5. Part D docs + PERF.md, AC-9 timings, AC-7 final `ci full`. Patches per part:
   `target/r1-mkpatch.sh <X> <prev>`.

## Open decisions

None. (Spec defects above were resolved by the smallest change.)

## Approvals still valid

Four step-1 commits A-D, given by the owner via the coordinator; each lands after its own acceptance
and an independent review, no trailer, no `.gitignore`, no push.
- 10:53 S-R1 session started; S-R1a script target/r1-s1/a.sh running (scratch config via --config-file, tree .config/ untouched)

## S-R1 (2026-12-03, session of the S-R1 spikes; scratch under target/r1-s1/, no tree file touched)

- S-R1a DONE: nextest 0.9.152; spec 6.2 config accepted via --config-file; all 6.3 flags accepted. Workspace list 1753 run + 50 ignored = 1803 (= 1798 + 5 arch_rules). Soak selection: 5 tests, ignored 0 (`test-ignored: 0`). Unit `--lib --bin inkterm` ignored 4, `--bins` also 4. Bad `required` -> rc 92, bad `status-level` -> rc 96. Log `target/r1-s1/a.log`.
- S-R1b DONE: 3 runs `--profile ci --no-fail-fast`, all rc=0, `1753 tests run: 1753 passed, 50 skipped` (1753 + 50 = 1803 = 1798 + 5 arch_rules). Walls 114/115/130 s at load1 10-13 on 10 cores (not a D-R0-26 measurement). No test group. First attempt failed `t_lottie::assets_notice` only because my spike TMPDIR was inside the git work tree (the "nogit" case needs a TMPDIR outside any work tree; ci's is). Logs `target/r1-s1/b*.log`.
- S-R1c DONE (real 0.9.152 text; logs `target/r1-s1/c-*.log`, generator `target/r1-s1/mkfix.py`). Grammar for the 6.4 parser:
  * Summary line (once, before the repeated failures): `     Summary [   0.017s] 5 tests run: 5 passed, 6 skipped`; singular `1 test run`; a zero count is omitted (`0 tests run: 0 passed, 11 skipped`, no `failed`); `2 tests run: 1 passed, 1 failed, 9 skipped`; slow tests add `(1 slow)` after `passed`; **a timeout is counted as `1 timed out`, not `failed`** (`1 test run: 0 passed, 1 timed out, 10 skipped`) so `failed` must also sum `timed out`. `skipped` mixes ignored + filtered (D-R1-27 holds).
  * Fail lines are printed twice: in stream and again after the Summary (final-status-level = fail): `        FAIL [   0.008s] (2/2) fx-term::it t_bad::forced_failure`, `     SIGABRT [   0.017s] (1/2) <id> <test>`, `     TIMEOUT [   2.004s] (1/1) ...` (also `TERMINATING [> 2.000s]` before it). The parser must dedupe (take only lines after the Summary line, or only before) or counts and fail records double.
  * Subject = binary id and test name separated by a SPACE: `inkterm-app::bin/inkterm shell_inject_pty::x`, `fx-term::it t_ref::sgr`, lib unit tests `fx-term tests::unit_ok`; the spec's `<binary-id>::<test>` join is a parser choice (a `bin/` id is `crate::bin/<name>`).
  * Slow: `        SLOW [> 60.000s] (───) <id> <test>` (no counter, `───`), then the PASS line.
  * Captured output block: `  stdout ───` / `  stderr ───` (box char U+2500), body indented 4 spaces; a test's own `eprintln!` skip line is in the stderr block: `    skipped: ZDOTDIR is set in the test environment (run with env -i)`; on its own line (never glued to `test x ... `), so `^[[:space:]]*skipped: ...` matches. SIGABRT block ends `    (test aborted with signal 6: SIGABRT)`; timeout `    (test timed out)`.
  * No match: `Starting 0 tests across 1 binary (660 tests skipped)`, `Summary [...] 0 tests run: 0 passed, 660 skipped`, then stderr `error: no tests to run`, **exit 4** (an empty selection fails the stage even without the parser). Failed run: exit 100 plus `error: test run failed`. No ANSI escapes when not a tty.
  * Fixtures written, untracked (not staged): scripts/ci/fixtures/fixture-nx-{pass,fail,crash,silent,notests,mismatch}.sh.
- S-R1e re-run: `cargo test --workspace --lib --bins --no-run` = 13 Executable lines; `--lib --bin inkterm` = 9. The 4 extra: bin gen_sounds, trim_sounds (inkterm-audio), inkterm-mux main.rs, echo_loop (inkterm-term) = the `test = false` bins. nextest list `--lib --bins` also lists them (as `crate::bin/<name>` suites with 0 tests). D-R1-31 applies.
- S-R1d DONE (informational, NOT D-R0-26: load1 5-12 on 10 cores; logs `target/r1-s1/d1-nx.log`, `d.log`; `scripts/test-run.sh` draft copied to `target/r1-s1/test-run-spike.sh` with `--config-file`): `test` stage nextest 130/116/117 s vs fallback cargo test 76/74/74 s; `test-unit` nextest 30/29/30 s vs fallback 37/36/37 s. nextest is SLOWER for the full suite here (~1.6x: 1753 single-test processes), faster for unit (~0.8x). Spec defect: S-R1d's `CI_PATH` holding only the symlink dir has no bash/awk/grep (rc 127); it must also list /usr/bin:/bin:/usr/sbin (nextest lives in /opt/homebrew/bin, so excluding that dir still hides it).
- S-R1 summary: a PASS, b PASS (3/3), c fixtures written, d recorded, e D-R1-31 applies. Plan changes for C: parser must (1) count `timed out` in failed, (2) dedupe the repeated FAIL/SIG*/TIMEOUT lines after Summary, (3) join subject as `<binary-id> <test>` with a chosen separator, (4) expect exit 4 + `error: no tests to run` for an empty selection, (5) `test-ignored: 0` for the soak line (5 soak tests, 0 ignored), (6) `ignored` count unit = 4. Spec text "run count + ignored = 1798" is now 1803 (Part A added 5 arch_rules tests).
- 2026-12-03 11:43:37 Part B started (HEAD 128ae48). live app pid 14706 untouched; old target/step1-s2 outputs moved to target/step1-s2-old (aborted earlier run, never reused)
- 11:44:07 S-R2 started: copies /tmp/r1-s2.UE6dmA, driver pid 55486 (nohup), rounds 1-3, out target/step1-s2/
- 11:49:55 STOP: S-R2 P0-r1 rc=2: copies have no target/ dir (rsync --exclude target), timings.sh mktemp fails -> empty T1/T2/T3-T7 values. Spec 5.2 step 1 lacks mkdir target. Driver killed by pid.
- 11:50:59 D-R1-107/108 read; driver matches D-R1-108. Fresh copies /tmp/r1-s2.2QGpoE (with target/); stale: /tmp/r1-s2.4qVQjm, /tmp/r1-s2.UE6dmA. Restarting S-R2 rounds 1-3
- 12:54:46 S-R2 DONE: 28/28 rows ok, decision no change (P1 T1 -9.6 T6 0.0; P3 T1 -23.9 T6 -1.4). Table in spec sec 12. No commit B (D-R1-66); spec rides with C
