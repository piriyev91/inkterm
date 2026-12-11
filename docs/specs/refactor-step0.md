# Refactor step 0: baselines and guard rails - implementation specification

Status: **draft for the owner's review (2026-12-01).** Step 0 of the 13-step migration
(steps 0-12) decided by the owner on 2026-11-26 (D1: incremental strangler; coordinator
default "Step 0 baselines and the key-latency harness before any refactor"). Decisions
**D-R0-1..D-R0-29** (section 8). The two former trade-offs T-R0-1 and T-R0-2 were ruled by
the coordinator on 2026-12-01 (D-R0-25, D-R0-26; section 9); no item waits for the owner.
**Amended 2026-12-03 by coordinator ruling D-R0-26a (owner decision): the load threshold of D-R0-26
no longer gates new runs; see 2.1 and section 9.**

Step 0 is **measurement and guard rails only**. It changes no behaviour of the shipped app:
every new runtime line is behind the existing cargo feature `e2e-hooks` (off in `just dist` and
`bundle`, `crates/inkterm-app/Cargo.toml:16-19`), and the new test and docs change nothing at
runtime.

Claims marked **(verified)** were checked on 2026-12-01 in this repository, branch
`session-server`, HEAD `82634d8` (the only uncommitted change is `.gitignore`, which this step
does not touch), by reading the files cited and by running `cargo metadata` offline (commands
in section 1.3). **(unverified)** marks everything else; section 10 collects those statements.
Line numbers are for this HEAD; the builder re-greps before editing.

---

## 0. Parts, files and order

| Part | What | Files written (all new unless marked) |
|---|---|---|
| A | Baselines: build timings, idle CPU, per-pane memory, recorded in `docs/PERF.md` | `tests/tools/timings.sh`, `tests/tools/baseline.sh`, `justfile` (edit: recipes `timings`, `baseline`), `docs/PERF.md` (edit: new section "Refactor baseline"), `docs/specs/session-server.md` (doc amendment: its load < 2.0 lines are replaced by the D-R0-26 rule, D-R0-27) |
| B | Key-latency harness (hidden, `e2e-hooks`) and its informational bench row | `crates/inkterm-app/src/win/latency_e2e.rs`, edits in `crates/inkterm-app/src/win/{latency.rs,mod.rs,input.rs,frame.rs}`, `crates/inkterm-app/Cargo.toml` (one entry in the `e2e-hooks` feature list), `crates/inkterm-app/tests/hook_guard.rs` (edit), `tests/tools/latency-summary.py` (edit), `tests/tools/bench.sh` (edit), `scripts/ci/run.sh` (edit), `scripts/ci/fixtures/fixture-bench-latency.sh`, `scripts/ci/fixtures/last.golden` (edit), `scripts/ci/selftest.sh` (edit), `docs/specs/ci.md` (edit: stage 22 text and the key list) |
| C | `ARCHITECTURE.md` at the repository root (matklad shape, short and stable) and the planned target in its own doc | `ARCHITECTURE.md`, `docs/specs/target-architecture.md` |
| D | Dependency-rule test over `cargo metadata` | `crates/inkterm-app/src/arch_rules.rs`, `crates/inkterm-app/src/main.rs` (edit: one `#[cfg(test)] mod` line) |

Order (D-R0-24): D first (smallest, no GUI, protects the rest), then C (documents the rules D
enforces), then B (spike S-1 first, section 3.3), then A last (the baselines are taken with the
final tooling of B, on a quiet machine). Each part is reviewed on its own diff.

---

## 1. Facts this spec builds on (verified)

### 1.1 Crates and their direct edges

Workspace members (`Cargo.toml:3-13`): `inkterm-term`, `-input`, `-config`, `-audio`, `-render`,
`-app`, `-workspace`, `-mux-proto`, `-mux`. Direct normal (`N`) / dev (`D`) dependencies from
`cargo metadata --filter-platform aarch64-apple-darwin` (identical for `x86_64-apple-darwin` and
with `--all-features`):

| Crate | Manifest | Direct dependencies of interest |
|---|---|---|
| inkterm-input | `crates/inkterm-input/Cargo.toml:1-13` | none at all (N and D) |
| inkterm-workspace | `crates/inkterm-workspace/Cargo.toml:12-18` | N: serde. D: serde_json, proptest |
| inkterm-mux-proto | `crates/inkterm-mux-proto/Cargo.toml:12-15` | N: serde, serde_json only |
| inkterm-config | `crates/inkterm-config/Cargo.toml:12-25` | N: toml, toml_edit, notify, libc |
| inkterm-audio | `crates/inkterm-audio/Cargo.toml:15-21` | N: rodio, tracing, toml |
| inkterm-term | `crates/inkterm-term/Cargo.toml:17-37` | N: alacritty_terminal, parking_lot, polling, libc, rustix, image, serde, flate2 |
| inkterm-render | `crates/inkterm-render/Cargo.toml:12-38` | N: wgpu, cosmic-text, swash, tiny-skia, thiserror, velato, serde_json, tempfile, kurbo, peniko. **D: winit** (`:33`) |
| inkterm-mux | `crates/inkterm-mux/Cargo.toml:20-30` | N: inkterm-mux-proto, inkterm-term, libc, rustix, serde_json |
| inkterm-app | `crates/inkterm-app/Cargo.toml:25-59` | N: every crate above except mux / mux-proto, plus winit, wgpu, objc2, objc2-app-kit, objc2-foundation, objc2-user-notifications, block2, muda, arboard, global-hotkey |

No library crate depends on another inkterm crate except `inkterm-mux` (term, mux-proto) and
`inkterm-app`; the app does not depend on the mux crates.

### 1.2 Transitive reach into windowing, GPU and Objective-C crates

Closure over normal + build edges, both Apple targets, all features. Paths are the first one
found:

| # | Crate | Reaches | Path | Kind |
|---|---|---|---|---|
| E1 | inkterm-config | objc2-core-services, objc2-core-foundation, objc2, objc2-encode, block2, dispatch2 | config -> **notify** -> objc2-core-services -> objc2-core-foundation -> objc2 | Objective-C runtime and CoreServices (FSEvents); no AppKit, no window, no GPU |
| E2 | inkterm-audio | cpal, coreaudio-rs, objc2-core-audio(-types), objc2-audio-toolbox, objc2-foundation, objc2-core-foundation, objc2, block2, dispatch2 | audio -> **rodio** -> cpal -> objc2-foundation / coreaudio-rs | CoreAudio and Foundation; no AppKit, no window, no GPU |
| E3 | inkterm-render | wgpu, wgpu-core, wgpu-hal, wgpu-types, naga, raw-window-handle, raw-window-metal, objc2-metal, objc2-quartz-core, objc2-foundation, objc2-core-graphics, objc2-io-surface, objc2-core-foundation, objc2, block2, dispatch2 | render -> **wgpu** -> wgpu-hal -> raw-window-metal -> objc2-quartz-core -> objc2-metal; wgpu -> wgpu-types -> raw-window-handle | the GPU stack; no AppKit, no winit |
| E4 | inkterm-render (dev only) | winit and objc2-app-kit (through winit) | render -[dev]-> winit | tests and `examples/proto` only |
| - | term, input, workspace, mux, mux-proto | none of the above | - | clean |

`inkterm-mux-proto`'s full closure is serde, serde_core, serde_derive, serde_json, itoa, memchr,
zmij, proc-macro2, quote, syn, unicode-ident.

### 1.3 Commands used (read-only)

```
cargo metadata --format-version 1 --offline --locked --filter-platform aarch64-apple-darwin
cargo metadata --format-version 1 --offline --locked --filter-platform x86_64-apple-darwin
cargo metadata --format-version 1 --offline --locked --all-features --filter-platform aarch64-apple-darwin
```

Each took about 0.2 s (`cargo 1.98.1 (Homebrew)`, host `aarch64-apple-darwin`).

### 1.4 wgpu and the present path

- `wgpu = "=30.0.2"` with features `metal, wgsl, std, parking_lot` (`Cargo.toml:32`); the lock
  file has `wgpu`, `wgpu-core`, `wgpu-hal`, `wgpu-types` 30.0.2 (`Cargo.lock:3456-3584`),
  `objc2-metal` 0.3.2 and 0.2.2, `objc2-quartz-core` 0.3.2 and 0.2.2 (`Cargo.lock:1989-2028`).
  It is wgpu **30**, not a 0.x release.
- The app configures `PresentMode::AutoVsync` and `desired_maximum_frame_latency: 2`
  (`crates/inkterm-app/src/win/mod.rs:878-879`); wgpu-hal 30.0.2 turns that into
  `setMaximumDrawableCount(latency + 1)` = 3 drawables and `setAllowsNextDrawableTimeout(false)`
  (`wgpu-hal-30.0.2/src/metal/surface.rs:331-336`).
- The frame path: `get_current_texture` (`crates/inkterm-app/src/win/frame.rs:675`), render,
  `window.pre_present_notify()` and `queue.present(tex)` (`frame.rs:705-706`); without a
  drawable (`--bench-hidden`, locked screen) the frame is rendered offscreen at most every
  16.667 ms (`frame.rs:20`, `:711-716`) and the GPU is awaited with
  `device.poll(wait_indefinitely)` (`frame.rs:730`).
- In wgpu-hal 30.0.2 the `CAMetalDrawable` lives in a **private** field of the Metal
  `SurfaceTexture` (`wgpu-hal-30.0.2/src/metal/mod.rs:653-659`) and is presented inside
  `Queue::present` on an internal command buffer (`mod.rs:803-826`). No public accessor returns
  it. What the public API reaches through `as_hal` (wgpu `src/api/surface.rs:233`,
  `queue.rs:360`, `texture.rs:62`): the `CAMetalLayer` (`hal::metal::Surface::render_layer`,
  `surface.rs:51`), the `MTLCommandQueue` (`hal::metal::Queue::as_raw`, `mod.rs:492`) and the
  drawable's `MTLTexture` (`hal::metal::Texture::raw_handle`, `mod.rs:884`), but not the drawable.
  `MTLDrawable::addPresentedHandler` and `presentedTime` exist in objc2-metal 0.3.2
  (`src/generated/MTLDrawable.rs:48-58`). Consequence: D-R0-9 and D-R0-25.
