# Automated test runs (`just ci`, git hooks, T-CI) - specification draft

Status: **draft for review** (2026-11-20; revised after the first Opus review, 16 findings). This file is the detailed annex; `SPEC.md` section 10
("`just ci` and git hooks", suite T-CI) carries the summary. Decisions D250..D264 (D1..D249 are
used; D261..D264 from Amendment 1, section 16); the rows in section 13 are byte-identical with
`docs/DEVIATIONS.md`. Amendment 1 (2026-11-20) also brings sections 2..11 in line with the
implementation (`scripts/ci/run.sh`, the ground truth) and its code review.

Owner request (2026-11-20, verbatim): "test-leri tam avtomatlashdir ki her defe token istifade
olunmasin". Meaning in this spec: tests are run and judged by tooling, not by an agent reading
logs; an agent reads one short summary file and opens a log only when a stage failed.

Claims marked "(verified ...)" were checked in this repository on 2026-11-20 at `a6fbf4b`;
"unverified - builder must check" marks the rest. Durations are estimates until T-CI-12 records
measured values.

---

## 1. Summary

- `just ci` runs every automatable gate (format, clippy, all unit and integration tests, T-ESC,
  licences, the guards, every `e2e-*` recipe, T-BENCH) isolated from the owner's environment,
  writes one log per stage and a summary `target/ci/last.txt` of at most stages + 19 lines (39
  today), and exits
  non-zero when anything failed. All stages run even after a failure (D250).
- `just ci fast` is the quick subset (format, workspace clippy, unit tests) for the pre-commit
  hook; `just ci` (`full`) is the pre-push hook (D255).
- Agents read `target/ci/last.txt` only, and a log only for a `fail` line, as a ranged read (D259).
- The flaky IPC test is fixed without timeouts (D256); test temp dirs are RAII and leaks fail
  the stage (D257); the GitHub workflow runs the same driver but stays inert until the
  repository is published (D258). The tooling has its own acceptance tests, T-CI (D260).

## 2. `just ci` (D250, D251)

### 2.1 Entry point

`just ci [profile] [stage...]`:

- `profile` is `full` (default) or `fast`. `fixtures` exists for T-CI only (D260).
- With stage names, only those stages of the profile run, in profile order; the header shows
  `subset=1`. An unknown profile or stage name is a driver error (exit 2).
- The recipe `ci profile="full" *stages` is a one-line call of `scripts/ci/run.sh "$@"` under
  the justfile's `set positional-arguments` (verified: `justfile:4`, `justfile:25-26`), so every
  argument reaches the driver as one word; all logic is in the
  script (bash 3.2 compatible, `/bin/bash`; macOS base tools, Homebrew `just`, `cargo`,
  `cargo-deny`; `perl` only where bash lacks a feature; no new tool, no Python).
- Every stage is exactly one `just <recipe>` (the T-CI fixture stages of section 11 excepted): the justfile stays the single place where a command
  line is written, and a stage name is the recipe name.
- Stages run sequentially; there is no fail-fast: every stage of the profile runs, then the
  driver writes `last.txt` and exits.

Exit codes:

| Code | Meaning | `last.txt` |
|---|---|---|
| 0 | every stage PASS or SKIP | written, `PASS` |
| 1 | at least one stage FAIL | written, `FAIL` |
| 2 | driver error, nothing judged: before the lock (not run at the repository root, `fixtures` without `INKTERM_CI_FIXTURES=1`, own start time unreadable, lock held or not taken) or after it (unknown profile or stage, run-directory `mkdir` failed, `mktemp` failed) | before the lock: not written (another run may own the file), like "lock held"; after it: written with `ERROR reason=usage`, `reason=rundir` (the driver is being changed to write it; today it exits 2 without a line, `scripts/ci/run.sh:802`) or `reason=mktemp`; the reason always goes to stderr (verified: `scripts/ci/run.sh:168-171, 202, 768-773, 776-790, 806`) |
| 130 | interrupted (SIGINT / SIGTERM to the driver) | written, `ABORTED`; the running stage's process group is stopped and the stage is FAIL `reason=interrupted` |

Single run per checkout (D250): the driver takes the lock `target/ci/.lock` with an atomic
`mkdir`, writes `<pid> <start time>` into `target/ci/.lock/pid` (start time from
`ps -o lstart= -p <pid>`), and removes the directory on exit (trap). A driver that cannot read
its own start time exits 2 before it touches the lock. After writing the pid file the driver
reads it back; if the write failed or the content is not its own `<pid> <start time>`, it removes
the lock directory only when that is empty (`rmdir`; a lock holding another pid is never
removed) and exits 2 (verified: `scripts/ci/run.sh:201-202, 223-232`). When `mkdir` fails:

- the pid file exists, a process with that pid is alive and `ps -o lstart= -p <pid>` equals the
  stored start time: held, exit 2 ("another ci run (pid N) is active");
- the pid file is missing and the lock directory is younger than 10 s (another driver is between
  `mkdir` and writing its pid): held, exit 2;
- otherwise (dead pid, reused pid with another start time, or an old directory without a pid
  file): stale. The driver runs `mv target/ci/.lock target/ci/.lock.stale.$$` (atomic; if the
  `mv` fails another driver won the race and this one exits 2). It then re-reads the pid file of
  the moved directory: if its content differs from what it judged stale (another driver took the
  lock in between), it moves the directory back (`mv target/ci/.lock.stale.$$ target/ci/.lock`)
  and exits 2; otherwise it removes the moved directory and tries `mkdir` once more.

Agents never delete the lock (D259); the driver handles stale locks itself. Separate worktrees
have separate `target/` directories and do not share the lock. `just check` is unchanged (D250).

### 2.2 Stages

Columns: recipe (= stage name), what it runs, capability it needs (section 5), hard timeout,
duration estimate on a warm `target/` (Apple Silicon laptop; unverified - T-CI-12 records the
measured values in `docs/TESTING.md`). A cold `target/` adds roughly 5-10 minutes of compiling,
mostly in the first stage that builds each profile; the timeouts allow for it.

`full` (default; pre-push):

| # | Stage | Runs | Needs | Timeout | Estimate |
|---|---|---|---|---|---|
| 1 | `ci-meta` | static checks of the tooling itself (2.3) | - | 120 s | 2 s |
| 2 | `ci-selftest` | T-CI fixtures (section 11; no cargo) | - | 300 s | 15 s |
| 3 | `fmt-check` | `cargo fmt --all -- --check` | - | 120 s | 3 s |
| 4 | `clippy` | the three lines of `just clippy` (workspace; `soak`; `e2e-hooks`) | - | 1800 s | 1-2 min |
| 5 | `test` | `just test` with `--no-fail-fast`, both lines run before it fails (D251): every unit and integration test (no library has doctests, `doctest = false`), incl. T-REF, T-PRE, T-KEY, T-GOLD (pixel comparisons skipped only with `INKTERM_SKIP_PIXEL_GOLDENS=1`), T-CONTRAST, `t_sh`, the real-PTY tests | - | 1800 s | 3-5 min |
| 6 | `esc` | T-ESC (needs `tools/esctest2` from `just setup`; missing is FAIL, as in `just check`) | - | 900 s | 1-2 min |
| 7 | `deny` | `cargo deny --offline check licenses bans sources` | - | 300 s | 5 s |
| 8 | `single-pane-guard` | `cargo check` + `cargo tree` feature guard | - | 900 s | 10 s |
| 9 | `net-guard` | SEC-7 dependency-tree and source guard | - | 300 s | 5 s |
| 10 | `fuzz-check` | type-check of `fuzz/` with the pinned nightly; its own `SKIPPED` without it (D130) | - | 900 s | 30 s (or SKIP) |
| 11 | `wanderer-hook-guard` | release build of `hook_guard`: no e2e hook in a default release build | - | 1800 s | 1-3 min |
| 12 | `e2e-fall` | T-FALL real path, hidden | gui | 600 s | 30 s |
| 13 | `e2e-lamp` | T-LAMP real path, hidden (D245) | gui | 600 s | 45 s |
| 14 | `e2e-wanderer` | T-WAN real path, hidden, `e2e-hooks` | gui | 600 s | 45 s |
| 15 | `e2e-mark` | T-MARK `mark_idle` real path, hidden, `e2e-hooks` (`docs/specs/result-mark.md` D208) | gui | 600 s | 30 s (unverified) |
| 15b | `e2e-actor` | T-ACT real path, hidden, `e2e-hooks` (`docs/specs/ai-motion.md` section 5) | gui | 600 s | 25 s |
| 16 | `e2e-sidebar` | T-SB-E2E `sidebar_e2e` (`docs/specs/sidebar.md` FR-SB-16, section 7): the workspace sidebar real path, hidden (`--bench-hidden`, `--no-flicker`), `e2e-hooks`, hook `INKTERM_SIDEBAR_E2E=script:<name>`: statuses and elapsed text from real zsh PTYs with OSC 133, two and three workspaces, 0 frames / applies / recomputes over 5 s idle (sidebar shown), no view built while hidden, a child keeps its pid when its tab moves to another window | gui | 600 s | 1 min (measured: 4 tests 17 s) |
| 17 | `e2e-si` | shell integration without an rc edit: real binary, hidden, default login zsh with a temporary `ZDOTDIR` (`shell_integration.inject`), `e2e-hooks` | gui | 600 s | 30 s (unverified) |
| 18 | `e2e-settings` | T-SET offscreen `NSWindow` | gui | 600 s | 20 s |
| 19 | `e2e-sound` | real audio engine on the real device at volume 1e-4 (no device: FAIL) | - | 300 s | 10 s |
| 20 | `e2e-audit` | functional audit 2026-11 real path, hidden, `e2e-hooks`, release: `audit_e2e_settings` + `audit_e2e_features`, `--skip deferred_` (deferred items stay out; `docs/audit/`) | gui | 900 s | 1-2 min (unverified) |
| 21 | `e2e-hotkey` | D119 hotkey panel lifecycle (shows a real panel for about 2 s) | gui, visible | 600 s | 30 s (default SKIP) |
| 22 | `bench` | T-BENCH, `tests/tools/bench.sh` in its default hidden mode; the max frame gap row is load-gated (D261, section 16); the settings drag rows (P-5, `docs/PERF.md` "Live settings drag", now including `sidebar.width`) run a second release binary built with `e2e-hooks` (`target/bench-e2e`); an informational hidden key-latency row (`docs/specs/refactor-step0.md`) uses the same binary | gui | 1800 s | 6-9 min |
| 23 | `bench-wanderer` | T-BENCH `wan_cpu` (FR-WAN-8), release; an honest FAIL until the M9 WP2 GPU port (D195 status, section 16) | gui | 1200 s | 3-4 min |
| 24 | `bench-mark` | T-BENCH `mark_cost` (FR-MARK-9, D241), release, hidden, median of 5 rounds against 150 ms | gui | 1200 s | 2-4 min (unverified) |
| 24b | `bench-actor` | T-BENCH `actor_cpu` (`docs/specs/ai-motion.md` section 4), release, hidden, 3 rounds, step median against 0.50 ms | gui | 1200 s | 1 min |
| 25 | `bench-sidebar` | T-BENCH `sb_cpu`, `sb_mem`, `sb_mem64` (FR-SB-15, FR-SB-16 R6 and R7, D264), release, hidden, `--no-flicker`, `e2e-hooks`: 5 rounds of shown vs hidden (60 s warm-up + 60 s measured, both runs of a round at once), CPU <= 0.3% of one core and <= 2 frames, memory delta <= 2 MB; 64 panes <= 40 MB per additional pane, 0 frames idle | gui | 1500 s | 12-13 min (unverified) |
| 26 | `bench-stroke-gpu` | T-BENCH `stroke_gpu` (FR-MARK-9), headless Metal; its early-return skip lines are FAIL, except unusable timestamps: SKIP with `proxy=` (5) | - | 900 s | 1 min |
| 27 | `bench-session-prov` | PROVISIONAL T-BENCH `session_provisional` (`docs/specs/session-server.md` D-SS-73): replay serialise + apply and a flood-resize step, in-process; a miss is WARN, never FAIL; the summary line carries `provisional=session-prov warn= discarded= loadavg=` | - | 900 s | 5 s |
| 28 | `e2e-reopen` | T-APP-REOPEN `reopen_e2e` (D-APP-REOPEN-1): the real binary, hidden, `e2e-hooks`, closes its last window the way the red X does and the Dock reopen request must open one again | gui | 600 s | ~27 s (measured once) |
| 29 | `e2e-wake` | T-WAKE `wake_e2e` (`docs/specs/refactor-step3.md`): the real binary, hidden, `e2e-hooks`, two windows; an `echo` loop in one window's real `/bin/sh`; a pane wakeup must serve only the window that holds the pane; from refactor step 3 Part B also T-KEY: a real key in a two-pane window marks only the focused pane | gui | 600 s | 15 s (unverified) |
| 30 | `e2e-window` | T-WIN `window_e2e` (`docs/specs/bugfix-1.md` section 4): the real binary, `e2e-hooks`, the hook `INKTERM_WINDOW_E2E=<scenario>` runs a script of actions and AppKit events against the first window. Always the `hidden_*` tests (hidden window, D133). With `CI_VISIBLE=1` (passed through to this stage only) also the `visible_*` tests: a window on screen, in front and key for a few seconds per test, events through the application's queue; the recipe fails on a locked screen (`IOConsoleLocked`). Never touches the pointer or the keyboard of the machine | gui | 600 s | ~70 s hidden (measured once), visible part unverified |
| 31 | `mux-guard` | AC-1.5 (`docs/specs/session-server.md` section 7): no GUI crate in the `inkterm-mux` dependency tree; the release `inkterm-mux` links no AppKit / Metal / WebKit / QuartzCore and carries no test hook (`INKTERM_MUX_TEST_PROTO`) | - | 900 s | 20 s (unverified) |
| 32 | `e2e-session` | T-SS-E2E `session_e2e`: the real binary hidden with the real `inkterm-mux` beside it, `e2e-hooks`: attach, detach, reboot restore, agent resume, older-server prompt | gui | 900 s | 3-4 min (measured: 24 tests about 200 s) |
| 33 | `bench-session` | T-BENCH `ss_resize` hard gates (D-SS-73 d): flood resize delta and absolute p95, resync frame p95; FAIL on a MISS on a quiet machine, NOT VERIFIED (exit 0) under load | - | 1800 s | 1-2 min (unverified) |

Estimated total, warm: about 34-46 minutes with `e2e-mark`, `bench-mark`, `e2e-sidebar` and `bench-sidebar` (unverified; the sidebar stages add about 13 minutes, `docs/specs/sidebar.md` section 7).

`fast` (pre-commit):