- A hidden window (`--bench-hidden`, D133, `cli.rs:214-216`, `:905`) has no drawable at all, so
  no present timestamp exists in a hidden run, whatever the wgpu version.

### 1.5 Existing measurement pieces reused

- Key latency probe (release builds, env-gated, no feature): `INKTERM_LATENCY_LOG`
  (`crates/inkterm-app/src/win/latency.rs:1-81`). Stamps: `Instant::now()` at `Win::key` entry
  (`win/input.rs:275`), key recorded after the PTY write (`input.rs:442-449`), damaged snapshot
  (`frame.rs:109-123`), "presented" = after `queue.present` returned (`frame.rs:741-742`). Line
  format `key_to_present_us <us>`; summarised by `tests/tools/latency-summary.py` (p50 / p95 /
  p99, nearest rank, `:9-12`). The owner run is `just latency-owner`
  (`tests/tools/latency-owner.sh`, `justfile:421-422`): it sets `HOME` only, not `TMPDIR`
  (`latency-owner.sh:23-26`).
- Bench: `tests/tools/bench.sh`, row printer `row` (`:100-104`), the INFO row for key latency
  (`:564`), the load line `bench-load:` (`:562`), the e2e-hooks release binary in
  `target/bench-e2e` (`:392-394`), isolated runs `env -i ... HOME= TMPDIR=` (`:272`, `:518`).
  `start_app` (used by the idle rows) sets `HOME` only (`bench.sh:121-131`).
- CI driver bench parser: `scripts/ci/run.sh:603-640` (keys `pass= fail= info=`,
  `bench-load:`, `bench-settings-*`, `bench-mem:`); fail records `:701-706` (subject = the first
  46 characters of a FAIL row). Fixtures `fixture-bench-*` (`run.sh:26`, `:126`), golden
  `scripts/ci/fixtures/last.golden:20-21`, checks `scripts/ci/selftest.sh:124-133`.
- `ci-meta` fails on a recipe starting with `e2e-` or `bench` that is neither a `full` stage nor
  excluded (`docs/specs/ci.md` 2.3 item 1, `run.sh:28-30`).
- Every ci stage runs isolated: `env -i`, own `HOME`, `XDG_*`, `TMPDIR` (`docs/specs/ci.md`
  section 3).
- Automation runs (`--exit-after`, `--bench-cat`, `--shot`) neither take the single-instance
  lock nor forward to a running instance (`crates/inkterm-app/src/instance.rs:282-307`); the
  lock and socket live in `$TMPDIR/inkterm-<uid>/` (`ipc.rs:5-8`, `:335`).
- Synthetic `NSEvent` key presses already exist as test code: `hotkey_panel.rs:1028-1053`
  (`keyEventWithType:...` and `postEvent_atStart`), `settings/selftest.rs:735-746`. The winit
  window's `NSWindow` is obtained with `hotkey_panel::ns_window` (`hotkey_panel.rs:184`).
- The `INKTERM_TEST_SHELL` hook (absolute path, `e2e-hooks` only) replaces the pane command
  (`win/mod.rs:105-120`). The sidebar hook scenarios `script:idle` (one pane, span armed at 1 s)
  and `script:bench64` (4 tabs x 16 panes, armed at 20 s, span to 50 s) exist
  (`win/sidebar_e2e.rs:301-337`).
- Scrollback default is 10 000 lines (`crates/inkterm-config/src/schema.rs:756`); sound is off by
  default (`schema.rs:903-906`).
- Machine at spec time: Apple M5, `hw.logicalcpu` = 10, 1/5/15-minute load average
  `2.91 2.48 2.77` with no build running (sampled once, 2026-12-01).

---

## 2. Part A: baselines

### 2.1 Load rule (D-R0-2)

Every recorded number carries the 1-minute load average sampled right before and right after
its run (`sysctl -n vm.loadavg`, first value, as `bench.sh:85`) and the logical core count
(`sysctl -n hw.logicalcpu`, `bench.sh:86`). The threshold is the D261 rule (D-R0-26): a run is
valid when the **smaller** of the two samples is below half the logical cores
(`hw.logicalcpu / 2`, 5.0 on this machine); otherwise it is **NOT VERIFIED**. Before each attempt
the script waits up to 120 s (poll every 5 s) for the load to drop below that threshold (300 s before T2, D-R0-31); a NOT
VERIFIED run is retried, at most 3 attempts per row. After
3 NOT VERIFIED attempts the row is recorded as `NOT VERIFIED` with the loads of every attempt;
it is never reported as a result. No build, test or other bench may run during a measurement
(the scripts check `pgrep -f 'cargo |rustc|cargo-fuzz|libfuzzer'` before each attempt and count
a hit as NOT VERIFIED; the process list is matched, nothing is killed).

This is the same threshold as D261 (`bench.sh:15-20`); D261 and the existing bench rows are not
changed. The same threshold replaces the 2.0 load threshold of the provisional session-server
gates noted in D-SS-73: `docs/specs/session-server.md` is amended in Part A so that every
"load < 2.0" (or equivalent) line there states the D-R0-26 rule instead, with a pointer to this
spec; nothing else in that file changes (D-R0-27).

**Amendment D-R0-26a (coordinator ruling, owner decision, 2026-12-03).** The background load on
this Mac is permanent, so tests and measurements no longer wait for low load. From this date the
threshold and the waits above no longer decide whether a new run counts; what holds is, verbatim:
(1) No wait for load1. Every run starts immediately. load1 (field 2 of `sysctl -n vm.loadavg`) and the core count are still recorded for every run/round. (2) The guard stays: no other cargo/rustc of ours (pgrep check) runs during a measurement. If one runs, wait in 30 s samples, at most 20, and on exhaustion behave exactly as the old wait-exhausted rule. (3) A/B comparisons keep interleaved rounds and are judged on medians, as already specified. (4) An absolute-number gate (a comparison against fixed numbers or old baselines, not same-session A/B) does not block. It is reported with its loads and marked NOT VERIFIED. (5) Runs already made under D-R0-26 stay valid.
The tools of this step (`tests/tools/timings.sh`, `tests/tools/baseline.sh`, the latency line of
`tests/tools/bench.sh`) still implement D-R0-26 internally (their own waits and their
`status=not-verified` on load); they are not changed by this amendment. A spec that uses them
states how it reads their output under D-R0-26a.

### 2.2 `just timings` (D-R0-3)

New recipe in `justfile` (near `bench`): `timings: tests/tools/timings.sh`. The name does not
start with `bench` or `e2e-`, so `ci-meta` needs no exclusion entry, and it is not a ci stage.

`tests/tools/timings.sh` (bash 3.2 compatible, macOS base tools; style of `bench.sh`):

- Target dir: `target/timings` (dedicated, so the owner's `target/debug` is never cleaned).
- Wall time: `/usr/bin/time -p <cmd>`, the `real` line, seconds with two decimals.
- Every cargo command carries `--locked --offline --timings`; the newest
  `target/timings/cargo-timings/cargo-timing-*.html` path is printed next to its row.
- Rows (dev profile, i.e. the workspace `profile.dev` with `[profile.dev.package."*"]
  opt-level = 2`, `Cargo.toml:110-112`):

| Row | Preparation | Measured command |
|---|---|---|
| T1 cold build | `cargo clean --target-dir target/timings` | `cargo build --workspace` |
| T2 test targets on top of T1 | none (after T1) | `cargo test --workspace --no-run` |
| T3 hot check, app touched | warm-up `cargo check -p inkterm-app`; `touch crates/inkterm-app/src/main.rs` | `cargo check -p inkterm-app` |
| T4 hot build, app touched | warm-up `cargo build -p inkterm-app`; touch as T3 | `cargo build -p inkterm-app` |
| T5 hot check, term touched | warm-up `cargo check --workspace`; `touch crates/inkterm-term/src/lib.rs` | `cargo check --workspace` |
| T6 hot build, term touched | warm-up `cargo build --workspace`; touch as T5 | `cargo build --workspace` |
| T7 hot test build, app touched | warm-up `cargo test --workspace --no-run`; touch as T3 | `cargo test --workspace --no-run` |

  T1 and T2 run once per attempt; T3-T7 run 3 times each (touch before each), reported as
  median and max. `touch` changes only the modification time; `git status` stays unchanged.
- Output, one line per row, machine-readable and stable:
  `timings: <row> wall_s=<median> max_s=<max> runs=<n> load=<before>,<after>[;...] status=ok|not-verified html=<path>`
  plus a header line `timings: <date> | <cpu brand> | macOS <ver> | <rustc -V> | <git rev-parse --short HEAD> | cores=<n>`.
- Exit 0 always (it is a measurement), 2 when a cargo command itself fails.

### 2.3 `just baseline`: idle CPU and per-pane memory (D-R0-4)

New recipe `baseline: tests/tools/baseline.sh` (not a ci stage; name passes `ci-meta`).

`tests/tools/baseline.sh` builds the two release binaries exactly as `bench.sh` does
(`cargo build --release --locked --offline -q -p inkterm-app -p inkterm-term --bin inkterm --bin
echo-loop` and the `e2e-hooks` binary in `target/bench-e2e`, `bench.sh:116`, `:392-394`), then
sources `bench.sh` with `INKTERM_BENCH_LIB=1` for `footprint_parse`, `settle_step` and `median`
(`bench.sh:24-82`). Every app run is isolated (section 6): `env -i PATH=/usr/bin:/bin
HOME=<work>/home-<row>-<i> TMPDIR=<work>/tmp-<row>-<i>/`, own working directory, hidden
(`--bench-hidden --focus on`), with `--exit-after`. A background run uses exactly this pattern,
so `$!` is the app's own pid (no wrapper shell in between):

```
( cd "$work" && exec env -i PATH=/usr/bin:/bin HOME="$home" TMPDIR="$tmp/" ... "$bin" ... 2>"$err" ) &
pid=$!
```

The process is ended by `--exit-after` or by `kill "$pid"`, never by name. The baseline rows
(I1-I4, M1-M3) never use the App Nap guard of B1: they measure the real behaviour, napping
included (D-R0-28). The S-1c nap observation is recorded in the PERF.md baseline header (2.4).

Rows, 5 runs each, the median is the baseline and min / max are printed:

| Row | Binary and flags | Measure |
|---|---|---|
| I1 idle, flicker off, blink off | release; `--no-flicker --cursor-blink off -e <echo-loop>` | process CPU % of one core over 18 s after a 6 s warm-up (`ps -o cputime`, as `bench.sh:181-212`); frames from the debug log |
| I2 idle, blink on, flicker off | release; `--no-flicker -e <echo-loop>` | same |
| I3 idle, flicker on | release; `-e <echo-loop>` | same |
| I4 idle, 64 panes, one 1 Hz ticker | `e2e-hooks`; `INKTERM_SIDEBAR_E2E=script:bench64`, `INKTERM_TEST_SHELL=<work>/pane.sh`, `--no-flicker --cursor-blink off --cols 300 --rows 100 --exit-after 100000` | CPU % over the 30 s that start at the log line `sidebar e2e: armed bench64` (the span is armed 20 s after start; the line `span bench64` comes 30 s later and is not used) |
| M1 footprint, 1 pane, full scrollback | `e2e-hooks`; `script:idle`, `INKTERM_TEST_SHELL=<work>/fill.sh`, same grid and flags | settled `phys_footprint` (D264 sampling, `bench.sh` `settle_step`) |
| M2 footprint, 64 panes, full scrollback | `e2e-hooks`; `script:bench64`, `INKTERM_TEST_SHELL=<work>/fill.sh`, same grid and flags | same, after the bench64 span is armed |
| M3 per additional pane | derived | `(M2 - M1) / 63` per run, median of the 5 per-run values |

`fill.sh` (written by the script into `<work>`, absolute path, `#!/bin/sh`): prints 20 000 lines
of mixed ASCII (as `mem_run`, `bench.sh:217-232`) with `/usr/bin/awk`, then `exec /bin/sleep 600`.
`pane.sh`: the first pane to `mkdir <work>/ticker` prints the time once per second
(`while :; do /bin/date; /bin/sleep 1; done`), every other pane `exec /bin/sleep 600`. I4 is the
case step 3 must move (wakeup fan-out over windows x panes, target-architecture page problem 4);
M3 with full scrollback is the SPEC 9 "per additional pane <= 40 MB" worst case, which the
existing 64-pane bench row measures with empty panes only (`docs/PERF.md` "Workspace sidebar").

Output: one line per row, `baseline: <row> value=<median><unit> min=<x> max=<y> runs=<n>
load=<b>,<a>[;...] status=ok|not-verified`, plus the same header as timings.

### 2.4 `docs/PERF.md` "Refactor baseline" (D-R0-5)

Appended at the end of `docs/PERF.md` (after "Workspace sidebar"), nothing above it edited:

```
## Refactor baseline (step 0, <date>)

Machine: <cpu>, macOS <ver>, <rustc -V>, branch <branch> at <short sha>, cores <n>.
App Nap (S-1c): <observation, and how it was read>. The baseline rows run without any nap
guard; the latency harness <holds / does not hold> its activity token (D-R0-28).
Load rule (D261): 1-minute load average before / after each run and the core count; a run whose
smaller sample is >= cores / 2 is NOT VERIFIED and retried (at most 3 attempts). Tools: `just timings`, `just baseline`, the latency harness
(`bench-latency:` line, docs/specs/refactor-step0.md).

### Build timings (`just timings`)
| Row | Command | Median s | Max s | Runs | Load per run | Status |

### Idle CPU and memory (`just baseline`, hidden, release)
| Row | Scenario | Median | Min - max | Runs | Load per run | Status |

### Key latency, hidden harness (key_to_gpu_done, not photon)
| Run | n | lost | p50 ms | p99 ms | p99.9 ms | max ms | Load | Status |
```

Every cell is copied from the script output; a NOT VERIFIED row keeps its loads and says
`NOT VERIFIED` in the Status column. The key-latency table states in one sentence that the
metric ends at GPU completion of the offscreen frame, not at present (D-R0-9), and is therefore
not judged against the SPEC 9 key-latency budget.

### 2.5 Acceptance criteria, Part A

- A-1 `just timings` prints a header and exactly seven `timings:` lines (T1..T7), each with
  `wall_s`, `load` and `status=ok|not-verified`, and exits 0 (its own output is captured by the
  caller to `target/timings-out.txt`, outside `target/timings`, which T1 cleans); `target/debug` is untouched (its mtime listing
  before and after is identical).
- A-2 `just baseline` prints seven `baseline:` lines (I1..I4, M1..M3); no Inkterm window
  appears; the owner's running Inkterm (if any) keeps its pid and its
  `$TMPDIR/inkterm-<uid>/` lock (checked as in section 6.2).
- A-3 `docs/PERF.md` ends with the "Refactor baseline" section in the form of 2.4; every row has
  load samples, the core count and a status `ok` or `NOT VERIFIED` (copied from the script's
  `status=ok|not-verified`); no row whose smaller load sample is `>= cores / 2` says `ok`.
- A-4 `git status --short` lists only paths named in section 0 (and the pre-existing
  `.gitignore` change); `Cargo.lock` is not among them.

Verification:

```
mkdir -p target && just timings 2>&1 | tee target/timings-out.txt
grep -c '^timings: T[1-7] ' target/timings-out.txt            # 7
mkdir -p target/bench && just baseline 2>&1 | tee target/bench/baseline.txt
grep -c '^baseline: \(I[1-4]\|M[1-3]\) ' target/bench/baseline.txt   # 7
grep -c 'status=\(ok\|not-verified\)' target/timings-out.txt target/bench/baseline.txt  # 7 and 7
grep -n '^## Refactor baseline' docs/PERF.md
awk '/^## Refactor baseline/,0' docs/PERF.md | grep -E 'load|cores|ok|NOT VERIFIED'
git status --short    # only the paths of section 0 (plus the pre-existing .gitignore)
```

---

## 3. Part B: key-latency harness

### 3.1 What is measured (D-R0-9)

Per key: the time from the moment the harness hands a key-down `NSEvent` to the window to the
moment the GPU has finished the first frame that contains its echo. All stamps use one clock:
`CLOCK_UPTIME_RAW` through `libc::clock_gettime` (libc is already a dependency,
`crates/inkterm-app/Cargo.toml:55`), in nanoseconds (D-R0-10).

Metric name: **`key_to_gpu_done`**. It is never called "present" or "photon": a hidden window
has no drawable (1.4), and with wgpu 30.0.2 the drawable is not reachable for
`addPresentedHandler` even in a visible window (1.4). The closest wgpu-reachable equivalent in a
hidden run is the return of `device.poll(wait_indefinitely)` on the offscreen frame
(`frame.rs:730`): all GPU work of that frame has completed. The harness runs only hidden
(`--bench-hidden`); without that flag the driver warns once and does nothing, so there is no
visible-run mode in step 0 (D-R0-9). Intermediate stamps are recorded so later steps see where
time goes:

| Stamp | Where | Meaning |
|---|---|---|
| `post` | harness, right before `keyDown:` on the content view (D-R0-30) | key handed to the window's view |
| `recv` | `Win::key` entry (`input.rs:275`) | key reached the app's routing |
| `write` | after `self.write(&bytes)` (`input.rs:442-449`) | bytes queued to the PTY |
| `snap` | first damaged snapshot after `write` (`frame.rs:121-123`) | echo parsed and copied |
| `submit` | after `render_scene` returned, offscreen branch (`frame.rs:727-729`) | frame submitted |
| `gpu` | after `device.poll(wait_indefinitely)` (`frame.rs:730`) | frame's GPU work done |

The real present (photon) timestamp is added in step 9 (D-R0-25); the owner's visible method
stays `just latency-owner` (D-R0-8).
Key injection is `keyDown:` / `keyUp:` on the window's content view, not `sendEvent` (D-R0-30; evidence in section 11).

### 3.2 Components

**B1 `crates/inkterm-app/src/win/latency_e2e.rs`** (new, `#[cfg(feature = "e2e-hooks")]`,
declared in `win/mod.rs` next to `mod sidebar_e2e;` at `:28`). Environment variable
`INKTERM_LATENCY_E2E=<n>` (decimal, 1..=20000; anything else: one `tracing::warn!` and no
driver). The driver exists only when `INKTERM_LATENCY_LOG` also names a writable file (the
probe, `latency.rs:35-46`) and the run is `--bench-hidden`; otherwise it warns and does nothing.

App Nap guard (D-R0-28): only if S-1c found that a hidden run naps, the driver, when it is
created (that is, only when `INKTERM_LATENCY_E2E` is set and valid), takes one
`NSProcessInfo::beginActivityWithOptions_reason` token (`UserInitiated | LatencyCritical`) and
holds it for the life of the process. No separate variable; nothing else in the app takes it, so
the baseline runs (which never set `INKTERM_LATENCY_E2E`) are unaffected. If S-1c found no
napping, this guard is not written.

Driver (D-R0-11), main thread only:

1. Created in `Win::new` next to `latency: latency::Probe::from_env()` (`win/mod.rs:1117`), for
   the first window only, holding a retained `NSWindow` from `hotkey_panel::ns_window`.
2. Scheduling uses `NSTimer` (one-shot timers, block API, main run loop) so the key is sent
   **outside** any winit handler callback (D-R0-12). The only `Cargo.toml` change of step 0 is
   in the feature table: `e2e-hooks = ["inkterm-render/e2e-hooks", "objc2-foundation/NSTimer"]`
   (plus `"objc2-foundation/NSProcessInfo"` only if the App Nap guard is needed), so a default
   build enables nothing new; no new crate, no `Cargo.lock` change (D-R0-23).
3. States: `Ready-wait` (poll every 50 ms until the shared `ready` flag is set) -> `Warm-up`
   (50 keys, not logged) -> `Measure` (`n` keys) -> `Done`. The flag is set by
   `Win::note_snapshot` (`frame.rs:109-123`), under the feature, at the moment it sets
   `output_seen` (`echo-loop` printed its banner, `frame.rs:111-119`).
4. One key: pick the next letter of `a..z` cyclically; build key-down and key-up events with
   `keyEventWithType:location:modifierFlags:timestamp:windowNumber:context:characters:charactersIgnoringModifiers:isARepeat:keyCode:`
   as `hotkey_panel.rs:1037-1049` does, `timestamp` = `post` in seconds (same clock, D-R0-10),
   `windowNumber` of the window, the ANSI virtual key code of the letter (D-R0-13); store
   `(seq, post)` in the shared state, `seq` = a key sequence id counting from 1 (warm-up keys
   included); call `keyDown:` then `keyUp:` on the window's content view (D-R0-30, not `sendEvent`). The probe carries `seq` with the key
   from `recv` to its close.
5. Wait for the probe to close key `seq` (shared `closed_seq`, below). Next key after a gap of
   40 ms + jitter uniform in [0, 16.667) ms from a fixed-seed xorshift32 (seed `0x1A7E_0C0D`),
   measured from the close (the driver polls for the close every 5 ms), so keys never overlap and their phase against the 60 Hz offscreen
   pacing (`frame.rs:20`) is spread. A key not closed within 500 ms is `lost`: the driver
   records `timed_out = seq` in the shared state, the probe removes that `seq` from its
   `pending` and `drawn` lists at its next call (so a late echo never closes it or a later key),
   and the driver moves on.
6. `Done`: the probe writes `latency_e2e_done n=<n> lost=<l>` to the log and to stderr; the app
   keeps running until `--exit-after` (the caller may end it earlier by its own pid).

Shared state between driver, probe and `note_snapshot`: one `thread_local!` `Cell`-based struct
in `latency_e2e.rs` (`ready: bool`, `posted: Option<(u64 seq, u64 post_ns)>`, `closed_seq: u64`,
`timed_out: Option<u64>`). It is hook code and is deleted with the
hook in a later step (the target architecture replaces the `thread_local!` set; a new one here is
accepted only because it is `e2e-hooks`-only).

**B2 Probe extension** (`win/latency.rs`), all additions `#[cfg(feature = "e2e-hooks")]`:

- `key()` keeps its `Instant` path unchanged; under the feature it also takes the `posted`
  `(seq, post)` value (if any) and the `recv` / `write` uptime stamps; entries in `pending` and
  `drawn` are keyed by `seq`, and a `timed_out` seq is dropped from both.
- `snapshot()` adds the `snap` stamp to the keys it moves; a new `submitted(ns)` and
  `gpu_done(ns)` pair is called from `frame.rs` under the feature; `presented(now)` (`:75-80`)
  is unchanged and still writes `key_to_present_us`, so `just latency-owner` and its summary
  are unaffected.
- When a key that carries a `post` stamp completes, one line is appended:
  `key_e2e seq=<seq> post_recv_us=<u> post_write_us=<u> post_snap_us=<u> post_submit_us=<u> post_gpu_us=<u>`
  and `closed_seq` is set to that `seq`. Warm-up keys are counted as closed but not written.
- Release builds: `latency.rs` compiles exactly as today (hook_guard, B6).

**B3 `frame.rs`** (feature-gated lines only): stamp `submit` after the offscreen `render_scene`
and `gpu` after `device.poll` (the offscreen branch; the drawable branch is not touched), pass both
to the probe before the existing `probe.presented(now)` call (`frame.rs:741`).

**B4 `tests/tools/latency-summary.py`**: new mode `--e2e LOG [--load B,A] [--attempt K]`
(the existing mode and its exit codes stay as they are). It reads `key_e2e` lines and the
`latency_e2e_done` line, computes nearest-rank p50 / p99 / p99.9 / max of `post_gpu_us` with the existing
`percentile` (`:9-12`), plus medians of `post_recv_us`, `post_snap_us`, `post_submit_us`, and
prints exactly one line:

`bench-latency: n=<n> lost=<l> metric=key_to_gpu_done p50_ms=<x.xx> p99_ms=<x.xx> p999_ms=<x.xx> max_ms=<x.xx> recv_p50_ms=<x.xx> snap_p50_ms=<x.xx> submit_p50_ms=<x.xx> load=<b>,<a> cores=<n> status=<ok|not-verified>`

`status=not-verified` when `min(b, a) >= cores / 2` (D-R0-2, D-R0-26; `--cores N`, default
`hw.logicalcpu`), when the `latency_e2e_done` line is missing (the line then says `lost=na`), when `done n - lost` differs from the number of samples, or when `lost` is more than 1 % of `done n` (B-3); `n` in the line is the sample count (= keys asked for - lost); the line also carries `cores=<n>` before `status=`. Without `--load` the line
says `load=na,na` and `status=not-verified` (an unmeasured load is never `ok`). Exit 0 whenever the line was printed,
1 when there are no samples. With `n = 2000`, p99.9 is the 1998th of 2000 sorted samples (the
third largest).

**B5 `tests/tools/bench.sh`** (D-R0-14): a block after the 64-pane block and before the
`bench-load:` line (`:562`), reusing `$sb_bin` (`:394`) and `$echo_loop`:

- Wait (at most 120 s) for load < cores / 2, sample load, run one attempt in the background
  with the pattern of 2.3, so `$!` is the app's pid:
  `( cd "$work" && exec env -i PATH=/usr/bin:/bin HOME="$work/lat-home-<k>" TMPDIR="$work/lat-tmp-<k>/"
  INKTERM_LATENCY_LOG="$work/lat-<k>.log" INKTERM_LATENCY_E2E=2000 INKTERM_LOG=info
  "$sb_bin" --bench-hidden --focus on --no-flicker --cursor-blink off --exit-after 300000
  -e "$echo_loop" 2>"$work/lat-err-<k>.txt" ) & pid=$!`, with a seeded config
  `[sound]\nenabled = false` in its HOME (defensive; sound is off by default). Poll the log for
  `latency_e2e_done` (at most 300 s), then `kill "$pid"` and `wait "$pid"`.
- Sample load; run `latency-summary.py --e2e`. If the line says `status=not-verified`, one more
  attempt (at most 2 attempts in the bench stage, to bound its time); the last line is echoed
  into the bench log.
- The summary-and-row step is a function `lat_report LOG LOAD_BEFORE LOAD_AFTER`. A scripted
  check hook: with `INKTERM_BENCH_ONLY=latency` and `INKTERM_BENCH_LAT_LOG=<file>`, `bench.sh`
  skips every build, app run and other row, calls `lat_report` on that file with loads `0.00`,
  prints the `bench-load:` line and exits with its usual `$fail` (used by B-5 only).
- One row, always INFO, subject within 46 characters:
  `row "key latency, hidden (key_to_gpu_done)" "p50 X / p99 Y / p99.9 Z ms (n, lost)" "none yet (info)" INFO`;
  no result or `not-verified`: the same row with `no result` / `NOT VERIFIED (load b,a)`, still
  INFO. The existing owner row (`:564`) stays.
- The header comment of `bench.sh` (`:1-5`) gets one sentence: the hidden harness is
  informational until a budget is set.

**B6 `crates/inkterm-app/tests/hook_guard.rs`**: one test in the existing pattern (`:13-24`):
`INKTERM_LATENCY_E2E` is in the binary iff `cfg!(feature = "e2e-hooks")`. The release run of it
is the `wanderer-hook-guard` stage (`justfile:252-253`).

**B7 `scripts/ci/run.sh`** (D-R0-15), in the `bench)` case after the `bench-mem` keys
(`:615-617`):

```
bl="$(grep -E '^bench-latency: n=[0-9]+ lost=[0-9]+ metric=[a-z_]+ p50_ms=[0-9.]+ p99_ms=[0-9.]+ p999_ms=[0-9.]+ max_ms=[0-9.]+ .* load=[^ ]+ cores=[0-9]+ status=(ok|not-verified)$' "$log" | tail -1)"
```

When present, append `latency-p50=<x>ms latency-p99=<y>ms latency-p999=<z>ms latency-n=<n>
latency-lost=<l>` and, only when `status=not-verified`, `latency=not-verified`. These keys never
change `STATUS` or `REASON`, also not under `CI_STRICT=1`.

**B8 T-CI fixture**: `scripts/ci/fixtures/fixture-bench-latency.sh` prints two PASS rows, the
INFO latency row, `bench-load: loadavg=0.80,1.10 cores=10` and
`bench-latency: n=2000 lost=0 metric=key_to_gpu_done p50_ms=9.10 p99_ms=17.20 p999_ms=21.40 max_ms=24.00 recv_p50_ms=0.20 snap_p50_ms=2.10 submit_p50_ms=8.30 load=0.80,1.10 cores=10 status=ok`,
exit 0. Add it to `FIXTURE_STAGES` (`run.sh:26`), add its stage line to `last.golden`, and one
`check` in `selftest.sh` next to `:124-125` asserting
`^stage fixture-bench-latency PASS t=[0-9]*s pass=2 fail=0 info=1 loadavg=0.80,1.10 cores=10 latency-p50=9.10ms latency-p99=17.20ms latency-p999=21.40ms latency-n=2000 latency-lost=0$`.
The fixture numbers are invented test input, not measurements.

**B9 `docs/specs/ci.md`**: stage 22 text gains "an informational hidden key-latency row
(`docs/specs/refactor-step0.md`)"; the stage-line key list gains the `latency-*` keys.

### 3.3 Spike S-1 (first task of Part B, before B1-B9 are written)

Three questions decide the design; each is answered by a throw-away experiment in an
`e2e-hooks` build, isolated as section 6, and the answers are written into section 11 of this
file before the rest of Part B. The experiment's temporary lines (e.g. an `eprintln!` in
`Win::key`) are reverted before B1 starts: `git diff -- crates/` must be empty at that point.