| # | Stage | Runs | Timeout | Estimate |
|---|---|---|---|---|
| 1 | `fmt-check` | as above | 120 s | 3 s |
| 2 | `clippy-fast` | new recipe: `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` (the first line of `clippy`) | 900 s | 20-40 s |
| 3 | `test-unit` | `just test-unit` through `scripts/test-run.sh unit`: cargo-nextest 0.9.152 (profile `ci`, `--workspace --lib`) or, when it is not installed, `cargo test --workspace --locked --offline --lib --no-fail-fast -- --nocapture` (unit tests in `src/`, no `tests/` targets, no doc tests) | 900 s | 30-60 s |

Budget of `just ci fast`: median <= 120 s over 3 runs on a warm `target/` after
`touch crates/inkterm-app/src/ipc.rs` (the largest crate rebuilds). `--workspace --lib` selects
the unit tests of all nine crates: `inkterm-app` has a library target since refactor step 2
(D-R2-9), and no binary is a test target (`arch_rules` R-T3).

Decisions on the stages the coordinator asked about (D251):

- `esc`, `deny`, `single-pane-guard`, `net-guard`: in `full`. They are `just check` gates, run
  offline, and cost under two minutes together; leaving one out would make `just ci` weaker than
  `just check`.
- `fuzz-check`: in `full`. It is the only check that the fuzz crate still compiles against the
  workspace API (D130); without the pinned nightly it prints `fuzz-check: SKIPPED - ...` and
  exits 0, which the driver reports as SKIP (reason `recipe`), unless the nightly is in fact
  installed (then FAIL, section 5). It is the one stage that puts rustup on its own
  `PATH` (its recipe does that, D103); `CI_PATH` itself stays rustup-free.
- `wanderer-hook-guard`: in `full`. It is the only proof that a default release build carries no
  e2e hook; it shares release artefacts with the bench stages that follow.
- Not in ci (D251): `audit` (network; milestone record), `soak` / `soak-smoke` (5 minutes to
  8 hours; milestone runs, T-SOAK), `vttest` (optional Homebrew tool; sections 4, 5, 7, 9, 11 are
  manual), `fuzz`, `check-long`, `fuzz-gate` (2 minutes to 3 hours of fuzzing), `latency-owner`
  (the owner types), `bench-cat` (part of `bench`), `bench-proto` (prints numbers, no gate),
  `shots*`, `bundle`, `dist`, `icon`, `esc-lists`, `setup`, `run`, `proto`.

### 2.3 `ci-meta`

A new recipe running `scripts/ci/meta.sh`; it fails (with one `fail` line per finding) when:

1. **Recipe coverage.** A recipe from `just --summary` whose name starts with `e2e-` or `bench`
   is neither a `full` stage nor on the exclusion list in `scripts/ci/run.sh` (today `bench-cat`,
   `bench-proto`, each with a one-line reason). Today the justfile has `e2e-fall`, `e2e-hotkey`,
   `e2e-audit`, `e2e-lamp`, `e2e-settings`, `e2e-sound`, `e2e-wanderer`, `bench`, `bench-cat`, `bench-proto`,
   `bench-stroke-gpu`, `bench-wanderer` (verified: `just --summary`); `e2e-mark` and `bench-mark`
   (`docs/specs/result-mark.md` D208) are `full` stages since M9 WP1e, `e2e-sidebar` and
   `bench-sidebar` (`docs/specs/sidebar.md` WP-SB10) and `e2e-reopen` (D-APP-REOPEN-1) since M10, `e2e-wake` (`docs/specs/refactor-step3.md`) since refactor step 3, `e2e-window` (`docs/specs/bugfix-1.md`) since bugfix-1 (verified: `scripts/ci/run.sh`
   `FULL_STAGES`).
2. **Workflow pins.** A `uses:` in `.github/workflows/*.yml` is neither `<owner>/<repo>@<40 hex>`
   nor a `<SHA_...>` placeholder (a tag or branch ref such as `@v4` or `@master`). Placeholders are
   reported as a count (`placeholders=N` on the stage line), not as a failure, until activation
   (D258).
3. **Hooks.** `scripts/hooks/pre-commit` or `scripts/hooks/pre-push` is missing; or it is tracked
   and its index mode is not 100755 (`git ls-files -s`); or it is untracked and not executable in
   the working tree. An untracked hook that is executable is accepted until it is tracked.
4. **Temp dirs.** A `temp_dir()` call (the pattern matches both `std::env::temp_dir()` and
   `env::temp_dir()`, i.e. `\btemp_dir\(\)`) in `crates/` that is not listed (path and reason) in
   `scripts/ci/temp-dir-allow.txt` (D257).

## 3. Isolation (D252)

Every stage, not only the e2e stages, runs as:

```
</dev/null env -i PATH="$CI_PATH" HOME="$S/home" XDG_CONFIG_HOME="$S/home/.config" \
  XDG_DATA_HOME="$S/home/.local/share" XDG_STATE_HOME="$S/home/.local/state" \
  XDG_CACHE_HOME="$S/home/.cache" TMPDIR="$S/tmp/" CARGO_HOME="$REAL_CARGO_HOME" \
  RUSTUP_HOME="$REAL_RUSTUP_HOME" CARGO_NET_OFFLINE=true CARGO_TERM_COLOR=never \
  http_proxy=http://127.0.0.1:9 https_proxy=http://127.0.0.1:9 HTTP_PROXY=http://127.0.0.1:9 \
  HTTPS_PROXY=http://127.0.0.1:9 ALL_PROXY=http://127.0.0.1:9 \
  USER="$USER" LOGNAME="$LOGNAME" LANG=en_US.UTF-8 RUST_BACKTRACE=1 \
  [INKTERM_SKIP_PIXEL_GOLDENS=...] [RUSTUP_TOOLCHAIN=...] \
  just <stage>
```

- Stdin is `/dev/null`: no stage can wait for input or read the caller's terminal.
- `CI_PATH` defaults on the owner's machine to `/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin`
  (`/usr/sbin` holds `sysctl`, which `bench.sh` uses): Homebrew `cargo`, `rustc` 1.98.1,
  `just`, `cargo-deny` (verified: `which -a` lists only `/opt/homebrew/bin` for all four, `rustc -V`
  = `1.98.1 (Homebrew)`); rustup and `~/.cargo/bin` are not on it. The hosted runner overrides it
  (D258).
- `$S` is a fresh per-stage directory `"$ROOT/<nn>"` under one `ROOT=$(mktemp -d /tmp/ikci.XXXXXX)`
  per run (short, so `$TMPDIR/<test dir>/ipc.sock` stays under the 104-byte `sun_path`; about 40
  bytes of prefix). `$S/tmp` and `$S/home` are created empty with mode 0700. After the stage and
  its leak check (8.3), `$S` is removed; `ROOT` is removed by the exit trap.
- `REAL_CARGO_HOME` = `${CARGO_HOME:-$HOME/.cargo}` and `REAL_RUSTUP_HOME` =
  `${RUSTUP_HOME:-$HOME/.rustup}`, resolved before `env -i`: the crate cache is read offline; the
  real home is not otherwise reachable.
- The pass-through list is fixed in the script (`INKTERM_SKIP_PIXEL_GOLDENS`, `RUSTUP_TOOLCHAIN`),
  copied only when set; nothing else from the caller's environment reaches a stage (no
  `SSH_AUTH_SOCK`, no tokens, no `INKTERM_*` debug hooks, no `INKTERM_BENCH_GUI_FLAGS`, so
  `bench.sh` keeps its hidden default).
- No network: every cargo call already has `--offline`; `CARGO_NET_OFFLINE=true` covers any that
  does not. The proxy variables (both spellings) point at a closed local port so a tool that
  honours them fails fast; this is defence in depth only, not the control (a tool may ignore
  proxy variables). `sandbox-exec` is not used (deprecated, and its effect on the
  window-server and Metal connections of the e2e stages is unknown).
- Windows: the e2e and bench recipes already use `--bench-hidden` or an offscreen `NSWindow`
  (verified: justfile comments of `e2e-fall`, `e2e-lamp`, `e2e-wanderer`, `e2e-settings`;
  `tests/tools/bench.sh:7-13`). `e2e-hotkey` shows a real panel for about 2 s (verified:
  `docs/TESTING.md:475`, `crates/inkterm-app/tests/hotkey_lifecycle.rs:7-10`), so it runs only with
  `CI_VISIBLE=1` (capability `visible`, section 5) and stays SKIP by default. Follow-ups: (a) make
  the hotkey panel offscreen in the lifecycle hook so D119 runs automatically (then the `visible`
  condition is removed); (b) until then, run `CI_VISIBLE=1 just ci full e2e-hotkey` once per
  milestone and record it in `docs/TESTING.md`.
- Processes: the driver runs each stage with job control on (`set -m`), so the stage is the leader
  of its own process group. Timeout or interrupt: `kill -TERM -- -<pgid>`, 10 s grace, then
  `kill -KILL -- -<pgid>`. Shells spawned on PTYs by the app under test are in their own sessions;
  they get SIGHUP when the app's PTY master closes. Nothing is ever signalled by name
  (no `pkill`, `killall`).
- Live app: the stage `TMPDIR` replaces the real `$TMPDIR`, so `ipc::default_dir()`
  (`std::env::temp_dir()/inkterm-<uid>`, `crates/inkterm-app/src/ipc.rs:337-338`) resolves inside
  `$S/tmp` and can never reach the live instance's socket.
- User defaults: `NSUserDefaults` does not follow `HOME`. The live app's domain
  `dev.inkterm.Inkterm` (`assets/macos/Info.plist:14-15`, verified) is never touched: test and
  debug binaries are unbundled, so they write their own per-binary domains, which is allowed.
  A test that writes a key removes it again, also on panic (a drop guard): today
  `secure_input::tests::menu_state_persists_in_the_user_defaults`
  (`crates/inkterm-app/src/secure_input.rs:372-387`, verified) removes its scratch key only at the
  end of a passing run (`:386`), so it gets a guard that removes the key on drop. T-CI-9 checks the
  owner's state before and after a full run.
- One known cost: `env -i` changes the environment compared with an interactive shell, so a
  build script that tracks an environment variable may rebuild once when switching between
  `cargo` in a shell and `just ci`. Inside ci the environment is constant; T-CI-13 checks that a
  second `just ci fast` compiles nothing.

## 4. Results (D253)

### 4.1 Files

- `target/ci/<run>/<stage>.log`: the stage's complete stdout and stderr, interleaved as written,
  never truncated (line numbers in `last.txt` stay valid). `<run>` =
  `$(date -u +%Y%m%dT%H%M%SZ)-<driver pid>` (unique even for two runs in one second).
- `target/ci/<run>/last.txt`: the summary of that run; `target/ci/last.txt`: a copy of the newest
  one, written as `last.txt.tmp` and renamed (never half-written). There is no `latest` symlink:
  the `logs` line of `last.txt` names the run directory.
- `target/ci/.lock/`: the run lock (2.1).

### 4.2 `last.txt` format