- S-1a Does `NSWindow::sendEvent(keyDown)` from an `NSTimer` callback on the **hidden**
  window produce `WindowEvent::KeyboardInput` with `text = "a"` and reach `Win::key`
  synchronously (inside `sendEvent`)? Check: a temporary `eprintln!` in `Win::key` and the
  `key_to_present_us` line of the existing probe.
- S-1b Is the key delivered without queueing? Rule over 200 keys: **PASS** when every key has
  `post <= recv`, the median of `recv - post` is below 1 ms and its maximum is below 16.7 ms;
  anything else is FAIL.
- S-1c Does the hidden process nap? During a 60 s hidden run, read the process's App Nap state
  (Activity Monitor "App Nap" column, or `pmset -g assertions` / `taskinfo <pid>` where
  available) and record what was seen and how; the answer decides whether the App Nap guard of
  B1 is written (D-R0-28).

Fallback if S-1a or S-1b fails (D-R0-12): the only fallback is calling `keyDown:` on the
window's content view directly, re-checked with the same S-1a / S-1b rules. Any other outcome
(the fallback also fails, or a result that fits neither rule) **stops Part B** for a
coordinator decision; no hook that bypasses AppKit and winit is added in step 0 (a number that
skips the real input path would be misleading).

### 3.4 Acceptance criteria, Part B