Space-separated fields, one record per line, the first word names the record, so
`grep -E '^(ci|fail)' target/ci/last.txt` gives the verdict and every failure. No colour, no
padding, no tabs; values never contain spaces (a subject's spaces become `_`); every line is cut
at 200 characters.

```
ci <profile> <RESULT> run=<run> sha=<short-sha> dirty=<0|1> t=<sec>s pass=<n> fail=<n> skip=<n>[ subset=1]
stage <name> <PASS|FAIL|SKIP> t=<sec>s[ <key>=<value>...]
fail <stage> <kind> <subject> <log>:<line>
fail <stage> more <n> <log>
fail all more <n>
logs target/ci/<run>/
```

- Line 1: `RESULT` is `PASS`, `FAIL`, `ABORTED` or `ERROR` (`ERROR` lines carry `reason=<token>`
  instead of the counts). `dirty=1` when tracked files differ from `HEAD`.
- One `stage` line per stage in run order. Keys by stage kind:
  - libtest stages (`test`, `test-unit`, `wanderer-hook-guard`, `e2e-*`, `bench-wanderer`,
    `bench-stroke-gpu`): `passed=`, `failed=`, `ignored=`, the sums of every
    `test result:` line in the log; under nextest (a log whose first `test-runner:` line starts with
    `test-runner: nextest `), `passed=` and `failed=` come from the nextest `Summary` lines
    (`failed` also counts `timed out` and every other count except `skipped`) and `ignored=` is the
    sum of the `test-ignored:` lines printed by `scripts/test-run.sh`; a stage whose log has a
    `test-runner:` line also carries `runner=nextest`, `runner=cargo-test` or
    `runner=cargo-nextest-mismatch:<ver>` after the counts (refactor step 1, D-R1-11, D-R1-27);
  - `fmt-check`: `files=` (number of `Diff in` files); `clippy`, `clippy-fast`: `errors=`
    (number of `error` diagnostics);
  - `esc`: `passed=`, `failed=`, `notrun=` from the harness line `T-ESC: N tests: ...`
    (`crates/inkterm-term/src/bin/esctest_harness.rs:229-234`, verified);
  - `bench`: `pass=`, `fail=`, `info=` (rows of `bench.sh`), `loadavg=<before>,<after>` and
    `cores=<n>` (D261), `latency-p50=<x>ms latency-p99=<y>ms latency-p999=<z>ms latency-n=<n> latency-lost=<l>` (and `latency=not-verified`) from the informational hidden key-latency line `bench-latency:` (`docs/specs/refactor-step0.md`; never changes the stage status), `mem=<median>MB peak=<max>MB gpu=<MB>|n/a runs=<n> unsettled=<k>` (D264: the
    median steady phys_footprint of the 100x30 memory row, the largest transient peak, the
    "Owned physical footprint (unmapped) (graphics)" category or `n/a` when it is missing, the
    valid runs, the unsettled runs; verified: `scripts/ci/run.sh:580-588`), `provisional=<token>[,<token>...]` when a row is PROVISIONAL: `fuzz-load`
    when `bench.sh` marked its rows for a fuzz run (statuses kept), `max-frame-gap` for the
    load-gated row of D261 (replaces the former `provisional=1`); a row whose status is
    `PROVISIONAL` (D261) counts in none of `pass=`, `fail=`, `info=`, while a fuzz-load mark keeps
    the row's status and its count;
  - `ci-meta`: `placeholders=`;
  - SKIP: `reason=<token>`: `declared`, `gui`, `visible`, `recipe`, `timestamps` (with
    `proxy=<ms>`), `no-agx` (the GPU-time bench of D262, once built);
  - FAIL also carries `reason=` when the cause is not the recipe's exit code alone: `timeout`,
    `interrupted` (the stage that was running when the driver got SIGINT / SIGTERM), `leak`,
    `unexpected-skip`, `crash`, `no-tests` (section 5), `insufficient-runs` (fewer than 3 valid runs: the memory rows of D264,
    `scripts/ci/run.sh:584-588`, and the GPU-time bench of D262; section 16), `provisional` (a
    PROVISIONAL max frame gap row of D261 under `CI_STRICT=1`, `scripts/ci/run.sh:596-601`), `runner` (`CI_STRICT=1` and `runner=cargo-test` or `runner=cargo-nextest-mismatch:<ver>`, refactor step 1, D-R1-28);
  - `leaks=<n>` on any stage whose leak check found entries.
- The fail block: only for FAIL stages, in stage order, at most 5 `fail` lines per stage and at
  most 15 in all. Overflow: only the first stage that overflows gets its own
  `fail <stage> more <n> <log>` line; every later overflow (of another stage, or of the 15 total)
  is folded into one `fail all more <n>` line at the end. The `more` lines count toward the
  block, which is at most 17 lines (15 + at most 2 `more` lines). `<log>:<line>` is
  the repository-relative log path and the 1-based line of the evidence. Kinds and how they are
  found:
  - `test`: a line `test <name> ... FAILED`; subject `<binary>::<name>`, where `<binary>` comes from
    the nearest preceding `Running <src> (target/.../deps/<binary>-<hash>)` line (hash removed) or
    `Doc-tests <crate>` (`doc-<crate>`);
  - `hang`: a line `test <name> has been running for over 60 seconds` in a stage that timed out;
  - `clippy`: the ` --> <file>:<line>:<col>` line of an `error` diagnostic; subject `<file>:<line>`;
  - `fmt`: a `Diff in <file>` line; subject the file;
  - `esc`: a `T-ESC REGRESSION: <name>` or `T-ESC: <name> is in neither list` line;
  - `deny`: an `error[...]` line; subject the bracketed code and crate name;
  - `bench`: a `bench.sh` row whose status is `FAIL`; subject the row name;
  - `meta`: a `ci-meta` finding; subject the recipe, file or `uses:` value;
  - `leak`: subject the leaked entry name; `<log>:<line>` points at the driver's leak note it
    appends to the stage log;
  - `timeout`: subject `<limit>s`; the line of the driver's timeout note in the log;
  - `crash`: the recipe ended on a signal (exit status 128 + n, or a libtest
    `process didn't exit successfully: ... (signal: n, SIG...)` line); subject `signal=<SIGNAME>`;
    the line of that libtest line or of the driver's note;
  - `skip`: an early-return skip line the driver knows (section 5, `unexpected-skip`); subject the
    first word of that line after an optional libtest `test <name> ... ` prefix; the line of the
    skip message;
  - `exit`: `no-tests` (section 5) with subject `no-tests`; otherwise the stage failed and none of
    the patterns above matched, subject `code=<n>`; line = the last non-empty line of the log.
- Size: header 1 + one line per stage + fail block <= 17 + `logs` 1 = at most stages + 19 lines:
  39 for the 20 `full` stages today, 22 for `fast`; T-CI-6 asserts the bound.

Example (illustrative values, a `full` run with one failing test, one leak and two SKIPs):

```
ci full FAIL run=20261121T091502Z-48211 sha=a6fbf4b dirty=0 t=1384s pass=17 fail=1 skip=2
stage ci-meta PASS t=2s placeholders=8
stage ci-selftest PASS t=14s
stage fmt-check PASS t=3s files=0
stage clippy PASS t=84s errors=0
stage test FAIL t=297s passed=2131 failed=1 ignored=44 leaks=1
stage esc PASS t=71s passed=1012 failed=0 notrun=38
stage deny PASS t=5s
stage single-pane-guard PASS t=9s
stage net-guard PASS t=4s
stage fuzz-check SKIP t=1s reason=recipe
stage wanderer-hook-guard PASS t=118s passed=1 failed=0 ignored=0
stage e2e-fall PASS t=31s passed=1 failed=0 ignored=0
stage e2e-lamp PASS t=44s passed=2 failed=0 ignored=0
stage e2e-wanderer PASS t=41s passed=1 failed=0 ignored=0
stage e2e-settings PASS t=19s passed=1 failed=0 ignored=0
stage e2e-sound PASS t=8s passed=1 failed=0 ignored=0
stage e2e-hotkey SKIP t=0s reason=visible
stage bench PASS t=468s pass=14 fail=0 info=4 loadavg=2.31,2.87 cores=10
stage bench-wanderer PASS t=205s passed=1 failed=0 ignored=0
stage bench-stroke-gpu PASS t=52s passed=1 failed=0 ignored=0
fail test test inkterm::ipc::tests::stale_socket_is_replaced target/ci/20261121T091502Z-48211/test.log:18234
fail test leak inkterm-sh-zsh-é€_d-k3J9aQ target/ci/20261121T091502Z-48211/test.log:40112
logs target/ci/20261121T091502Z-48211/
```

A passing `fast` run:

```
ci fast PASS run=20261121T093020Z-50317 sha=a6fbf4b dirty=1 t=74s pass=3 fail=0 skip=0
stage fmt-check PASS t=2s files=0
stage clippy-fast PASS t=29s errors=0
stage test-unit PASS t=43s passed=1688 failed=0 ignored=31
logs target/ci/20261121T093020Z-50317/
```

### 4.3 Retention

After every run (PASS, FAIL, ABORTED; also ERROR once a run directory exists) the driver keeps
the newest 5 run directories and deletes the older ones, then stops. It deletes only entries of
`target/ci/` that are directories (never following symlinks) and whose name matches
`^[0-9]{8}T[0-9]{6}Z-[0-9]+$`; it never touches `.lock`, `.lock.stale.*` of a live driver,
`last.txt` or anything else. The T-CI output directory `target/ci-selftest.XXXXXX` (`mktemp -d`)
is removed by the self-test when every check passes and on INT / TERM; at its start the
self-test prunes `target/ci-selftest.*` directories older than 24 h, always keeping the newest 3
(verified: `scripts/ci/selftest.sh:13-21, 37, 474`).

## 5. SKIP vs FAIL (D254)

A stage is SKIP for exactly one of these reasons; everything else that does not exit 0 is FAIL:

| `reason=` | When | Stages |
|---|---|---|
| `declared` | the stage name matches `CI_SKIP` (comma-separated, `*` globs); `CI_SKIP_REASON` is printed in the stage log | any |
| `gui` | `launchctl managername` does not print `Aqua` (no logged-in GUI session, e.g. an ssh login). Verified: prints `Aqua` in this session; the value in an ssh session is unverified - builder must check | `e2e-fall`, `e2e-lamp`, `e2e-wanderer`, `e2e-mark`, `e2e-settings`, `e2e-hotkey`, `bench`, `bench-wanderer`, `bench-mark`, `e2e-sidebar`, `e2e-reopen`, `e2e-wake`, `e2e-window`, `bench-sidebar`, `e2e-session` |
| `visible` | `CI_VISIBLE` is not `1` | `e2e-hotkey` |
| `recipe` | the stage is on the driver's recipe-skip list (today only `fuzz-check`), exits 0, and its log has a line matching `^fuzz-check: SKIPPED - ` | `fuzz-check` |
| `timestamps` | the stage exits 0, libtest reports no failure, and its log has a line matching `^(test [^ ]+ \.\.\. )?stroke_gpu: skipped, unusable timestamps` (`t_stroke.rs:1773-1793`, verified: Apple GPUs often return begin and end stamps out of order, the test then prints a wall-clock proxy); the stage line carries `proxy=<ms>`, the `+<ms>` value of that line | `bench-stroke-gpu` |
| `no-agx` | the GPU-time bench (D262, section 16) finds no `AGXDeviceUserClient` entry of its own process (no Apple GPU driver, e.g. the hosted runner); never PASS | the D262 stage, once built |

Rules:

- There are no GPU, audio or load probes (coordinator decision after the review): the owner's
  laptop always has a GPU and an audio device, so a missing one makes the stage FAIL loudly; the
  hosted runner declares its skips (`CI_SKIP`, section 9).
- The `gui` probe runs once per run, before the first stage; its result goes into the log of each
  stage it skips. A passed probe never turns a failure into a SKIP: when the stage runs, its own
  exit code and output decide.
- The recipe-skip list in `scripts/ci/run.sh` holds, per stage, an anchored pattern and a "tool
  present" path glob. Unexpected recipe skip: if the glob matches (for `fuzz-check`:
  `$REAL_RUSTUP_HOME/toolchains/nightly-2026-11-15-*`, the pinned fuzz nightly, D103), the SKIP
  line is FAIL `reason=unexpected-skip`. A
  `SKIPPED` line in any stage that is not on the recipe-skip list is ignored for SKIP purposes
  (the exit code decides).
- Silent early-return skips: a test that returns early and is reported `ok` by libtest is FAIL
  `reason=unexpected-skip` (`fail <stage> skip ...`) when the driver finds its skip line. The
  driver keeps a list of anchored patterns per stage; today for `bench-stroke-gpu`:
  `skipped: no Metal adapter` (`crates/inkterm-render/tests/t_stroke.rs:57`) and
  `stroke_gpu: skipped, the adapter has no TIMESTAMP_QUERY` (`t_stroke.rs:1743`), both verified.
  Every such pattern, and the `timestamps` pattern, accepts an optional libtest same-line prefix
  `^(test [^ ]+ \.\.\. )?`: with `--nocapture --test-threads=1` (the `bench-stroke-gpu` recipe,
  `justfile:196`) libtest prints `test <name> ... ` without a newline, so the test's `eprintln!`
  lands on that line; the bare form on a line of its own still matches (verified:
  `scripts/ci/run.sh:89-100, 543`). Under nextest a skip line sits indented in the captured-output block,
  so for a nextest log each pattern's optional libtest prefix is replaced by `^[[:space:]]*`
  (refactor step 1, D-R1-55).
  The third early return of that test, `stroke_gpu: skipped, unusable timestamps` (`:1793`), is
  SKIP `reason=timestamps` with `proxy=<ms>` (table above; coordinator decision: SKIP, not PASS, so
  the run never claims a timestamp measurement it did not make). If the test itself reports a failure
  (libtest `failed` > 0 or a non-zero exit), the stage is FAIL whatever skip line it printed. A new
  early-return skip in a gated test is added to that list in the same change. The former
  follow-up (assert the budget against the calibrated proxy) is replaced by the GPU-time bench of
  D262 (section 16), which gates the FR-MARK-9 budget; the `timestamps` SKIP stays as a separate
  signal.
- Subjects of `test` records: libtest
  `<bin>::<test>`, `<bin>` being the deps file name without its hash; for the merged integration
  target of a crate (refactor step 1) that is `it::<module>::<test>` (e.g. `it::t_ref::sgr`):
  module stems are unique across crates (`arch_rules` R-T4), so the module names the crate; a
  failure in a shared helper module reads `it::common::...`. nextest prints a status line
  `FAIL [ <time>] (<i>/<n>) <binary-id> <test>` (also `SIG<name>`, `TIMEOUT`), e.g.
  `inkterm-term::it t_ref::sgr` or `inkterm-app x::y` (a library unit test), and repeats it after its
  `Summary`; the driver reads only the first copy and writes the subject
  `<binary-id>@<test>` (e.g. `inkterm-term::it@t_ref::sgr`).
- No tests: a libtest-kind stage (4.2) that would otherwise PASS but whose log has no
  `test result:` line, or whose `passed` + `failed` sum is 0, is FAIL `reason=no-tests`
  (`fail <stage> exit no-tests <log>:<last non-empty line>`; verified: `scripts/ci/run.sh:497-501`, `REASON=no-tests` at `:499`). Under
  nextest: a log with no `Summary` line that would otherwise PASS, a `Summary` line with `0 tests
  run` (nextest itself prints `error: no tests to run`), or passed + failed = 0 is FAIL
  `reason=no-tests`.
  A filter that matches nothing or a recipe that builds but runs no test can never pass.
- Bench rows: `bench.sh` marks rows PROVISIONAL while a fuzz run loads the machine
  (`tests/tools/bench.sh:49-50`, verified); the status of a row is kept, a FAIL row stays FAIL, and
  the stage line adds `provisional=fuzz-load`. The max frame gap row is load-gated by D261
  (section 16): it is the only row whose over-budget status can be PROVISIONAL instead of FAIL.
- `CI_STRICT=1` turns every SKIP into FAIL (`reason=` kept) and every PROVISIONAL bench row of
  D261 into a FAIL row; the hooks do not set it.
- Pixel goldens are not probed: `INKTERM_SKIP_PIXEL_GOLDENS=1` is a declared setting (D111) passed
  through on the hosted runner only.

## 6. Git hooks (D255)

Files: `scripts/hooks/pre-commit`, `scripts/hooks/pre-push` (bash, mode 100755, committed).

**Installation: `core.hooksPath`, not copies.** `just install-hooks` runs
`git config --local core.hooksPath scripts/hooks` and prints the result; if `core.hooksPath` is
already set to another value it refuses and prints that value (the owner decides). `just
uninstall-hooks` unsets it only when its value is `scripts/hooks`. Reasons: the hooks are
versioned and change with the branch, no stale copy in `.git/hooks` can drift, and every worktree
of the repository uses its own checkout's `scripts/hooks` (a relative `core.hooksPath` is resolved
from the top of the working tree; unverified - builder must check with `git worktree`). Today no
hook is installed and `core.hooksPath` is unset (verified: `.git/hooks` holds only `*.sample`,
`git config --get core.hooksPath` prints nothing). Known limit: checking out a commit older than
the hooks leaves git with an empty hooks directory, so no hook runs there.

**Docs-only** (both hooks): every changed path, listed with `git diff --no-renames --name-only`
(so a rename shows both its old and its new path), is under `docs/` or is a top-level `*.md`
(no `/` in the path). A path under `assets/`, `crates/`, `tests/` or `fuzz/` is never docs-only,
whatever its extension (tests read files there, e.g. `assets/ASSETS.md` is read by
`mech_assets.rs:347`).

Both hooks:

- set `PATH` to `INKTERM_HOOK_PATH` when it is set (only the T-CI self-test sets it, to put its
  stub `just` first), else to `/opt/homebrew/bin:/usr/bin:/bin`; `cd` to
  `git rev-parse --show-toplevel`;
- never use the network (no fetch), never start, stop or open Inkterm, and touch only what
  `just ci` touches;