- B-1 S-1 answers are recorded in section 11 with the commands used.
- B-2 A default release build has no `INKTERM_LATENCY_E2E` string; an `e2e-hooks` build has it
  (`hook_guard`, both feature states).
- B-3 One isolated hidden run with `n = 2000` writes one `latency_e2e_done n=2000 lost=<l>`
  line with `l <= 20` (1 %) and exactly `2000 - l` `key_e2e` lines with distinct `seq`; every line has
  `post_recv_us <= post_write_us <= post_snap_us <= post_submit_us <= post_gpu_us`.
- B-4 `latency-summary.py --e2e` prints exactly one `bench-latency:` line matching the B7
  regex; the old mode on an old-format log gives byte-identical output to HEAD (commands below).
- B-5 `just ci full bench` shows the INFO row and the `latency-*` keys on the stage line; the
  bench stage status is unchanged by the new block whatever its numbers are: with an empty log
  the summary exits 1 and prints no line, and one scripted run of the bench block against that
  empty log prints the `no result` INFO row, no FAIL row, and exits 0 (commands below).
- B-6 `just ci full ci-selftest` passes with the new fixture and the golden.
- B-7 `just clippy` (all three lines) and `just fmt-check` pass.
- B-8 Release behaviour unchanged: the default release binary built from HEAD (a `git worktree`
  in `target/`) and from the changed tree have the same set of `INKTERM_` strings (commands below).

Verification:

```
cargo build --release --locked --offline -q -p inkterm-app -p inkterm-term --bin inkterm --bin echo-loop
cargo build --release --locked --offline -q -p inkterm-app --features e2e-hooks --bin inkterm --target-dir target/bench-e2e
W="$(mktemp -d "$PWD/target/lat-XXXXXX")"; mkdir -p "$W/home/.config/inkterm" "$W/tmp"
printf '[sound]\nenabled = false\n' >"$W/home/.config/inkterm/inkterm.toml"
(cd "$W" && env -i PATH=/usr/bin:/bin HOME="$W/home" TMPDIR="$W/tmp/" INKTERM_LATENCY_LOG="$W/lat.log" \
  INKTERM_LATENCY_E2E=2000 INKTERM_LOG=info "$OLDPWD/target/bench-e2e/release/inkterm" --bench-hidden \
  --focus on --no-flicker --cursor-blink off --exit-after 240000 -e "$OLDPWD/target/release/echo-loop" 2>"$W/err.txt")
grep -c '^key_e2e ' "$W/lat.log"; grep '^latency_e2e_done' "$W/lat.log"
python3 -I tests/tools/latency-summary.py --e2e "$W/lat.log" --load 1.0,1.0 | grep -cE '^bench-latency: .* cores=[0-9]+ status=ok$'   # 1
# B-4 old mode unchanged:
printf 'key_to_present_us 3000\nkey_to_present_us 5000\n' >"$W/old.log"
python3 -I tests/tools/latency-summary.py "$W/old.log" >"$W/new.txt"; echo "rc=$?" >>"$W/new.txt"
git show HEAD:tests/tools/latency-summary.py >"$W/old.py"
python3 -I "$W/old.py" "$W/old.log" >"$W/head.txt"; echo "rc=$?" >>"$W/head.txt"
cmp "$W/head.txt" "$W/new.txt" && echo B-4-old-mode-ok
# B-5 empty log: no line, exit 1
: >"$W/empty.log"; python3 -I tests/tools/latency-summary.py --e2e "$W/empty.log"; echo "rc=$?"   # rc=1, no bench-latency line
# B-5 scripted bench block against the empty log: INFO "no result" row, no FAIL, exit 0
INKTERM_BENCH_ONLY=latency INKTERM_BENCH_LAT_LOG="$W/empty.log" tests/tools/bench.sh >"$W/b5.txt"; echo "rc=$?"   # rc=0
grep -cE '^key latency, hidden .*no result.* INFO$' "$W/b5.txt"   # 1
grep -c ' FAIL' "$W/b5.txt"                                       # 0
# B-8 release strings, HEAD vs tree:
git worktree add --detach target/b8-head HEAD
(cd target/b8-head && cargo build --release --locked --offline -q -p inkterm-app --bin inkterm --target-dir ../b8-head-target)
cargo build --release --locked --offline -q -p inkterm-app --bin inkterm
diff <(strings target/b8-head-target/release/inkterm | grep -o 'INKTERM_[A-Z0-9_]*' | sort -u) \
     <(strings target/release/inkterm | grep -o 'INKTERM_[A-Z0-9_]*' | sort -u) && echo B-8-ok
git worktree remove target/b8-head
cargo test --locked --offline -p inkterm-app --test hook_guard
cargo test --release --locked --offline -p inkterm-app --test hook_guard
cargo test --locked --offline -p inkterm-app --features e2e-hooks --test hook_guard
just ci full bench && grep '^stage bench ' target/ci/last.txt
just ci full ci-selftest
just clippy && just fmt-check
```

(The single run blocks for up to 240 s, `--exit-after`; it is ended by the app itself. The B-8
worktree is a scratch checkout under `target/`, removed afterwards; it creates no branch.)

---

## 4. Part C: ARCHITECTURE.md

### 4.1 Shape (D-R0-16)

matklad's form (matklad.github.io/2021/02/06/ARCHITECTURE.md.html): short, stable, names
instead of links that rot, no line numbers, no per-function docs. Short and stable: about
150-250 lines, describing only what exists. Sections, in this order:

1. **Bird's-eye view.** What Inkterm is (macOS terminal, Rust, winit + wgpu on Metal,
   alacritty_terminal engine, a lamp-and-ink look). The threads: main (winit and all AppKit),
   one PTY I/O + parse thread per pane under a `FairMutex<Engine>`, plus ink-map, image decode,
   config watch, settings writer, IPC, audio; no async runtime. Two paths in prose: **one
   keystroke** (`App::window_event` -> `Win::key` routing -> `encode_key` ->
   `Terminal::write_input` -> write queue + poller) and **one PTY read** (parse under the lock ->
   coalesced wake -> `UserEvent::Wakeup` -> `pane_events` -> redraw -> snapshot -> renderer ->
   present). The session server (`inkterm-mux`) is described as present but not wired into the
   app.
2. **Codemap**, one subsection per workspace crate, today's nine, each headed
   `### <crate name>` (e.g. `### inkterm-term`): purpose in one or two
   sentences, the important types and entry points by name (e.g. `App`, `UserEvent`, `Win`,
   `Win::with_pane`, `Terminal`, `Snapshot`, `Backend`, the render `gpu` / `content` modules,
   `schema`, `rows`, `store`, `Audio`, the workspace `space` / `session` / `sidebar` modules, the
   mux-proto `frame` / `control` / `data` modules, the mux `server`), and the crate's
   architecture invariant in one line ("never depends on winit", ...). File-level detail is
   referenced to `docs/MAP.md`, not repeated.
3. **Invariants.** Only invariants that a check enforces, each with its guard named
   (D-R0-17). The list of 4.2.
4. **Cross-cutting concerns.** Test tiers today (`just ci fast`, `just ci`, `docs/specs/ci.md`),
   test hooks gated by `e2e-hooks` / `soak` / `debug_assertions` and guarded by `hook_guard`,
   performance budgets in `docs/PERF.md` / SPEC 9, decisions in `docs/DEVIATIONS.md`, spec-first
   process (`docs/MAP.md` "Development process").
5. **Target architecture.** One line pointing to `docs/specs/target-architecture.md` (planned
   structure; the rule test already carries its future rules, D-R0-21). Nothing planned is
   described in `ARCHITECTURE.md` itself.
6. **Keeping this file true.** A change that adds a crate or a cross-crate edge updates this
   file and the rule table in `arch_rules.rs` in the same commit.

Content rules: English; no absolute paths, no paths outside the repository, no reference to the
owner's private notes (the file is public with the repository, `README.md`/`CONTRIBUTING.md`
style); every factual claim about today's code is something the builder re-checks in the repo
(the facts of section 1 are the starting set).

`docs/specs/target-architecture.md` (new, D-R0-16): the owner-approved target, every item marked
**planned**: the crate map (new crates `inkterm-types`, `inkterm-core`, `inkterm-macos`;
`inkterm-app` as a thin leaf; the "depends on / must not" column, worded as corrected in D-R0-29:
render may reach wgpu, config may reach the Objective-C runtime through `notify`), the target
thread model and data flows in a few lines, and the 13-step migration list (steps 0-12) with one
line per step. It copies that content; it does not link outside the repository. Same content
rules as `ARCHITECTURE.md`.

### 4.2 Invariants to list (each enforced today or by Part D)

| # | Invariant | Guard |
|---|---|---|
| I-1 | Library crates never reach `winit`, `objc2-app-kit`, `muda`, `arboard`, `global-hotkey`, `objc2-user-notifications`; only `inkterm-app` does | `arch_rules` (D) |
| I-2 | Only `inkterm-render` reaches `wgpu` / `naga` / `raw-window-handle`; `inkterm-render` never reaches `winit` in its normal graph | `arch_rules` |
| I-3 | Objective-C runtime crates reach a library crate only through its named carrier: config through `notify`, audio through `rodio`, render through `wgpu`; no library crate has a direct `objc2*` / `block2` dependency | `arch_rules` |
| I-4 | Layering: input, workspace, config, audio, term, render, mux-proto depend on no other inkterm crate; mux depends only on term and mux-proto; the app is the only leaf | `arch_rules` |
| I-5 | `inkterm-input` has no dependencies; `inkterm-mux-proto` depends only on serde and serde_json | `arch_rules` |
| I-6 | No `unsafe` in config, audio, workspace, input, mux-proto (`forbid`) and term, render, mux (`deny`) | `#![forbid/deny(unsafe_code)]` in each `lib.rs` (`crates/inkterm-config/src/lib.rs:13`, `-audio/src/lib.rs:10`, `-workspace/src/lib.rs:18`, `-input/src/lib.rs:12`, `-mux-proto/src/lib.rs:13`, `-term/src/lib.rs:10`, `-render/src/lib.rs:20`, `-mux/src/lib.rs:12`) |
| I-7 | A default build carries no e2e hook | `crates/inkterm-app/tests/hook_guard.rs` |
| I-8 | No network crate or API anywhere (SEC-7) | `just net-guard` (`justfile:70-77`) |
| I-9 | The `esctest-harness` and `single-pane` features are never enabled by the app | `just single-pane-guard`, `just esc` (`justfile:62-68`, `:107`) |

### 4.3 Acceptance criteria, Part C

- C-1 `ARCHITECTURE.md` exists at the root with the six sections of 4.1 in order;
  `docs/specs/target-architecture.md` exists and section 5 of `ARCHITECTURE.md` is one line
  pointing to it.
- C-2 Every workspace member from `cargo metadata` has a codemap subsection `### <name>`, and
  there is no `### inkterm-*` subsection for a crate that does not exist.
- C-3 Every invariant in section 3 of the file names its guard, and every guard named exists.
- C-4 Every item of `docs/specs/target-architecture.md` is marked planned; `ARCHITECTURE.md`
  names no planned crate (`inkterm-types`, `inkterm-core`, `inkterm-macos`).
- C-5 Neither file contains an absolute or home path, a path outside the repository, a reference
  to private notes, or a line number after a file name.

Verification:

```
grep -n '^## ' ARCHITECTURE.md
cargo metadata --format-version 1 --offline --locked --no-deps | python3 -I -c 'import json,sys; [print(p["name"]) for p in json.load(sys.stdin)["packages"]]' >target/members.txt
while read c; do grep -q "^### $c\$" ARCHITECTURE.md || echo "missing codemap: $c"; done <target/members.txt   # expect nothing
grep -o '^### inkterm-[a-z-]*$' ARCHITECTURE.md | sed 's/^### //' | grep -vxFf target/members.txt   # expect nothing
grep -nE 'inkterm-(types|core|macos)' ARCHITECTURE.md                                             # expect nothing
grep -nE '/Users/|/home/|/private/|/tmp/|/var/|/Applications/|Documents/|~/|\$HOME|brain|obsidian|vault|\.(rs|toml|md|sh|py|json|yml):[0-9]+' ARCHITECTURE.md docs/specs/target-architecture.md   # expect nothing
grep -c -i 'planned' docs/specs/target-architecture.md
```

---

## 5. Part D: dependency-rule test

### 5.1 Where and how (D-R0-18)

`crates/inkterm-app/src/arch_rules.rs`, included from `main.rs` with
`#[cfg(test)] mod arch_rules;`. A unit test of the app binary runs in `just ci fast`
(`test-unit`: `--lib --bins`, `justfile:101-103`) and in `just test`; an integration test in
`tests/` would not run in the fast gate. Step 2 (app `lib.rs`) moves the module with the rest.

The test runs `cargo metadata --format-version 1 --offline --locked --all-features
--filter-platform <triple>` for `aarch64-apple-darwin` and `x86_64-apple-darwin` (both shipped,
`justfile:341`), with `--manifest-path` = `CARGO_MANIFEST_DIR/../../Cargo.toml` and the cargo
binary from the `CARGO` environment variable (fallback `cargo`). It parses with `serde_json`
(already a normal dependency of the app, `Cargo.toml:54`); no new crate. A failing or
non-UTF-8 `cargo metadata` fails the test with its stderr (a stale `Cargo.lock` fails loudly
through `--locked`). The graph is built from `packages[]` (id -> name) and
`resolve.nodes[].deps[]` (`pkg`, `dep_kinds[].kind`).

Override for negative checks: when `INKTERM_ARCH_METADATA=<file>` is set, the test reads that
one metadata JSON file instead of running `cargo metadata` (once, in place of both targets) and
says so in its output. Nothing else changes.

Structure: a pure function `check(graph: &Graph, rules: &[Rule]) -> Vec<Violation>` over an
in-memory graph (package name -> list of (dependency name, kinds)); the `#[test]` builds the
graph from metadata and asserts `check(...)` is empty, printing every violation as
`<rule id>: <crate> -> <path a -> b -> c>`. Only edges of kind normal and build count; dev edges
are ignored (D-R0-19).

### 5.2 Name sets (D-R0-20)

- `WINDOW` = `winit`, `raw-window-handle`, `raw-window-metal`, `tao`.
- `GPU` = names starting `wgpu`, plus `naga`, `metal`.
- `APPKIT` = `objc2-app-kit`, `muda`, `arboard`, `global-hotkey`, `objc2-user-notifications`,
  names starting `cocoa`.
- `OBJC` = `objc2`, names starting `objc2-` not in `APPKIT`, `block2`, `dispatch`, `dispatch2`,
  names starting `core-foundation`, `core-graphics`, `coreaudio`.

### 5.3 Rules for today's crates

"Reaches" = in the transitive closure over normal + build edges. "Behind walls W" = the closure
computed without expanding the dependencies of crates in W (the carrier itself is reached; what
it pulls is its business). GUI sets are always checked without walls.

| Rule | Crate(s) | Condition |
|---|---|---|
| R-1 | term, config, workspace, input, audio, mux, mux-proto | reaches nothing in `WINDOW`, `GPU`, `APPKIT` |
| R-2 | render | reaches nothing in `APPKIT`, and not `winit` / `tao` |
| R-3 | config | `OBJC` not reachable behind walls {`notify`} |
| R-4 | audio | `OBJC` not reachable behind walls {`rodio`} |
| R-5 | render | `OBJC` not reachable behind walls {`wgpu`} |
| R-6 | term, workspace, input, mux, mux-proto | `OBJC` not reachable at all |
| R-7 | every crate except app (and, later, macos) | no direct dependency in `OBJC` or `APPKIT` |
| R-8 | input | no direct normal or build dependency at all |
| R-9 | mux-proto | direct normal + build dependencies are exactly {serde, serde_json} |
| R-10 | layering | direct inkterm dependencies: input, workspace, config, audio, term, render, mux-proto: none (plus `inkterm-types` once it exists); mux: {term, workspace, mux-proto} (plus types; workspace since WP-SS4, D-SS-76); app: any |
| R-11 | render | never reaches `inkterm-term` |
| R-12 | membership | every workspace member is named in the rule table; an unknown crate fails as `unclassified` |

Decisions on today's real edges (section 1.2):

- **E1 config -> notify -> objc2-core-services ... objc2: allowed** behind the `notify` wall
  (R-3). It is the FSEvents backend of live config reload (FR-CFG-1); no AppKit, no window.
  Noted for step 4 / the target crate `inkterm-core`, which will depend on config: the wall is
  inherited (R-F2), so core does not fail; moving the watcher out of config is a possible later
  clean-up, not a step-0 change.
- **E2 audio -> rodio -> cpal -> CoreAudio / Foundation: allowed** behind the `rodio` wall
  (R-4). Playback is the crate's job.
- **E3 render -> wgpu -> wgpu-hal -> Metal / QuartzCore / Foundation, and
  wgpu-types -> raw-window-handle: allowed** (R-2 does not forbid `GPU` or `raw-window-handle`
  for render; R-5 walls `OBJC` behind `wgpu`). render has no direct `objc2*` dependency (R-7).
- **E4 render -[dev]-> winit: allowed**; dev edges do not count (D-R0-19). The proto example and
  tests need a window.
- No other edge into the sets exists today (1.2), so R-1, R-6, R-8..R-11 pass on HEAD.

### 5.4 Rules for future crates (D-R0-21)

Kept in the same table, inactive while the crate is absent from the metadata (the test prints
`rule <id> inactive: <crate> absent` once per run, so a typo cannot hide silently: the names are
fixed here, and a present crate with no rule fails R-12).

| Rule | Crate | Condition (when present) |
|---|---|---|
| R-F1 | inkterm-types | no normal or build dependency at all |
| R-F2 | inkterm-core | direct inkterm deps within {types, input, workspace, config}; reaches nothing in `WINDOW`, `GPU`, `APPKIT`; `OBJC` not reachable behind walls {`notify`} (inherited through config); never reaches `inkterm-term`, `inkterm-render`, `inkterm-audio`, `inkterm-mux`, `inkterm-app` |
| R-F3 | inkterm-macos | direct inkterm deps within {types, config}; reaches nothing in `GPU`; never reaches `inkterm-term`, `inkterm-render` (`WINDOW`, `APPKIT`, `OBJC` allowed: it is the platform crate) |
| R-F4 | inkterm-term, -render, -workspace, -config | `inkterm-types` becomes an allowed direct dependency (R-10 already lists it) |

R-7 exempts app and macos. When `inkterm-macos` exists the target says AppKit moves there; a rule
"app has no direct `objc2-app-kit`" is step 8's to add, not step 0's.

### 5.5 Sensitivity (D-R0-22)