- on a non-zero `just ci` exit print `target/ci/last.txt` to stderr (exit 2 from a held lock prints
  the driver's message instead) and exit 1; on success print line 1 of `last.txt`.

`pre-commit`:

1. Staged paths: `git diff --cached --no-renames --name-only`. None, or docs-only: print
   `pre-commit: docs only, ci skipped` and exit 0.
2. If tracked files have unstaged changes (`git diff --quiet` fails), print one note line: the
   working tree is checked, not the index. No stash, no change to the working tree.
3. Run `just ci fast`. Budget: median <= 120 s over 3 runs on a warm `target/` after
   `touch crates/inkterm-app/src/ipc.rs` (T-CI-12).

`pre-push` (stdin lines `<local ref> <local sha> <remote ref> <remote sha>`):

1. Ignore deletions (local SHA all zeros). If no ref is left, exit 0.
2. Build-input pathspec `B` = `crates tests fuzz scripts shaders assets justfile Cargo.toml
   Cargo.lock deny.toml clippy.toml rustfmt.toml` (paths that do not exist are fine for git).
   Refuse (exit 1, one line why) when, for a pushed ref, `git rev-parse <local sha>^{commit}`
   (so an annotated tag compares as its commit) is not `git rev-parse HEAD` ("check out the branch
   you push"); when tracked files under `B` differ from `HEAD` (`git diff --quiet HEAD -- B`
   fails); or when untracked, not ignored files exist under `B`
   (`git ls-files --others --exclude-standard -- B` is not empty). Changes outside `B` (notes,
   docs) do not block: they do not change what `just ci` tests.
3. Changed files of the push: for each ref, `git rev-list <commit> --not --remotes` (commits not
   on any remote; for an existing remote ref also `^<remote sha>`) and their paths
   (`git diff-tree --no-commit-id --no-renames --name-only -r`). None, or docs-only: print
   `pre-push: docs only, ci skipped` and exit 0. The repository has no remote today (verified:
   no remote configured), so this hook first matters after publication; until then a push to a
   local bare repository exercises it (T-CI-8).
4. Run `just ci` (`full`, about 20-25 minutes warm; estimate).

**Bypass (emergency, owner only).** `git commit --no-verify`, `git push --no-verify`, or
`just uninstall-hooks`. Agents never bypass: no `--no-verify`, no `-c core.hooksPath=...`, no
`git config` change of the hooks, no edit of `scripts/hooks/` or `scripts/ci/` to obtain a pass,
no raised timeout or budget, no added `CI_SKIP`. An agent whose change cannot pass reports the
`fail` lines to the coordinator (D259). Commits and pushes still need the owner's approval each
time (SPEC 13 rule 4).

## 7. Flaky test `ipc::tests::stale_socket_is_replaced` (D256)

### 7.1 Current code (verified, `crates/inkterm-app/src/ipc.rs`)

- `IO_TIMEOUT` = 2 s (`:46`); the server sets it as read and write timeout on every accepted
  stream (`serve`, `:550-551`); the client `send` sets it on its stream (`:676-677`).
- `temp_dir(name)` = `std::env::temp_dir()/ik-<pid>-<name>`, removed first, removed again only at
  the end of a passing test (`:694-697`): a failing test leaks it, and concurrent test processes
  with a recycled pid would share it.
- `stale_socket_is_replaced` (`:745-761`): binds and drops a listener to leave a stale socket,
  asserts `ConnectionRefused`, claims, `server.spawn(sink)`, `send(...)`, then
  `rx.recv_timeout(IO_TIMEOUT)` (`:759`).
- The same pattern: `round_trip_through_a_real_socket` (`:729`, and the negative check
  `recv_timeout(200 ms).is_err()` at `:740`), `size_limit_is_enforced_before_reading_the_body`
  (`:813`), `peer_uid_is_checked` (`:829`, `:833`).

Every wait there is a race with a clock: the client's 2 s read timeout, the server's 2 s read
timeout and the 2 s channel wait all fail when a thread gets no CPU for 2 s (parallel test
threads, real PTY tests, e2e runs and other agents' builds on the same machine), and the 200 ms
negative checks pass vacuously when the server thread is slow. Which of these produced the
observed failures is unverified; the fix removes all of them.

### 7.2 Fix (production behaviour unchanged)

1. `Server` gains a field `io_timeout: Option<Duration>`; `claim` sets `Some(IO_TIMEOUT)`; `serve`
   uses `stream.set_read_timeout(self.io_timeout)` and `set_write_timeout(self.io_timeout)`
   instead of `Some(IO_TIMEOUT)` (`:550-551`). Tests set it to `None` the way
   `peer_uid_is_checked` already sets `allowed_uid` (`:824`).
2. `send` (`:648`) becomes a wrapper: `pub fn send(dir, req) = send_with(dir, req, Some(IO_TIMEOUT))`;
   the new private `fn send_with(dir: &Path, req: &NewWindow, io_timeout: Option<Duration>) ->
   Result<(), Error>` holds the current body with `set_read_timeout(io_timeout)` /
   `set_write_timeout(io_timeout)` (`:676-677`). `CONNECT_PATIENCE` is untouched.
3. Test helpers (in `mod tests`):
   - `fn test_dir(name: &str) -> tempfile::TempDir`: `tempfile::Builder::new()
     .prefix(&format!("ik-{name}-")).tempdir()` (mode 0700, removed on drop, also on panic);
     `temp_dir` is removed.
   - `fn blocking_primary(dir: &Path) -> Server`: `primary(dir)` with `io_timeout = None`.
   - The `TempDir` is the first local of each test, so it is dropped last, after the `Server`
     (whose `Drop` removes the socket file).
4. `stale_socket_is_replaced`, new body (each step waits only on a protocol event):
   1. `let tmp = test_dir("stale"); let dir = tmp.path();` then `ensure_dir(dir)` (tightens to
      0700 if needed), bind and drop the stale listener, assert the socket file exists and connect
      gives `ConnectionRefused` (unchanged).
   2. `let server = blocking_primary(dir);`
   3. A client thread: `send_with(&dir_buf, &NewWindow::default(), None)`.
   4. The test thread: `assert_eq!(server.accept_one().unwrap(), Some(NewWindow::default()));`
      (`accept_one`, `:505`, accepts one connection and answers it; blocks until the client
      connects and its frame arrives).
   5. `client.join().unwrap().unwrap();` (the client returns once the reply arrived).
5. `round_trip_through_a_real_socket`: a valid `send_with(.., None)` on a client thread gives
   `accept_one() == Ok(Some(sample()))` on the test thread, then the client's `Ok(())`. The
   refused `bad` request (relative `cwd`) never reaches the server: `send_with` runs `to_wire`,
   which runs `validate` and returns `Err(Error::Invalid(_))` before connecting (`ipc.rs:92-96`,
   `:118-119`, verified). So the test asserts `matches!(send_with(dir, &bad, None),
   Err(Error::Invalid(_)))` synchronously on the test thread, with no client thread and no
   `accept_one()` (an `accept_one()` there would block forever). Server-side refusal is covered by
   the raw `{"verb":"run",...}` frame: written first, then `accept_one() == Ok(None)`, then its
   reply is read (`ok: false`). The negative check `:740` is replaced by that `Ok(None)` result.
6. `size_limit_is_enforced_before_reading_the_body`: server side, the raw oversized header is
   written, then `accept_one() == Ok(None)`, then the reply is read and contains `exceeds`. The
   `huge` request is refused by the client before connecting (`send` checks
   `body.len() > MAX_REQUEST`, `ipc.rs:650-652`, verified): asserted synchronously as
   `matches!(send_with(dir, &huge, None), Err(Error::TooLarge(_)))` with no `accept_one()`; `:813`
   is removed without replacement.
   Audit of every case: the client refuses before connecting for an invalid request (`validate`:
   relative or non-UTF-8 `cwd`, bad profile, bad command, `ipc.rs:92-116`) and for an oversized body;
   `socket_path` errors (`PathTooLong`) also come before connecting. Each such case is asserted
   only on `send_with`'s return value. Only a refusal decided by `serve` (foreign uid, unknown
   verb, oversized header, `check` refusal) is paired with `accept_one() == Ok(None)`.
7. `peer_uid_is_checked`: the raw connection writes its frame (ignoring an error, as now), then
   `accept_one() == Ok(None)` on the test thread (the server drops the stream without a reply),
   then the client's `read_to_end` gives 0 bytes or an error (unchanged); `:829` (client read
   timeout) and `:833` are removed.
8. One new test `spawn_delivers_to_the_sink` keeps `Server::spawn` covered: `blocking_primary`,
   `spawn(move |r| tx.send(r).unwrap())`, `send_with(.., None)` returns `Ok`, then a blocking
   `rx.recv()`: the server thread calls the sink right after it wrote the reply (`serve` returns,
   then `sink`, `:621-624`), so the value is already on its way; no timeout.
9. `no_instance_is_reported` and `directory_checks` only switch to `test_dir` (`directory_checks`
   builds its link and file paths inside the `TempDir`: `tmp.path().join("link")`,
   `.join("file")`). `no_instance_is_reported` keeps its lower-bound check on `CONNECT_PATIENCE`
   (a lower bound on elapsed time cannot race).
10. A hang instead of a flake: should a regression make a wait block forever, libtest prints
    `has been running for over 60 seconds` and the `test` stage's hard timeout ends it; `last.txt`
    names the test (`fail test hang ...`).

Acceptance (T-CI-10): no `recv_timeout` and no `ik-{}` format string left in `ipc.rs` tests;
`cargo test -p inkterm-app --lib ipc::tests -- --test-threads=16` passes 200 consecutive
times while one `yes >/dev/null` per logical core loads the machine (started and stopped by pid by
the test script).

The same timer pattern exists in other test modules (for example `instance.rs` near `:493`); they
are not changed by this decision. A flake found there gets the same treatment and a regression
test.

## 8. Test temp-dir hygiene (D257)

### 8.1 Found (verified 2026-11-20)

`ls $TMPDIR` held 270 `inkterm-*` entries: 127 `inkterm-sh-zsh-é€ d-<pid>`, 127
`inkterm-sh-bash-é€ d-<pid>`, 6 + 4 + 2 other `inkterm-sh-*`, 2 `inkterm-lamp-<pid>`, 1
`inkterm-fall-clear*`, plus the live app's `inkterm-501` (drwx------, the single-instance socket
directory; never touched). The leaked entries were removed with the owner's approval on
2026-11-20 (coordinator); no cleanup recipe is part of this spec.

`grep -rn 'temp_dir()' crates --include='*.rs'` (41 calls in 32 files, verified) lists the
inventory. Test code to convert to `tempfile` (8.2):

- `crates/inkterm-term/tests/t_sh.rs:599-606` `temp_dir(tag)`: `create_dir_all`, never removed
  (one test removes its own base at `:887`); `crates/inkterm-term/tests/t_img_core.rs` (7 calls);
  `crates/inkterm-term/src/tests/fall.rs:461` (`inkterm-fall-<name>-<pid>`), `crates/inkterm-term/src/tests/pty.rs:76`;
- `crates/inkterm-app/src/`: `ipc.rs:695`, `ipc.rs:898`, `instance.rs:493`, `image_e2e.rs:85`, `t_sec_app.rs:201`,
  `config_bridge.rs:698`, `lamp_pty.rs:147` (`inkterm-lamp-<pid>`),
  `mark_pty.rs:36` (`inkterm-mark-<tag>-<pid>`), `export.rs:274`, `cli.rs:816`,
  `apple_events.rs:478`, `logging.rs:354`, `session_glue.rs:308`, `layout/model.rs:545`,
  `layout/session.rs:439`, `layout/tests.rs:569` (the builder confirms each sits in a test module);
- `crates/inkterm-app/tests/`: `fall_e2e.rs:28`, `wanderer_e2e.rs:29`, `lamp_e2e.rs:20`,
  `wanderer_cpu.rs:41`, `hotkey_lifecycle.rs:18`;
- `crates/inkterm-config/src/`: `path.rs:66`, `store.rs:521`, `settings.rs:696`, `parse.rs:852`,
  `parse.rs:916`;
- `inkterm-fall-clear-<pid>`: `fall.rs:461` `temp_home`, called as `temp_home("clear")` at `fall.rs:561` (verified).

Non-test uses, out of scope of the conversion and listed in `scripts/ci/temp-dir-allow.txt`:

- `crates/inkterm-app/src/ipc.rs:338` `default_dir` (the live single-instance directory);
- `crates/inkterm-term/src/images/kitty.rs:445` `Assembler::new` (production: the kitty
  file-transfer staging directory); its tests use `Assembler::with_temp_dir` with a `TempDir`;
- `crates/inkterm-term/src/bin/esctest_harness.rs:70` (the T-ESC run log; a bin cannot use a
  dev-dependency; the builder confirms it removes its log, or makes it do so);
- `crates/inkterm-app/src/win/latency.rs:90` (`ik-latency-<pid>.log`, the measurement output read
  by `latency-owner`), if the builder confirms it is not test-only; otherwise converted;
- `crates/inkterm-app/src/settings/selftest.rs:1052` `render_all` (debug-only, non-test code of the
  Settings self-test; it cannot use a dev-dependency).

### 8.2 Rule

- Every temporary file or directory a test creates comes from `tempfile` 3.27.0 (`TempDir`,
  `NamedTempFile`, `Builder::prefix`): `tempfile = "=3.27.0"` in `[workspace.dependencies]`
  (the workspace pins exact versions, `Cargo.toml:23-48`, verified) and `tempfile.workspace = true`
  under `[dev-dependencies]` of each crate that needs it. It is already in `Cargo.lock` as a
  dev-dependency of `insta` (verified: `cargo tree -i tempfile`), so no new crate is fetched and
  `deny` already covers it; it never enters the normal or build graph (`net-guard` unchanged).
  The `Cargo.lock` change is dependency edges only: `git diff Cargo.lock` adds `"tempfile"` to the
  `dependencies` lists of the crates that use it and adds no `[[package]]` entry (checked at
  review).
- The `TempDir` is declared before the objects that use it (PTY sessions, spawned binaries,
  servers), so Rust drops it last; a test that spawns a process waits for it before the end of
  scope.
- Prefixes stay recognisable: `inkterm-sh-<tag>-\u{e9}\u{20ac} d-` (the non-ASCII and space path
  test of `t_sh.rs`), `inkterm-lamp-`, `inkterm-mark-<tag>-`, `ik-<name>-`; the random suffix of
  `tempfile` replaces the pid.
- `ci-meta` fails on any `temp_dir()` call (`\btemp_dir\(\)`, matching `std::env::temp_dir()`
  and `env::temp_dir()`) in `crates/` that is not in the allow file as `<path>: <reason>` (2.3).

### 8.3 Leak check in ci