Unit tests of `check` on synthetic graphs, in the same module:

1. term -> x -> winit: one R-1 violation with the path `inkterm-term -> x -> winit`.
2. config -> notify -> objc2: no violation; config -> toml_edit -> objc2: one R-3 violation.
3. render -[dev]-> winit only: no violation; render -[normal]-> winit: one R-2 violation.
4. mux-proto -> serde, serde_json, itoa: one R-9 violation.
5. A member named `inkterm-foo`: one R-12 violation; `inkterm-types` with one dependency: one
   R-F1 violation; `inkterm-core` absent: no violation and one "inactive" note.
6. term -[build]-> winit: one R-1 violation (build edges count).
7. config -> notify -> objc2-app-kit: one R-1 violation (a carrier wall excuses `OBJC` only,
   never the GUI sets).

### 5.6 Acceptance criteria, Part D

- D-1 On HEAD the test passes for both targets; it prints the inactive future rules.
- D-2 The sensitivity tests pass, and the real test fails with an R-1 line
  `inkterm-term -> winit` when pointed (`INKTERM_ARCH_METADATA`) at a metadata JSON edited to add
  a normal edge inkterm-term -> winit. No manifest and no `Cargo.lock` is edited;
  `git status --short` is the same before and after.
- D-3 Runs offline and inside the ci isolation (`just ci fast` passes).
- D-4 Run time of the test below 2 s on a warm machine.

Verification:

```
cargo test --locked --offline -p inkterm-app --bin inkterm arch_rules -- --nocapture
just ci fast && grep '^stage test-unit ' target/ci/last.txt
# D-2: edited metadata copy, no manifest change
git status --short >target/d2-before.txt
cargo metadata --format-version 1 --offline --locked --all-features --filter-platform aarch64-apple-darwin >target/d2-meta.json
python3 -I - target/d2-meta.json <<'PY'
import json, sys
p = sys.argv[1]; m = json.load(open(p))
ids = {x["name"]: x["id"] for x in m["packages"]}
for n in m["resolve"]["nodes"]:
    if n["id"] == ids["inkterm-term"]:
        n["deps"].append({"name": "winit", "pkg": ids["winit"], "dep_kinds": [{"kind": None, "target": None}]})
json.dump(m, open(p, "w"))
PY
INKTERM_ARCH_METADATA="$PWD/target/d2-meta.json" cargo test --locked --offline -p inkterm-app --bin inkterm arch_rules -- --nocapture 2>&1 | grep 'R-1: inkterm-term -> winit'   # one line; the test FAILS
git status --short | diff target/d2-before.txt - && echo D-2-clean
```

---

## 6. Constraints for the implementer

### 6.1 Hard rules

- The live `/Applications/Inkterm.app`, its config (`~/.config/inkterm/`), its state, logs and
  its sockets under the real `$TMPDIR/inkterm-<uid>/` are hands-off: not written, not signalled,
  and not read beyond a metadata listing only (names and mtimes, 6.2).
- Every app run uses a binary built from this tree (in `target/`), its own `HOME` and `TMPDIR`
  (and `XDG_*` where the script already sets them) under `target/`, `env -i`, hidden
  (`--bench-hidden`) and `--exit-after`. Bench and baseline runs go through the ci driver or the
  new scripts, which do this; a bare `just bench` (its `start_app` sets only `HOME`,
  `bench.sh:121-131`) is not used during step 0; use `just ci full bench`.
- No `pkill`, `killall` or `kill` by name; only `kill <pid>` of a process the script itself
  started.
- No new third-party crate, no new direct dependency; the only manifest change is
  `"objc2-foundation/NSTimer"` (and, only if S-1c requires it, `"objc2-foundation/NSProcessInfo"`)
  in the `e2e-hooks` feature list (D-R0-23). `Cargo.lock` stays
  byte-identical.
- No commits, no pushes; the existing uncommitted `.gitignore` change is left as it is.
- No behaviour change of a default or release build (B-8, hook_guard).
- `unsafe` only in `latency_e2e.rs`, each block with a `// SAFETY:` comment (workspace lint
  `undocumented_unsafe_blocks`, `Cargo.toml:86`).

### 6.2 Check that the live app was not touched

Before and after each run session, a metadata listing only (no file content is read):

```
pgrep -x inkterm -l; ls -l "$TMPDIR"/inkterm-"$(id -u)"/ 2>/dev/null
```

The pids and the lock / socket files (names and mtimes) must be the same before and after.

---

## 7. Definition of done for step 0

- A-1..A-4, B-1..B-8, C-1..C-5, D-1..D-4 met; commands of 2.5, 3.4, 4.3, 5.6 run and their
  output kept in the reviewer hand-off.
- `just ci fast` passes; `just ci full` changes no existing stage's status (it stays red only
  where it was red by design, `bench-wanderer`).
- Independent review of each part's diff against this spec.
- `docs/PERF.md` "Refactor baseline" filled; rows that could not be taken under the D261 load rule say
  NOT VERIFIED.

---

## 8. Decisions

| # | Decision | Reason |
|---|---|---|
| D-R0-1 | Step 0 is measurement and guard rails only; every new runtime line is behind `e2e-hooks` | Owner decision D1 and the coordinator default; a baseline taken with a changed app would not be a baseline |
| D-R0-2 | Load rule: smaller of the 1-minute load before / after `>= hw.logicalcpu / 2` = NOT VERIFIED (D-R0-26), load and core count recorded with every number, wait <= 120 s before an attempt, <= 3 attempts (2 inside the bench stage); concurrent cargo / rustc / fuzz processes count as NOT VERIFIED | Coordinator ruling D-R0-26; the bench limit bounds the stage time. D261 is untouched |
| D-R0-3 | `just timings` = `tests/tools/timings.sh`, rows T1..T7, dedicated `target/timings`, `/usr/bin/time -p` wall time, `--timings` HTML kept, hot rows median of 3 | The migration page names cold build and hot check/build after touching app and term; T2 / T7 add the test-link cost that step 1 targets |
| D-R0-4 | `just baseline` = `tests/tools/baseline.sh`: idle rows I1..I3 as the bench rows but 5 runs and isolated; I4 = 64 panes with one 1 Hz ticker; M1..M3 = per-pane footprint with full scrollback through the existing `script:idle` / `script:bench64` hooks and `INKTERM_TEST_SHELL` | No new app code; I4 is the scaling case of step 3; M3 is the SPEC 9 worst case the existing row does not cover |
| D-R0-5 | PERF.md gets one appended section, "Refactor baseline", in the fixed form of 2.4 | Later steps compare against one table |
| D-R0-6 | Neither new recipe is a ci stage; names avoid the `bench` / `e2e-` prefixes | Owner-run measurements on a quiet machine; `ci-meta` coverage rule stays as it is |
| D-R0-7 | The harness runs hidden and isolated, behind `e2e-hooks`, driven by an env variable `INKTERM_LATENCY_E2E=<n>` that needs `INKTERM_LATENCY_LOG` | Same pattern as the other e2e hooks; no window on the owner's screen |
| D-R0-8 | The existing probe line `key_to_present_us` and `just latency-owner` stay unchanged | The owner's manual method keeps working and comparable |
| D-R0-9 | Metric = `key_to_gpu_done` (post -> `device.poll` return of the echo frame), hidden runs only; no visible-run mode and no `key_to_submit` metric in step 0; never labelled present / photon; not judged against the SPEC 9 budget | wgpu 30.0.2 keeps the drawable private (1.4); a hidden window has none; the owner's visible method stays `just latency-owner` |
| D-R0-10 | One clock: `CLOCK_UPTIME_RAW` via `libc::clock_gettime`, ns; the synthetic `NSEvent.timestamp` is set from it | No mixing of `Instant` and AppKit time; libc is already a dependency |
| D-R0-11 | Driver: 50 warm-up + `n` keys (2000 in bench), letters a..z, key-down + key-up, gap 40 ms + xorshift32 jitter [0, 16.667) ms after the close, 500 ms timeout = lost | Keys never overlap; phase spread against 60 Hz offscreen pacing; with 2000 keys p99.9 is the third largest sample |
| D-R0-12 | Keys enter through `NSWindow::sendEvent` from an `NSTimer`, outside winit callbacks; spike S-1 first with the S-1b pass rule; the only fallback is the content view's `keyDown:`; any other outcome stops Part B for a coordinator decision; no injection that bypasses AppKit / winit | The real input path is what later steps change; a re-entrant winit handler would queue the event and add artificial delay (S-1b) |
| D-R0-13 | ANSI virtual key codes of the letters (a 0, s 1, d 2, f 3, h 4, g 5, z 6, x 7, c 8, v 9, b 11, q 12, w 13, e 14, r 15, y 16, t 17, o 31, u 32, i 34, p 35, l 37, j 38, k 40, n 45, m 46) | winit derives the physical key from the key code and the text from `characters`; both must agree (codes from Carbon `Events.h`, unverified here; S-1a checks the text) |
| D-R0-14 | bench.sh: one INFO row and one `bench-latency:` line, built from the existing e2e-hooks binary, `env -i`, own HOME / TMPDIR, sound off in the seeded config, ended by its own pid | Informational until a budget is set; no extra build |
| D-R0-15 | run.sh: `latency-*` keys on the bench stage line, never a status change, also under `CI_STRICT=1`; one new T-CI fixture | The parser is tested like every other bench key (T-CI) |
| D-R0-16 | `ARCHITECTURE.md` in matklad's shape, short and stable, describes only what exists, six sections, no line numbers, no paths outside the repo; the planned target (crate map, thread model, 13 steps) lives in `docs/specs/target-architecture.md`, to which `ARCHITECTURE.md` points in one line | Agents start cold; the file must stay true without churn and be publishable; planned structure changes per step and would churn it |
| D-R0-17 | The invariants section lists only invariants with a named guard (I-1..I-9) | An unchecked invariant drifts; this is the "no unchecked invariants" principle of the target |
| D-R0-18 | The rule test is a unit test module of the app binary (`arch_rules`), runs `cargo metadata --offline --locked --all-features` for both Apple targets, parses with `serde_json` | Runs in `just ci fast`; no new crate; feature-gated deps cannot hide |
| D-R0-19 | Only normal and build edges count; dev edges are ignored | Dev edges do not ship; render's dev `winit` is legitimate |
| D-R0-20 | Name sets WINDOW, GPU, APPKIT, OBJC as in 5.2 | One place to extend; prefixes catch new `objc2-*` frameworks |
| D-R0-21 | Rules R-1..R-12 for today; R-F1..R-F4 activate when their crate appears; an unknown member fails | Guard rails for steps 2-8 exist before the crates do |
| D-R0-22 | Synthetic-graph sensitivity tests plus one manual negative check (D-2) | Proves the test can fail, as `hook_guard` does for hooks |
| D-R0-23 | Manifest: only `"objc2-foundation/NSTimer"` (and `"objc2-foundation/NSProcessInfo"` only if D-R0-28 applies) added to the `e2e-hooks` feature list; no new crate or direct dependency | Owner constraint; a default build enables nothing new; `Cargo.lock` unchanged |
| D-R0-25 | Real present (photon) time is deferred to step 9 (coordinator ruling on former T-R0-1, option 1). Step 0 ships `key_to_gpu_done` under that name; step 9 adds the present timestamp (`MTLDrawable` presented time) together with its pacing and drawable rework | The drawable is private in wgpu-hal 30.0.2 and a hidden run has none; step 9 reworks that path anyway |
| D-R0-26 | Load threshold = the D261 rule: valid when the smaller 1-minute load sample is below `hw.logicalcpu / 2` (5.0 here); load and core count recorded with every number. The same threshold replaces the 2.0 threshold of the provisional session-server gates of D-SS-73 (coordinator ruling on former T-R0-2) | One load rule across benches; this machine rests at about 2-3. Coordinator addition (2026-12-01): a run is valid only if load1 < hw.logicalcpu/2 AND no agent or cargo/rustc process of ours is running (`pgrep -x cargo; pgrep rustc`, ignoring the measured app's own pid); load1 and the core count are recorded every round; a run above the limit is discarded, not counted |
| D-R0-26a | **Coordinator ruling (owner decision, 2026-12-03), amends D-R0-26, D-R0-2 and D-R0-31 for new runs:** (1) No wait for load1. Every run starts immediately. load1 (field 2 of `sysctl -n vm.loadavg`) and the core count are still recorded for every run/round. (2) The guard stays: no other cargo/rustc of ours (pgrep check) runs during a measurement. If one runs, wait in 30 s samples, at most 20, and on exhaustion behave exactly as the old wait-exhausted rule. (3) A/B comparisons keep interleaved rounds and are judged on medians, as already specified. (4) An absolute-number gate (a comparison against fixed numbers or old baselines, not same-session A/B) does not block. It is reported with its loads and marked NOT VERIFIED. (5) Runs already made under D-R0-26 stay valid. | The background load on this Mac is permanent; a load threshold of `hw.logicalcpu / 2` can no longer be met, so waiting for it only stops every measurement. The no-concurrent-build guard keeps our own work from distorting a run; same-session interleaved A/B on medians cancels a steady background load |
| D-R0-27 | `docs/specs/session-server.md` is amended in Part A: its load < 2.0 lines (provisional gates, D-SS-73) state the D-R0-26 rule instead | One load rule; coordinator ruling |
| D-R0-28 | S-1c checks App Nap in a hidden run and its observation goes into the PERF.md baseline header. Only if the process naps, the latency driver takes an `NSProcessInfo` activity (`UserInitiated | LatencyCritical`) when it is created, i.e. only when `INKTERM_LATENCY_E2E` is set, under `e2e-hooks`. The baseline rows I1-I4, M1-M3 never use it | The harness measures the input-to-frame path, not timer coalescing; the baselines measure real behaviour, nap included |
| D-R0-29 | Wording correction of the owner's architecture notes (migration row 0): it said core/term/render/config/workspace never reach winit, wgpu or objc2; measured E1 and E3 show render reaches wgpu (its job) and config reaches the Objective-C runtime through `notify`. The notes were corrected on 2026-12-01; the rules of section 5 follow the measured graph | The rule test must encode the real, decided graph, not a wording that fails on HEAD |
| D-R0-24 | Order D, C, B (S-1 first), A; baselines taken last with the final tooling | The rule test protects the following work; the latency numbers in PERF come from the final harness |
| D-R0-30 | Key injection uses `keyDown:` / `keyUp:` on the window's content view, not `NSWindow::sendEvent` | S-1 showed `sendEvent` delivers 0 events to a hidden, non-key window (its first responder is the `WinitWindow`); the fallback of D-R0-12 passed S-1a and S-1b. Evidence: section 11 |
| D-R0-31 | Before T2 the quiet wait is up to 300 s (`wait_quiet` takes a bound argument; default 120 s) | T1 drives load1 to about 31 and it takes about 145 s to decay below 5.0; with 120 s T2 could never be verified. T2 stays NOT VERIFIED, with its load shown, if the load is still too high |

---

## 9. Coordinator rulings (2026-12-01, resolved)

- Former T-R0-1 (true present time unreachable with wgpu 30.0.2): option 1, defer to step 9.
  Recorded as D-R0-25. The rejected options were an `e2e-hooks` swizzle of
  `-[CAMetalLayer nextDrawable]` and a patched wgpu-hal.
- Former T-R0-2 (2.0 load threshold against a resting load of about 2-3): the D261 rule, half
  the logical cores. Recorded as D-R0-26; it also replaces the 2.0 threshold of the provisional
  session-server gates of D-SS-73.
- 2026-12-03, owner decision relayed by the coordinator: the background load is permanent; no new
  run waits for low load. Recorded as D-R0-26a (2.1, section 8); runs made under D-R0-26 stay
  valid.

---

## 10. Unverified statements (collected)

- `NSWindow::sendEvent` of a synthetic key on a hidden winit window reaches `Win::key`
  synchronously (S-1a, S-1b).
- Whether a hidden run is subject to App Nap (S-1c).
- The ANSI key code table of D-R0-13.
- `cargo metadata --offline` can run while `cargo test` executes the test binary (no lock
  conflict); D-3 checks it.
- With `--no-flicker --cursor-blink off` and gaps of at least 40 ms the 60 Hz offscreen pacing
  rarely delays the echo frame; `post_snap_us` and `post_submit_us` show it if not.
- That baseline runs reach load < cores / 2 on this machine within the wait (D-R0-26). Superseded
  for new runs by D-R0-26a (2026-12-03): the load is permanently above that limit.

## 11. Spike S-1 results

Run 2026-12-01 on `session-server` at `82634d8`, Apple M5 (10 logical cores), release `e2e-hooks`
build in `target/bench-e2e` with temporary code: a repeating `NSTimer` (0.05 s, block API, main run
loop) on the first window that, after 60 ticks, posted 200 synthetic `a` key-down + key-up events
built with `keyEventWithType:...` (as `hotkey_panel.rs` does) with `timestamp` and `windowNumber` of
the window, an `eprintln!` at `Win::key` entry (`recv`) and the post stamp (`CLOCK_UPTIME_RAW` ns). All
runs: `env -i PATH=/usr/bin:/bin HOME=<target/s1-*/home> TMPDIR=<target/s1-*/tmp/>
INKTERM_LATENCY_LOG=... inkterm --bench-hidden --focus on --no-flicker --cursor-blink off
--exit-after <ms> -e echo-loop`, load 1 min 3.82 before, 3.91 after (5.0 limit).

- **S-1a with `NSWindow::sendEvent`: FAIL.** 0 `Win::key` lines in 4 runs (about 200 events each).
  The hidden window is not visible, not key and not main, and its first responder is the
  `WinitWindow` itself, not the `WinitView` (printed: `visible=false key=false main=false
  firstResponder=<WinitWindow>`), so the key-down never reaches winit's view.
- **Fallback (D-R0-12): `keyDown:` / `keyUp:` sent to `window.contentView` (the `WinitView`).**
  S-1a PASS: 192 `Win::key` lines (96 presses and 96 releases) in an 8 s run (the first fallback run), `text = Some("a")` on every press, and `Win::key`
  runs synchronously inside the call (the `recv` line precedes the line printed after `keyDown:`
  returns). The existing probe wrote one `key_to_present_us` line per key (200 of 200) in the 22 s run, the one the S-1b numbers below come from.
- **S-1b with the fallback: PASS.** 200 keys: `recv < post` for 0 keys, median `recv - post` =
  0.146 ms (min 0.059 ms), maximum 4.181 ms (rule: all `post <= recv`, median < 1 ms, max < 16.7
  ms). Injection path chosen: `keyDown:` / `keyUp:` on the content view, scheduled from an
  `NSTimer`, outside any winit callback. It still goes through winit's view and `Win::key`; it
  bypasses only `NSWindow::sendEvent` routing.
- **S-1c: the hidden process is throttled like an App Nap process (indirect evidence).** Direct
  tools were not usable: `taskinfo` needs root (`must be run as root`), `pmset -g assertions` and
  `lsappinfo` list no entry for the isolated binary (the only Inkterm entry belongs to the live
  app and was not touched), and Activity Monitor was not driven. Observed instead: the 0.05 s
  `NSTimer` of a 75 s hidden run (914 ticks) kept 50.0 ms for the first 10 s, then alternated
  between 50 and 100-150 ms for the rest (median interval per 10 s window: 50.0, 50.0, 103.9,
  111.5, 50.5, 100.1 ms; max 150.0 ms), the timer coalescing App Nap applies. `ps` state `SN`.
  Answer for D-R0-28: **a hidden run naps, so the activity guard is written** (feature
  `objc2-foundation/NSProcessInfo` added to `e2e-hooks`). The effect of the guard on the timer
  cadence was not measured separately (NOT VERIFIED); the 2000-key runs of Part B had 0 lost keys.
- `git diff -- crates/` before B1: only the intended `crates/inkterm-app/src/main.rs` line of Part
  D (the temporary spike file and edits were removed; see the progress note).