After each stage, before `$S` is removed, the driver lists the top level of the stage's `TMPDIR`
(`$S/tmp`). Every entry whose name starts with `inkterm-` or `ik-`, except exactly
`inkterm-<uid>` (an app under test may create its own single-instance directory; it is removed with
`$S`), is a leak: the driver appends `ci: leak <name>` lines to the stage log, the stage becomes
FAIL with `reason=leak` (if it was PASS) and `leaks=<n>`, and one `fail <stage> leak <name>` line
per leak (within the caps of 4.2). Other leftovers (for example compiler temp files) are listed in
the log only. The real `$TMPDIR` is never listed or changed by `just ci`.

## 9. GitHub Actions workflow (D258)

Today `.github/workflows/ci.yml` exists (verified) with `on: push` (all branches) and
`pull_request`, a `gate` job running the `just check` steps one by one, `msrv` and
`x86_64-smoke` jobs, and `uses:` pinned to `<SHA_...>` placeholders (comment: "could not be
verified offline"). `release.yml` is unchanged by this spec.

Changes to `ci.yml`:

1. **Inert until publication.** `on:` holds only `workflow_dispatch:`. The `push` and
   `pull_request` triggers are removed. A `workflow_dispatch` workflow runs only when someone
   starts it from the Actions tab (or the API) of the published repository; the repository has no
   remote today, so nothing can run. A header comment states this and the activation steps.
2. **`gate` runs the driver.** After the existing toolchain, tool-install, nightly and `just setup`
   steps (setup stays the only network step), one step runs `just ci` with:
   - `CI_PATH`, set in the step's script as
     `"$HOME/.cargo-tools/bin:$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin"`
     (the runner uses rustup's `cargo` with the pinned 1.98.1 toolchain of D111 and the tools
     installed into `~/.cargo-tools`; the rustup-free `PATH` rule applies to the owner's machine);
   - `CI_SKIP: "e2e-*,bench,bench-wanderer,bench-stroke-gpu"`, `CI_SKIP_REASON: hosted-runner`
     (no stable GPU, no audio device; D111);
   - `INKTERM_SKIP_PIXEL_GOLDENS: "1"` (already in the workflow `env`),
     `RUSTUP_TOOLCHAIN: "1.98.1"` (already in the job `env`; both on the pass-through list).
   The separate `fmt-check` ... `fuzz-check` steps are removed (the driver runs them). The job's
   `timeout-minutes` becomes 90 (cold build plus every non-skipped stage).
3. **Always report.** Two steps with `if: always()`: append `target/ci/last.txt` to
   `$GITHUB_STEP_SUMMARY`; upload `target/ci/` with `actions/upload-artifact` pinned by SHA
   (`<SHA_ACTIONS_UPLOAD_ARTIFACT> # v4.x (placeholder, unverified)`), `retention-days: 7`,
   `if-no-files-found: warn`.
4. `msrv` and `x86_64-smoke` are unchanged. `permissions: contents: read` and
   `persist-credentials: false` stay; no secrets.
5. **Pins.** Every `uses:` is `<owner>/<repo>@<40-hex SHA> # <tag>` or a `<SHA_...>`
   placeholder; `ci-meta` fails on any other form (2.3).

Activation checklist (after the repository is published, each step with the owner's approval):
resolve each action's SHA with `git ls-remote https://github.com/<owner>/<action> refs/tags/<tag>`
(network); replace every placeholder; add `push` and `pull_request` triggers; dispatch the
workflow once by hand and read its job summary (`last.txt`).

## 10. Agent rule for the build HANDOFF (D259)

The following text goes verbatim into the build HANDOFF, under its testing rules:

> **Tests (D259).** Judge a change only through `just ci fast` (while working) and `just ci`
> (before you report a work package done); the git hooks run the same commands. Then read only
> `target/ci/last.txt` (at most 39 lines today). If line 1 says `PASS`, report that line and open no
> log. If it says `FAIL`, take each `fail` line and open only the named log at the named line
> with a ranged read of at most 80 lines (for example `sed -n '<line-20>,<line+60>p' <log>`);
> never read a whole log, never `cat`, `grep -r` or list the run directory. Report SKIP lines as
> they are; a SKIP is never a PASS. To iterate on one failing test you may run only that test
> (`cargo test -p <crate> <test name>`) and read only the end of its output; then confirm with
> `just ci fast` or `just ci`. Never run an `e2e-*` or `bench*` recipe outside `just ci` (only
> `just ci` isolates it from the owner's Inkterm; to run one stage: `just ci full <stage>`). If
> `just ci` exits 2 because another run holds the lock, wait for it; never delete the lock (the
> driver takes over stale locks itself). Never
> bypass or weaken the gate: no `--no-verify`, no `core.hooksPath` change, no edit of
> `scripts/hooks/` or `scripts/ci/` to get a pass, no `CI_SKIP`, no raised timeout or budget. A
> failure you cannot fix goes to the coordinator with the `fail` lines verbatim.

## 11. T-CI: tests of the ci tooling (D260)

Run by `just ci-selftest` (`scripts/ci/selftest.sh`), which is stage 2 of `full`; T-CI-9..13 are
one-off acceptance runs recorded in `docs/TESTING.md`.

**Fixture profile.** `scripts/ci/run.sh fixtures` is accepted only with `INKTERM_CI_FIXTURES=1`;
`selftest.sh` sets it for its own nested runs, with `CI_OUT` under `target/ci-selftest.XXXXXX` (output
directory override, its own lock) and short timeouts. Fixtures-only environment variables (refused with
exit 2 outside the fixtures profile): `CI_FIXTURE_PATH` (the `PATH` the fixture stages see) and
`CI_FIXTURE_OUT` (where fixture stages write their markers); `INKTERM_CI_HOOK_PAUSE_DIR` (the
T-CI-4 race hook: the driver pauses after its stale judgement until a file appears in that
directory), active only with `INKTERM_CI_FIXTURES=1`. The fixture stages are shell commands in
`scripts/ci/fixtures/`, not justfile recipes (no cargo), run through the same stage runner as the
real stages:

| Fixture stage | Does | Expected |
|---|---|---|
| `fixture-pass` | prints a libtest block `test a::ok ... ok`, `test result: ok. 1 passed; 0 failed; 0 ignored`, exits 0 | `PASS passed=1 failed=0 ignored=0` |
| `fixture-fail` | a `Running tests/fx.rs (target/debug/deps/fx-0123abcd)` line, two tests, `test fx::fails ... FAILED`, `test result: FAILED. 1 passed; 1 failed; 0 ignored`, exits 101 | `FAIL`, `fail fixture-fail test fx::fx::fails <log>:<n>` with `<n>` the exact line |
| `fixture-skip` | on the fixture recipe-skip list (pattern `^fixture-skip: SKIPPED - `, tool path a file under the self-test directory); prints `fixture-skip: SKIPPED - no tool`, exits 0 | `SKIP reason=recipe`; in a second run with the tool path present: `FAIL reason=unexpected-skip` |
| `fixture-skip-unlisted` | not on the list; prints `fixture-skip-unlisted: SKIPPED - x`, exits 0 | `PASS` (an unlisted stage cannot skip itself) |
| `fixture-silent` | a libtest `ok` block whose test line carries the skip message in the prefixed form `test gpu::stroke ... skipped: no Metal adapter (fixture)` | `FAIL reason=unexpected-skip`, `fail ... skip skipped: <log>:<n>` |
| `fixture-silent-bare` | a libtest `ok` block plus the bare form `skipped: no Metal adapter (fixture)` on a line of its own | `FAIL reason=unexpected-skip` |
| `fixture-silent-tsq` | as `fixture-silent` (prefixed form) with `stroke_gpu: skipped, the adapter has no TIMESTAMP_QUERY` | `FAIL reason=unexpected-skip`, `fail ... skip stroke_gpu: <log>:<n>` |
| `fixture-timestamps` | a libtest `ok` block whose `test gpu::stroke_gpu ... ` line continues with `stroke_gpu: skipped, unusable timestamps (3 / 4 / 2 samples); wall-clock proxy: plain frame 1.20 ms, figure frame 1.31 ms, +0.110 ms` (prefixed form); a second variant also prints a `FAILED` test and exits 101 | `SKIP reason=timestamps proxy=0.110`; the variant: `FAIL` |
| `fixture-notests` | libtest-kind; `running 0 tests` and `test result: ok. 0 passed; 0 failed; ...`, exits 0 | `FAIL reason=no-tests passed=0 failed=0 ignored=0` |
| `fixture-nx-pass` | real cargo-nextest 0.9.152 log of 5 passing tests (two print a `skipped:` line that is not this stage's pattern) after `test-runner: nextest 0.9.152 runner=nextest`, then `test-ignored: 2`; exits 0 | `PASS passed=5 failed=0 ignored=2 runner=nextest` |
| `fixture-nx-fail` | real 0.9.152 log with one `FAIL` line, repeated after the `Summary` line, then `error: test run failed` and `test-ignored: 2`; exits 1 | `FAIL passed=1 failed=1 ignored=2 runner=nextest`, `fail ... test fx-term::it@t_bad::forced_failure <log>:15` (once) |
| `fixture-nx-crash` | real 0.9.152 log with one `SIGABRT` line, repeated after the `Summary` line, then `error: test run failed` and `test-ignored: 2`; exits 1 | `FAIL reason=crash passed=1 failed=1 ignored=2 runner=nextest`, `fail ... test fx-term::it@t_bad::forced_abort <log>:5`, `fail ... crash signal=SIGABRT <log>:5` |
| `fixture-nx-silent` | real 0.9.152 log of 15 passing tests, one printing `skipped: ZDOTDIR is set in the test environment (run with env -i)` indented in its captured output, then `test-ignored: 0`; exits 0 | `FAIL reason=unexpected-skip passed=15 failed=0 ignored=0 runner=nextest`, `fail ... skip skipped: <log>:59` |
| `fixture-nx-notests` | real 0.9.152 log of an empty selection (`0 tests run: 0 passed, 660 skipped`, `error: no tests to run`), then `test-ignored: 0`; exits 1 | `FAIL reason=no-tests passed=0 failed=0 ignored=0 runner=nextest`, `fail ... exit no-tests <log>:9` |
| `fixture-nx-mismatch` | the `fixture-nx-pass` log after `test-runner: nextest 0.9.999 runner=cargo-nextest-mismatch:0.9.999 (pinned 0.9.152)`; exits 0 | `PASS passed=5 failed=0 ignored=2 runner=cargo-nextest-mismatch:0.9.999`; with `CI_STRICT=1`: `FAIL reason=runner`, `fail ... runner cargo-nextest-mismatch:0.9.999 <log>:1` |
| `fixture-nx-fallback` | `test-runner: cargo-test (cargo-nextest not found) runner=cargo-test` and the libtest block of `fixture-pass`; exits 0 | `PASS passed=1 failed=0 ignored=0 runner=cargo-test`; with `CI_STRICT=1`: `FAIL reason=runner` |
| `fixture-nx-notes` | the `fixture-nx-pass` log whose `Summary` line reads `5 tests run: 5 passed (1 slow, 1 leaky), 6 skipped` (derived, not captured); exits 0 | `PASS passed=5 failed=0 ignored=2 runner=nextest` (parenthesised notes are not counts) |
| `fixture-crash` | `kill -SEGV $$` | `FAIL reason=crash`, `fail ... crash signal=SIGSEGV` |
| `fixture-declared` | would fail; listed in `CI_SKIP` by the self-test | `SKIP reason=declared`, the command never ran (marker file absent) |
| `fixture-timeout` | starts a child `sleep 300` and itself sleeps; stage timeout 2 s | `FAIL reason=timeout`, `fail ... timeout 2s`; afterwards no process of its group exists (`pgrep -g <pgid>` empty) |
| `fixture-leak` | creates `$TMPDIR/ik-leak-probe` and `$TMPDIR/other-file`, exits 0 | `FAIL reason=leak leaks=1`, one `fail ... leak ik-leak-probe`; `other-file` only in the log |
| `fixture-env` | writes `env` to the log and asserts: `HOME`, `TMPDIR` under `/tmp/ikci.`, `PATH` exactly `CI_PATH`, no `rustup` or `.cargo/bin` on it, `CARGO_NET_OFFLINE=true`, the five proxy variables set, stdin is `/dev/null` (`[ ! -t 0 ]` and `read` gets EOF at once), no `SSH_AUTH_SOCK`, no variable outside the documented list plus the shell's own `PWD`, `OLDPWD`, `SHLVL` and `_` | `PASS` |
| `fixture-many` | 30 failing libtest tests | 5 `fail` lines + `fail fixture-many more 25 <log>` |
| `fixture-many-b`, `fixture-many-c` | further failing libtest tests after `fixture-many` | their lines fill the 15-line total; their overflow is folded into one `fail all more <n>` (no `fail fixture-many-b more` line) |

Tests:

- **T-CI-1** `INKTERM_CI_FIXTURES=1 run.sh fixtures` exits 1; `last.txt` equals
  `scripts/ci/fixtures/last.golden` after normalising `run=`, `sha=`, `dirty=`, `t=` values and the
  run directory with `sed`; every `<log>:<line>` points at the line holding the evidence; every
  stage log exists.
- **T-CI-2** Without `INKTERM_CI_FIXTURES=1`, `run.sh fixtures` exits 2 and creates no `last.txt`;
  run from a directory other than the repository root, the driver exits 2 and creates no
  `last.txt`; an unknown profile or stage exits 2 with `ERROR reason=usage`.
- **T-CI-3** Retention: six `fixture-pass` runs leave exactly the newest five run directories
  (names `YYYYMMDDTHHMMSSZ-<pid>`); a sentinel file `target/ci-selftest/keep.me` and a directory
  not matching the run pattern survive.
- **T-CI-4** Lock: a run started while another holds the lock exits 2 and leaves the other's
  `last.txt` unchanged; taken over: a lock with a dead pid, a lock whose pid is alive with another
  start time (pid reuse, simulated with the pid of the self-test's own shell and a wrong start
  time), a lock without a pid file older than 10 s; held: a lock without a pid file younger than
  10 s; race: a second driver that takes the lock between the first one's stale judgement and its
  `mv` is detected by the re-read pid file, the first driver moves the directory back and exits 2,
  and the second keeps its lock (driven by the hook `INKTERM_CI_HOOK_PAUSE_DIR`, active only with `INKTERM_CI_FIXTURES=1`, that pauses the driver after the judgement).
- **T-CI-5** Interrupt: SIGINT to the driver during `fixture-timeout` gives exit 130, `ABORTED` in
  line 1 and no surviving process of the stage group.
- **T-CI-6** Size: with `fixture-many` and every other failing fixture, `last.txt` has at most
  stages + 19 lines, the fail block at most 17 lines, `fail all more <n>` when over 15; no line
  over 200 characters.
- **T-CI-7** Exit 0: `run.sh fixtures fixture-pass fixture-skip` exits 0 with `PASS` and
  `subset=1`.
- **T-CI-8** Hooks, in a scratch repository under the stage `TMPDIR` (`git init`, the two hooks
  copied in, `core.hooksPath` set, a stub `just` that records its arguments and exits with a
  chosen code, reached through `INKTERM_HOOK_PATH=<stub dir>:/usr/bin:/bin`, every `git` call with
  `-c user.name=ci -c user.email=ci@invalid` (the isolated `HOME` has no git identity), a local
  bare repository as the remote; no network):
  pre-commit calls `just ci fast`; a docs-only commit does not call it; a failing stub refuses the
  commit and prints `last.txt`; pre-push calls `just ci`; pre-push refuses a dirty tree, an
  untracked file under `crates/`, and a pushed ref whose SHA is not `HEAD`; it accepts a pushed
  annotated tag on `HEAD` and an edited file outside the build inputs; a change under `assets/`
  to an `.md` file is not docs-only; a rename from `docs/` into `crates/` is not docs-only; a
  docs-only push skips;
  `--no-verify` bypasses both (git behaviour, documented).
- **T-CI-9** (acceptance, once, recorded) Live state untouched by a full `just ci`: before and
  after, record `stat` (inode, mtime) of the real `$TMPDIR/inkterm-<uid>` and its socket,
  `~/.config/inkterm` (or the configured config directory), `~/Library/Application Support/Inkterm`,
  `~/Library/Logs/Inkterm`, `defaults read dev.inkterm.Inkterm` (the live app's domain), the
  output of `ls ~/Library/Preferences | grep -i inkterm` (any new or changed test domain is
  listed in `docs/TESTING.md` and must hold no scratch key after the run), and the pid list of processes whose executable is
  `/Applications/Inkterm.app/Contents/MacOS/inkterm`: all identical.
- **T-CI-10** The IPC fix (7.2): 200 consecutive passes under full CPU load; static check of
  `ipc.rs` as stated there.
- **T-CI-11** Hygiene: a full `just ci` reports `leaks` on no stage; the number of `inkterm-*` and
  `ik-*` entries in the real `$TMPDIR` is the same before and after the run.
- **T-CI-12** Timing: one full run's per-stage seconds and the median of 3 warm `just ci fast`
  runs after `touch crates/inkterm-app/src/ipc.rs` are recorded in `docs/TESTING.md`; the fast
  median must be <= 120 s (else reported to the coordinator, not tuned silently).
- **T-CI-13** Stability: a second `just ci fast` directly after a first one has no `Compiling`
  line in the `clippy-fast` and `test-unit` logs.
- **T-CI-14** `ci-meta`: a fixture workflow with `uses: actions/checkout@v4`, a fixture justfile
  with an extra `e2e-new` recipe and fixture sources with an unlisted `std::env::temp_dir()` and an
  unlisted `env::temp_dir()` each
  produce one `fail ... meta` line (run against fixture copies through `CI_META_ROOT`, never by
  editing the real files).

## 12. Build list

Files (new unless noted): `scripts/ci/run.sh`, `scripts/ci/meta.sh`, `scripts/ci/selftest.sh`,
`scripts/ci/temp-dir-allow.txt`, `scripts/ci/fixtures/*` (fixture
commands, `last.golden`), `scripts/hooks/pre-commit`, `scripts/hooks/pre-push`;
`justfile` (changed): `set positional-arguments`; new recipes `ci profile="full" *stages`
(body `scripts/ci/run.sh "$@"`), `ci-meta`, `ci-selftest`,
`clippy-fast`, `test-unit`, `install-hooks`, `uninstall-hooks`; `test`
with `--no-fail-fast` on both lines, written so the second line runs when the first fails and the
recipe still fails; `Cargo.toml` and crate `Cargo.toml` files (changed): `tempfile` (8.2);
`crates/inkterm-app/src/ipc.rs` (7.2); the test files of 8.1 (8.2);
`crates/inkterm-app/src/secure_input.rs` (a drop guard removes the scratch defaults key, section 3);
`crates/inkterm-render/tests/t_stroke.rs` unchanged (its skip lines are matched by the driver); `.github/workflows/ci.yml`
(section 9); `docs/TESTING.md` (a `just ci` section: profiles, stages, `last.txt`, hooks, bypass,
measured timings), `docs/MAP.md` (the new files), `.gitignore` unchanged (`target/` already
ignored, verified). Order: driver and fixtures with T-CI first (so the tooling is proven before
it judges anything), then the IPC fix and temp-dir hygiene, then hooks, then the workflow.

## 13. Decisions (rows for `docs/DEVIATIONS.md`)

| # | Spec | Deviation / interpretation | Reason and impact | Status |
|---|---|---|---|---|
| D250 | 10 T-CI, `just ci` | One entry point `just ci [profile] [stage...]`, driven by `scripts/ci/run.sh` (bash with macOS tools and the Homebrew `just`, `cargo`, `cargo-deny`; no new tool). Profiles `full` (default, run by the pre-push hook) and `fast` (run by the pre-commit hook); named stages run only those stages of the profile (header `subset=1`). Every stage is exactly one `just <recipe>`; stages run one after another; a failing stage never stops the run: all stages run, then the exit code is 0 (every stage PASS or SKIP), 1 (any FAIL), 2 (driver error, nothing judged: lock held or not taken, unknown profile or stage, not at the repository root, `fixtures` without `INKTERM_CI_FIXTURES=1`) or 130 (interrupted; the running stage is FAIL `reason=interrupted`). The `ci` recipe passes its arguments as `"$@"` under the justfile's `set positional-arguments`. One run per checkout: lock directory `target/ci/.lock`, taken by an atomic `mkdir`, holding the driver's pid and that process's start time (`ps -o lstart= -p <pid>`); a driver that cannot read its own start time exits 2, and after writing the pid file the driver reads it back and, when the write failed or the content is not its own, removes the lock directory only if it is empty and exits 2. The lock is held while a process with that pid and the same start time is alive, or while the pid file is missing and the directory is younger than 10 s; otherwise the driver takes it over (`mv target/ci/.lock target/ci/.lock.stale.<own pid>`; it re-reads the moved pid file and, if it differs from what it judged stale, moves the directory back and exits 2; else it removes the moved directory and runs `mkdir` again). Every exit 2 before the lock is taken (not at the repository root, `fixtures` without `INKTERM_CI_FIXTURES=1`, own start time unreadable, lock held or not taken) leaves `target/ci/last.txt` untouched; after the lock, an unknown profile or stage writes `ERROR reason=usage`, a failed run-directory `mkdir` `ERROR reason=rundir`, a failed `mktemp` `ERROR reason=mktemp`. `just check` is unchanged and stays the SPEC 10 gate. | Owner request (2026-11-20, verbatim): "test-leri tam avtomatlashdir ki her defe token istifade olunmasin". The tooling judges the results, so agents spend tokens only on failures; running every stage gives the complete failure list in one run instead of one failure per re-run. | Proposed: coordinator (2026-11-20); lock rule after the Opus review (2026-11-20); exit-2 cases, pid-file check and argument passing from the implementation and its review (2026-11-20, Amendment 1) |
| D251 | 10 T-CI | Stages. `full`, in this order: `ci-meta`, `ci-selftest`, `fmt-check`, `clippy`, `test`, `esc`, `deny`, `single-pane-guard`, `net-guard`, `fuzz-check`, `wanderer-hook-guard`, `e2e-fall`, `e2e-lamp`, `e2e-wanderer`, `e2e-settings`, `e2e-sound`, `e2e-hotkey`, `bench`, `bench-wanderer`, `bench-stroke-gpu` (the benches last, on a machine no other stage loads). `fast`: `fmt-check`, `clippy-fast` (the workspace line of `clippy` only), `test-unit` (`cargo test --workspace --lib --bins --no-fail-fast`). Kept on purpose: `esc`, `deny`, `single-pane-guard`, `net-guard`, `fuzz-check` (`just check` gates, offline, cheap; `fuzz-check` keeps its own SKIP without the pinned nightly, D130) and `wanderer-hook-guard` (the only proof that a default release build carries no e2e hook). Not in ci: `audit` (network), `soak` / `soak-smoke` (5 min to 8 h, milestone runs), `vttest` (optional tool, manual sections), `fuzz`, `check-long`, `fuzz-gate` (minutes to hours), `latency-owner` (owner types), `bench-cat` (run inside `bench`), `bench-proto` (no gate), `shots*`, `bundle`, `dist`, `icon`. `ci-meta` fails when an `e2e-*` or `bench*` recipe of the justfile is neither a `full` stage nor on the driver's exclusion list, so a new recipe (`e2e-mark`, `bench-mark`) cannot be forgotten. `just test` gains `--no-fail-fast` and runs both of its cargo lines before it fails. Refactor step 1 (2026-12, D-R1-10..13, D-R1-26..29, D-R1-51..86): `test-unit` runs through `scripts/test-run.sh` (cargo-nextest 0.9.152 with a cargo test fallback); `CI_STRICT=1` fails a fallback or version mismatch; `test` stays on cargo test (D-R1-59). Refactor step 2 (2026-12, D-R2-9): `test-unit` selects `--workspace --lib` and the soak line of `test` selects `--lib`; the app's unit tests are in its library. | Everything automatable runs on every push; long, network and owner-driven runs keep their milestone place. | Proposed: coordinator (2026-11-20); M9 WP1e (2026-11-20): `e2e-mark` after `e2e-wanderer` and `bench-mark` after `bench-wanderer` joined `full` (`scripts/ci/run.sh` `FULL_STAGES`) |
| D252 | 10 T-CI, SEC-7 | Isolation of every stage (not only e2e): the stage runs under `env -i` with stdin from `/dev/null`, `PATH` = `CI_PATH` (default on the owner's machine `/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin`: Homebrew `rustc`, `/usr/sbin` for `sysctl` in `bench.sh`, rustup not on `PATH`); `HOME`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_STATE_HOME`, `XDG_CACHE_HOME` and `TMPDIR` in a fresh per-stage directory under one `mktemp -d /tmp/ikci.XXXXXX` root (short, for the 104-byte `sun_path`); `CARGO_HOME` and `RUSTUP_HOME` set to the real ones (used offline); `CARGO_NET_OFFLINE=true`; `http_proxy`, `https_proxy`, `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY` = `http://127.0.0.1:9` (defence in depth only; the offline flags are the control); `USER`, `LOGNAME`, `LANG=en_US.UTF-8`, `RUST_BACKTRACE=1`, `CARGO_TERM_COLOR=never`; and a fixed pass-through list (`INKTERM_SKIP_PIXEL_GOLDENS`, `RUSTUP_TOOLCHAIN`). Windows are only hidden or offscreen (`--bench-hidden`, offscreen `NSWindow`); `e2e-hotkey` shows a real panel for about 2 s (D119), so it is SKIP unless `CI_VISIBLE=1` (follow-ups: make the panel offscreen so D119 runs automatically; until then `CI_VISIBLE=1 just ci full e2e-hotkey` once per milestone). Each stage runs in its own process group with a hard timeout; on timeout or interrupt only that group is signalled (TERM, 10 s, KILL), never a process by name. The real `$TMPDIR/inkterm-<uid>`, `/Applications/Inkterm.app`, a running Inkterm, the owner's config and session state, and the live app's defaults domain (`dev.inkterm.Inkterm`) are never touched; `NSUserDefaults` does not follow `HOME`, so test binaries may write their own per-binary domains, and tests that write a defaults key remove it again, also on panic. | A run can never reach the owner's live Inkterm, and a stage cannot pass or fail because of the developer's shell environment. | Proposed: coordinator (2026-11-20); defaults, stdin and proxy wording after the Opus review, `/usr/sbin` from the implementation (2026-11-20) |
| D253 | 10 T-CI | Results: the full output of stage `<stage>` goes to `target/ci/<run>/<stage>.log` (`<run>` = UTC `YYYYMMDDTHHMMSSZ-<driver pid>`); the summary `target/ci/last.txt` (also kept as `target/ci/<run>/last.txt`) is written atomically (temporary file, then rename) in the format of `docs/specs/ci.md` 4.2: line 1 `ci`, one `stage` line per stage (PASS / FAIL / SKIP, seconds, counts), then the fail block (at most 5 `fail` lines per stage and 15 in all, each naming the failing test or item and `<log>:<line>`, plus at most 2 overflow lines: at most 17 lines), last line `logs`; at most stages + 19 lines (39 for the 20 `full` stages). A stage line carries `reason=` for every SKIP and for a FAIL not caused by the recipe's exit code alone (`timeout`, `interrupted`, `leak`, `unexpected-skip`, `crash`, `no-tests`, `insufficient-runs`, `provisional`, `runner`); a driver error before the lock is taken writes no `last.txt` (D250). Retention: after every run (PASS, FAIL or ABORTED) the driver keeps the newest 5 run directories and deletes older ones; it deletes only directories whose name matches `^[0-9]{8}T[0-9]{6}Z-[0-9]+$`. Logs are never truncated, so line numbers stay valid. | One short, grep-friendly file is all an agent reads; disk use is bounded. | Proposed: coordinator (2026-11-20); run id, caps and retention simplified after the Opus review (2026-11-20); FAIL reasons and the no-`last.txt` exits from the implementation (2026-11-20, Amendment 1) |
| D254 | 10 T-CI | SKIP vs FAIL. A stage is SKIP only for one of six reasons, shown as `reason=`: (1) `declared`: its name matches `CI_SKIP` (comma-separated names, `*` globs, with `CI_SKIP_REASON`, e.g. the hosted runner); (2) `gui`: `launchctl managername` is not `Aqua`, for `e2e-fall`, `e2e-lamp`, `e2e-wanderer`, `e2e-settings`, `e2e-hotkey`, `e2e-mark`, `bench`, `bench-wanderer`, `bench-mark`; (3) `visible`: `CI_VISIBLE` is not `1`, for `e2e-hotkey`; (4) `recipe`: only for stages on the driver's recipe-skip list, today only `fuzz-check`, exit 0 and a line matching `^fuzz-check: SKIPPED - `; but if `$REAL_RUSTUP_HOME/toolchains/nightly-2026-11-15-*` exists, that SKIP is FAIL `reason=unexpected-skip`; (5) `timestamps`: `bench-stroke-gpu` exits 0 without a test failure and printed `stroke_gpu: skipped, unusable timestamps` (`t_stroke.rs:1773-1793`; Apple GPUs often return stamps out of order), the stage line carries `proxy=<ms>` from the test's wall-clock proxy (SKIP, not PASS: no timestamp measurement was made; the budget itself is gated by the GPU-time bench of D262, which replaces the proxy-calibration follow-up); (6) `no-agx`: the GPU-time bench of D262 finds no `AGXDeviceUserClient` entry of its own process (e.g. the hosted runner), never PASS. There are no GPU, audio or load probes: a missing GPU or audio device fails loudly on the owner's machine, the hosted runner declares its skips. A test that skips itself by returning early is FAIL `reason=unexpected-skip` when the driver finds its skip line (in `bench-stroke-gpu`: `skipped: no Metal adapter`, `stroke_gpu: skipped, the adapter has no TIMESTAMP_QUERY`, `crates/inkterm-render/tests/t_stroke.rs:57, 1743`); these patterns and the `timestamps` one accept an optional libtest same-line prefix `^(test [^ ]+ \.\.\. )?`, because with `--nocapture --test-threads=1` the test's `eprintln!` lands on the `test <name> ... ` line; a stage whose test reports a failure is FAIL whatever skip line it printed. A libtest-kind stage with no `test result:` line, or with passed + failed = 0, is FAIL `reason=no-tests`. Bench rows marked PROVISIONAL by `bench.sh` for a fuzz load keep their status, a FAIL row stays FAIL; the max frame gap row follows D261. Everything else that does not exit 0 is FAIL. `CI_STRICT=1` turns every SKIP into FAIL and a PROVISIONAL max frame gap row of D261 into FAIL `reason=provisional`. | A missing window server is not a code failure, but a SKIP must always say why and never hide a failing or silently skipped test. | Proposed: coordinator (2026-11-20); probes reduced to `gui` and recipe skips restricted after the Opus review, `timestamps` SKIP after its re-check (2026-11-20); libtest prefix, `no-tests`, `no-agx` and the D261 / D262 links (2026-11-20, Amendment 1); M9 WP1e (2026-11-20): `e2e-mark` and `bench-mark` joined the `gui` stages |
| D255 | 10 T-CI, 13 | Versioned git hooks in `scripts/hooks/` (`pre-commit`, `pre-push`, mode 100755), activated by `just install-hooks` = `git config --local core.hooksPath scripts/hooks` (refuses when `core.hooksPath` already holds another value; `just uninstall-hooks` unsets it only when it is `scripts/hooks`); no copies into `.git/hooks`. Docs-only means every changed path (`git diff --no-renames --name-only`) is under `docs/` or a top-level `*.md`; a path under `assets/`, `crates/`, `tests/` or `fuzz/` is never docs-only. `pre-commit`: skipped when docs-only; otherwise `just ci fast` on the working tree; budget: median <= 120 s over 3 runs on a warm `target/` after touching `crates/inkterm-app/src/ipc.rs`. `pre-push`: refuses when `git rev-parse <local sha>^{commit}` of a pushed ref is not `HEAD`, or when tracked files under the build inputs (`crates tests fuzz scripts shaders assets justfile Cargo.toml Cargo.lock deny.toml clippy.toml rustfmt.toml`) differ from `HEAD`, or untracked, not ignored files exist under the same pathspec; skipped when the pushed commits are docs-only; otherwise `just ci` (`full`). The repository has no remote today. On a failure the hook prints `target/ci/last.txt` and exits 1. Hooks never use the network, never touch the live app, and set `PATH` themselves (`/opt/homebrew/bin:/usr/bin:/bin`, or `INKTERM_HOOK_PATH` when set, which only the T-CI self-test does). Emergency bypass, owner only: `git commit --no-verify`, `git push --no-verify` or `just uninstall-hooks`; agents never bypass (no `--no-verify`, no `-c core.hooksPath=`, no hook or driver edit to get a pass). | Versioned hooks update with the branch and cannot go stale; the fast set keeps commits quick, the full set guards what leaves the machine. | Proposed: coordinator (2026-11-20); docs-only and pre-push checks tightened after the Opus review (2026-11-20) |
| D256 | 10 T-CI, FR-CFG-6 | Flaky `ipc::tests::stale_socket_is_replaced` (`crates/inkterm-app/src/ipc.rs:745-761`) and its siblings: no test waits on a clock. `Server` gains `io_timeout: Option<Duration>` (`claim` sets `Some(IO_TIMEOUT)`, so production is unchanged) used by `serve` (`ipc.rs:550-551`); `send` becomes `send_with(dir, req, io_timeout: Option<Duration>)` with `send` = `send_with(.., Some(IO_TIMEOUT))` (`ipc.rs:648-686`); the tests use a blocking server (`io_timeout = None`), `send_with(.., None)` on a client thread and `Server::accept_one()` on the test thread, so every wait ends on a protocol event (connect, frame, reply, EOF), never on `recv_timeout`. A request the client refuses before connecting (invalid fields through `to_wire` / `validate`, `ipc.rs:92-119`; oversized, `ipc.rs:650-652`) is asserted synchronously on `send_with`'s result with no `accept_one()`; a server-side refusal is asserted as `accept_one() == Ok(None)` after a raw frame (the `{"verb":"run",...}` frame, the oversized header, the foreign-uid peer); the old negative checks `recv_timeout(200 ms).is_err()` (`ipc.rs:740, 813, 833`) go. One test keeps `Server::spawn` with a blocking `recv()` after `send_with` returned `Ok`. Each test gets its own `tempfile::TempDir` (prefix `ik-<name>-`) instead of `ik-<pid>-<name>` (`ipc.rs:694-697`). | A 2 s timeout on a loaded machine (parallel tests, real PTYs, other agents' builds) is a race, not a check; a longer timeout only makes the race rarer. | Proposed: coordinator (2026-11-20); client-side refusals corrected after the Opus review (2026-11-20) |
| D257 | 10 T-CI | Test temp-dir hygiene: every temporary path a test creates comes from `tempfile` (`TempDir` / `NamedTempFile`, workspace dev-dependency `tempfile = "=3.27.0"`, already in `Cargo.lock` through `insta`; the `Cargo.lock` change is dependency edges only, `git diff Cargo.lock` adds no `[[package]]`), declared before anything that uses it so it is removed last, also on panic; the prefixes stay recognisable (`inkterm-sh-<tag>-\u{e9}\u{20ac} d-` keeps the non-ASCII and space test of `t_sh.rs:599-606`). The inventory to convert is `docs/specs/ci.md` 8.1. `ci-meta` fails on any `temp_dir()` call (matching `std::env::temp_dir()` and `env::temp_dir()`) in `crates/` that is not on `scripts/ci/temp-dir-allow.txt` (non-test uses with a reason: `ipc::default_dir`, the kitty `Assembler::new`, the `esctest-harness` log). After every stage the driver lists the stage's own `TMPDIR`: an entry named `inkterm-*` or `ik-*` other than `inkterm-<uid>` is a leak and makes the stage FAIL (`fail <stage> leak ...`). | About 270 leaked directories were found in `$TMPDIR` (removed with the owner's approval on 2026-11-20); a leak check only works when every stage has its own empty `TMPDIR`. | Proposed: coordinator (2026-11-20); inventory, pattern and lock-file rule after the Opus review (2026-11-20) |
| D258 | 10 T-CI, 11 M6 | `.github/workflows/ci.yml` stays inert until the repository is published: its only trigger is `workflow_dispatch` (the `push` and `pull_request` triggers are removed), so nothing runs unless someone starts it by hand on the published repository. Its `gate` job (`timeout-minutes: 90`) keeps setup (the only network step) and then runs `just ci` with `CI_SKIP=e2e-*,bench,bench-wanderer,bench-stroke-gpu`, `CI_SKIP_REASON=hosted-runner`, `CI_PATH` including the rustup and tool directories, and `INKTERM_SKIP_PIXEL_GOLDENS=1` (D111); it always appends `target/ci/last.txt` to the job summary and uploads `target/ci/` as an artifact for 7 days; `msrv` and `x86_64-smoke` are unchanged. Every `uses:` is a full 40-hex SHA or a `<SHA_...>` placeholder; `ci-meta` fails on a tag or branch ref. Activation (after publication): resolve the SHAs (network, owner approval), replace every placeholder, add the `push` / `pull_request` triggers, dispatch once by hand. | A hosted runner has no stable GPU and no audio device (D111); declared skips keep the hosted run honest and the same driver runs everywhere. | Proposed: coordinator (2026-11-20) |
| D259 | 13 | Agent test rule, added verbatim to the build HANDOFF (`docs/specs/ci.md` section 10): agents judge a change only through `just ci` / `just ci fast`, read only `target/ci/last.txt`, open a stage log only for a `fail` line and then only a ranged read around the named line, never run the `e2e-*` or `bench*` recipes outside `just ci`, never delete the lock (the driver handles stale locks itself), and never bypass the hooks or loosen a stage. | Reading logs is where the tokens went; the summary carries everything needed to decide the next step. | Proposed: coordinator (2026-11-20) |
| D260 | 10 T-CI | The ci tooling is itself tested (T-CI, `docs/specs/ci.md` section 11): a fixture profile `fixtures`, accepted only with `INKTERM_CI_FIXTURES=1` (otherwise exit 2 and no `last.txt`), runs fixture stages that pass, fail with libtest output, skip, skip themselves silently, time out, crash on a signal, leak a temp dir and dump their environment, in its own output directory `target/ci-selftest.XXXXXX` (`mktemp -d`; removed when every check passes and on INT / TERM; at start, leftovers older than 24 h are pruned, always keeping the newest 3); `just ci-selftest` (stage `ci-selftest`) checks the exit code, `last.txt` against a golden with run id, SHA and seconds normalised, the log line numbers, retention, the lock (live, stale, pid reuse), interrupt handling, the line cap and the hooks (in a scratch repository with a stub `just` on `INKTERM_HOOK_PATH` and `git -c user.name=ci -c user.email=ci@invalid`). | The driver decides what agents read; a wrong summary or exit code would hide failures. | Proposed: coordinator (2026-11-20); fixtures extended after the Opus review (2026-11-20); output directory and its retention as built (2026-11-20) |
| D261 | 9 Throughput, 10 T-BENCH, T-CI | Max frame gap gating. The T-BENCH row `throughput: max frame gap (worst of 3)` (`tests/tools/bench.sh:114`, gap parsed at `:105`; budget <= 100 ms, SPEC 9; seen at 105 ms under heavy load) is judged against the machine load. Before the throughput loop `bench.sh` waits, at most 60 s and polling every 5 s, for the 1-minute load average (first value of `sysctl -n vm.loadavg`) to drop below cores / 2 (`sysctl -n hw.logicalcpu`), then samples it immediately before and immediately after the throughput loop (not at bench start and end: the bench's own builds raise the load) and prints both; the driver adds `loadavg=<before>,<after>` and `cores=<n>` to the `bench` stage line of `last.txt`. With L = min(before, after): L < cores / 2 -> a gap over 100 ms is FAIL; L >= cores / 2 -> a gap over 100 ms is PROVISIONAL (row status `PROVISIONAL`, never PASS) and the stage line shows `provisional=max-frame-gap`; a gap within 100 ms is PASS at any load. A load sample that cannot be read counts as low load (the FAIL rule applies). Stage verdict: when the only over-budget rows are PROVISIONAL, the `bench` stage is PASS and its stage line lists them in `provisional=`; any FAIL row makes the stage FAIL; `CI_STRICT=1` turns a PROVISIONAL row into FAIL. A PROVISIONAL row counts in none of `pass=`, `fail=`, `info=`. After a passing `just ci` the pre-push hook prints the `last.txt` header and every stage line carrying `provisional=`. Only this row is load-gated; every other row keeps D254's rule, and the fuzz-load mark of `bench.sh` (statuses kept) is shown as `provisional=fuzz-load`. | Owner and coordinator requirement: objective gating, never silent. A gap caused by an overloaded machine is not a code regression, but when the load was below half the cores at either end of the throughput loop an over-budget gap always fails. | Coordinator (2026-11-20); sampling points, bounded wait, min, `CI_STRICT` and pre-push output after the review (2026-11-20) |
| D262 | 9 GPU rows, FR-MARK-9, FR-WGPU-5, 10 T-BENCH, T-CI | GPU-time bench gate. Source: the per-process GPU counter of the Apple GPU driver, IOKit class `AGXDeviceUserClient`, property `AppUsage` (array), field `accumulatedGPUTime` (ns, cumulative, monotonic, no drift at idle); an entry belongs to the process named by its `IOUserClientCreator` (`pid <N>, <name>`); a process's counter is the sum over all its entries; no sudo. The entries vanish when the process exits, so the bench reads its own counter in-process (IOKit `IORegistryEntryCreateCFProperties` on its own user clients) at the end of the warm-up (t0) and after the last frame (t1); t0 and t1 are read only after the GPU has finished the submitted work (`device.poll(Wait)` or a queue-idle wait). Metric `gpu_ms_per_1000_frames`: per run, (t1 - t0) in ms x 1000 / frames of a fixed headless scenario with the figure minus the same figure of the scenario without it, with the same frame count (the budgets are added cost); the gated value is the median of these per-run differences over 5 runs; fewer than 3 valid runs is FAIL `reason=insufficient-runs`. Gates at the budget, at 2x: the stroke layer of `stroke_gpu` <= 100 (0.10 ms per frame, `crates/inkterm-render/tests/t_stroke.rs:1735`), a result-mark frame (fill + stroke passes + composite) <= 150 (0.15 ms, FR-MARK-9, D241), a wanderer frame on the GPU (coverage + glow) <= 300 (0.30 ms, FR-WGPU-5, D213). One baseline file per machine type (`sysctl hw.model`; this M5 first) records the measured values; it is informational, never a gate. A process with no `AGXDeviceUserClient` entry of its own pid (e.g. the hosted runner) is SKIP `reason=no-agx`, never PASS. The recipe becomes a `full` stage (D251; `ci-meta` enforces it). This replaces the unverified status of the GPU budgets (the proxy-calibration follow-up of D254); the `stroke_gpu` timestamp SKIP (`reason=timestamps`) stays as a separate signal. Built in M9 WP2 step 0 together with the wanderer spike; the spec fixes only the interface (counter source, read points, metric, gates, SKIP). | wgpu timestamp queries on Apple GPUs often return unusable stamps, so the GPU budgets were never verified; a spike showed the counter readable without privileges, cumulative and flat at idle. | Proposed: coordinator (2026-11-20); feasibility from the spike (2026-11-20); GPU-idle read points, per-run differences and `insufficient-runs` after the review (2026-11-20) |
| D263 | 3.3 "Flicker", 9 idle rows, T-LAMP | Idle redraw gate: the window's frame gate asks `Renderer::needs_frame_in(Some(&drawn))` with the panes drawn this frame (`crates/inkterm-app/src/win/frame.rs:580`, `crates/inkterm-render/src/gpu.rs:1505`) instead of `needs_frame()` over every renderer pane. Cause: the renderer's built-in `PaneId::PRIMARY` (id 0, `crates/inkterm-render/src/window.rs:22`, created at `gpu.rs:1069`) is never drawn by the multi-pane app (app pane ids start at 1, `crates/inkterm-app/src/layout/model.rs:23`); its dirty flags stayed set, so every 1/30 s flicker tick drew a frame (30 fps and 3.1-5.6% of one core at idle since M6). After the fix about 11 fps and 1.6% at idle, in line with D44's about 10 fps. The same gate covers panes of hidden tabs and panes hidden by zoom that were dirtied while hidden: they are neither prepared nor painted and no longer force frames. Regression gate: `idle_flicker_draws_only_gated_frames` (`crates/inkterm-app/tests/lamp_e2e.rs:252`, T-LAMP), run by the `e2e-lamp` stage: idle with the flicker on draws only the frames the flicker gate asks for, and an undrawn pane (pane 0, a hidden tab) does not keep the frame gate open. | A fixed bug recorded as a decision: the SPEC 9 idle row with flicker on (<= 3%) did not hold since M6. | Accepted: coordinator (2026-11-20); fix and regression test in the working tree; test name and stage after the review (2026-11-20) |
| D264 | 9 memory rows, T-BENCH, D114 | SPEC 9 memory metric: phys_footprint, read with `footprint -p <pid>` (the "Memory" column of Activity Monitor), replaces RSS for the SPEC 9 memory rows; D114 is superseded there, D134 (T-SOAK) is unchanged. Protocol: the scenario is unchanged (`tests/tools/bench.sh` `mem_run`: 10 000 lines of scrollback at 100x30, D136; the app runs with `--exit-after 85000`); after the fill marker the footprint is sampled every 1 s on the wall clock (whole seconds); settled = two consecutive samples within 1 MB at an elapsed time >= 21 s (so at least 20 s); bound 30 s: if not settled, the 30 s value is taken and the run is marked `unsettled`. A run is dropped when `phys_footprint` or `phys_footprint_peak` is missing; an app that dies at >= 21 s is kept as `unsettled` with its last sample, an earlier death drops the run. The median of the valid runs (of 5; for an even count the mean of the two middle values) is judged against <= 150 MB (steady state, budget unchanged); fewer than 3 valid runs is FAIL `reason=insufficient-runs`. Reported as info: the graphics / malloc split from the categories of `footprint` (graphics = only the category "Owned physical footprint (unmapped) (graphics)"; when it is missing, `gpu=n/a` and the split row says "category missing"), RSS (labelled compressor-dependent) and the transient peak (`phys_footprint_peak`). Peak ceiling: the largest peak of the 5 runs <= 2x the steady budget = 300 MB, FAIL above (today peak 254-256 MB; footprint up to 232 MB at t = 1 s under load). The 200x60 row stays info, with the same metric. The `bench` stage line of `last.txt` gains `mem=<median>MB peak=<max>MB gpu=<MB>|n/a runs=<n> unsettled=<k>` (`gpu` = the graphics category; `runs` = valid runs, `unsettled` = runs not settled). The same metric and protocol are used for the later RAM comparison with other terminals. | An independently confirmed investigation (17 runs): RSS of 73-152 MB is an artefact of the memory compressor and of the release after the output burst; the steady footprint is 125-127 MB (68 MB GPU, 44-47 MB malloc, about 8 MB other). RSS is not a stable gate; phys_footprint is what the user sees. | Accepted: coordinator (2026-11-20); protocol details as built (2026-11-20) |

## 14. Merge map

- `SPEC.md` section 10: suite row T-CI after T-MARK; paragraph "`just ci` and git hooks" after
  the `just check` paragraph (both added with this draft).
- `SPEC.md` version history: one 1.1 update entry (added with this draft).
- `docs/DEVIATIONS.md` "From M6 (fixes)": rows D250..D260 after D249; numbering note updated.
- Amendment 1 (2026-11-20): rows D261..D264 after D260 in `docs/DEVIATIONS.md`, numbering note
  updated; the D114 status (D264); D250, D253, D254 amended in both files; the D195 status in `docs/specs/wanderer.md` and
  `docs/DEVIATIONS.md`; the GPU rows of `docs/specs/result-mark.md` cite D262; `SPEC.md` section 9
  rows, section 10 (T-BENCH, `just ci` paragraph) and one 1.1 update entry.
- Build HANDOFF: the text of section 10 (coordinator).
- `docs/TESTING.md`, `docs/MAP.md`: by the builder with the implementation (section 12).

## 15. Open questions

None blocks the build. One item needs the owner's approval when it comes up: the activation of
the GitHub workflow after publication (network to resolve the action SHAs; section 9). The
leaked temp directories were already removed with his approval (8.1).

Follow-ups (not part of this build):

- make the hotkey panel offscreen so `e2e-hotkey` runs automatically (section 3); until then
  `CI_VISIBLE=1 just ci full e2e-hotkey` once per milestone;
- `crates/inkterm-app/src/t_sec_app.rs` still waits with `recv_timeout(5 s)`: convert it to a
  protocol-event wait as in 7.2;
- `crates/inkterm-app/tests/settings_e2e.rs` uses `CARGO_TARGET_TMPDIR` (under `target/`, not the
  stage `TMPDIR`), so the 8.3 leak check does not see its files: move it to `tempfile` or list it;
- unverified: the `launchctl managername` value in an ssh session (the `gui` probe, section 5) and
  the exact `cargo deny` error-line format the `deny` fail kind parses (4.2).

## 16. Amendment 1 (2026-11-20): bench gating, GPU time, idle redraw

### 16.1 Max frame gap gating (D261)

The T-BENCH row `throughput: max frame gap (worst of 3)` (`tests/tools/bench.sh:114`, the gap
parsed at `:105`; budget <= 100 ms, SPEC 9 throughput row) was seen at 105 ms while the machine was heavily loaded.
Owner and coordinator requirement: objective gating, never silent.

- Before the throughput loop `bench.sh` waits, at most 60 s and polling every 5 s, for the
  1-minute load average (first value of `sysctl -n vm.loadavg`) to drop below cores / 2 (logical
  core count `sysctl -n hw.logicalcpu`; `/usr/sbin` is on `CI_PATH`, D252); after 60 s it goes on
  regardless. It samples the load immediately before and immediately after the throughput loop,
  not at bench start and end (the bench's own release builds raise the load), and prints both.
  The driver adds `loadavg=<before>,<after>` and `cores=<n>` to the `bench` stage line (4.2).
- L = min(before, after). L < cores / 2: a gap over 100 ms is FAIL. L >= cores / 2: a
  gap over 100 ms is PROVISIONAL (row status `PROVISIONAL`, never PASS), shown on the stage line
  as `provisional=max-frame-gap`. A gap within 100 ms is PASS at any load. An unreadable sample
  counts as low load, so the FAIL rule applies.
- Stage verdict: when the only over-budget rows are PROVISIONAL, the stage is PASS and lists them
  in `provisional=`; any FAIL row makes it FAIL. `CI_STRICT=1` turns a PROVISIONAL row into FAIL.
  A PROVISIONAL row counts in none of `pass=`, `fail=`, `info=` (4.2).
- Never silent: after a passing `just ci` the pre-push hook prints the `last.txt` header and every
  stage line carrying `provisional=` (on a failure it prints all of `last.txt`, D255).
- Only this row is load-gated. The fuzz-load mark of `bench.sh` keeps every status and is shown as
  `provisional=fuzz-load` (formerly `provisional=1`).

Example stage line: `stage bench PASS t=471s pass=13 fail=0 info=4 loadavg=6.12,7.40 cores=10
provisional=max-frame-gap` (pass=13: the PROVISIONAL row is not counted).

### 16.2 GPU-time bench gate (D262)

Feasibility was proven by a spike (coordinator, 2026-11-20; not re-run for this text).

- Source: IOKit class `AGXDeviceUserClient`, property `AppUsage` (array of dictionaries), field
  `accumulatedGPUTime` (ns, cumulative, monotonic, no drift at idle). The owning process is in
  `IOUserClientCreator` = `pid <N>, <name>`. A process's counter is the sum over all its entries.
  No sudo.
- Read points: the entries vanish when the process exits, so the bench reads its own counter
  in-process (`IORegistryEntryCreateCFProperties` on its own user clients) at the end of the
  warm-up (t0) and after the last frame (t1). Both reads happen only after the GPU has finished
  the submitted work (`device.poll(Wait)` or a queue-idle wait), so no frame's GPU time falls
  outside the window.
- Metric: `gpu_ms_per_1000_frames`. Per run: (t1 - t0) in ms x 1000 / frames of the scenario with
  the figure, minus the same figure of the scenario without it, with the same frame count (the
  budgets are added cost). The gated value is the median of these per-run differences over 5
  runs. Fewer than 3 valid runs is FAIL `reason=insufficient-runs`.
- Gates at the budget, at 2x:

| Scenario | Gate (`gpu_ms_per_1000_frames`) | Budget source |
|---|---|---|
| stroke layer, the `stroke_gpu` scene | <= 100 | 0.10 ms per frame, `crates/inkterm-render/tests/t_stroke.rs:1735` |
| result-mark frame (fill + stroke passes + composite) | <= 150 | 0.15 ms per mark frame, FR-MARK-9, D241 |
| wanderer frame on the GPU (coverage + glow) | <= 300 | 0.30 ms per frame, FR-WGPU-5, D213 |

- Machine baseline: one file per machine type (`sysctl hw.model`; this M5 first) with the
  measured values; informational only, never a gate.
- No `AGXDeviceUserClient` entry of its own pid (e.g. the hosted runner): SKIP `reason=no-agx`,
  never PASS (section 5).
- The recipe becomes a `full` stage (D251, `ci-meta` enforces it) and is added to the hosted
  runner's `CI_SKIP` list with the other GPU stages (D258) when it lands.
- This replaces the unverified status of the GPU budgets (the proxy-calibration follow-up of
  section 5); the `stroke_gpu` timestamp SKIP (`reason=timestamps`) stays as a separate signal.
- Work package: M9 WP2 step 0, together with the wanderer spike (`docs/specs/result-mark.md`
  Part B). This spec fixes only the interface: counter source, read points, metric, gates, SKIP.

### 16.3 Idle redraw gate (D263)

A fixed bug, recorded as a decision. The window's frame gate asks
`Renderer::needs_frame_in(Some(&drawn))` with the panes drawn this frame
(`crates/inkterm-app/src/win/frame.rs:580`, `crates/inkterm-render/src/gpu.rs:1505`) instead of
`needs_frame()` over every renderer pane (verified in the working tree). Cause: the renderer's
built-in `PaneId::PRIMARY` (id 0, `crates/inkterm-render/src/window.rs:22`, created at
`gpu.rs:1069`) is never drawn by the multi-pane app, whose pane ids start at 1
(`crates/inkterm-app/src/layout/model.rs:23`); its dirty flags stayed set, so every 1/30 s
flicker tick drew a frame: 30 fps and 3.1-5.6% of one core at idle since M6. After the fix: about
11 fps and 1.6%, in line with D44's about 10 fps (coordinator measurements, not re-measured for
this text). The gate also covers panes of hidden tabs and panes hidden by zoom that were dirtied
while hidden. Regression gate: `idle_flicker_draws_only_gated_frames`
(`crates/inkterm-app/tests/lamp_e2e.rs:252`, T-LAMP, hidden real binary), run by the `e2e-lamp`
stage: idle with the flicker on draws only the frames the flicker gate asks for, and an undrawn
pane (pane 0, a hidden tab) does not keep the frame gate open.

### 16.4 `bench-wanderer` stays an honest FAIL (D195 status)

Coordinator decision (2026-11-20), no new D: `bench-wanderer` (T-BENCH `wan_cpu`) measures
1.44-1.64% of one core over 60 s against the 1.5% hard gate (D192, D195). It stays an honest FAIL
in `just ci` until the M9 WP2 GPU port (D213) moves the wanderer onto the GPU. There is no
known-fail allowlist: a full `just ci` exits 1 until then, and the gate is not loosened.

### 16.5 SPEC 9 memory metric (D264)

The SPEC 9 memory rows are judged on phys_footprint (`footprint -p <pid>`, the "Memory" column of
Activity Monitor) instead of RSS; D114 is superseded for these rows, D134 (T-SOAK) is unchanged.

- Scenario unchanged: `tests/tools/bench.sh` `mem_run`, 10 000 lines of scrollback at the default
  grid 100x30 (D136), the app started with `--exit-after 85000`; the 200x60 row stays info, with
  the same metric.
- After the fill marker: one sample per second on the wall clock (whole-second `SECONDS`);
  `settle_step` says settled when the elapsed time is >= 21 s (so at least 20 s) and two
  consecutive samples are within 1 MB; bound 30 s, then the 30 s value is taken and the run is
  marked `unsettled` (verified: `tests/tools/bench.sh:33-44`).
- `footprint_parse` (`tests/tools/bench.sh:45-78`): a run is dropped when `phys_footprint` or
  `phys_footprint_peak` is missing. An app that dies at >= 21 s is kept as `unsettled` with its
  last sample; an earlier death drops the run (`:258-266`).
- Median of the valid runs (5 attempted) against <= 150 MB (steady state, budget unchanged); for
  an even count the median is the mean of the two middle values (`median`, `:79-80`). Fewer than
  3 valid runs: the row is FAIL and the stage FAIL `reason=insufficient-runs`.
- Info: the graphics / malloc split from the categories of `footprint`: graphics is only the
  category "Owned physical footprint (unmapped) (graphics)", malloc the Malloc categories; when
  the graphics category is missing, `gpu=n/a` and the split row says "category missing". Also RSS
  (labelled compressor-dependent) and the transient peak (`phys_footprint_peak`).
- Peak ceiling: the largest peak of the 5 runs <= 300 MB (2x the steady budget), FAIL above;
  today peak 254-256 MB; footprint up to 232 MB at t = 1 s under load (coordinator figures).
- Stage line: `mem=<median>MB peak=<max>MB gpu=<MB>|n/a runs=<n> unsettled=<k>` (4.2), from the
  `bench-mem:` line of `bench.sh` (`:309`, or `bench-mem: insufficient-runs runs=<n>`, `:312`).
- Evidence (coordinator, an independently confirmed investigation of 17 runs; not re-measured for
  this text): RSS 73-152 MB is an artefact of the compressor and the release after the burst; the
  steady footprint is 125-127 MB (68 MB GPU, 44-47 MB malloc, about 8 MB other).
- The same metric and protocol are used for the later RAM comparison with other terminals.
