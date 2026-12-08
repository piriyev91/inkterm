# Refactor step 9, slice 9a: the frames of an on-screen window are paced by its display link, and the wait in `get_current_texture` is measured - implementation specification

Status: **draft 3, 2026-12-08: the pre-build visible session recorded (10.5); the coordinator's rulings on O-1..O-12 recorded (D-R9-48..D-R9-52; D-R9-53 records where the pre-build rulings live); reviewed (PASS-WITH-FIXES), fixes applied.** Step 9 of the 13-step migration
(`docs/specs/target-architecture.md`, migration row 9: "Render pipeline: lock only for the
snapshot, per-row instance cache, cached composite, display-link pacing, renderer
quality-of-service by visibility, resize coalescing, a measured drawable count, and the real
present timestamp for the key-latency harness. Acceptance: no main-thread stall in
`get_current_texture` under a `cat` flood."). This spec builds **the first slice only (9a)**:
the instrument that measures the row's acceptance sentence, and display-link pacing, the one
change of the row aimed at that sentence. Slices 9b to 9e of row 9 are deferred follow-ups
(D-R9-1, section 21 O-1). **Row 10 (the render-thread spike) runs only if step 9 fails its
acceptance**, so the acceptance is defined exactly here (section 10) and its numbers are
recorded (section 17, R9-REC-3). Steps 3b, 4b, 5b, the step 6 follow-up, slices 7b-7d and 8b-8e
are out of scope; the session server (`crates/inkterm-mux`, `crates/inkterm-mux-proto`,
`docs/specs/session-server.md`) is not touched. Decisions **D-R9-1..D-R9-53** (section 14).
Section 21 lists the items raised for the coordinator, O-1..O-12, all closed by the coordinator's
rulings D-R9-48..D-R9-52; D-R9-53 records where the pre-build rulings live.

**Owner rule (in force from 2026-12-03): the spec decides everything before the build** (names,
paths, contents, commands, expected numbers); the developer never chooses. A point this spec does
not close is a gap: **the developer stops and reports it** (section 19.3).

Claims marked **(verified)** were checked on 2026-12-08 in `~/Documents/inkterm`, branch
`session-server`, HEAD `5f7d371` (`docs: step 8 records`), by reading the files cited or by the
read-only command named. **(spike)** = proven on 2026-12-08 in throw-away copies of `5f7d371`
(`git archive`, outside the repository, own `CARGO_TARGET_DIR`; D-R9-39): both parts were
written and applied there and `cargo fmt --all -- --check`, the three `cargo clippy` runs of
`just clippy`, `cargo check --all-targets` in the default, `e2e-hooks` and `soak` builds, the
release build, the app's library unit tests, the crate `inkterm-macos`'s tests, the listings,
`just ci fast` and the non-bench stages of `just ci full` ran (22 of the 23; `esc` could not,
U-9); the app was started only hidden, by those ci stages and as automation runs with their
own `HOME` and `TMPDIR`; nothing ran in the repository except read-only commands. **(sourced)** = taken from the step 8 record
(`docs/specs/refactor-step8.md` section 17, `target/r8-b-artifacts/`) or the step 6 record
(`target/r6-b-artifacts/`), not re-measured. **(computed)** = derived from a measured number by
the arithmetic shown. **(read)** = read in the source of a dependency, not observed at run
time. **NOT VERIFIED** = not observed; section 15 collects those. Line numbers are of the BASE
tree; they are hints for the reviewer, not anchors: nothing in this step is typed or searched
for by hand.

**The one thing the spike could not do:** during the whole spike the Mac's screen was locked,
so no window was ever on screen and `get_current_texture` was never reached with a drawable.
The wait this step is about, at BASE and after, is therefore **NOT VERIFIED** by the spike
(U-1, U-2, O-2). **After the spike, on 2026-12-08, one visible session was run with the spike's
two release binaries** (the pre-build session, 10.5; D-R9-49): it is the first measurement, it
is the reference for the thresholds of 10.2, and statements it showed are marked
**observed (once)**. The session of AC-11 measures the committed binaries.

Both parts are applied from patch files (D-R9-37); the patches are the normative text and are
formatted (`cargo fmt --all -- --check` is clean on both trees, spike).

---

## 0. Parts, files and order

| Part | What | Files written |
|---|---|---|
| A | The instrument. A `--bench-cat` run times every call of `Surface::get_current_texture` and prints one more line, `bench-acquire:`, after its `bench-cat:` line. **No behaviour change outside a `--bench-cat` run** | the 4 files of list A below, `docs/specs/refactor-step9.md` (this spec) |
| B | Display-link pacing. A new module `display_link` of `inkterm-macos` wraps the `CADisplayLink` of a window; a new app module `win/pace.rs` holds the rule; a window that is on screen draws at most one frame per refresh, and a frame asked for sooner waits for the link's next tick (`UserEvent::FrameTick`). `ARCHITECTURE.md` and `docs/MAP.md` name it | the 11 paths of list B below; plus `docs/specs/refactor-step9.md` only when a D-R9 ruling was recorded after commit A |
| (session) | Not a part: the visible A/B session of section 10 (AC-11), run once in the heavy block from two scripts that are not in the repository tree (`target/r9-base-keep/r9-session.sh`, `r9-judge.py`) | only files under `target/r9-v/` and `target/r9-b-artifacts/` |

List A (4 files; numstat in 4.3):

```
crates/inkterm-app/src/win/acquire.rs                    (new)
crates/inkterm-app/src/win/frame.rs
crates/inkterm-app/src/win/mod.rs
docs/MAP.md
```

List B (11 paths: 9 changed, 2 new; numstat in 5.8):

```
ARCHITECTURE.md
crates/inkterm-app/src/app.rs
crates/inkterm-app/src/win/events.rs
crates/inkterm-app/src/win/frame.rs
crates/inkterm-app/src/win/mark.rs
crates/inkterm-app/src/win/mod.rs
crates/inkterm-app/src/win/pace.rs                       (new)
crates/inkterm-app/src/win/wanderer.rs
crates/inkterm-macos/src/display_link.rs                 (new)
crates/inkterm-macos/src/lib.rs
docs/MAP.md
```

Not touched by any part (the list `U` of section 8, 145 paths): every other crate
(`inkterm-term`, `-mux`, `-mux-proto`, `-render`, `-workspace`, `-input`, `-audio`, `-config`,
`-core`); `Cargo.toml`, `Cargo.lock` and every crate's `Cargo.toml`; the other five files of
`crates/inkterm-macos/src`; `crates/inkterm-app/tests`, `crates/inkterm-app/proptest-regressions`;
every file of `crates/inkterm-app/src` that is in neither list (among them `arch_rules.rs`,
`win/latency.rs`, `win/wake_e2e.rs`, `hotkey_panel.rs`, the whole `layout/`, `act/` and
`settings/` directories); `fuzz`, `clippy.toml`, `rustfmt.toml`, `deny.toml`, `justfile`,
`scripts`, `tests`, `tools`, `shaders`, `assets`, `packaging`, every tracked file of
`docs/specs`, `docs/audit`, `docs/PERF.md`, `docs/STACK.md`, `docs/SECURITY-AUDIT.md`,
`docs/DEVIATIONS.md`, `docs/TESTING.md`, `SPEC.md`, `README.md`, `.github`, `.config`.

Order: AC-0 (BASE capture) -> Part A -> fast gates -> commit A -> Part B -> fast gates ->
commit B -> the heavy block, once, on the committed tree (the visible session first, then
`ci full` with every stage) -> records (commit D). Section 11 has the steps.

---

## 1. Facts this spec builds on

### 1.1 What row 9 asks, item by item, and where BASE stands (verified by reading unless marked)

| Item of row 9 | At BASE | In this step |
|---|---|---|
| lock only for the snapshot | **already true**: the frame takes the engine lock only inside `Terminal::snapshot_into` (`crates/inkterm-term/src/terminal.rs:556-566`); the conversion to rows and everything after it runs without the lock | nothing to do |
| per-row instance cache | **already true**: the renderer keeps `RowInstances` per row and rebuilds only damaged rows (its `rows_rebuilt` count is what the frame statistics print) | nothing to do |
| cached composite | not present | deferred, slice 9b |
| display-link pacing | not present: frames are asked for with `request_redraw` and paced only by the wait inside `get_current_texture` (`docs/STACK.md:863`: "paced through `request_redraw`") | **Part B** |
| renderer quality-of-service by visibility | not present (an occluded window draws nothing, `win/frame.rs:628`; there is no finer grading) | deferred, slice 9c |
| resize coalescing | not present | deferred, slice 9d |
| a measured drawable count | not present: the surface asks for `desired_maximum_frame_latency: 2` (`win/mod.rs:881`), which wgpu turns into 3 drawables (1.3) | deferred, slice 9e |
| the real present timestamp for the key-latency harness | not present: wgpu-hal keeps the drawable private (D-R0-25) | deferred, slice 9e |
| **Acceptance: no main-thread stall in `get_current_texture` under a `cat` flood** | no instrument exists; the stall was never measured | **Part A** (the instrument) and section 10 (the measurement and its gates) |

### 1.2 The frame path at BASE (verified)

- One frame is `Win::redraw` (`crates/inkterm-app/src/win/frame.rs:625`). It is called from
  winit's `RedrawRequested` and, for the offscreen fallback, from the `paced_redraw` deadline
  (`app.rs:1879-1881`).
- The drawable is taken at `win/frame.rs:732`, `self.surface.get_current_texture()`, on the
  main thread, unless the window is occluded.
- The surface is configured once per size with `present_mode: wgpu::PresentMode::AutoVsync`
  and `desired_maximum_frame_latency: 2` (`win/mod.rs:880-881`).
- Output arrives as `UserEvent::Wakeup(PaneId)`; the window then asks for a redraw
  (`ARCHITECTURE.md:27-32`). Under a flood the wakeups never stop, so a redraw is asked for
  as soon as the previous frame ends.
- An animation asks for its next frame from inside the frame, and deadlines that only need a
  frame (`Win::skin_deadline`, the wanderer's and the result mark's deadlines) are served by
  the event loop's `next_deadline` (`app.rs:1810-1816`).

### 1.3 Why the main thread can wait in `get_current_texture` (read: wgpu-hal 30.0.2 and winit 0.30.13 in the cargo registry; NOT VERIFIED at run time)

- wgpu-hal's Metal surface sets `maximumDrawableCount` to `desired_maximum_frame_latency + 1`,
  here 3 (`wgpu-hal-30.0.2/src/metal/surface.rs:331`), and
  `allowsNextDrawableTimeout` to `false` (`:335`).
- `get_current_texture` ends in `CAMetalLayer nextDrawable` (`:376`). With vsync on, a
  drawable is given back once per refresh. When the app asks faster than the display shows,
  all three are in flight and **`nextDrawable` blocks the calling thread until the next
  refresh frees one**; with the timeout off it blocks without limit.
- A window that is not on screen gets `SurfaceError::Occluded` instead (`:369`); it never
  waits there. A hidden automation window has no drawable at all.
- So under a `cat` flood the main thread is expected to spend most of every refresh interval
  inside `get_current_texture`, where it serves no key, no menu and no other window. This is
  the stall of the acceptance sentence. Its size on the spike's commit A binary was observed
  once (10.5): 989 of 1000 calls waited 4.0 ms or longer, 95.28% of the flood's wall time.
- winit queues `request_redraw` (`winit-0.30.13/src/platform_impl/apple/appkit/window_delegate.rs:916-918`)
  and sends `RedrawRequested` after the user events of one loop turn
  (`.../appkit/app_state.rs:384-389`); the proxy that carries user events is a run-loop source
  in the common modes.

### 1.4 What the hidden runs of ci can and cannot see (verified by reading; spike)

- Every e2e stage and every bench stage starts the app hidden (`--bench-hidden`;
  `tests/tools/bench.sh:92` sets `gui_flags` to `--bench-hidden --focus on`; 36 lines under
  `crates/inkterm-app/tests/it` name the flag; exception: `e2e-settings` starts `--settings-selftest` without the flag;
  `e2e-hotkey` is skipped). A hidden window has no drawable:
  its frames go to the offscreen fallback and `get_current_texture` does not wait.
- Spike, hidden, 400 MB floods, release builds, 5 interleaved rounds: BASE plus the
  instrument and the tree with Part B both printed `stalls 0` with a summed wait under 1 ms
  per run, the second with `bench-pace: off`; median throughput 76.5 and 80.0 MB/s. **A
  hidden run says nothing about the stall.** The acceptance needs a window that is on
  screen: section 10.
- An automation run (`--shot`, `--bench-cat` or `--exit-after`) takes no instance lock and
  forwards to no running instance (`crates/inkterm-app/src/instance.rs:282-286`, `:305-307`).
  Started with its own `HOME` and `TMPDIR` it reads and writes nothing of an installed Inkterm.
- `tests/tools/bench.sh` reads only the line that starts with `bench-cat:` from a
  `--bench-cat` run (`tests/tools/bench.sh:178`, `grep '^bench-cat:'`; verified by reading),
  so the added lines do not disturb the `bench` stage.

### 1.5 Counts at BASE (sourced: step 8 record R8-REC-1, `target/r8-b-artifacts/`; bench stages: step 6 record, `target/r6-b-artifacts/`)

BASE is `5f7d371`. `git diff --name-only 3c6876d 5f7d371` prints only
`docs/specs/refactor-step8.md` (verified), so the artifacts of step 8's final block, taken on
`3c6876d`, describe BASE's code.

| Item | Value | Source |
|---|---|---|
| listings (tests/ignored) | default 1851/50, e2e 718/56, soak 618/2 | `wc -l` of `target/r8-b-artifacts/list-*.txt`, `ign-*.txt` (verified) |
| `ci fast` | `stage test-unit PASS ... passed=1166 failed=0 ignored=4 runner=nextest` | `target/r8-b-artifacts/ci-fast-last.txt` (verified) |
| heavy block header | `ci full PASS run=20261208T084908Z-87330 sha=3c6876d dirty=1 t=404s pass=22 fail=0 skip=1 subset=1` | `target/r8-b-artifacts/ci-full-last.txt` line 1 (verified) |
| stages | 23 (the non-bench stages); all `PASS` except `e2e-hotkey SKIP` (`reason=visible`) | same file (verified) |
| `test` | `passed=1806 failed=0 ignored=50` | same file (verified) |
| `esc` | `passed=267 failed=257 notrun=43` | same file |
| `wanderer-hook-guard` | `passed=14` | same file |
| `e2e-fall` / `-lamp` / `-wanderer` / `-mark` / `-sidebar` / `-reopen` / `-wake` / `-si` / `-settings` / `-sound` / `-audit` | `passed=` 1 / 3 / 1 / 1 / 4 / 1 / 2 / 4 / 1 / 1 / 24 | same file |
| `e2e-wake` log | `key e2e: focused_marks=2 other_marks=0`; `window=busy wakes=104`; `window=idle wakes=0` | `target/r8-b-artifacts/e2e-wake.log` (verified) |
| session-server tests | 5 `test result` lines | `target/r8-b-artifacts/ss-tests.txt` (verified) |
| `arch_rules` | 21 tests | spike, on the copy of BASE |
| release binary | 8 distinct `INKTERM_*` names; the release build prints no warning | spike |
| `unsafe` tokens (files/tokens) | workspace 33/293, `crates/inkterm-app/src` 20/204, `crates/inkterm-macos` 4/55 | spike, counter `UN8`; equal to R8-REC-1 |
| the six bench stages, last run | `bench PASS`, `bench-wanderer FAIL`, `bench-mark PASS`, `bench-sidebar PASS`, `bench-stroke-gpu SKIP` (`reason=timestamps`), `bench-session-prov PASS`; header `ci full FAIL run=20261208T060331Z-13938 sha=e579d93 dirty=1 t=1874s pass=26 fail=1 skip=2` | `target/r6-b-artifacts/ci-full-last.txt` (verified by reading). It is the step 6 tree, two steps older than BASE: a reference for reading, not a gate (D-R9-23) |

### 1.6 How the ci driver runs (verified: `scripts/ci/run.sh:24`)

- `just ci full` with no stage name runs all 29 stages of the profile, in this order:
  `ci-meta ci-selftest fmt-check clippy test esc deny single-pane-guard net-guard fuzz-check
  wanderer-hook-guard e2e-fall e2e-lamp e2e-wanderer e2e-mark e2e-sidebar e2e-reopen e2e-wake
  e2e-si e2e-settings e2e-sound e2e-audit e2e-hotkey bench bench-wanderer bench-mark
  bench-sidebar bench-stroke-gpu bench-session-prov`. Its header then carries no `subset=1`.
  The last such run took 1874 s (1.5).
- `just ci full <stage> ...` runs only the named stages; the header then ends with `subset=1`
  (used only by the `e2e-sound` rule of AC-12).
- `CI_SKIP` and `CI_VISIBLE` exist; `docs/specs/ci.md` forbids agents to add `CI_SKIP`.
  Neither is set in this step (AC-12 checks both are unset).

### 1.7 The load rule, quoted (D-R0-26a, `docs/specs/refactor-step0.md` 2.1)

The Mac is always loaded. No step waits for a quiet machine. Every run records `load1` and the
core count; an A/B comparison runs both sides in one session, interleaved, and is judged on
medians; absolute-number gates (the bench stages) are recorded as NOT VERIFIED and never block;
every long run is wrapped in `caffeinate -dimsu`; no bench run is started in the evening for the
night or left running with the screen locked.

---

## 2. Goal

After this step a window that is on screen never asks the system for a drawable faster than
its display can show one, so the main thread no longer waits in `get_current_texture` while a
`cat` floods the terminal: a frame asked for too early waits for the next tick of the window's
display link, and the main thread stays free for keys, menus and other windows in between. A
`--bench-cat` run reports how long the main thread waited for drawables, which makes the
acceptance sentence of row 9 a number. What the user sees is identical to BASE: the same
pixels, at most one frame per refresh as before, an idle window that draws nothing and wakes
nothing, a key on an idle window drawn without added delay.

## 3. Scope and non-goals

In scope: the 4 files of list A, the 11 paths of list B, this spec, and the session of
section 10.

Non-goals (each is a stop if a step seems to need it):

- No cached composite, no quality-of-service by visibility, no resize coalescing, no change of
  the drawable count, no present timestamp (slices 9b-9e, D-R9-1).
- The surface configuration does not change: `PresentMode::AutoVsync` and
  `desired_maximum_frame_latency: 2` stay (D-R9-15).
- No render thread (that is row 10, and only on a ruling after a failed acceptance).
- `win/latency.rs` and the key-latency harness are not edited (D-R9-45).
- The two known bugs are **not fixed** (D-R9-42): the double click on a tab label that zooms
  the window, and Window > Rename Tab doing nothing.
- No e2e hook, environment variable, cargo feature or `cfg` is added, removed or renamed
  (D-R9-43). Every file under `crates/inkterm-app/tests` is byte-identical to BASE.
- No dependency is added: no `Cargo.toml` and no `Cargo.lock` changes (D-R9-16).
- `arch_rules.rs` is not edited (section 9).
- No file under `scripts/` or `tests/`, no `justfile` change, no new ci stage (D-R9-46).
- `docs/STACK.md`, `docs/PERF.md`, `SPEC.md`, `docs/specs/target-architecture.md` and the
  vault page are not edited (O-8).
- No push; no installed app is built, replaced, started or signalled.

---

## 4. Part A: the instrument (no behaviour change outside a `--bench-cat` run)

Part A runs on BASE. **Its normative text is the patch `target/r9-base-keep/r9-part-a.patch`**
(191 lines; the 4 files of list A; 121 lines in, 3 out; sha256 in P-3). The developer applies
it with this block and types nothing by hand:

```bash
git apply --check target/r9-base-keep/r9-part-a.patch; echo "rc=$?"         # rc=0
git apply target/r9-base-keep/r9-part-a.patch; echo "rc=$?"                 # rc=0
shasum -a 256 -c target/r9-base-keep/r9-part-a.sha256 | grep -vc ': OK$'    # 0 (each of the 4 files is byte for byte the spike's)
cargo fmt --all -- --check; echo "rc=$?"                                    # rc=0 (the patch is formatted)
```

(Verified: `git apply --check` of this patch on the repository at `5f7d371` printed `rc=0`; it
is a read-only check.) 4.1 to 4.3 describe the patch for the reviewer. Where a subsection and
the patch differ, that is a gap: stop and report (19.3); the developer edits neither.

### 4.1 What is timed (D-R9-3)

- `win/frame.rs`, at the one call of `self.surface.get_current_texture()` (BASE line 732): an
  `Instant` is taken before the call; after it, **only when the window has a bench state**
  (`self.bench`, set only by `--bench-cat`), the elapsed time goes to `Bench::acquire`. The
  call itself, its result and the `match` that follows are BASE's. Outside a bench run the
  added cost is one `Instant::now()` per frame.
- `win/mod.rs`: `Bench` gets the field `acquire: acquire::Acquire` and the method
  `Bench::acquire(&mut self, wait: Duration)`; `Bench::report` appends a line feed and
  `self.acquire.line()` to its text. The first line of the report is BASE's format string,
  unchanged.
- An occluded window never reaches the call (BASE's branch `wgpu::CurrentSurfaceTexture::Occluded`),
  so it adds no sample.

### 4.2 The module `win/acquire.rs` and its line (D-R9-4, D-R9-5)

- `pub(crate) const STALL_US: u32 = 4_000`: a call that took 4.0 ms or longer is a **stall**
  (half a frame of a 120 Hz display; O-3).
- `Acquire { waits_us: Vec<u32> }`: every wait of the run in microseconds, in call order
  (a wait beyond `u32::MAX` microseconds is stored as `u32::MAX`). `note(Duration)` appends.
- `line()` returns exactly this shape (one line, no line feed at its end):
  ```
  bench-acquire: calls N; total T ms; p50 A ms; p99 B ms; max C ms; stalls K (>= 4.0 ms)
  ```
  `N` the number of calls; `T` the sum of all waits with one decimal; `A`, `B` the 50th and
  99th percentile by nearest rank and `C` the longest wait, each with two decimals; `K` the
  number of waits of `STALL_US` or more. An empty run prints zeros.
- Four unit tests (7.1).

### 4.3 Numstat of Part A (spike; `git diff --numstat` of BASE against the tree at commit A)

```
102	0	crates/inkterm-app/src/win/acquire.rs
6	1	crates/inkterm-app/src/win/frame.rs
12	2	crates/inkterm-app/src/win/mod.rs
1	0	docs/MAP.md
```

4 files, 121 lines in, 3 out. `docs/MAP.md` gets one line for `win/acquire.rs`.

---

## 5. Part B: display-link pacing

Part B runs on the tree at commit A. **Its normative text is the patch
`target/r9-base-keep/r9-part-b.patch`** (732 lines; the 11 paths of list B; 526 lines in, 5
out; sha256 in P-3). The developer applies it with this block and types nothing by hand:

```bash
git apply --check target/r9-base-keep/r9-part-b.patch; echo "rc=$?"         # rc=0
git apply target/r9-base-keep/r9-part-b.patch; echo "rc=$?"                 # rc=0
shasum -a 256 -c target/r9-base-keep/r9-part-b.sha256 | grep -vc ': OK$'    # 0 (each of the 11 files is byte for byte the spike's)
cargo fmt --all -- --check; echo "rc=$?"                                    # rc=0 (the patch is formatted)
```

5.1 to 5.8 describe the patch for the reviewer. Where a subsection and the patch differ, that
is a gap: stop and report (19.3). Spike: the round trip "clean copy of BASE, apply A, manifest,
apply B, manifest" gives the spike's final tree byte for byte (`diff -r` empty). `git apply
--check` of Part B was run on copies of the tree at commit A only, not in the repository (U-12).

### 5.1 The rule (D-R9-7; `win/pace.rs`)

`pace::step(tick, since_last, interval) -> Step` is the whole rule, a pure function:

| The frame request | Result |
|---|---|
| is the display link's tick | `Step::Draw` |
| comes when no frame has got a drawable yet (`since_last` is `None`) | `Step::Draw` |
| comes `interval` or longer after the start of the last frame that got a drawable | `Step::Draw` |
| comes sooner | `Step::Wait` |

`interval` is the refresh interval of the screen the window is on (5.2). `Pacer` holds one
window's state: the link, the start of the last frame that got a drawable (`last`), whether a
request waits (`waiting`), whether the request in progress is a tick's (`tick`), and four
counts.

- `Pacer::request(now) -> bool` applies `step`. `Draw`: clears `waiting`, counts the request
  as `now` (drawn at once) or `ticked` (drawn by a tick), returns `false`. `Wait`: sets
  `waiting`, counts `waits`, **starts the link**, returns `true`.
- `Pacer::tick(drawable) -> bool` counts `ticks`. When a request waits and the window can
  draw: clears `waiting`, marks the next request as the tick's, returns `true`. Otherwise:
  clears `waiting`, **stops the link**, returns `false`.
- `Pacer::drawn(start)` records the start of a frame that got its drawable.
- `Pacer::clear()` drops a waiting request and a pending tick mark (the window cannot draw on
  screen).

### 5.2 The shim `inkterm_macos::display_link` (D-R9-8, D-R9-14)

- `DisplayLink::new(mtm, &NSWindow, Box<dyn Fn()>) -> Option<DisplayLink>`: asks the window
  for `displayLinkWithTarget:selector:` (`NSWindow`, macOS 14, which is the app's minimum
  system, `LSMinimumSystemVersion` 14.0; the selector is checked with `respondsToSelector:`
  and `None` is returned without it). The target is an object of the new Objective-C class
  `InktermFrameLinkTarget` whose one method `tick:` calls the closure. The link is **paused
  before** it is added to the main run loop in the common modes, so it is created stopped.
- `set_running(bool)`: sets the link's `paused` flag; a call that changes nothing does
  nothing. When it starts the link and the screen's rate differs from the rate last asked
  for, it first sets the link's preferred frame-rate range to minimum = rate / 2, maximum =
  preferred = rate (the setter is checked with `respondsToSelector:`).
- `interval()`: one second divided by `NSScreen.maximumFramesPerSecond` of the window's
  screen; `FALLBACK_INTERVAL` (16.667 ms) when the window is on no screen or the rate is not
  positive. `interval_of(fps)` is that arithmetic as a free function.
- `in_live_resize()`: `NSWindow.inLiveResize`.
- `Drop` invalidates the link, which removes it from the run loop and releases the target.
- The type is not `Send`; every method runs on the main thread.
- 11 `unsafe` tokens, each with its `SAFETY` comment: the `extern` block of
  `kCFRunLoopCommonModes`, the two `Encode` impls of the `CAFrameRateRange` struct, the class
  definition and the message sends. No dependency is added: the link is driven with
  `msg_send!` through `objc2`, `objc2-app-kit` and `objc2-foundation`, which the crate already
  has (D-R9-16).
- `crates/inkterm-macos/src/lib.rs`: the line `pub mod display_link;` and one line of crate
  documentation.
- Three unit tests of the arithmetic (7.2); they create no window and no link.

### 5.3 The wiring in the app (D-R9-9, D-R9-10)

- `app.rs`: the new event `UserEvent::FrameTick(WindowId)`. Its handler calls
  `Win::frame_tick` of that window when it still exists, and, when a frame was drawn, calls
  `self.sync_menu(false)` as the handler of `RedrawRequested` does.
- `win/mod.rs`: `frame_link(window, proxy)` makes the window's `DisplayLink`; its closure does
  one thing, `proxy.send_event(UserEvent::FrameTick(id))`. **No frame is drawn inside the
  Objective-C callback**: the tick becomes a user event and is served by winit's loop like
  every other. `Win` gets the field `pacer: Option<pace::Pacer>`, set at construction:
  `None` when `opts.bench_hidden` or the window is the hotkey window (`panel.is_some()`),
  else `frame_link(...).map(pace::Pacer::new)`.
- `win/frame.rs`, `Win::redraw`: after BASE's first block (the early return of an occluded
  window that does not render occluded) comes the gate `if self.pace_wait() { return; }`.
  Nothing else of `redraw` moves. Where the frame has got its drawable (`tex.is_some()`,
  right after BASE's `self.no_drawable = false`), `Pacer::drawn(now)` records the frame's
  start.
- `Win::pace_wait`: no pacer: `false`. Occluded, no drawable, or a live resize:
  `Pacer::clear()` and `false`. Else `Pacer::request(now)`; when the request must wait and no
  watchdog is set, `paced_redraw = now + 2 x interval` (5.5); when it is drawn,
  `paced_redraw = None`.
- `Win::frame_tick`: `Pacer::tick(drawable)` with `drawable = !occluded && !no_drawable`;
  when it returns `true`, `self.redraw()` (whose gate then lets the frame through) and
  `true`.

### 5.4 What is never paced (D-R9-11)

The cases of R-6. For a hidden automation run and the hotkey window there is no `Pacer` at
all, so every e2e stage, every bench stage and the hotkey slide run BASE's code path.

### 5.5 The watchdog and the deadlines (D-R9-12, D-R9-13)

- **Watchdog.** `Win::paced_redraw` is BASE's deadline of the offscreen fallback, served by
  the event loop (`app.rs:1879-1881`: when it is due, `redraw` is called). Part B also sets it
  when a frame is first made to wait, to two refresh intervals ahead. If the link does not
  tick (a display that just went to sleep, a link the system throttled), that deadline calls
  `redraw`; by then one interval has passed, so the rule answers `Draw`. A frame can
  therefore never wait longer than two intervals plus one loop turn. The two uses cannot
  collide: the fallback sets the field only on the path without a drawable, where pacing is
  off.
- **Deadlines.** `Win::skin_deadline` (`win/frame.rs`), the wanderer's deadline
  (`win/wanderer.rs`) and the result mark's deadline (`win/mark.rs`) return `None` while
  `Win::pace_waiting()` is true (a pacer exists, the window is not occluded, has a drawable,
  and a request waits). Without this a deadline that is already due would make the loop ask
  for a redraw again at once, be told to wait, and spin until the tick. One side effect:
  `skin_deadline` also carries the autoscroll time of a drag selection; while a frame waits
  that step is served by the same tick, at most two refresh intervals late (R-5).
- **A watchdog that outlives its frame.** A watchdog set before the window became occluded or
  entered a live resize is not cancelled; it causes at most one extra `redraw` call.

### 5.6 The counts, the bench line and the log line (D-R9-18, D-R9-19)

- `Pacer::counts()` is `[now, ticked, waits, ticks]`: frame requests drawn at once, drawn by
  a tick, made to wait, and ticks received. Under a flood every wakeup asks for a frame, so
  `waits` can be many times `ticked`.
- `win/events.rs`: the report of a `--bench-cat` run gets one more line after Part A's,
  `Win::pace_line()`: `bench-pace: now N; ticked N; waits N; ticks N`, or `bench-pace: off`
  for a window without a pacer.
- `app.rs`, at the end of a session: after BASE's `session end` line of each window, for a
  paced window, `tracing::info!(now, ticked, waits, ticks, "frame pacing")` (R-8).

### 5.7 Living docs (D-R9-44)

`ARCHITECTURE.md`: the data-flow paragraph says that an on-screen window draws at most one
frame per refresh and names `Win::frame_tick`; the `inkterm-macos` paragraph names
`display_link`. `docs/MAP.md`: one line each for `win/pace.rs` and
`crates/inkterm-macos/src/display_link.rs`.

### 5.8 Numstat of Part B (spike; `git diff --numstat` of commit A against the tree at commit B)

```
6	2	ARCHITECTURE.md
12	0	crates/inkterm-app/src/app.rs
5	1	crates/inkterm-app/src/win/events.rs
72	1	crates/inkterm-app/src/win/frame.rs
3	0	crates/inkterm-app/src/win/mark.rs
29	1	crates/inkterm-app/src/win/mod.rs
158	0	crates/inkterm-app/src/win/pace.rs
3	0	crates/inkterm-app/src/win/wanderer.rs
234	0	crates/inkterm-macos/src/display_link.rs
2	0	crates/inkterm-macos/src/lib.rs
2	0	docs/MAP.md
```

11 files, 526 lines in, 5 out. BASE against the tree at commit B: 12 files, 647 lines in, 8
out.

---

## 6. Behaviour rules (normative)

- **R-1** A frame draws the same pixels as at BASE: no shader, renderer, snapshot, skin or
  chrome code changes; Part B changes only **when** `Win::redraw` runs its body.
- **R-2** A window that is on screen starts at most one frame per refresh interval of its
  display, counted from the start of the last frame that got a drawable, except during a live
  resize (R-6). A frame asked for earlier is drawn by the next tick of the window's display
  link, or two refresh intervals after it was first asked for, whichever comes first.
- **R-3** A frame asked for at least one refresh interval after the start of the last frame is
  drawn at once, in the same `RedrawRequested` as at BASE: an idle window answers a key, a
  paste or an output line without waiting for a tick.
- **R-4** The display link runs only while a frame waits for it. It is created stopped, starts
  when a frame is made to wait and stops at the first tick that finds no frame waiting. A
  window that asks for no frame causes no tick and no wakeup.
- **R-5** While a frame waits, the deadlines of that window that only ask for a frame
  (`Win::skin_deadline`, the wanderer's deadline, the result mark's deadline) report nothing:
  the waiting frame serves them. No deadline of another kind changes. One side effect:
  `skin_deadline` also carries the autoscroll time of a drag selection; while a frame waits
  that step is served by the same tick, at most two refresh intervals late.
- **R-6** Never made to wait: a window started with `--bench-hidden`; the hotkey window; a
  window that is occluded or has no drawable (the offscreen fallback keeps its own pacing,
  `FALLBACK_FRAME`); a frame asked for while the user resizes the window with the mouse; a
  window for which no display link can be made. For these every line of BASE's frame path
  runs as at BASE.
- **R-7** Outside a `--bench-cat` run nothing is timed, counted or printed by Part A. In a
  `--bench-cat` run the line `bench-cat: ...` is byte for byte BASE's; the lines after it are
  new (`bench-acquire:` from commit A, `bench-pace:` from commit B).
- **R-8** One log line is new: at the end of a session, after the line `session end frames=N`
  of a window that is paced, `frame pacing now=N ticked=N waits=N ticks=N` (level `INFO`,
  target `inkterm::app`). No other log line changes.
- **R-9** No environment variable, hook, feature, setting, file or path is added or removed;
  the release binary carries the same 8 `INKTERM_*` names (AC-10).
- **R-10** `unsafe` accounting: the app's count does not change (204); the 11 new tokens are
  all in `crates/inkterm-macos/src/display_link.rs` (workspace 293 -> 304).
- **R-11** `inkterm-macos` still depends on no Inkterm crate, no GPU crate, no `winit` and no
  `muda` (R-F3; gate G8), and the feature sets of the `objc2` family, `block2`, `libc` and
  `tracing` in the app's build are BASE's (`FT`).

---

## 7. Tests

### 7.1 New at commit A

Against BASE the app's library has four names more and none less:

```
> inkterm-app win::acquire::tests::a_wait_beyond_the_counter_saturates
> inkterm-app win::acquire::tests::empty_run_reports_zeros
> inkterm-app win::acquire::tests::line_counts_stalls_from_the_threshold
> inkterm-app win::acquire::tests::percentiles_are_nearest_rank_in_any_call_order
```

### 7.2 New at commit B

Against commit A the workspace has seven names more and none less: four in the app,

```
> inkterm-app win::pace::tests::a_request_from_the_interval_on_is_drawn_at_once
> inkterm-app win::pace::tests::a_request_within_the_interval_waits
> inkterm-app win::pace::tests::a_tick_always_draws
> inkterm-app win::pace::tests::the_first_frame_is_drawn_at_once
```

and three in `inkterm-macos` (they are in the `default` listing only; the `e2e` and `soak`
listings are the app's):

```
> inkterm-macos display_link::tests::interval_follows_the_rate
> inkterm-macos display_link::tests::no_rate_means_sixty_hertz
> inkterm-macos display_link::tests::the_asked_range_tops_at_the_display_rate
```

No existing test is edited, removed or marked `#[ignore]`.

### 7.3 The real path

- The pacing rule is a pure function (`pace::step`) with four unit tests; the link's rate
  arithmetic has three. **No automatic stage drives a paced window**: every ci stage starts
  the app hidden, and a hidden window is not paced (R-6). The real path of this step - a real
  window on a real display, a real `CADisplayLink`, a real `cat` through a real PTY - is the
  session of section 10 (AC-11), run once with the owner at the Mac. A visible ci stage is a
  follow-up (O-9).
- The heavy block (AC-12, AC-13) proves the other direction: every hidden path (all e2e
  stages, the goldens of the `test` stage, `esc`, the bench stages) behaves as at BASE with
  Part B in the binary, and an idle hidden window still gets 0 wakeups (`e2e-wake`).

### 7.4 Expected listing counts (D-R9-41)

| Listing (`target/r2-list.sh`) | BASE | Commit A | Commit B |
|---|---|---|---|
| default (`--workspace`) | 1851/50 | 1855/50 | 1862/50 |
| e2e (`-p inkterm-app --features e2e-hooks`) | 718/56 | 722/56 | 726/56 |
| soak (`-p inkterm-app --features soak`) | 618/2 | 622/2 | 626/2 |

BASE: sourced (1.5). Commit A and commit B: spike (`target/r2-list.sh` copied into the spike
trees printed these lines). `just ci fast` `test-unit` (`--workspace --lib`): 1166 at BASE
(sourced), 1170 at commit A, 1177 at commit B, `ignored=4` at each (spike: `just ci fast` on
both trees). `just ci full` stage `test`: 1806 at BASE (sourced), 1817 at commit B (spike),
`ignored=50`. `arch_rules`: 21 at every commit.

---

## 8. Untouched paths and the session-server code (D-R9-32)

Slice 9a does not come near the session-server code, the renderer, the terminal engine or any
crate other than the app and `inkterm-macos`. The proof is mechanical:

1. **Empty diff** over every path of the "not touched" list of section 0. `U` is the list
   (145 paths; spike: every path exists at BASE, and W-1 and W-2 print `0` on the trees at
   commit A and commit B); the array form works in `bash` and in `zsh`:
   ```bash
   BASE=5f7d371
   U=(.config .github CHANGELOG.md CONTRIBUTING.md Cargo.lock Cargo.toml LICENSE-APACHE LICENSE-MIT NOTICE README.md RELEASE.md SECURITY.md SPEC.md assets clippy.toml crates/inkterm-app/Cargo.toml crates/inkterm-app/proptest-regressions crates/inkterm-app/src/a11y.rs crates/inkterm-app/src/act crates/inkterm-app/src/arch_rules.rs crates/inkterm-app/src/audit_b_tests.rs crates/inkterm-app/src/carry.rs crates/inkterm-app/src/cli.rs crates/inkterm-app/src/close.rs crates/inkterm-app/src/config_bridge crates/inkterm-app/src/config_bridge.rs crates/inkterm-app/src/convert.rs crates/inkterm-app/src/export.rs crates/inkterm-app/src/fall.rs crates/inkterm-app/src/hotkey.rs crates/inkterm-app/src/hotkey_panel.rs crates/inkterm-app/src/image_e2e.rs crates/inkterm-app/src/instance.rs crates/inkterm-app/src/ipc.rs crates/inkterm-app/src/keys.rs crates/inkterm-app/src/lamp_pty.rs crates/inkterm-app/src/layout crates/inkterm-app/src/lib.rs crates/inkterm-app/src/links.rs crates/inkterm-app/src/logging.rs crates/inkterm-app/src/main.rs crates/inkterm-app/src/mark.rs crates/inkterm-app/src/mark_pty.rs crates/inkterm-app/src/menu.rs crates/inkterm-app/src/menu_glue.rs crates/inkterm-app/src/notify.rs crates/inkterm-app/src/pane.rs crates/inkterm-app/src/paste.rs crates/inkterm-app/src/print.rs crates/inkterm-app/src/responder.rs crates/inkterm-app/src/search.rs crates/inkterm-app/src/select.rs crates/inkterm-app/src/session_glue.rs crates/inkterm-app/src/settings crates/inkterm-app/src/shell_inject_pty.rs crates/inkterm-app/src/shortcuts.rs crates/inkterm-app/src/sidebar_pty.rs crates/inkterm-app/src/sidebar_record_tests.rs crates/inkterm-app/src/soak.rs crates/inkterm-app/src/sound.rs crates/inkterm-app/src/t_sec_app.rs crates/inkterm-app/src/tab_editor.rs crates/inkterm-app/src/ui_selftest.rs crates/inkterm-app/src/wanderer.rs crates/inkterm-app/src/win/banner.rs crates/inkterm-app/src/win/config.rs crates/inkterm-app/src/win/fall.rs crates/inkterm-app/src/win/fall_e2e.rs crates/inkterm-app/src/win/ime.rs crates/inkterm-app/src/win/input.rs crates/inkterm-app/src/win/key_e2e.rs crates/inkterm-app/src/win/lamp_e2e.rs crates/inkterm-app/src/win/latency.rs crates/inkterm-app/src/win/latency_e2e.rs crates/inkterm-app/src/win/panes.rs crates/inkterm-app/src/win/quickbar.rs crates/inkterm-app/src/win/shell_e2e.rs crates/inkterm-app/src/win/sidebar.rs crates/inkterm-app/src/win/sidebar_e2e.rs crates/inkterm-app/src/win/sidebar_focus.rs crates/inkterm-app/src/win/sidebar_glue.rs crates/inkterm-app/src/win/sidebar_input.rs crates/inkterm-app/src/win/sidebar_menu.rs crates/inkterm-app/src/win/sidebar_rename.rs crates/inkterm-app/src/win/tabbar.rs crates/inkterm-app/src/win/wake_e2e.rs crates/inkterm-app/tests crates/inkterm-audio crates/inkterm-config crates/inkterm-core crates/inkterm-input crates/inkterm-macos/Cargo.toml crates/inkterm-macos/src/apple_events.rs crates/inkterm-macos/src/dock.rs crates/inkterm-macos/src/macos.rs crates/inkterm-macos/src/registry.rs crates/inkterm-macos/src/secure_input.rs crates/inkterm-mux crates/inkterm-mux-proto crates/inkterm-render crates/inkterm-term crates/inkterm-workspace deny.toml docs/DEVIATIONS.md docs/PARITY.md docs/PERF.md docs/SECURITY-AUDIT.md docs/STACK.md docs/TESTING.md docs/audit docs/m0 docs/m1 docs/m2 docs/m4 docs/m5 docs/m6 docs/specs/ci.md docs/specs/clear-fall.md docs/specs/lottie.md docs/specs/night-scheme.md docs/specs/refactor-step0.md docs/specs/refactor-step1.md docs/specs/refactor-step2.md docs/specs/refactor-step3.md docs/specs/refactor-step4.md docs/specs/refactor-step5.md docs/specs/refactor-step6.md docs/specs/refactor-step7.md docs/specs/refactor-step8.md docs/specs/result-mark.md docs/specs/session-server.md docs/specs/settings-window.md docs/specs/sidebar.md docs/specs/sound-pack.md docs/specs/target-architecture.md docs/specs/vim-defaults.md docs/specs/wanderer.md fuzz justfile packaging rustfmt.toml scripts shaders tests tools)
   git diff "$BASE" --stat -- "${U[@]}" | wc -l | tr -d ' '                         # W-1: 0 (working tree against BASE)
   git status --porcelain --untracked-files=all -- "${U[@]}" | wc -l | tr -d ' '     # W-2: 0 (no new file there)
   git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '         # H-1: 0 (committed; run after each commit)
   ```
   W-1 and W-2 run before each commit (AC-4, AC-9, before commit C or the amend, AC-14, AC-15);
   H-1 runs after each commit (13.1 to 13.4). `.gitignore` is in H-1 only: its ` M` at BASE
   (pre-existing, never staged) makes the working-tree form non-empty by design. The tracked
   files of `docs/specs` are listed one by one because the directory also holds this spec and
   two untracked files that are not this step's.
2. **The session-server tests still run and pass with the same counts as BASE** (the BASE lines
   are the `ss-tests.txt` of AC-0): the function `SS` of section 12.
3. **The heavy block** (AC-12): the `test` stage covers every crate's tests again.
4. **`arch_rules`** (section 9).

## 9. `arch_rules` impact

No edit. `inkterm-macos` gains a module and no dependency; the app gains a use of
`inkterm_macos::display_link`. Gates:

```bash
cargo test -p inkterm-app --lib --locked --offline arch_rules:: 2>&1 | grep -E '^running|^test result' | sed -E 's/; [0-9]+ measured.*//'
cargo test -p inkterm-app --lib --locked --offline arch_rules::dependency_rules_hold -- --nocapture 2>&1 | grep -c 'rule R-F3 inactive: inkterm-macos absent'
```

The first prints `running 21 tests` and `test result: ok. 21 passed; 0 failed; 0 ignored` at
BASE, commit A and commit B (spike: at commit A and at commit B). The second prints `0` at
each (the rule is active since step 8; spike: `0` at commit B). A rule that fails is a stop: the
developer edits neither a rule nor the code.

---

## 10. Measurement: the acceptance of row 9 (D-R9-6, D-R9-24..D-R9-31)

### 10.1 The sentence made measurable

"No main-thread stall in `get_current_texture` under a `cat` flood" is measured like this:

- **Flood:** `inkterm --bench-cat target/r9-v/flood.txt`, where `flood.txt` is the 100 MB
  file of the `bench` stage (`target/bench/mixed-100mb.txt`) four times in a row: 400 MB of
  mixed ASCII, UTF-8 and SGR text that the real `cat` writes through a real PTY into a real
  pane (D-R9-25).
- **Window:** on screen. Not `--bench-hidden`: only an on-screen window has drawables (1.4).
- **Instrument:** Part A's line `bench-acquire:`: every call of `get_current_texture` of the
  run is timed on the main thread.
- **Stall:** a call that took 4.0 ms or longer (`STALL_US`).
- **Two numbers per run:** the stalls per 1000 calls, and the share of the run's wall time the
  main thread spent inside `get_current_texture` (`total` of the line divided by the seconds
  of the `bench-cat:` line), in percent.
- **Sides:** `a` is the release binary of **commit A**, which is BASE's frame path plus the
  instrument and nothing else; `b` is the release binary of **commit B** (D-R9-26). BASE
  itself cannot be a side: it has no instrument.
- **Run plan (the load rule, 1.7):** one session, 5 rounds, each round side `a` then side `b`,
  so both sides see the same minutes of machine load. Every run records `load1` and the core
  count. The statistic of a side is the **median of its 5 runs** (the third value in order).
  No run waits for a quiet machine.

### 10.2 The gates (D-R9-27)

All gates compare side `b` with side `a` of the same session (relative; they may block, by the
owner's ruling). `m(x)` is the median of side x.

| Gate | Statement | Meaning |
|---|---|---|
| **V-G1** | stalls per 1000 calls: `m(b) <= 0.25 x m(a)` (re-ruled from 0.10, D-R9-49) | **the acceptance:** at least three of four stalls are gone |
| **V-G2** | share of wall time inside `get_current_texture`: `m(b) <= 0.25 x m(a) + 0.5` percentage points | **the acceptance:** the main thread is no longer parked there |
| V-G3 | throughput in MB/s: `m(b) >= 0.90 x m(a)` | pacing does not slow the flood down |
| V-G4 | frames per second of the run: `m(b) >= 0.80 x m(a)` | the window keeps drawing at about the display's rate |
| V-G5 | side `b` only: in every run `ticks - ticked <= waits + 2`; and, when side `a` stalls, the median of `ticked` is 10 or more | the display link really paced the flood (second half). The first half is a sanity bound only: in a flood `waits` is far above any possible tick count, so it cannot fail there; that the link stops is proven by V-G6 |
| V-G6 | idle window, 20 s, 2 rounds: in each round the frames of `b` are at most the frames of `a` plus 60, `b` received at most 120 ticks, and `ticks - ticked <= waits + 2` | an idle window draws nothing extra and the link does not keep running (a link left running gives 1200 ticks or more in 20 s; idle CPU stays about 0) |
| V-G7 | the screenshots of the two sides of the same fixed content are byte-identical | the pixels are BASE's |

**Step 9's acceptance is met when V-G1 and V-G2 pass.** V-G3 to V-G7 guard what must not
change. When V-G1 to V-G7 all pass at AC-11 (`verdict PASS`), step 9 passes and migration row
10 does not run (D-R9-50).

**When side `a` does not stall.** Side `a` "stalls" when its median is 50 or more stalls per
1000 calls. In the pre-build session it did (989 per 1000, 10.5; observed once). If in the
session of AC-11 it does not, a quarter of almost nothing is noise, so V-G1 and V-G2 are judged in their
**no-stall form**: V-G1 `m(b) < 50` stalls per 1000 calls (side `b` does not stall either),
V-G2 `m(b) <= m(a) + 2.0` percentage points, and the second half of V-G5 does not apply. The
judge then prints **`NOTE V-N2`**: the acceptance sentence already holds on commit A, pacing
removed nothing, and the record says so; what that means for row 9 and row 10 is the
coordinator's to rule from R9-REC-3, not the developer's.

One absolute number is printed and recorded but **never blocks** (the load rule):

- **V-N1** "no call of side `b` reached 4.0 ms": `yes` or `no`, with the longest wait. It is
  the acceptance sentence read literally; under the load rule it is NOT VERIFIED as a gate
  and goes into the record as measured (R9-REC-3). It never triggers row 10 (D-R9-50).

A run whose window was not on screen (fewer than 100 frames or 100 calls) or a missing or
malformed result line is not a failure but a **STOP** of the session (the display slept, the
screen locked): nothing is judged.

### 10.3 The two scripts (D-R9-28, D-R9-37)

They live with the patches in `target/r9-base-keep/`, are run from there and are never copied
into the tree or edited.

- `r9-session.sh <repo-root>`: runs, in this order, the 10 flood runs (5 rounds, `a` then
  `b`), 4 idle runs (2 rounds; a window that prints one word and sleeps, closed after 20 s by
  `--exit-after 20000`; the numbers are read from the run's own log:
  `session end frames=N` and, on side `b`, `frame pacing ...`), and 2 screenshot runs (40
  fixed lines with bold, colours, box drawing and wide characters; `--shot-after 3000`,
  `--no-flicker`, `--cursor-blink off`, `--focus on`). Every run is an automation run
  started with `env -i PATH=/usr/bin:/bin HOME=target/r9-v/home TMPDIR=target/r9-v/tmp/`
  from the directory `target/r9-v/home`: it takes no instance lock, opens no socket of an
  installed Inkterm, and reads and writes only under `target/r9-v/` (1.4). It writes
  `flood-<side>-<round>.txt`, `idle-<side>-<round>.txt`, `shot-<side>.png`; it refuses to
  start when results exist. The word `hidden` as its second argument runs every window
  hidden; that form is the spike's dry run of the mechanics and is not used in this step.
- `r9-judge.py <dir>`: reads those files, prints every median, every gate as `PASS` or `FAIL`,
  the note V-N1, and a last line `verdict PASS`, `verdict FAIL` or `verdict STOP`.

Spike: the session script ran in its `hidden` form with the spike's two release binaries (all
16 runs; 17 output lines; hidden throughput median 76.5 MB/s on side `a` and 80.0 on side
`b`; the two screenshots byte-identical; the judge then answered `verdict STOP`, as it must
for windows that are not paced); the judge was run on hand-made result files (U-24) and
printed `verdict PASS`, `verdict FAIL` and `verdict STOP` as designed.
**No visible session was run in the spike** (the screen was locked). The pre-build session of
10.5 is the first visible run; for the committed binaries every number of 10.2 is measured at
AC-11.

### 10.4 The bench stages (D-R9-22, D-R9-23)

By the owner's ruling the bench stages run in this step: the heavy block is `just ci full`
with **all 29 stages**. Their numbers are absolute and taken on a loaded Mac, so by the load
rule each of the six bench stages is **recorded and never blocks**: its status line goes into
R9-REC-1 next to the status of the last run that had them (step 6, 1.5), and every one of
them is NOT VERIFIED as a regression signal. That covers `bench-wanderer`, which **failed in
the step 6 run** on older code: `PASS` or `FAIL` here are both accepted and recorded, with
the line that names its log. Only a bench stage that has **no line at all** in the summary is
a stop (the driver did not run it). Every bench stage starts the app hidden, where Part B is
inactive (1.4), so none of them can show the effect of this step; the effect is measured by
10.1 and 10.2 only.

---

### 10.5 The pre-build visible session: the reference (D-R9-49; observed once)

Run on 2026-12-08, 14:08 to 14:11, after draft 1, on the owner's ruling of O-2, with the owner
at the Mac and hands off. `IOConsoleLocked` read `false` at 14:08:41. Side `a` and side `b`
were the **spike's** release binaries of the trees at commit A and commit B (not the committed
ones), in the scratch copy `/private/tmp/claude-501/r9d`, run by `r9-session.sh` in its visible
form; the script printed the 17 lines of AC-11 item 3 (the last is `r9-session: done`). Every flood run
had 556 to 632 frames, so every window was on screen. The display ran at about 120 Hz. The
result files and both judge outputs are kept in `~/.local/share/inkterm-refactor/r9-prebuild/`
(`v-judge-0.10.txt`: the judge of draft 1; `v-judge.txt`: the judge of this draft on the same
files). Every absolute number is NOT VERIFIED as such (the load rule); `load1` was 1.81 to 2.96
on 10 cores.

| Number (median of 5 rounds) | side `a` | side `b` |
|---|---|---|
| stalls per 1000 calls | 989.2 | 135.0 (per round: 338.6, 68.8, 135.0, 132.8, 184.7) |
| share of wall time inside `get_current_texture` | 95.28% | 19.95% (per round: 36.6, 13.5, 19.9, 20.0, 25.1) |
| p99 of a call | 9.04 ms | 8.40 ms |
| longest call of any round | 16.23 ms | 17.18 ms |
| throughput | 79.2 MB/s | 80.6 MB/s |
| frames per second | 118.7 | 118.6 |
| longest frame gap of any round | 104.4 ms | 63.4 ms |

Side `b`, `bench-pace:` per round as `now ticked waits ticks`: `100 530 1881 555`,
`25 542 2027 547`, `42 543 1764 556`, `51 543 1918 560`, `48 542 1892 552` (median `ticked`
542). Idle windows, 20 s: frames `a` 10 and 9, `b` 8 and 8; side `b` logged
`frame pacing now=4 ticked=5 waits=5 ticks=6` in both rounds. The two screenshots were
byte-identical.

Judged with draft 1's threshold (V-G1 0.10): `FAIL V-G1` (135.0 against a limit of 98.9), V-G2
to V-G7 `PASS`, `NOTE V-N1 ... no (worst 17.18 ms)`, `verdict FAIL`. Judged with the re-ruled
threshold (V-G1 0.25, limit 247.3): V-G1 to V-G7 `PASS`, the same note, `verdict PASS`.

What it shows (once): the stall of the acceptance sentence is real and large on commit A
(U-1); pacing removes most of it (the ratio of stalls is 0.136, the share of blocked time falls
to about a fifth) with no loss of throughput or frames (U-2); the link ticks, paces and stops
(U-3); the pixels are the same (U-4); at about 120 Hz the frame rate is not halved (U-13).

What it does not explain (deferred, D-R9-49): about 135 stalls per 1000 calls remain on side
`b`. In three of the five rounds side `b` had more stalls than frames drawn at once (79
against `now` 42, 79 against 51, 109 against 48), so some frames drawn on a tick also waited;
round 1 of side `b` (338.6 per 1000, `now` 100) stands apart. The cause of both is
**NOT VERIFIED** and is not investigated in this step: it is recorded for slice 9e (the
measured drawable count and the real present timestamp).

## 11. Order of steps

Preconditions (any that fails: stop and report):

- **P-1** `git rev-parse --short HEAD` prints `5f7d371` and `git log -1 --format=%s` prints
  `docs: step 8 records`. That commit is **BASE**.
- **P-2** `git status --short` prints exactly these 4 lines:
  ```
   M .gitignore
  ?? docs/specs/refactor-handoff.md
  ?? docs/specs/refactor-step1-progress.md
  ?? docs/specs/refactor-step9.md
  ```
- **P-3** `git worktree list | wc -l | tr -d ' '` prints `1`; `cargo nextest --version | head -1`
  prints `cargo-nextest 0.9.152`; `test -x target/r2-list.sh && echo ok` prints `ok`;
  `for f in ci-fast-last.txt ci-full-last.txt loadavg-ci-full.txt ss-tests.txt e2e-wake.log list-default.txt list-e2e.txt list-soak.txt ign-default.txt ign-e2e.txt ign-soak.txt; do test -f target/r8-b-artifacts/$f || echo "missing $f"; done; test -f target/r6-b-artifacts/ci-full-last.txt || echo "missing r6"; echo done`
  prints only `done` (the sourced BASE reference of AC-0, D-R9-21);
  `test ! -e crates/inkterm-app/src/win/acquire.rs && test ! -e crates/inkterm-app/src/win/pace.rs && test ! -e crates/inkterm-macos/src/display_link.rs && echo ok`
  prints `ok`. The flood source is the `bench` stage's file:
  `wc -c < target/bench/mixed-100mb.txt | tr -d ' '; shasum -a 256 target/bench/mixed-100mb.txt | cut -c1-64`
  prints `100000000` and
  `a6692d9469a19cf9199f8498bcba77299d6d550a15d255deea7d8e6f244056aa` (verified; a missing
  file or another value: stop). The two patches, their manifests and the two scripts are the
  spike's:
  `shasum -a 256 target/r9-base-keep/r9-judge.py target/r9-base-keep/r9-part-a.patch target/r9-base-keep/r9-part-a.sha256 target/r9-base-keep/r9-part-b.patch target/r9-base-keep/r9-part-b.sha256 target/r9-base-keep/r9-session.sh`
  prints exactly these 6 lines (anything else: stop):
  ```
  620db96585fe420aff162e09c964c401f51a55ff2c3f138d2c89606649e3b54a  target/r9-base-keep/r9-judge.py
  44201db19189a524cb834467565a79a196578d0fe208f6b98f010696c99425b9  target/r9-base-keep/r9-part-a.patch
  540c9d117434e1590b8158d8b927ddca7867b0a994534f681c214a6aebb74b45  target/r9-base-keep/r9-part-a.sha256
  4a1fd58010c4abd1405ae9200aa55d28c842e8364003ee79f439e28125af1d5c  target/r9-base-keep/r9-part-b.patch
  07d86d73eaedc75dcf3c13015153f253de8db5167cf17aba65e2e27811fd6f51  target/r9-base-keep/r9-part-b.sha256
  6be88f77775fb22728b46441329eebdf8d9ac2bbaa012637e12b89d8a8972faf  target/r9-base-keep/r9-session.sh
  ```
  If one of these six files is missing under `target/r9-base-keep/` (not: present with another
  hash), it is copied back from the second copy (D-R9-37) and the command above is run again:
  `mkdir -p target/r9-base-keep && cp ~/.local/share/inkterm-refactor/r9-base-keep/<file> target/r9-base-keep/<file>`.
  The 6 lines must then be exactly those above; a hash that differs, or a file missing in both
  places: stop. The developer never writes to `~/.local/share/inkterm-refactor/`.
- **P-4** both patches apply to their base: the two `git apply --check` lines of sections 4 and
  5 print `rc=0` when their turn comes (Part B's is checked on the tree at commit A).
- **P-5** `git config --get core.hooksPath; ls .git/hooks | grep -v '\.sample$'` prints nothing.
- **P-6** Commit approval (D-R9-35): the owner's rule relayed with the request is that the
  commits of the step are made locally, each by the coordinator right after the independent
  review of its staged diff says PASS, with no push and no trailer. The developer never commits:
  he runs only the staging block of 13.x, stops and hands off; the coordinator runs the commit
  block.
- **P-7** The items of section 21 are ruled and the rulings are recorded in section 14 as new
  D-R9 ids. **Holds:** D-R9-48..D-R9-52 (and D-R9-53). The build starts only after this spec's
  independent review says PASS.
- **P-8** No cargo build runs on the Mac when the work starts:
  `ps -axo comm= | grep -cE '(^|/)(cargo|rustc)$'` prints `0` (the command matches by executable
  name only, so it does not count itself). If it prints another number: stop and report (another
  agent may be building in this repository; the developer waits for the coordinator's word, he
  does not kill anything).

The coordinator line `go heavy block` means: the owner is at the Mac, the display is awake and
**unlocked**, and for the first five minutes he does not use the keyboard or the mouse (the
session of AC-11 opens and closes 16 Inkterm windows of its own, one after the other, in front
of whatever is on screen; they belong to the two test binaries, not to the installed app). The
developer starts the commands of AC-11 only after that line.

Execution order (D-R9-33; the owner's rule: all code first, heavy gates once): Parts A and B run
only the fast gates before their commits: `cargo fmt --all -- --check`, the builds (`cargo
check` of AC-1 / AC-6, `just clippy`, the release builds of AC-0 / AC-5 / AC-10), the listings
(AC-2 / AC-7, compile only), the named `cargo test` filters of AC-3 and AC-8 (seconds each),
`just ci fast` (`fmt-check`, `clippy-fast`, `test-unit`) and `arch_rules` (21 tests). The
visible session, the `test` stage, every `e2e-*` stage, every bench stage, `deny`,
`wanderer-hook-guard` and the session-server run of section 8 item 2 run only in row 9, once,
on the final tree. BASE gets no heavy run of its own: its reference is the step 8 record of
the same code (D-R9-21).

| # | Step | Done when |
|---|---|---|
| 1 | Live-app listing `before` (19.1) | file written |
| 2 | AC-0 (BASE capture) | as AC-0 |
| 2a | Live-app check `after-1` | `cmp` exits 0 |
| 3 | Part A: the apply block of section 4 | every line prints its value; `git status --short` prints exactly the 8 lines of block S-A below |
| 4 | Gates of Part A: AC-1, AC-2, AC-3, AC-4, AC-5 | as stated |
| 4a | Live-app check `after-2` | `cmp` exits 0 |
| 5 | Hand-off of Part A; the staging block of 13.1; stop. The coordinator has the staged diff reviewed and, after review PASS, runs the commit block of 13.1 (P-6) | commit A exists; `target/r9-commit-a.txt` holds its sha |
| 6 | Part B: the apply block of section 5 | every line prints its value; `git status --short` prints exactly the 14 lines of block S-B below (15 when a D-R9 ruling was recorded in this spec after commit A: then ` M docs/specs/refactor-step9.md` is the last tracked line, after ` M docs/MAP.md`) |
| 7 | Fast gates of Part B: AC-6, AC-7, AC-8, AC-9, AC-10 (no heavy run) | as stated |
| 7a | Live-app check `after-3` | `cmp` exits 0 |
| 8 | Hand-off of Part B; the staging block of 13.2; stop. After review PASS the coordinator runs the commit block of 13.2 | commit B exists |
| 9 | Final heavy block on the committed tree, each gate once: after the line `go heavy block`, AC-11 (the visible session), then AC-12 (`ci full`, all stages), then AC-13, then AC-14; then the final-block report to the coordinator (the outputs of AC-11 to AC-14 named there, `target/r9-b-artifacts/v-judge.txt` in full) | every gate as stated; any failure: H-STOP below |
| 9a | Live-app check `after-4` | `cmp` exits 0 |
| 10 | Only after row 9 passed: section 17 of this spec filled (D-R9-38); the staging block of 13.4; AC-15; hand-off of the record; stop. After review PASS the coordinator runs the commit block of 13.4 | commit D exists |

**H-STOP (D-R9-36).** A heavy gate of section 11 row 9 that fails (a `verdict FAIL` of AC-11, a
stop of AC-12, AC-13 or AC-14; row 10 has not started, so section 17 is still unfilled): the
developer stops, reports the failing output and the files named in that gate, and changes
nothing. The coordinator rules. For a failed **V-G1 or V-G2** the ruling is one of two: a fix
(below), or the recorded statement **"step 9 fails its acceptance; migration row 10 runs"**,
which is the owner's to make; the developer never proposes which. For any other failed gate
the ruling is a fix: its exact edits, the counts it changes, and whether it lands as **(a)** a
fix-up amend of commit B or **(b)** a new **commit C** (13.3). The developer then:

1. first moves the artifacts of the failed try aside, with `n` = 1 for the first fix, 2 for
   the second, and so on (exactly; `target/r2-list.sh` exits 3 with `STOP listings exist` and
   `r9-session.sh` exits 3 with `STOP results exist` when a result file is still in place):
   ```bash
   n=1; mkdir target/r9-final-try$n && for x in target/r9-b-artifacts target/r9-unsafe-b.txt target/r9-v/inkterm-b target/r9-v/session.txt target/r9-v/flood-{a,b}-{1,2,3,4,5}.txt target/r9-v/idle-{a,b}-{1,2}.txt target/r9-v/shot-{a,b}.png; do if [ -e "$x" ]; then mv "$x" target/r9-final-try$n/; fi; done; ls target/r9-final-try$n | wc -l | tr -d ' '
   ```
2. makes exactly the ruled edits, `cargo fmt --all`, and runs the fast gates of row 7 with the
   counts of the ruling (AC-10 builds `target/r9-v/inkterm-b` again);
3. runs the staging block of 13.3 with the paths the ruling names; stops; the coordinator has
   the staged diff reviewed and, after review PASS, runs the 13.3 commit block of the ruled
   form (a) or (b);
4. runs row 9 again from its start (after a new `go heavy block`); a second failure is H-STOP
   again.

**Session STOP.** `verdict STOP` of AC-11, or a session script that did not end with
`r9-session: done`, is not a failed gate: the developer stops and reports the output. On the
coordinator's line `rerun session` (the display is awake and unlocked again) he runs exactly
this, with `n` = 1 for the first rerun, 2 for the second, and then AC-11 from its item 3:

```bash
n=1; mkdir target/r9-v-try$n && for x in target/r9-v/session.txt target/r9-b-artifacts/v-judge.txt target/r9-v/flood-{a,b}-{1,2,3,4,5}.txt target/r9-v/idle-{a,b}-{1,2}.txt target/r9-v/shot-{a,b}.png; do if [ -e "$x" ]; then mv "$x" target/r9-v-try$n/; fi; done; ls target/r9-v-try$n | wc -l | tr -d ' '
```

Block S-A (`git status --short` after step 3):

```
 M .gitignore
 M crates/inkterm-app/src/win/frame.rs
 M crates/inkterm-app/src/win/mod.rs
 M docs/MAP.md
?? crates/inkterm-app/src/win/acquire.rs
?? docs/specs/refactor-handoff.md
?? docs/specs/refactor-step1-progress.md
?? docs/specs/refactor-step9.md
```

Block S-B (`git status --short` after step 6):

```
 M .gitignore
 M ARCHITECTURE.md
 M crates/inkterm-app/src/app.rs
 M crates/inkterm-app/src/win/events.rs
 M crates/inkterm-app/src/win/frame.rs
 M crates/inkterm-app/src/win/mark.rs
 M crates/inkterm-app/src/win/mod.rs
 M crates/inkterm-app/src/win/wanderer.rs
 M crates/inkterm-macos/src/lib.rs
 M docs/MAP.md
?? crates/inkterm-app/src/win/pace.rs
?? crates/inkterm-macos/src/display_link.rs
?? docs/specs/refactor-handoff.md
?? docs/specs/refactor-step1-progress.md
```

(The tracked and untracked lines of both blocks except the `.gitignore` and `docs/specs` lines
were printed by `git status --short` in the spike copy after each apply.) Nothing is committed
between the steps of one part. A live-app step is never skipped.

---

## 12. Acceptance criteria

Every cargo command that builds, checks, tests, lints or lists is written in full below and
carries `--locked --offline`; `cargo fmt --all` and `cargo nextest --version` take neither flag
and are written as shown. `BASE=5f7d371`: every command that uses `$BASE` runs in the same shell
call as the assignment `BASE=5f7d371`, and every command that uses `${U[@]}` in the same shell
call as the `U=(...)` line of section 8 item 1. The sha of commit A is always written
as `"$(cat target/r9-commit-a.txt)"`, typed in full. Never put the sha in a shell variable followed by `:` (zsh reads `$VAR:c`
as a modifier); if a variable is used, write `"${VAR}":path`.

Shared shell definitions used below: every shell call that uses `SS`, `RT8`, `UN8`, `FT` or
`GN9` first runs that definition (the line, or for `GN9` its 9 lines) of this block in the same
call. `SS`, `RT8`, `UN8` and `FT` are step 8's, unchanged.

```bash
SS() { cargo test -p inkterm-mux --locked --offline 2>&1 | grep '^test result'; cargo test -p inkterm-mux-proto --locked --offline 2>&1 | grep '^test result'; cargo test -p inkterm-term --lib --locked --offline -- tests::mirror tests::pty 2>&1 | grep '^test result'; }   # section 8 item 2
RT8() { cargo test --locked --offline -p "$1" --lib "$2" 2>&1 | grep '^test result' | sed -E 's/; [0-9]+ measured.*//'; }   # one named filter of one crate's library tests
UN8() { for d in "$@"; do find "$d" -name '*.rs' -type f 2>/dev/null; done | LC_ALL=C sort | while read -r f; do n=$(grep -vE '^[[:space:]]*//' "$f" | grep -ow unsafe | wc -l | tr -d ' '); [ "$n" != 0 ] && echo "$n $f"; done; }   # per file: the word unsafe on lines that are not comment lines
FT() { cargo tree -p inkterm-app --locked --offline -e normal,build -f '{p} {f}' --prefix none | grep -E '^(objc2|block2|libc|tracing)' | sed -E 's/ \(\*\)$//' | LC_ALL=C sort -u; }   # the feature sets of the objc2 family, block2, libc and tracing in the app's build
GN9() { A=crates/inkterm-app/src; M=crates/inkterm-macos/src; n() { wc -l | tr -d ' '; }
  echo "G1 $(for f in $A/win/acquire.rs $A/win/pace.rs $M/display_link.rs; do test -e $f && echo x; done | n)"
  echo "G2 $(grep -rn 'get_current_texture()' $A | n) $(grep -rn 't_acquire' $A | n)"
  echo "G3 $(grep -rn '"bench-acquire: ' $A | n) $(grep -rn '"bench-pace: ' $A | n) $(grep -rn '"bench-cat: ' $A | n)"
  echo "G4 $(grep -rn 'FrameTick' $A | n) $(grep -rn 'pace_waiting()' $A | n) $(grep -rn 'inkterm_macos::display_link' $A | n)"
  echo "G5 $(grep -rnE '^[[:space:]]*thread_local! \{' $A | n) $(grep -rnE '^[[:space:]]*thread_local! \{' $M | n)"
  echo "G6 $(grep -rn 'e2e-hooks' $A $M | n) $(grep -rhoE 'INKTERM_[A-Z0-9_]+' $A $M | sort -u | n)"
  echo "G7 $(grep -rn 'desired_maximum_frame_latency: 2' $A | n) $(grep -rn 'PresentMode::AutoVsync' $A | n) $(grep -rn 'desired_maximum_frame_latency' $A | n)"
  echo "G8 $(grep -rhoE '(winit|wgpu|muda|inkterm_[a-z_]+)::' $M | n) $(grep -c '^pub mod ' $M/lib.rs)"; }
```

`GN9` prints 8 lines, named G1 to G8. (Spike: the definition as printed here was sourced in
`bash` on the trees at BASE, commit A and commit B, in `zsh` on the tree at commit B, and in
the repository at BASE, and printed the values of AC-0, AC-4 and AC-9.) What the lines count:
G1 how many of the three new files exist; G2 the calls of `get_current_texture()` in the app
(one, always) and the lines of its timing; G3 the report lines `bench-acquire:`, `bench-pace:`
and `bench-cat:` named in the app's source; G4 the uses of `FrameTick`, of `pace_waiting()` and
of the shim's path in the app; G5 `thread_local!` blocks in the app and in `inkterm-macos` (no
change); G6 `e2e-hooks` lines and distinct `INKTERM_*` names in both (no hook changes); G7 the
surface configuration (unchanged: one `desired_maximum_frame_latency: 2`, one
`PresentMode::AutoVsync`); G8 uses of a GUI crate or an Inkterm crate inside `inkterm-macos`
(none) and its public modules.

- **AC-0 BASE capture (before the first edit).** In this order:
  1. `test ! -e target/r9-base-artifacts && test ! -e target/r9-a-artifacts && test ! -e target/r9-b-artifacts && test ! -e target/r9-v && echo ok`
     prints `ok` (else stop).
  2. The reference of BASE is sourced, not run (D-R9-21). Each line prints the value in its
     comment:
     ```bash
     git diff --name-only 3c6876d 5f7d371 | tr '\n' ' '                                  # docs/specs/refactor-step8.md
     sed -n 1p target/r8-b-artifacts/ci-full-last.txt | grep -c '^ci full PASS .* sha=3c6876d .* pass=22 fail=0 skip=1 subset=1$'   # 1
     mkdir target/r9-base-artifacts && cp target/r8-b-artifacts/ci-fast-last.txt target/r8-b-artifacts/ci-full-last.txt target/r8-b-artifacts/loadavg-ci-full.txt target/r8-b-artifacts/ss-tests.txt target/r8-b-artifacts/e2e-wake.log target/r8-b-artifacts/list-default.txt target/r8-b-artifacts/list-e2e.txt target/r8-b-artifacts/list-soak.txt target/r8-b-artifacts/ign-default.txt target/r8-b-artifacts/ign-e2e.txt target/r8-b-artifacts/ign-soak.txt target/r9-base-artifacts/ && cp target/r6-b-artifacts/ci-full-last.txt target/r9-base-artifacts/ci-full-bench-ref.txt
     for n in default e2e soak; do echo "$n tests=$(wc -l < target/r9-base-artifacts/list-$n.txt | tr -d ' ') ignored=$(wc -l < target/r9-base-artifacts/ign-$n.txt | tr -d ' ')"; done   # default tests=1851 ignored=50 / e2e tests=718 ignored=56 / soak tests=618 ignored=2
     grep -c '^stage test-unit PASS .* passed=1166 failed=0 ignored=4 runner=nextest' target/r9-base-artifacts/ci-fast-last.txt   # 1
     grep -c '^stage test PASS .* passed=1806 failed=0 ignored=50' target/r9-base-artifacts/ci-full-last.txt   # 1
     grep -c '^stage ' target/r9-base-artifacts/ci-full-last.txt                         # 23
     awk '$1=="stage"{print $2, $3}' target/r9-base-artifacts/ci-full-last.txt | grep -v ' PASS$' | tr '\n' ';'   # e2e-hotkey SKIP;
     grep -c '^test result' target/r9-base-artifacts/ss-tests.txt                        # 5
     grep -o 'key e2e: focused_marks=[0-9]* other_marks=[0-9]*' target/r9-base-artifacts/e2e-wake.log   # key e2e: focused_marks=2 other_marks=0
     awk '$1=="stage" && $2 ~ /^bench/{print $2, $3}' target/r9-base-artifacts/ci-full-bench-ref.txt | tr '\n' ';'   # bench PASS;bench-wanderer FAIL;bench-mark PASS;bench-sidebar PASS;bench-stroke-gpu SKIP;bench-session-prov PASS;
     ```
     (Verified on 2026-12-08: every one of these read-only commands, run on the files of
     `target/r8-b-artifacts/` and `target/r6-b-artifacts/`, printed the stated value.)
  3. The release build of BASE (the binary is never run; AC-5 and AC-10 read its strings). Each
     line prints the value in its comment:
     ```bash
     cargo build --release --locked --offline -q -p inkterm-app --bin inkterm 2> target/r9-release-base.txt; echo "rc=$?"   # rc=0
     grep -c '^warning' target/r9-release-base.txt                                       # 0
     cp target/release/inkterm target/r9-base-artifacts/inkterm-release
     strings - target/r9-base-artifacts/inkterm-release | grep -oE 'INKTERM_[A-Z0-9_]+' | sort -u | wc -l | tr -d ' '   # 8
     ```
  4. The structural numbers of BASE: `GN9` prints exactly
     ```
     G1 0
     G2 1 0
     G3 0 0 1
     G4 0 0 0
     G5 16 1
     G6 110 33
     G7 1 1 1
     G8 0 4
     ```
  5. The `unsafe` accounting of BASE (R-10). Each line prints the value in its comment:
     ```bash
     UN8 crates > target/r9-unsafe-base.txt; awk '{s+=$1} END {print NR, s}' target/r9-unsafe-base.txt   # 33 293
     grep ' crates/inkterm-app/src/' target/r9-unsafe-base.txt | awk '{s+=$1} END {print NR, s}'          # 20 204
     grep ' crates/inkterm-macos/' target/r9-unsafe-base.txt | awk '{s+=$1} END {print NR, s}'            # 4 55
     ```
  6. The feature sets of BASE: `FT > target/r9-ft-base.txt; wc -l < target/r9-ft-base.txt | tr -d ' '; shasum -a 256 < target/r9-ft-base.txt | cut -c1-12`
     prints `22` and `21ffd5d76155` (verified: run in the repository at BASE; `cargo tree`
     builds nothing).
  7. The two commands of section 9 print `running 21 tests`,
     `test result: ok. 21 passed; 0 failed; 0 ignored` and `0`.
  Any other number or output: stop and report.
- **AC-1 (A) Builds clean.** Each of these three lines prints `rc=0` and then `0`:
  ```bash
  cargo check --locked --offline -p inkterm-app --all-targets > target/r9-check-default.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r9-check-default.txt
  cargo check --locked --offline -p inkterm-app --all-targets --features e2e-hooks > target/r9-check-e2e.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r9-check-e2e.txt
  cargo check --locked --offline -p inkterm-app --all-targets --features soak > target/r9-check-soak.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r9-check-soak.txt
  ```
  and `just clippy` exits 0 (spike: all as stated).
- **AC-2 (A) Listings.** `target/r2-list.sh target/r9-a-artifacts lib` prints
  `default tests=1855 ignored=50`, `e2e tests=722 ignored=56`, `soak tests=622 ignored=2`. For
  each `n` of `default`, `e2e`, `soak`,
  `diff target/r9-base-artifacts/list-$n.txt target/r9-a-artifacts/list-$n.txt | grep '^[<>]' | LC_ALL=C sort`
  prints exactly the 4 lines of 7.1, and
  `diff target/r9-base-artifacts/ign-$n.txt target/r9-a-artifacts/ign-$n.txt` prints nothing
  (spike: as stated, against the listings of the step 8 record).
- **AC-3 (A) The instrument's tests pass.**
  `RT8 inkterm-app win::acquire::` prints `test result: ok. 4 passed; 0 failed; 0 ignored`
  (spike). Then `just ci fast; cp target/ci/last.txt target/r9-a-artifacts/ci-fast-last.txt`:
  every stage `PASS`; the file has
  `stage test-unit PASS ... passed=1170 failed=0 ignored=4 runner=nextest` (spike). A test that
  fails here: stop and report the assertion text; the developer changes neither a test nor the
  production code. No command of this spec passes `--ignored` or `--include-ignored` (19.1).
- **AC-4 (A) Nothing else changed.** The two commands of section 9: `running 21 tests`,
  `21 passed`, and `0`. Section 8 item 1 W-1 and W-2 print `0` and `0`. `GN9` prints the 8
  lines of AC-0 item 4 with these three lines instead of theirs: `G1 1`, `G2 1 2`, `G3 4 0 1`.
  `shasum -a 256 -c target/r9-base-keep/r9-part-a.sha256 | grep -vc ': OK$'` prints `0`. The
  `unsafe` accounting and the feature sets; each line prints the value in its comment:
  ```bash
  UN8 crates > target/r9-unsafe-a.txt; awk '{s+=$1} END {print NR, s}' target/r9-unsafe-a.txt       # 33 293
  diff target/r9-unsafe-base.txt target/r9-unsafe-a.txt | wc -l | tr -d ' '                           # 0 (Part A adds no unsafe code)
  diff target/r9-ft-base.txt <(FT) | wc -l | tr -d ' '                                                # 0
  ```
  `git diff "$BASE" --name-only | LC_ALL=C sort` (working tree, before commit A) prints exactly
  these 4 lines:
  ```
  .gitignore
  crates/inkterm-app/src/win/frame.rs
  crates/inkterm-app/src/win/mod.rs
  docs/MAP.md
  ```
  and `git status --porcelain --untracked-files=all -- crates | grep '^??' | LC_ALL=C sort`
  prints exactly this 1 line:
  ```
  ?? crates/inkterm-app/src/win/acquire.rs
  ```
- **AC-5 (A) The release build of side `a`.** Each line prints the value in its comment:
  ```bash
  cargo build --release --locked --offline -q -p inkterm-app --bin inkterm 2> target/r9-release-a.txt; echo "rc=$?"   # rc=0
  grep -c '^warning' target/r9-release-a.txt                                                              # 0
  mkdir target/r9-v && cp target/release/inkterm target/r9-v/inkterm-a
  diff <(strings - target/r9-base-artifacts/inkterm-release | grep -oE 'INKTERM_[A-Z0-9_]+' | sort -u) <(strings - target/r9-v/inkterm-a | grep -oE 'INKTERM_[A-Z0-9_]+' | sort -u) | wc -l | tr -d ' '   # 0
  strings - target/r9-v/inkterm-a | grep -c 'bench-acquire: calls'                                        # 1
  strings - target/r9-v/inkterm-a | grep -c 'bench-pace: '                                                # 0
  ```
  The binary is not run before AC-11. (Spike: as stated.)
- **AC-6 (B) Builds clean.** Each of these four lines prints `rc=0` and then `0`:
  ```bash
  cargo check --locked --offline -p inkterm-app --all-targets > target/r9-check-default.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r9-check-default.txt
  cargo check --locked --offline -p inkterm-app --all-targets --features e2e-hooks > target/r9-check-e2e.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r9-check-e2e.txt
  cargo check --locked --offline -p inkterm-app --all-targets --features soak > target/r9-check-soak.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r9-check-soak.txt
  cargo check --locked --offline -p inkterm-macos --all-targets > target/r9-check-macos.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r9-check-macos.txt
  ```
  and `just clippy` exits 0 (spike: all as stated).
- **AC-7 (B) Listings.** `target/r2-list.sh target/r9-b-artifacts lib` prints
  `default tests=1862 ignored=50`, `e2e tests=726 ignored=56`, `soak tests=626 ignored=2`.
  `diff target/r9-a-artifacts/list-default.txt target/r9-b-artifacts/list-default.txt | grep '^[<>]' | LC_ALL=C sort`
  prints exactly the 7 lines of 7.2; for `n` of `e2e` and `soak` the same command on
  `list-$n.txt` prints exactly the 4 `inkterm-app` lines of 7.2; for each `n` of `default`,
  `e2e`, `soak`, `diff target/r9-a-artifacts/ign-$n.txt target/r9-b-artifacts/ign-$n.txt`
  prints nothing (spike: as stated).
- **AC-8 (B) Fast gates: the new tests and the suites around them.** Each line prints the text
  in its comment (spike: as stated):
  ```bash
  RT8 inkterm-app win::pace::         # test result: ok. 4 passed; 0 failed; 0 ignored
  RT8 inkterm-app win::acquire::      # test result: ok. 4 passed; 0 failed; 0 ignored
  RT8 inkterm-macos display_link::    # test result: ok. 3 passed; 0 failed; 0 ignored
  cargo test --locked --offline -p inkterm-macos 2>&1 | grep -E '^running|^test result' | sed -E 's/; [0-9]+ measured.*//' | tr '\n' ';'   # running 31 tests;test result: ok. 30 passed; 0 failed; 1 ignored;
  ```
  Then `just ci fast; cp target/ci/last.txt target/r9-b-artifacts/ci-fast-last.txt`: every stage
  `PASS`; `test-unit passed=1177 failed=0 ignored=4` (spike). A failure here: **stop**.
- **AC-9 (B) Nothing else changed.** The two commands of section 9: `running 21 tests`,
  `21 passed`, and `0`. Section 8 item 1 W-1 and W-2 print `0` and `0` (this is also the proof
  that no `Cargo.toml` and no `Cargo.lock` changed: they are in `U`). `GN9` prints exactly
  ```
  G1 3
  G2 1 2
  G3 4 2 1
  G4 4 3 3
  G5 16 1
  G6 110 33
  G7 1 1 1
  G8 0 5
  ```
  The manifests, the `unsafe` accounting and the feature sets; each line prints the value in
  its comment:
  ```bash
  shasum -a 256 -c target/r9-base-keep/r9-part-b.sha256 | grep -vc ': OK$'                            # 0
  shasum -a 256 -c target/r9-base-keep/r9-part-a.sha256 2>/dev/null | grep -c 'acquire.rs: OK$'       # 1 (Part B does not touch the instrument's module)
  UN8 crates > target/r9-unsafe-b.txt; awk '{s+=$1} END {print NR, s}' target/r9-unsafe-b.txt         # 34 304
  grep ' crates/inkterm-app/src/' target/r9-unsafe-b.txt | awk '{s+=$1} END {print NR, s}'            # 20 204
  grep ' crates/inkterm-macos/' target/r9-unsafe-b.txt | awk '{s+=$1} END {print NR, s}'              # 5 66
  diff target/r9-unsafe-a.txt target/r9-unsafe-b.txt | grep '^[<>]' | tr '\n' ';'                     # > 11 crates/inkterm-macos/src/display_link.rs;
  diff target/r9-ft-base.txt <(FT) | wc -l | tr -d ' '                                                # 0
  ```
  `git diff "$(cat target/r9-commit-a.txt)" --name-only | LC_ALL=C sort` (working tree, before
  commit B) prints exactly these 10 lines (11 when a D-R9 ruling was recorded in this spec
  after commit A: then `docs/specs/refactor-step9.md` is the last line):
  ```
  .gitignore
  ARCHITECTURE.md
  crates/inkterm-app/src/app.rs
  crates/inkterm-app/src/win/events.rs
  crates/inkterm-app/src/win/frame.rs
  crates/inkterm-app/src/win/mark.rs
  crates/inkterm-app/src/win/mod.rs
  crates/inkterm-app/src/win/wanderer.rs
  crates/inkterm-macos/src/lib.rs
  docs/MAP.md
  ```
  and `git status --porcelain --untracked-files=all -- crates | grep '^??' | LC_ALL=C sort`
  prints exactly these 2 lines:
  ```
  ?? crates/inkterm-app/src/win/pace.rs
  ?? crates/inkterm-macos/src/display_link.rs
  ```
- **AC-10 (B) The release build of side `b`.** Each line prints the value in its comment:
  ```bash
  cargo build --release --locked --offline -q -p inkterm-app --bin inkterm 2> target/r9-release-b.txt; echo "rc=$?"   # rc=0
  grep -c '^warning' target/r9-release-b.txt                                                              # 0 (no code is left unused in the release build)
  cp target/release/inkterm target/r9-v/inkterm-b
  diff <(strings - target/r9-base-artifacts/inkterm-release | grep -oE 'INKTERM_[A-Z0-9_]+' | sort -u) <(strings - target/r9-v/inkterm-b | grep -oE 'INKTERM_[A-Z0-9_]+' | sort -u) | wc -l | tr -d ' '   # 0
  strings - target/r9-v/inkterm-b | grep -oE 'INKTERM_[A-Z0-9_]+' | sort -u | wc -l | tr -d ' '           # 8
  strings - target/r9-v/inkterm-b | grep -c 'bench-acquire: calls'                                        # 1
  strings - target/r9-v/inkterm-b | grep -c 'bench-pace: '                                                # 2
  ```
  The binary is not run before AC-11. (Spike: as stated.)
- **AC-11 (section 11 row 9) The visible session: the acceptance of row 9 (section 10).** On
  the committed tree, after the line `go heavy block`, in this order:
  1. The two binaries are in place and the display is not locked. Each line prints the value
     in its comment (else stop):
     ```bash
     test -x target/r9-v/inkterm-a && test -x target/r9-v/inkterm-b && echo ok                            # ok
     cmp -s target/r9-v/inkterm-a target/r9-v/inkterm-b; echo "rc=$?"                                     # rc=1 (two different binaries)
     ioreg -n Root -d1 -a | grep -A1 CGSSessionScreenIsLocked | grep -c true                              # 0 (the screen is not locked)
     ```
  2. The flood file. Each line prints the value in its comment (else stop):
     ```bash
     cat target/bench/mixed-100mb.txt target/bench/mixed-100mb.txt target/bench/mixed-100mb.txt target/bench/mixed-100mb.txt > target/r9-v/flood.txt
     wc -c < target/r9-v/flood.txt | tr -d ' '                                                            # 400000000
     shasum -a 256 target/r9-v/flood.txt | cut -c1-64                                                     # 397d286c0bdee7dab508386dae65bbdab495fea23dc64d507060e772a2905c7c
     ```
  3. The session, exactly this line:
     ```bash
     caffeinate -dimsu bash target/r9-base-keep/r9-session.sh "$PWD" > target/r9-v/session.txt 2>&1; echo "rc=$?"; cat target/r9-v/session.txt
     ```
     It prints `rc=0` and then exactly these 17 lines:
     ```
     flood a 1: 2 lines
     flood b 1: 3 lines
     flood a 2: 2 lines
     flood b 2: 3 lines
     flood a 3: 2 lines
     flood b 3: 3 lines
     flood a 4: 2 lines
     flood b 4: 3 lines
     flood a 5: 2 lines
     flood b 5: 3 lines
     idle a 1: 2 lines
     idle b 1: 3 lines
     idle a 2: 2 lines
     idle b 2: 3 lines
     shot a: written
     shot b: written
     r9-session: done
     ```
     Anything else: Session STOP (section 11).
  4. The judgement:
     ```bash
     python3 -I target/r9-base-keep/r9-judge.py target/r9-v > target/r9-b-artifacts/v-judge.txt; echo "rc=$?"; cat target/r9-b-artifacts/v-judge.txt
     ```
     - `rc=0` and the last line `verdict PASS`: the acceptance of row 9 is met and nothing
       guarded changed; `grep -c '^PASS V-G' target/r9-b-artifacts/v-judge.txt` prints `7`.
       Continue with AC-12.
     - `rc=1` and the last line `verdict FAIL`: **H-STOP**. The report quotes the whole file.
     - `rc=3` and the last line `verdict STOP`: Session STOP (section 11).
     - Anything else: stop and report.
  The developer judges nothing by eye and re-runs nothing on his own. Every `NOTE` line
  (`V-N1` always, `V-N2` when side `a` does not stall) is copied into the final-block report
  as printed and reaches R9-REC-3 with the file; a `NOTE` is not a gate (10.2).
- **AC-12 (section 11 row 9) The heavy block: `ci full`, all 29 stages (D-R9-22).** Right
  after AC-11, exactly these two lines, the `echo` line first (it prints `unset unset`, else
  stop):
  ```bash
  echo "${CI_VISIBLE:-unset} ${CI_SKIP:-unset}"   # unset unset (else stop)
  caffeinate -dimsu just ci full; cp target/ci/last.txt target/r9-b-artifacts/ci-full-last.txt; { /usr/sbin/sysctl -n vm.loadavg; /usr/sbin/sysctl -n hw.ncpu; } > target/r9-b-artifacts/loadavg-ci-full.txt
  ```
  The 23 non-bench stages except `e2e-sound` must match BASE exactly, in status and in their
  `passed` / `failed` / `ignored` / `notrun` numbers (the `test` stage in status only: its
  count is the one below), or stop; `e2e-sound` follows the rule after the block; the six
  bench stages follow 10.4. Each line prints the value in its comment:
  ```bash
  sed -n 1p target/r9-b-artifacts/ci-full-last.txt | grep -c 'subset=1'                              # 0 (the whole profile ran)
  grep -c '^stage ' target/r9-b-artifacts/ci-full-last.txt                                           # 29
  awk '$1=="stage"{print $2}' target/r9-b-artifacts/ci-full-last.txt | tr '\n' ' '
  #   prints ci-meta ci-selftest fmt-check clippy test esc deny single-pane-guard net-guard fuzz-check wanderer-hook-guard e2e-fall e2e-lamp e2e-wanderer e2e-mark e2e-sidebar e2e-reopen e2e-wake e2e-si e2e-settings e2e-sound e2e-audit e2e-hotkey bench bench-wanderer bench-mark bench-sidebar bench-stroke-gpu bench-session-prov
  diff <(awk '$1=="stage"{print $2, $3}' target/r9-base-artifacts/ci-full-last.txt | grep -v '^e2e-sound ') <(awk '$1=="stage"{print $2, $3}' target/r9-b-artifacts/ci-full-last.txt | grep -v '^e2e-sound \|^bench') | grep -c '^[<>]'
  #   prints 0 (the same 22 stages with the same status; `e2e-hotkey SKIP` is on both sides)
  diff <(awk '$1=="stage"{for (i = 4; i <= NF; i++) if ($i ~ /^(passed|failed|ignored|notrun)=/) print $2, $i}' target/r9-base-artifacts/ci-full-last.txt | grep -v '^e2e-sound \|^test ') <(awk '$1=="stage"{for (i = 4; i <= NF; i++) if ($i ~ /^(passed|failed|ignored|notrun)=/) print $2, $i}' target/r9-b-artifacts/ci-full-last.txt | grep -v '^e2e-sound \|^test \|^bench') | grep -c '^[<>]'
  #   prints 0 (every e2e stage, esc and the hook guard ran the same number of tests with the same results)
  grep -c '^stage test PASS .* passed=1817 failed=0 ignored=50' target/r9-b-artifacts/ci-full-last.txt   # 1
  grep -c '^stage deny PASS ' target/r9-b-artifacts/ci-full-last.txt                                 # 1
  awk '$1=="stage" && $2=="e2e-sound"{print $2, $3}' target/r9-b-artifacts/ci-full-last.txt          # e2e-sound PASS, or e2e-sound FAIL: the rule below
  awk '$1=="stage" && $2 ~ /^bench/{print $2, $3}' target/r9-b-artifacts/ci-full-last.txt | grep -cE '^(bench|bench-wanderer|bench-mark|bench-sidebar|bench-stroke-gpu|bench-session-prov) (PASS|FAIL|SKIP)$'   # 6 (each bench stage has a line; its status is recorded, never a gate: 10.4)
  ```
  **The bench stages (D-R9-23).** The last line above must print `6`; any other number: stop.
  The status of a bench stage - `PASS`, `FAIL` or `SKIP` - stops nothing. The final-block
  report quotes the six stage lines and the `fail ...` lines of the summary as printed, next
  to the reference `bench PASS;bench-wanderer FAIL;bench-mark PASS;bench-sidebar PASS;bench-stroke-gpu SKIP;bench-session-prov PASS;`
  of AC-0. `bench-wanderer` failed in the reference run: `PASS` or `FAIL` are both accepted
  and recorded. No bench stage is rerun.
  **The `e2e-sound` rule (D-R9-34; decided here, no coordinator ruling is needed; it is step
  8's D-R8-27).** `RUN` below is the run id of a summary file:
  `sed -n 1p <file> | grep -o 'run=[^ ]*' | sed 's/run=//'`.
  - The `e2e-sound` line above printed exactly `e2e-sound PASS`: the stage passed. The record
    line is `R9-S: e2e-sound PASS in the heavy block (run <RUN of ci-full-last.txt>).`
  - It printed exactly `e2e-sound FAIL`: rerun that one stage once, right away, with exactly
    `caffeinate -dimsu just ci full e2e-sound; cp target/ci/last.txt target/r9-b-artifacts/e2e-sound-rerun.txt; { /usr/sbin/sysctl -n vm.loadavg; /usr/sbin/sysctl -n hw.ncpu; } > target/r9-b-artifacts/loadavg-e2e-sound-rerun.txt`.
    Then `awk '$1=="stage"{print $2, $3}' target/r9-b-artifacts/e2e-sound-rerun.txt`:
    - exactly `e2e-sound PASS`: the stage passed. The record line is
      `R9-S: e2e-sound FAIL in the heavy block (run <RUN of ci-full-last.txt>), PASS on rerun 1 (run <RUN of e2e-sound-rerun.txt>); real-device timing (D-R9-34), no code change.`
    - exactly `e2e-sound FAIL`: rerun once more, with exactly
      `caffeinate -dimsu just ci full e2e-sound; cp target/ci/last.txt target/r9-b-artifacts/e2e-sound-rerun2.txt; { /usr/sbin/sysctl -n vm.loadavg; /usr/sbin/sysctl -n hw.ncpu; } > target/r9-b-artifacts/loadavg-e2e-sound-rerun2.txt`.
      Then
      `awk '$1=="stage"{print $2, $3}' target/r9-b-artifacts/e2e-sound-rerun2.txt`: exactly
      `e2e-sound PASS`: the stage passed, and the record line is
      `R9-S: e2e-sound FAIL in the heavy block (run <RUN of ci-full-last.txt>) and on rerun 1 (run <RUN of e2e-sound-rerun.txt>), PASS on rerun 2 (run <RUN of e2e-sound-rerun2.txt>); real-device timing (D-R9-34), no code change.`
      Exactly `e2e-sound FAIL` (the third failure in a row): **stop** and report (H-STOP).
  - Any other output at any point: stop and report. There is no third rerun.
  The first word after `ci full` in the header (`PASS` or `FAIL`) is copied into the
  final-block report and is not a gate by itself (a failed bench stage makes it `FAIL`): the
  stage lines above are.
- **AC-13 (section 11 row 9) Wakeups, keys, tabs, the sidebar and reopen on the real path.**
  Right after AC-12 (the `e2e-wake` stage of that run):
  ```bash
  log="$(awk '$1 == "logs" { print $2 }' target/r9-b-artifacts/ci-full-last.txt)e2e-wake.log"
  grep -o 'wake e2e: window=busy wakes=[0-9]*' "$log" | sed 's/.*=//'     # b: one line, b >= 20
  grep -o 'wake e2e: window=idle wakes=[0-9]*' "$log" | sed 's/.*=//'     # one line: 0 (an idle window is not woken)
  grep -o 'key e2e: focused_marks=[0-9]* other_marks=[0-9]*' "$log"       # one line
  grep -o 'key e2e: focused_marks=[0-9]*' "$log" | sed 's/.*=//'          # f: one line, f >= 1
  grep -o 'other_marks=[0-9]*' "$log" | sed 's/.*=//'                    # one line: 0
  grep -o 'key e2e: error=[a-z-]*' "$log" | wc -l | tr -d ' '              # 0
  cp "$log" target/r9-b-artifacts/e2e-wake.log
  grep -c '^stage e2e-lamp PASS .* passed=3 failed=0 ignored=0' target/r9-b-artifacts/ci-full-last.txt      # 1
  grep -c '^stage e2e-sidebar PASS .* passed=4 failed=0 ignored=0' target/r9-b-artifacts/ci-full-last.txt   # 1
  grep -c '^stage e2e-reopen PASS .* passed=1 failed=0 ignored=0' target/r9-b-artifacts/ci-full-last.txt    # 1
  ```
  (Spike, hidden, on the tree of commit B: `window=busy wakes=103`, `window=idle wakes=0`,
  `key e2e: focused_marks=2 other_marks=0`.)
- **AC-14 (section 11 row 9) Session-server code untouched and passing.** Right after AC-13:
  `SS > target/r9-b-artifacts/ss-tests.txt; diff <(sed -E 's/finished in [0-9.]+s//' target/r9-base-artifacts/ss-tests.txt) <(sed -E 's/finished in [0-9.]+s//' target/r9-b-artifacts/ss-tests.txt)`
  prints nothing; section 8 item 1 W-1 and W-2 print `0` and `0`.
- **AC-15 (section 11 row 10) Record, after the staging block of 13.4.** Each command prints the value in
  its comment:
  ```bash
  grep -c '^### R9-REC-[123] ' docs/specs/refactor-step9.md                                        # 3
  sed -n '/^## 17\. Results/,/^## 18\. Rollback/p' docs/specs/refactor-step9.md | grep -c '<'      # 0 (no placeholder left)
  git diff --cached --name-only                                                                    # docs/specs/refactor-step9.md (the only staged path)
  git diff --name-only                                                                             # .gitignore (the only unstaged change)
  ```
  and section 8 item 1 W-1 and W-2 print `0` and `0`.
- **AC-16 (all parts) Live app.** Every `cmp` of 19.1 exits 0.

---

## 13. Commits

Three commits (A, B, D), four when a heavy-gate fix lands as commit C (H-STOP); commit D holds
the records of section 17 only (D-R9-38). Local only: no push, no trailer of any kind (no
`Co-Authored-By`, no "Generated with" line, no other attribution; D-R9-35); never staged:
`.gitignore`, `docs/specs/refactor-step1-progress.md`, `docs/specs/refactor-handoff.md`,
anything under `target/`. No `git add -A`, `git add .` or `git commit -a`. Each lands only after
its acceptance criteria are met and the independent review of its staged diff against this spec
says PASS; the coordinator then makes it right away (P-6). Each subsection has a **staging
block** (the developer runs it, checks its output, then stops and hands off) and a **commit
block** (the coordinator runs it after the review PASS; every line of it, in order).

`UL` below stands for the two assignment lines `BASE=5f7d371` and `U=(...)` of section 8 item 1,
typed in full in the same shell call.

### 13.1 Commit A

Staging block (one `git add` line; the 4 files of list A and this spec):

```bash
git add -- crates/inkterm-app/src/win/acquire.rs crates/inkterm-app/src/win/frame.rs crates/inkterm-app/src/win/mod.rs docs/MAP.md docs/specs/refactor-step9.md
git diff --cached --name-only | LC_ALL=C sort
git diff --cached --numstat -- . ':(exclude)docs/specs/refactor-step9.md' | awk '{a+=$1; d+=$2} END {print NR, a, d}'
```

The second command prints exactly these 5 lines (anything else: stop, nothing is committed):

```
crates/inkterm-app/src/win/acquire.rs
crates/inkterm-app/src/win/frame.rs
crates/inkterm-app/src/win/mod.rs
docs/MAP.md
docs/specs/refactor-step9.md
```

The third command prints `4 121 3`.

Commit block:

```bash
git commit -F - <<'EOF'
refactor: step 9 part A, --bench-cat reports the wait in get_current_texture

Migration row 9 is accepted when the main thread no longer stalls in
get_current_texture under a cat flood. Nothing measured that wait.

- win/acquire.rs: Acquire collects the wait of every
  Surface::get_current_texture call of a --bench-cat run and prints
  one line after the bench-cat line:
  bench-acquire: calls, total, p50, p99, max, stalls (>= 4.0 ms).
- win/frame.rs times the one call; the time is kept only when the
  window has a bench state.

No behaviour change outside a --bench-cat run; the bench-cat line
itself is unchanged, and tests/tools/bench.sh reads only that line.

Spec: docs/specs/refactor-step9.md (section 4, D-R9-3..D-R9-5).
EOF
git log -1 --format=%s    # refactor: step 9 part A, --bench-cat reports the wait in get_current_texture
git rev-parse HEAD > target/r9-commit-a.txt
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

### 13.2 Commit B

Staging block (one `git add` line; the 11 paths of list B and this spec):

```bash
git add -- ARCHITECTURE.md crates/inkterm-app/src/app.rs crates/inkterm-app/src/win/events.rs crates/inkterm-app/src/win/frame.rs crates/inkterm-app/src/win/mark.rs crates/inkterm-app/src/win/mod.rs crates/inkterm-app/src/win/pace.rs crates/inkterm-app/src/win/wanderer.rs crates/inkterm-macos/src/display_link.rs crates/inkterm-macos/src/lib.rs docs/MAP.md docs/specs/refactor-step9.md
git diff --cached --name-only | LC_ALL=C sort
git diff --cached --diff-filter=A --name-only | wc -l | tr -d ' '; git diff --cached --diff-filter=D --name-only | wc -l | tr -d ' '
git diff --cached --numstat -- . ':(exclude)docs/specs/refactor-step9.md' | awk '{a+=$1; d+=$2} END {print NR, a, d}'
```

The second command prints exactly these 11 lines (anything else: stop, nothing is committed):

```
ARCHITECTURE.md
crates/inkterm-app/src/app.rs
crates/inkterm-app/src/win/events.rs
crates/inkterm-app/src/win/frame.rs
crates/inkterm-app/src/win/mark.rs
crates/inkterm-app/src/win/mod.rs
crates/inkterm-app/src/win/pace.rs
crates/inkterm-app/src/win/wanderer.rs
crates/inkterm-macos/src/display_link.rs
crates/inkterm-macos/src/lib.rs
docs/MAP.md
```

(A twelfth line, `docs/specs/refactor-step9.md`, after `docs/MAP.md`, appears only when this
spec changed after commit A, that is when a coordinator ruling was recorded in section 14; if
it did not change, the `git add` reports nothing for it.) The third command prints `2` and
`0` (two new files, none deleted). The fourth prints `11 526 5`.

Commit block:

```bash
git commit -F - <<'EOF'
refactor: step 9 part B, on-screen frames are paced by the window's display link

Under a flood the app asked for a frame as soon as the last one ended,
so the main thread waited for a free drawable inside
get_current_texture and served no key, menu or other window meanwhile.

- inkterm-macos: display_link, the CADisplayLink of a window (macOS
  14); created stopped, each tick calls a closure on the main thread.
- win/pace.rs: the rule. A frame asked for at least one refresh
  interval after the start of the last one is drawn at once; an
  earlier one waits for the next tick. The link runs only while a
  frame waits and stops at the first tick that finds none.
- the tick reaches the app as UserEvent::FrameTick; a waiting frame is
  also due two intervals later, should the link not tick; the skin,
  wanderer and mark deadlines stay silent while a frame waits.
- not paced: hidden automation runs, the hotkey window, a window
  without a drawable, a live resize.
- --bench-cat prints the counts (bench-pace:), and a paced window logs
  them at the end of a session.

Same pixels; an idle window draws and wakes nothing. No dependency is
added; the 11 new unsafe tokens are all in inkterm-macos.

Spec: docs/specs/refactor-step9.md (section 5, D-R9-7..D-R9-19).
EOF
git log -1 --format=%s    # refactor: step 9 part B, on-screen frames are paced by the window's display link
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

### 13.3 Commit C, or the fix-up amend of commit B (only on an H-STOP ruling)

Runs only when the coordinator ruled a fix under H-STOP; the ruling names the form, (a) amend or
(b) commit C, and the paths. Staging block (the developer):

```bash
git add -- <each path the ruling names, in the ruling's order>
git diff --cached --name-only | LC_ALL=C sort    # exactly the ruling's paths, LC_ALL=C sorted
UL; git diff "$BASE" --stat -- "${U[@]}" | wc -l | tr -d ' '; git status --porcelain --untracked-files=all -- "${U[@]}" | wc -l | tr -d ' '    # W-1: 0, W-2: 0
```

Commit block, form (a), fix-up amend of commit B (the coordinator):

```bash
git commit --amend --no-edit
git log -1 --format=%s    # refactor: step 9 part B, on-screen frames are paced by the window's display link
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

Commit block, form (b), commit C (the coordinator; the two angle-bracket fields are copied
verbatim from the ruling: its one-line summary and its D-R9 id):

```bash
git commit -F - <<'EOF'
fix: step 9, <the ruling's one-line summary>

Fix of a heavy gate of section 11 row 9 (H-STOP), as ruled by the coordinator.

Spec: docs/specs/refactor-step9.md (D-R9-36, <the ruling's D-R9 id>).
EOF
git log -1 --format=%s    # fix: step 9, <the ruling's one-line summary>
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

### 13.4 Commit D (records)

Runs in section 11 row 10, only after row 9 passed and section 17 is filled (D-R9-38). Staging block:

```bash
git add -- docs/specs/refactor-step9.md
git diff --cached --name-only | LC_ALL=C sort    # exactly docs/specs/refactor-step9.md
```

Then AC-15; anything else: stop, nothing is committed.

Commit block (the coordinator, right after the review PASS of the staged diff):

```bash
git commit -F - <<'EOF'
docs: step 9 records

Fill section 17 of the step 9 spec: the commits of slice 9a, the test
listings and the unsafe counts of BASE, commit A and commit B, the
visible A/B session that measures the acceptance of migration row 9
(wait in get_current_texture under a cat flood, commit A against
commit B), the statuses of the bench stages, and the rulings of the
run.

Spec: docs/specs/refactor-step9.md (section 17, D-R9-38).
EOF
git log -1 --format=%s    # docs: step 9 records
UL; git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

---

## 14. Decisions

| ID | Decision | Reason |
|---|---|---|
| D-R9-1 | Scope is the first slice of migration row 9, called 9a: the acceptance instrument and display-link pacing. Two items of the row already hold at BASE (lock only for the snapshot; per-row instance cache: 1.1). Deferred, each its own spec: **9b** cached composite, **9c** renderer quality-of-service by visibility, **9d** resize coalescing, **9e** a measured drawable count and the real present timestamp for the key-latency harness (both need access to the drawable that wgpu-hal keeps private, D-R0-25) | The row is eight changes; one reviewable change per step. The acceptance sentence names one symptom, the wait for a drawable, and pacing is the one item aimed at it. The other items change what a frame costs or what the harness reads, and none of them can be judged before the instrument exists. The spike could not rank them by measurement (the screen was locked, U-1): the choice rests on the reading of 1.3 and is O-1, O-2 |
| D-R9-2 | Two parts. A: the instrument alone, on BASE's frame path. B: pacing | Commit A is then the measurable stand-in for BASE (side `a` of section 10), and commit B is judged against it by one number |
| D-R9-3 | The instrument is part of `--bench-cat`: one `Instant` around the one call of `get_current_texture`, kept only when the window has a bench state | `--bench-cat` is the existing flood run of the release binary (SPEC 9 throughput); no new flag, hook or feature; outside it the cost is one clock read per frame |
| D-R9-4 | A stall is a call of 4.0 ms or longer (`STALL_US = 4_000`) | Half a frame at 120 Hz, a quarter at 60 Hz: clearly a wait for the display, clearly above the cost of a call that finds a free drawable (expected well under 1 ms; NOT VERIFIED, U-1). O-3 |
| D-R9-5 | The line is `bench-acquire: calls N; total T ms; p50 A ms; p99 B ms; max C ms; stalls K (>= 4.0 ms)`, printed after the `bench-cat:` line, which keeps its bytes | A second line cannot break a reader of the first (`tests/tools/bench.sh` reads only `^bench-cat:`); the line carries what the gates need (calls, total, stalls) and what a reader wants (p50, p99, max) |
| D-R9-6 | The acceptance of row 9 is V-G1 and V-G2 of 10.2: both relative, commit B against commit A in one interleaved session, judged on medians. The literal reading "no call reaches 4.0 ms" is printed as V-N1 and recorded, and does not block | The owner's load rule: only a relative A/B in the same window may gate; absolute numbers are NOT VERIFIED. O-3 |
| D-R9-7 | The pacing rule is the hybrid of 5.1: draw at once when one refresh interval has passed since the start of the last frame, else wait for the display link's tick | An idle window must answer a key with no added delay (so not "always wait for a tick"), and a flood must not ask for drawables faster than the display frees them (so not "always draw at once"). O-4 |
| D-R9-8 | The link is the `CADisplayLink` an `NSWindow` gives (`displayLinkWithTarget:selector:`, macOS 14), wrapped by a new module `display_link` of `inkterm-macos` | The architecture puts the display-link shim in that crate (`docs/specs/target-architecture.md`, crate map). The window's own link follows the window from display to display; macOS 14 is the app's minimum system |
| D-R9-9 | A tick reaches the app as `UserEvent::FrameTick(WindowId)` through the event-loop proxy; no frame is drawn inside the Objective-C callback | Drawing stays on winit's one dispatch path: no re-entrancy into the window's state from a run-loop callback, and the handler can do what `RedrawRequested` does (menu sync) |
| D-R9-10 | The link runs only while a frame waits: created stopped, started by a waiting request, stopped at the first tick that finds none | Idle cost must stay about zero: no timer, no tick, no wakeup for a window that asks for no frame (`e2e-wake`: idle wakes 0; V-G6) |
| D-R9-11 | Never paced: `--bench-hidden` runs, the hotkey window, a window that is occluded or has no drawable, a live resize, a window without a link (R-6) | Hidden runs have no display to pace against and keep every ci stage on BASE's path; the hotkey window slides on its own clock; the offscreen fallback has its own pacing; AppKit asks for resize frames from inside its tracking loop and expects them at once (O-6) |
| D-R9-12 | A waiting frame is also due two refresh intervals after it was first asked for, through BASE's `paced_redraw` deadline | A frame must never depend on a tick that does not come (display asleep, link throttled) |
| D-R9-13 | The skin, wanderer and mark deadlines report nothing while a frame waits | Their only effect is a frame request; a due deadline plus a waiting frame would spin the loop until the tick |
| D-R9-14 | The link's rate: interval = 1 s / `NSScreen.maximumFramesPerSecond` (60 Hz when unknown); the preferred frame-rate range asked of the link is minimum = rate / 2, maximum = preferred = rate, set when the rate of the window's screen changed | The interval of the rule must be the display's real fastest frame. On a variable-rate display the system may otherwise tick slowly; the range asks for the full rate and lets the system go down to half (O-5; NOT VERIFIED on such a display, U-13) |
| D-R9-15 | The surface configuration stays: `PresentMode::AutoVsync`, `desired_maximum_frame_latency: 2` (3 drawables) | "A measured drawable count" is its own item of the row (9e); changing it here would mix two causes in one measurement. Gate G7 |
| D-R9-16 | No dependency, no feature, no `Cargo.toml` or `Cargo.lock` change: the link is driven with `msg_send!` | `objc2-quartz-core` is not in the lock file; a new crate would need `deny` and licence review for five message sends. `Cargo.*` are in `U`; `FT` pins the feature sets |
| D-R9-17 | `unsafe`: +11 tokens, all in `crates/inkterm-macos/src/display_link.rs`; the app stays at 204 | The architecture isolates AppKit `unsafe` in `inkterm-macos`; the app's wiring is safe code (R-10; AC-9) |
| D-R9-18 | A `--bench-cat` run prints a third line from commit B, `bench-pace: now N; ticked N; waits N; ticks N` or `bench-pace: off` | The session must prove that the link really paced the run and then stopped (V-G5); `off` makes a hidden run say so |
| D-R9-19 | A paced window logs `frame pacing now=.. ticked=.. waits=.. ticks=..` once, at the end of a session, at `INFO` | The only way to read the idle behaviour of a real window without a hook (V-G6); one line per window and session (O-10) |
| D-R9-20 | The instrument and the counts stay in the product binary; they are not behind a cargo feature | `--bench-cat` itself is in the product binary, and the `bench` stage measures that binary; a feature would measure a different build |
| D-R9-21 | BASE's reference numbers are sourced from step 8's record (`target/r8-b-artifacts/`, taken on `3c6876d`), not re-run; the bench reference from step 6's record | `5f7d371` differs from `3c6876d` only by a spec file (AC-0 checks it); the owner's rule: heavy gates once, on the final tree |
| D-R9-22 | **Owner ruling:** the bench stages run in this step. The heavy block is `just ci full` with all 29 stages, after an `echo` line that proves `CI_VISIBLE` and `CI_SKIP` are unset | The owner's ruling for step 9, relayed with the request (step 8 deferred the benches to here, D-R8-25) |
| D-R9-23 | The six bench stages are recorded and never block; `bench-wanderer`, which failed in the step 6 run, is accepted as `PASS` or `FAIL`; a bench stage with no line is a stop; none is rerun | The owner's load rule (1.7): absolute numbers on a loaded Mac are NOT VERIFIED. They all run hidden, where Part B is inactive, so they cannot show this step's effect either way (O-11) |
| D-R9-24 | The acceptance is measured with a window on screen, once, as the first gate of the heavy block, with the owner at the Mac and the display unlocked | A hidden window has no drawable and never waits (1.4); a locked screen gives no drawable either (the spike's whole day). Run first so that a failed acceptance is known before the 31-minute `ci full` |
| D-R9-25 | The flood is 400 MB: the `bench` stage's 100 MB file four times | About 5 s per run at the spike's 75 to 81 MB/s (hidden): a few hundred frames, enough calls for a per-1000 number, short enough for 10 runs |
| D-R9-26 | Side `a` is commit A, side `b` is commit B | BASE has no instrument; commit A differs from BASE by the instrument only (D-R9-2) |
| D-R9-27 | The gates and their thresholds are those of 10.2 (V-G1 0.25 as re-ruled by D-R9-49 (0.10 at draft 1), V-G2 0.25 + 0.5 points, V-G3 0.90, V-G4 0.80, V-G5, V-G6 60 frames / 120 ticks, V-G7; side `a` "stalls" from 50 stalls per 1000 calls, below that V-G1 and V-G2 take their no-stall form and the judge prints V-N2) | V-G1 and V-G2 ask for a change no noise can fake (a quarter each); V-G3 and V-G4 allow the run-to-run spread seen in the spike's hidden runs (74.5 to 81.2 MB/s, about 9%); V-G6's numbers sit far below a link left running (1200 ticks in 20 s at 60 Hz) and above the spread of an idle window's start-up frames (10 and 23 in the spike). At draft 1 all thresholds were set without a visible measurement (O-2); the pre-build session of 10.5 is their reference: V-G1 was re-ruled, V-G2 to V-G7 passed with margin and stand |
| D-R9-28 | The session and its judgement are two scripts kept with the patches, run from `target/r9-base-keep/`; each run is an automation run with its own `HOME` and `TMPDIR` under `target/r9-v/` | The developer types no measurement command and judges nothing by eye; isolation keeps the installed app, its config, state and socket untouched (19.1) |
| D-R9-29 | 5 rounds, each `a` then `b`; the statistic is the median of 5; `load1` and the core count are recorded per run; no waiting for a quiet machine | The load rule (1.7), applied as written |
| D-R9-30 | A session ends in one of three ways: `verdict PASS` (continue), `verdict FAIL` (H-STOP), `verdict STOP` or an incomplete session (Session STOP: rerun only on the coordinator's line `rerun session`) | A window that was not on screen is not evidence either way; a failed gate is never rerun "to see" |
| D-R9-31 | Pixel identity and the idle behaviour of a real window are gates of the same session (V-G7, V-G6); on the hidden path they are covered by the goldens of the `test` stage and by `e2e-wake` | "Visually identical" and "idle CPU about 0" are requirements of the step; the session is the only place a paced window exists |
| D-R9-32 | The untouched paths are proven by an empty diff over the list `U` (145 paths), the session-server tests and `arch_rules` | As in steps 7 and 8 |
| D-R9-33 | Execution order: Part A, fast gates, commit A; Part B, fast gates, commit B; then the heavy block once | The owner's rule: all code first, heavy gates once |
| D-R9-34 | The `e2e-sound` rule is step 8's D-R8-27: two solo reruns, a pass on either is a pass with a fixed record line, a third failure is H-STOP | The owner's ruling, relayed with the request |
| D-R9-35 | Commits are local, each made by the coordinator after the independent review of its staged diff says PASS; no push; no attribution trailer of any kind | The owner's rule |
| D-R9-36 | H-STOP: a failed heavy gate stops the developer; the coordinator rules a fix (amend of B or commit C). For a failed V-G1 or V-G2 the ruling may instead be "step 9 fails its acceptance; migration row 10 runs" | Row 10 exists for exactly that case; whether it runs is not the developer's call |
| D-R9-37 | Both parts are patch files, with sha256 manifests, and the two scripts, kept in two identical places: `target/r9-base-keep/` and `~/.local/share/inkterm-refactor/r9-base-keep/` | The developer types no code; `target/` can be cleaned by accident |
| D-R9-38 | Section 17 is filled after the heavy block passed and committed alone as commit D | Records never ride on a code commit |
| D-R9-39 | The spike ran in throw-away `git archive` copies of BASE outside the repository with their own target directories; the repository saw only read-only commands | The owner's rule for specs with spikes |
| D-R9-40 | The live app (any process under `/Applications/Inkterm.app`), its config, state, socket, logs and temp directory are hands-off; a listing is compared before and after every part (19.1) | The owner uses it all day |
| D-R9-41 | The expected counts of 7.4 are the spike's (listings, `test-unit`, `test`) | They ran; nothing is guessed |
| D-R9-42 | The two known bugs (double click on a tab label zooms the window; Window > Rename Tab does nothing) are not fixed | Out of scope by the owner's ruling |
| D-R9-43 | No e2e hook, environment variable, feature or `cfg` is added | Gate G6; the release binary keeps its 8 `INKTERM_*` names |
| D-R9-44 | `ARCHITECTURE.md` and `docs/MAP.md` follow the code in commit B; other docs are a follow-up (O-8) | The two living docs are part of every step; the rest is batched |
| D-R9-45 | `win/latency.rs` and the key-latency harness are not edited; no latency number is taken in this step | The real present timestamp is slice 9e. By the rule, a key on an idle window is drawn at once as at BASE (R-3); that it measures the same is NOT VERIFIED (U-18, O-7) |
| D-R9-46 | No ci stage is added; no stage drives a paced window | Every stage runs hidden; a visible stage needs `CI_VISIBLE` and the owner's display (O-9) |
| D-R9-47 | STOP rule (19.3) | The owner's rule: the developer never decides |
| D-R9-48 | **(2026-12-08, coordinator; closes O-1)** Step 9 builds slice 9a; slices 9b to 9e are deferred follow-ups, each its own spec, as slices 3b to 8e were; migration row 9 is recorded as "slice 9a done; 9b-9e deferred". Their order is 9d, 9b, 9c, 9e | Coordinator ruling |
| D-R9-49 | **(2026-12-08, coordinator; closes O-2)** The pre-build visible session was run (10.5) and is the reference of the thresholds. V-G1 is re-ruled to `m(b) <= 0.25 x m(a)` on the median; V-G2 to V-G7 are unchanged. The one constant and its label in `r9-judge.py` follow the ruling (its P-3 hash is the new file's); the patches and the session script are unchanged. The residual of about 135 stalls per 1000 calls on side `b` is a follow-up for slice 9e; its unexplained parts (stalls above `now` in three rounds, round 1 of side `b`) are deferred, NOT VERIFIED, not investigated in this step | Coordinator ruling; 0.10 was set without data and the measured ratio is 0.136 |
| D-R9-50 | **(2026-12-08, coordinator; closes O-3)** The relative reading is the acceptance of row 9. `verdict PASS` at AC-11 (V-G1 to V-G7) means step 9 passes and migration row 10 does not run. V-N1 is recorded and never triggers row 10 | Coordinator ruling |
| D-R9-51 | **(2026-12-08, coordinator; closes O-4, O-5, O-6, O-7)** The built design stands: the window's display link with the hybrid rule (D-R9-7, D-R9-8). The variable-rate risk is accepted for 9a with V-G4 as the guard (D-R9-14 stands). A live resize is not paced; that is slice 9d (D-R9-11 stands). The timing of a key while output flows is accepted; `just latency-owner` is the owner's optional by-hand check, not a gate (D-R9-45 stands) | Coordinator ruling |
| D-R9-52 | **(2026-12-08, coordinator; closes O-8, O-9, O-10, O-11, O-12)** The docs of O-8 are a follow-up after commit B (D-R9-44 stands). No ci stage drives a paced window in 9a; a visible e2e stage is a follow-up with its own spec (D-R9-46 stands). The new bench lines and the log line are accepted. The bench stages never block (D-R9-23 stands); the coordinator reads the six stage lines before approving commit D. The owner keeps hands off during the session of AC-11; a spoiled V-G7 is ruled by the coordinator | Coordinator ruling |
| D-R9-53 | **(2026-12-08, coordinator)** The rulings made before the build are this spec's text at commit A and are not repeated in R9-REC-2 | As D-R8-53 in step 8 |

## 15. Unverified statements (collected)

The spike (D-R9-39) proved the build-time statements and everything a hidden window can show;
they are listed with their result so that nothing silently changes status. **What a window on
screen does was not observed in the spike** (the screen was locked); the pre-build session of
10.5 observed it once, with the spike's binaries, and the rows below say so.

| # | Statement | Status | Checked by |
|---|---|---|---|
| U-1 | At BASE the main thread waits in `get_current_texture` under a visible `cat` flood, and how long | **observed (once)**, pre-build session (10.5): on the spike's commit A binary 989 of 1000 calls waited 4.0 ms or longer (p50 8.03 to 8.06 ms, one refresh interval at about 120 Hz), 95.28% of the wall time. NOT VERIFIED for the committed binary | AC-11 (side `a`) |
| U-2 | Part B removes that wait (V-G1, V-G2) without costing throughput or frames (V-G3, V-G4) | **observed (once)**, pre-build session (10.5): stalls 989.2 to 135.0 per 1000, blocked share 95.28% to 19.95%, throughput 79.2 to 80.6 MB/s, 118.7 to 118.6 frames per second. The residual is not explained (D-R9-49). NOT VERIFIED for the committed binaries | AC-11 |
| U-3 | On a real display the link ticks, `FrameTick` reaches the loop, the waiting frame is drawn, and the link stops when nothing waits (V-G5, V-G6) | **observed (once)**, pre-build session (10.5): median `ticked` 542, `ticks - ticked` 5 to 25 with `waits` 1764 to 2027; idle: 6 ticks in 20 s. NOT VERIFIED for the committed binary. V-G5: the display link really paced the flood (second half). The first half is a sanity bound only: in a flood `waits` is far above any possible tick count, so it cannot fail there; that the link stops is proven by V-G6 | AC-11 |
| U-4 | A visible window draws the same pixels on both sides (V-G7) | **observed (once)** for a visible window, pre-build session (10.5): byte-identical. Hidden: **proven (spike)**, the screenshots of the two release binaries are byte-identical (same sha256, in two separate runs of the pair) | AC-11; the goldens of the `test` stage |
| U-5 | The tree compiles and lints clean after each part in the default, `e2e-hooks`, `soak` configurations; `inkterm-macos` alone; the release builds without a warning | **proven (spike)** on the trees at commit A and commit B: `cargo fmt --all -- --check`, `just clippy`, the `cargo check --all-targets` runs with no warning, release rc=0 with no warning | AC-1, AC-5, AC-6, AC-10 |
| U-6 | The unit tests pass at commit A and commit B | **proven (spike)**: the filters of AC-3 and AC-8 printed the stated lines; `just ci fast` gave `test-unit passed=1170` at A and `1177` at B, `ignored=4`. The spike ran tests with a short `TMPDIR` and its own `HOME` | AC-3, AC-8 |
| U-7 | The listing totals of 7.4 and the name differences of 7.1 and 7.2 | **proven (spike)** with `target/r2-list.sh` copied into the trees at commit A and commit B, diffed against the listings of the step 8 record | AC-2, AC-7 |
| U-8 | The structural numbers G1..G8, the `UN8` numbers and the `FT` fingerprint | **proven (spike)** at BASE, commit A and commit B; `GN9` also in the repository at BASE and in `zsh` | AC-0, AC-4, AC-9 |
| U-9 | The 23 non-bench stages of `ci full` on the tree at commit B give BASE's statuses and counts | **partly proven (spike)**, hidden, screen locked, `load1` 14 to 24: 21 stages `PASS` with BASE's counts, `test passed=1817 failed=0 ignored=50`, `e2e-sound PASS`, `e2e-hotkey SKIP`; `e2e-wake`: `window=idle wakes=0`. **`esc` did not run** in the copy (`tools/esctest2` is git-ignored and absent from a `git archive`); it tests `inkterm-term`, which no part touches | AC-12, AC-13 |
| U-10 | The six bench stages on the tree at commit B | **NOT VERIFIED**: not run in the spike (a locked screen; the load rule forbids it) | AC-12 (recorded, never a gate) |
| U-11 | A hidden window behaves as at BASE with Part B in the binary | **proven (spike)**: `bench-pace: off`; hidden 400 MB floods, 5 interleaved rounds: median 76.5 MB/s on side `a`, 80.0 on side `b`, `stalls 0` on both | AC-12 |
| U-12 | `git apply --check`, the manifests, the status blocks S-A and S-B and the staging numbers of 13.1 and 13.2, in the repository | **proven (spike)** on a clean copy (round trip of section 5: apply A, manifest, `rustfmt` check, apply B, manifest, `rustfmt` check; the result equals the spike's trees, `diff -r` empty); Part A's `git apply --check` also on the repository itself. The lines of S-A and S-B that name `.gitignore` and `docs/specs` files were not printed by a spike | the apply blocks; 13.1, 13.2 |
| U-13 | On a variable-rate display the link ticks at the display's top rate with the range of D-R9-14 | **observed (once)** at about 120 Hz, pre-build session (10.5): 118.7 and 118.6 frames per second, not halved. Other power states and other displays: **NOT VERIFIED**. If the link ticks slower than the display: frames drawn at once between ticks; the wait in `get_current_texture` partly returns (as at BASE). NOT VERIFIED; accepted, D-R9-51; V-G1/V-G2 on the owner's display; no hang (watchdog) | AC-11 (V-G4 would show a halved frame rate) |
| U-14 | The window's link follows the window to another display, and `interval()` then reads the new display's rate | **read** (AppKit documentation of `NSWindow.displayLink`); not observed | nothing in this step |
| U-15 | The watchdog draws the waiting frame when the link does not tick | **by reading** (5.5); not observed | review of commit B |
| U-16 | A live resize behaves as at BASE | **by reading** (`Pacer::resizing` turns pacing off); not observed | review of commit B; the owner, by hand (O-6) |
| U-17 | The log line reads `frame pacing now=N ticked=N waits=N ticks=N` | **observed (once)**, pre-build session (10.5): `frame pacing now=4 ticked=5 waits=5 ticks=6` | AC-11 (idle runs of side `b` print 3 lines) |
| U-18 | Key latency on an idle window is BASE's | **NOT VERIFIED**: no latency run (`just latency-owner` is the owner's) | O-7 |
| U-19 | The wgpu-hal and winit facts of 1.3 | **read** in the registry sources of the locked versions; not observed | AC-11 |
| U-20 | The lock check of AC-11 item 1 prints `0` on an unlocked screen | **observed (review, 2026-12-08)**: with `IOConsoleLocked` = No the command of AC-11 item 1 printed `0`; the spike saw `1` locked | AC-11 |
| U-21 | The `strings` counts of AC-5 and AC-10 | **proven (spike)** on the spike's release binaries | AC-5, AC-10 |
| U-22 | `just ci full` with no stage name writes 29 stage lines and no `subset=1` | **sourced**: the step 6 record (1.5) | AC-12 |
| U-23 | The session script in its visible form | **observed (once)**, pre-build session (10.5): the visible form printed the 17 lines of AC-11 item 3 (the last is `r9-session: done`). Its `hidden` form ran in the spike | AC-11 |
| U-24 | The judge's arithmetic | **proven (spike)** on hand-made result files: a stalling side `a` with a paced side `b` (`verdict PASS`, rc 0), the same with a link that never ticked (`FAIL V-G5`, `verdict FAIL`, rc 1), a side `a` without stalls (`NOTE V-N2`, no-stall form, `verdict PASS`), a missing file (`verdict STOP`, rc 3) | AC-11 |
| U-25 | A debug build with a paced on-screen window (objc2 encoding checks active) | **by review**: the runtime type encodings of the six selectors equal the declarations; not run | nothing in this step |

## 16. Risks

| Risk | Effect | Mitigation |
|---|---|---|
| BASE does not stall where 1.3 says (U-1) | Side `a` shows no stalls; pacing removes nothing and the step proves nothing about the row | The no-stall form of V-G1 and V-G2 (10.2) still checks that side `b` is no worse; the judge prints `NOTE V-N2` and both sides' numbers; they go into R9-REC-3; the coordinator rules. In the pre-build session side `a` did stall (10.5) |
| Pacing does not remove the stall (U-2) | V-G1 or V-G2 fails | H-STOP; the ruling is a fix or row 10 (D-R9-36) |
| The link ticks slower than the display (variable rate, power state) | Frames drawn at once between ticks; the wait in `get_current_texture` partly returns (as at BASE). NOT VERIFIED | accepted, D-R9-51; V-G1/V-G2 on the owner's display; no hang (watchdog) |
| The link keeps running on an idle window | Idle CPU above zero, battery | The rule stops it at the first empty tick; V-G6 (120 ticks against 1200). V-G5: the display link really paced the flood (second half). The first half is a sanity bound only: in a flood `waits` is far above any possible tick count, so it cannot fail there; that the link stops is proven by V-G6 |
| A frame waits for a tick that never comes | A frozen window | The watchdog (D-R9-12); a window without a drawable is never paced |
| The loop spins while a frame waits | 100% of one core for up to a refresh interval, repeated | D-R9-13 (the three deadlines stay silent); V-G3 would show the lost throughput |
| A tick arrives for a window that is gone | A panic or a draw on a dead window | The handler looks the window up by id and does nothing when it is absent; dropping the `Pacer` invalidates the link |
| A hidden path changed (ci, bench) | An e2e or bench regression | No `Pacer` exists for a hidden window; `bench-pace: off`; AC-12, AC-13 |
| V-G7 fails for a reason that is not pacing (the owner clicks during the screenshot run, a notification banner) | A false H-STOP | `--focus on`, `--no-flicker`, `--cursor-blink off`; the owner keeps hands off for five minutes (the line `go heavy block`); the coordinator rules |
| The session's windows take the owner's keystrokes | Text typed into a test window | They run `cat` or `sleep`, read nothing typed, and close by themselves; the owner keeps hands off (O-12) |
| The display sleeps or locks during the session | No drawable; meaningless numbers | `caffeinate -dimsu`; the lock check of AC-11; fewer than 100 frames is `verdict STOP`, not a result |
| A bench stage fails | The `ci full` header says `FAIL` | By ruling it does not block (D-R9-23); the six lines are in the final-block report |
| The patch files or scripts are lost or altered before the build | A part cannot be applied, or a different text is applied or judged | P-3 checks six sha256 values; manifests after each apply; second copy (D-R9-37) |
| Collision with the session-server work | WP-SS breaks | No file of those crates is edited; section 8, AC-14 |
| A concurrent cargo build by another agent | Lock waits, a half-built binary copied as a side | P-8; AC-11 item 1 checks that the two binaries exist and differ |
| A test disturbs the owner's running Inkterm | Lost work | Tests run only through `just ci` (isolated state), `cargo test` (no app) and the session (own `HOME` and `TMPDIR`, automation runs, no instance lock); live-app listing before and after every part; no signal by name (19.1) |
| The `e2e-sound` stage flakes on the real audio device | A false stop | The rerun rule of AC-12 (D-R9-34) |

## 17. Results

Filled in section 11 row 10, after row 9 passed, by the developer from the named files only, and
committed as commit D (13.4, D-R9-38). Every angle-bracket placeholder below is replaced, no
other text is typed; the fixed lines stay as written. The three headings below are unique in
this file.

### R9-REC-1 Commits and counts

BASE `5f7d371`; commit A `bc0156d`; commit B `3b386eb`; commit C `none`.

| Listing | BASE | Commit A | Commit B |
|---|---|---|---|
| default | 1851/50 | 1855/50 | 1862/50 |
| e2e | 718/56 | 722/56 | 726/56 |
| soak | 618/2 | 622/2 | 626/2 |

| `unsafe` tokens (files/tokens) | BASE | Commit A | Commit B |
|---|---|---|---|
| workspace (`crates`) | 33/293 | 33/293 | 34/304 |
| `crates/inkterm-app/src` | 20/204 | 20/204 | 20/204 |
| `crates/inkterm-macos` | 4/55 | 4/55 | 5/66 |

Heavy block header: `ci full FAIL run=20261208T110810Z-94288 sha=3b386eb dirty=1 t=1858s pass=26 fail=1 skip=2`; loadavg and cores
`{ 1.62 1.77 1.98 } 10`.

Bench stages (recorded, NOT VERIFIED, never a gate: D-R9-23); reference, step 6 run:
`bench PASS;bench-wanderer FAIL;bench-mark PASS;bench-sidebar PASS;bench-stroke-gpu SKIP;bench-session-prov PASS;`

```
stage bench PASS t=514s pass=48 fail=0 info=28 loadavg=3.12,3.27 cores=10 mem=126.0MB peak=256.0MB gpu=68.0MB runs=5 unsettled=0 latency-p50=18.35ms latency-p99=23.59ms latency-p999=24.10ms latency-n=
stage bench-wanderer FAIL t=165s passed=0 failed=1 ignored=0
stage bench-mark PASS t=54s passed=1 failed=0 ignored=0
stage bench-sidebar PASS t=698s passed=2 failed=0 ignored=0
stage bench-stroke-gpu SKIP t=5s reason=timestamps passed=3 failed=0 ignored=0 proxy=0.200
stage bench-session-prov PASS t=4s provisional=session-prov warn=0 discarded=0 loadavg=1.80,1.80
fail bench-wanderer exit code=101 target/ci/20261208T110810Z-94288/bench-wanderer.log:81
```

Migration row 9: slice 9a done; slices 9b, 9c, 9d, 9e deferred (D-R9-1).

(each listing cell is tests/ignored: tests = `wc -l target/r9-SIDE-artifacts/list-NAME.txt | awk '{print $1}'`,
ignored = `wc -l target/r9-SIDE-artifacts/ign-NAME.txt | awk '{print $1}'`, with SIDE `a`, `b`
for the columns Commit A, Commit B and NAME `default`, `e2e`, `soak` for the rows. Each
`unsafe` cell is files/tokens with the blank of the output replaced by a slash: workspace =
`awk '{s+=$1} END {print NR, s}' target/r9-unsafe-SIDE.txt`, app =
`grep ' crates/inkterm-app/src/' target/r9-unsafe-SIDE.txt | awk '{s+=$1} END {print NR, s}'`,
crate = `grep ' crates/inkterm-macos/' target/r9-unsafe-SIDE.txt | awk '{s+=$1} END {print NR, s}'`.
Commit A: `git rev-parse --short "$(cat target/r9-commit-a.txt)"`. Commit B:
`git log --format=%h --grep='^refactor: step 9 part B' -1`. Commit C:
`git log --format=%h --grep='^fix: step 9' -1`, or the word `none` when that prints nothing.
The bench block: `grep '^stage bench' target/r9-b-artifacts/ci-full-last.txt; grep '^fail bench' target/r9-b-artifacts/ci-full-last.txt`.
This paragraph stays as written.)

### R9-REC-2 Rulings of the run

(Rulings made during the run only; rulings made before the build are in section 14.)

R9-S: e2e-sound PASS in the heavy block (run 20261208T110810Z-94288).

R9-H1, 2026-12-08, coordinator: V-G7 FAIL because shot-a (unpaced reference, commit A) was captured before its first text draw; shot-b complete; V-G1..V-G6 PASS; no code change, no commit C, no rerun.

### R9-REC-3 The acceptance of migration row 9, as measured

One visible session (section 10): the release binary of commit A (side `a`) against the
release binary of commit B (side `b`), 400 MB `cat` flood, 5 interleaved rounds, medians. The
gates are relative; every absolute number below (ms, MB/s, frames per second, percent) was
taken on a loaded Mac and is NOT VERIFIED as such (the load rule, D-R0-26a).

```
side a load1 2.05 2.47 2.93 3.51 3.83 cores 10
side a median stalls 598 permille 988.4 blocked 95.43% p99 9.04 ms mbs 78.8 fps 119.0
side a worst max-acquire 24.01 ms max-frame-gap 92.5 ms
side b load1 2.43 2.75 2.86 3.47 3.93 cores 10
side b median stalls 68 permille 113.9 blocked 18.51% p99 8.44 ms mbs 80.1 fps 118.5
side b worst max-acquire 18.40 ms max-frame-gap 56.5 ms
side b pace median ticked 549; 101 467 1599 492 | 16 572 2120 577 | 42 554 1906 566 | 83 523 1514 540 | 44 549 1815 561
idle round 1: frames a 59 b 9; pace b 5 5 5 6
idle round 2: frames a 10 b 9; pace b 3 7 7 8
PASS V-G1 stalls per 1000 calls: b at most 0.25 x a
PASS V-G2 share of wall time in get_current_texture: b at most 0.25 x a + 0.5 points
PASS V-G3 throughput: b at least 0.90 x a
PASS V-G4 frames per second: b at least 0.80 x a
PASS V-G5 the link stopped when nothing waited, and paced the flood when side a stalls
PASS V-G6 an idle window: no more frames than a + 60, at most 120 ticks
FAIL V-G7 the two screenshots are byte-identical
NOTE V-N1 (absolute, never blocks): no acquire of side b reached 4.0 ms: no (worst 18.40 ms)
verdict FAIL
```

Acceptance of migration row 9 (V-G1 and V-G2): met under R9-H1: V-G1 PASS (stalls per 1000 calls 988.4 -> 113.9, bound 0.25 x a) and V-G2 PASS (blocked 95.43% -> 18.51%); the judge's `verdict FAIL` comes from V-G7 only, ruled not caused by Part B.

Migration row 10 (render-thread spike): does not run (D-R9-50): row 9's acceptance is met under R9-H1.

## 18. Rollback

Parts A and B are one commit each, and an H-STOP fix is commit C or an amend of B. **There is
no data, file-format or state migration**: no file the app writes or reads changes, no setting,
no hook; the shipped app (`/Applications/Inkterm.app`) is not built, replaced or signalled by
any step. Commit D changes this spec only.

- **Triggers:** an AC count that differs; a non-empty diff of section 8 item 1; a ci stage whose
  status or test counts differ from BASE's (with the `e2e-sound` rule of AC-12 and the bench
  rule of 10.4); an `arch_rules` failure; an `unsafe` count that differs; a failed gate of
  AC-11; any behaviour report from the owner (a window that stops drawing or draws late, a
  stutter in an animation or while scrolling, a frozen window after the display wakes, a
  resize that tears or lags more than before, higher idle CPU, a key that appears late on an
  idle window).
- **Before a commit:** the developer does not restore anything on his own; he reports the state
  and the coordinator decides.
- **After commit B:** `git revert --no-edit <commit B>` removes pacing (the module
  `display_link`, `win/pace.rs`, the event, the gate in `redraw`, the doc lines) and leaves
  the instrument; about 2 minutes plus one rebuild. After commit D: revert D, then C when it
  exists, then B. Commit A is reverted only if the instrument itself is unwanted
  (`git revert --no-edit <commit A>` after B's revert). A revert is a new commit: the developer
  only proposes the exact command; it runs after a fresh owner approval relayed by the
  coordinator.
- **Verify the rollback of B:** `GN9` (section 12) prints the lines of AC-4 (the 8 lines of
  AC-0 item 4 with `G1 1`, `G2 1 2`, `G3 4 0 1`);
  `test ! -e crates/inkterm-app/src/win/pace.rs && test ! -e crates/inkterm-macos/src/display_link.rs && echo ok`
  prints `ok`; `RT8 inkterm-app win::acquire::` prints its line of AC-3;
  `UN8 crates | awk '{s+=$1} END {print NR, s}'` prints `33 293`; `just ci fast` gives
  `test-unit ... passed=1170`.

## 19. Constraints for the implementer

### 19.1 The live app (D-R9-40)

- The live app is **any process whose executable path is under `/Applications/Inkterm.app`**.
  It, its config (`~/.config/inkterm/`, `inkterm.toml` among it), its state
  (`~/Library/Application Support/Inkterm/`, the session file among it), its socket, its logs
  and `$(getconf DARWIN_USER_TEMP_DIR)inkterm-<uid>/` are hands-off: not written, not signalled,
  not opened, not read beyond the listing below. No pid is assumed anywhere. **`session.json`
  of the owner is never opened, copied or listed.**
- Listing, taken when no test of ours runs (`<name>` is `before`, `after-1`, `after-2`,
  `after-3`, `after-4`, as section 11 says):
  ```bash
  { for p in $(pgrep -x inkterm); do printf '%s %s\n' "$p" "$(ps -o comm= -p "$p")"; done; ls -l "$(getconf DARWIN_USER_TEMP_DIR)inkterm-$(id -u)/" 2>/dev/null; } > target/r9-liveapp-<name>.txt
  cmp target/r9-liveapp-before.txt target/r9-liveapp-after-<n>.txt
  ```
  A difference: stop and report; nothing is "fixed". (If the owner restarts the app during the
  work the pid line differs: that is reported, and the coordinator rules a new `before`.)
- No `pkill`, `killall` or `kill` by name. `kill <pid>` only for a pid whose
  `ps -o comm= -p <pid>` path is under this repository's `target/`, and only on a coordinator
  ruling. **Never a pid whose path is under `/Applications`.**
- **The only `inkterm` binaries started by hand in step 9 are `target/r9-v/inkterm-a` and
  `target/r9-v/inkterm-b`, and only by `target/r9-base-keep/r9-session.sh` in AC-11**: every
  such run is an automation run (`--bench-cat` or `--exit-after`), which takes no instance
  lock and forwards to no running instance, with `HOME` and `TMPDIR` under `target/r9-v/`.
  Their windows are on screen by design; that is the measurement.
- Not run in step 9: `cargo run`, `just run`, `just bundle`, `just dist`, `just bench` and
  `just bench-cat` by hand (the bench stages run only inside the `just ci full` of AC-12),
  `just soak`, `just latency-owner`, `tests/tools/baseline.sh`, `tests/tools/bench.sh` and
  `tests/tools/throughput.sh` by hand, any `inkterm` binary by hand outside the session
  script (the release binary of AC-0 is built and read with `strings`, never started),
  `just ci full` in any form other than the two of AC-12 (bare, and `just ci full e2e-sound`
  for a prescribed rerun), and any `cargo test` with `--ignored` or `--include-ignored` (the
  ignored test `secure_input::tests::system_switch_round_trip` flips the real system switch).
- Other app starts happen only through `just ci ...` (isolated state and configuration). The
  new unit tests start no app, no window and no display link.

### 19.2 Repository rules

- Only the commits of section 13; no push, no stash, no `git worktree`, no `--no-verify`, no
  `CI_SKIP`, no `CI_VISIBLE`.
- No crate, no dependency, no feature: no `Cargo.toml` and no `Cargo.lock` changes; no tool
  install; no `cargo update`.
- Only the files of section 0 are written in the repository; scratch only under `target/`
  (names `r9-*`). `target/r9-base-keep/` is read only: the developer never writes or deletes a
  file in it, and never copies its scripts into the tree.
- No test is marked `#[ignore]`; no `std::env::temp_dir()` call is added (the patches add none).
- The only files created in the repository are the 1 new file of list A and the 2 of list B;
  no file is deleted.
- Nothing under `scripts/`, `tests/`, `.github/` or the `justfile` is edited.
- No commit message, file or hand-off carries an AI attribution of any kind.

### 19.3 STOP rule (D-R9-47)

The developer stops, changes nothing further and reports to the coordinator (what was run, the
exact output, the state of the tree) when:

- a precondition fails;
- a command prints something other than its expected output and the spec names no next action;
- a patch does not apply, a manifest line is not `OK`, or a sha256 of P-3 differs;
- the compiler reports any error or warning on the patched tree;
- `clippy` or `rustfmt` asks for any change (the patches are clean in the spike);
- an existing test or an `arch_rules` rule fails;
- the judge prints anything but `verdict PASS`;
- anything requires a choice between two ways of doing it.

A stop is never resolved by the developer's own judgement, by a re-run "to see" (the two
`e2e-sound` reruns of AC-12 are the only reruns he starts himself; a session rerun needs the
coordinator's line), by editing an expectation, a threshold, a script or a rule, or by editing
a file outside section 0. The coordinator's ruling is written into section 14 as a new D-R9 id
before the work continues.

## 20. Definition of done

- AC-0..AC-16 met; the outputs are in the hand-offs of Parts A and B and the final-block report
  of section 11 row 9; section 17 filled and committed as commit D (AC-15).
- A `--bench-cat` run prints `bench-acquire:` (and, from commit B, `bench-pace:`) after an
  unchanged `bench-cat:` line.
- A window on screen is paced by its display link by the rule of 5.1; a hidden run, the hotkey
  window, a window without a drawable and a live resize are not (R-6).
- **The acceptance of migration row 9 is measured and recorded** (R9-REC-3): `verdict PASS`
  of the visible session, that is V-G1 and V-G2 met and V-G3 to V-G7 unchanged, with the
  notes (V-N1, and V-N2 when printed) as printed.
- The pixels are BASE's: V-G7, and the goldens of the `test` stage.
- An idle window is not woken: `e2e-wake` `window=idle wakes=0`, and V-G6.
- `unsafe` accounting: workspace 304 (BASE 293), app 204 (BASE 204), `inkterm-macos` 66
  (BASE 55); `thread_local!` blocks 16 and 1, as at BASE.
- No `Cargo.toml` or `Cargo.lock` changed; the app's build enables the same features of the
  `objc2` family, `block2`, `libc` and `tracing` as at BASE (`FT`); the release build has no
  warning and the same 8 `INKTERM_*` names.
- The heavy block ran all 29 stages of `ci full` once on the final tree: the 23 non-bench
  stages with BASE's statuses and counts (`test` 1817; `e2e-sound` by the rule of AC-12); the
  six bench stages recorded, NOT VERIFIED (D-R9-23).
- Independent review of each commit's diff against this spec says PASS; the commits as in
  section 13 (A, B, D, and C only after an H-STOP ruling), each made by the coordinator after
  its review PASS, none with an attribution trailer.
- Every path of `U` byte-identical to BASE, the session-server crates and
  `docs/specs/session-server.md` among them.
- The live-app listing is identical before and after.
- **Not done by this slice, by decision:** slices 9b-9e of row 9 (D-R9-1); the two known bugs
  (D-R9-42); a visible ci stage (D-R9-46); a key-latency measurement (D-R9-45); the docs of
  O-8.

---

## 21. Items raised for the coordinator (all closed)

All twelve items are closed (D-R9-48..D-R9-52; D-R9-53 records where the pre-build rulings
live), so P-7 holds. The item and recommendation texts are draft 1's, kept as written; where a
ruling differs from or adds to a recommendation (O-2; the V-G1 figure quoted in O-3 is draft 1's, the rule is 0.25, D-R9-49), the ruling in section 14 is the rule. Items that touch what the owner sees are marked
**(user-visible)**.

| # | Item | Recommendation | Closed by |
|---|---|---|---|
| O-1 | **Row 9 stays open after this step.** 9a builds the instrument and pacing. Two items of the row already hold at BASE (1.1). Proposed order of the rest, each its own spec, each judged with 9a's instrument: 9d resize coalescing (the one place 9a leaves unpaced, O-6), 9b cached composite, 9c quality-of-service by visibility, 9e the measured drawable count and the real present timestamp (needs a way to the drawable that wgpu-hal hides, D-R0-25: its own design) | Accept slice 9a as step 9's scope and record the row as "slice 9a done; 9b-9e deferred", as rows 3 to 8 were. Rule the order when the next slice is requested, with R9-REC-3 in hand | D-R9-48 |
| O-2 | **The spike never saw a window on screen** (the screen was locked from start to end), so the size of BASE's stall and the effect of pacing are NOT VERIFIED, and the thresholds of 10.2 were set without data. Consequence: the first visible session is AC-11, after both commits. It can end three ways the spike could not rule out: side `a` shows no stall (the judge then prints `NOTE V-N2` and judges V-G1 and V-G2 in their no-stall form, 10.2: the session can pass, but the step then proves nothing about the row); side `b` still stalls (H-STOP: fix or row 10); a guard gate fails for a threshold that was guessed too tight | Before the build, when the owner is next at the unlocked Mac for five minutes, have one agent run the session once with the spike's two release binaries: the spike's scratch copy `/private/tmp/claude-501/r9d` is laid out for it (run `r9-session.sh` of the second keep copy on that directory, then `r9-judge.py` on its `target/r9-v`; `/private/tmp` does not survive a reboot). With those numbers the thresholds are confirmed or re-ruled before P-7. If that is not possible, accept that AC-11 is the first measurement | D-R9-49 (done: 10.5; V-G1 re-ruled) |
| O-3 | **What "no stall" means.** This spec reads the acceptance as relative (V-G1: nine of ten stalls gone; V-G2: the time parked in the call falls to a quarter), because the owner's load rule lets only relative A/B numbers gate. The literal reading - not one call of 4.0 ms or more - is printed as V-N1 and recorded, and does not block. The 4.0 ms threshold itself is a choice | Accept. If V-N1 prints `no` while V-G1 and V-G2 pass, the row's acceptance counts as met and the residue is named in R9-REC-3; row 10 is triggered only by a failed V-G1 or V-G2 | D-R9-50 |
| O-4 | **The pacing design.** Built: the window's `CADisplayLink`, running only while a frame waits, with the hybrid rule (draw at once after one interval, else wait for the tick). Alternatives not taken: (a) a plain timer deadline at "last frame + interval" in the event loop, with no link and no `unsafe` (simpler, 11 `unsafe` tokens fewer, but it drifts against the real vsync, so a frame can still arrive just before a drawable frees and wait); (b) an always-running link that draws every dirty window (simplest rule, but wakes the app at the display rate whenever a window is on screen: idle CPU is no longer zero); (c) lowering `desired_maximum_frame_latency` or switching the present mode (changes latency and tearing behaviour, and is the row's own "measured drawable count" item) | Keep the built design: it is the row's named item ("display-link pacing"), keeps idle at zero wakeups and keeps an idle key undelayed. Revisit (a) only if AC-11 shows the link misbehaving on the owner's display | D-R9-51 |
| O-5 | **(user-visible risk) Variable-rate displays.** The link is asked for the display's top rate with a floor of half of it (D-R9-14). On a ProMotion panel the system may still tick below the top rate in some power states; a flood or an animation would then draw at a lower rate than at BASE, where the rate was whatever `nextDrawable` allowed. NOT VERIFIED on any such display (U-13) | Accept for 9a; V-G4 (frames per second at least 80% of side `a`) is the guard on the owner's display. If it fails there, the fix is a ruling on the range (for example minimum = maximum = top rate) | D-R9-51 |
| O-6 | **A live resize is not paced** (D-R9-11): AppKit asks for those frames from inside its tracking loop and expects them immediately. A window that is resized while output floods can therefore still wait in `get_current_texture`, as at BASE | Accept; it is slice 9d (resize coalescing). The acceptance sentence names a `cat` flood, not a resize | D-R9-51 |
| O-7 | **(user-visible) Timing of a key while output flows.** On an idle window nothing changes (the frame is drawn at once). While frames are being paced, a key's frame waits for the next tick like any other, at most one refresh interval; at BASE the same key waited for the main thread to come back from `nextDrawable`, about as long. No latency number was taken (U-18), and the key-latency harness still reads its old timestamp (slice 9e) | Accept. Optional by-hand check for the owner after commit B, not a gate: `just latency-owner` before and after | D-R9-51 |
| O-8 | **Docs not updated:** `docs/STACK.md` (line 863 says frames are "paced through `request_redraw`"), `docs/PERF.md`, `docs/specs/target-architecture.md` (row 9's status), and the vault page | A docs follow-up after commit B, as in steps 7 and 8 | D-R9-52 |
| O-9 | **No automatic stage drives a paced window.** Every ci stage runs hidden, and a hidden window is not paced, so after this step the pacing path is covered by 7 unit tests and by one by-hand session. A regression in `Win::pace_wait` or `Win::frame_tick` would be seen only by the owner | Accept for 9a. Follow-up, its own small spec: a visible e2e stage (skipped without `CI_VISIBLE`, like `e2e-hotkey`) that runs a short flood and asserts on the `bench-pace:` counts | D-R9-52 |
| O-10 | **(user-visible, small) New output.** A `--bench-cat` run prints two more lines; a paced window writes one more `INFO` line to its log at the end of a session (R-7, R-8) | Accept: no reader of the bench output is disturbed (1.4), and the log line is the only way to read a real window's pacing without a hook | D-R9-52 |
| O-11 | **The bench stages never block in this step** (D-R9-23), including the `bench` stage itself. That follows the owner's load rule, but it means a real hidden-path regression that only a bench would show (none is expected: hidden windows are not paced, and the spike's hidden floods were equal on both sides) would pass the step | Accept as ruled by the owner. The coordinator reads the six stage lines of the final-block report next to the step 6 reference before approving commit D | D-R9-52 |
| O-12 | **(user-visible) The session takes the screen for about five minutes.** 16 test windows open and close in front of the owner's work, one at a time (10 floods of about 5 to 10 s, 4 idle windows of 20 s, 2 screenshot windows of 20 s). They are separate processes with their own state and never touch the installed app, but a key typed meanwhile can land in a test window, and a click can spoil the screenshot comparison (V-G7) | The owner keeps hands off for those minutes; the line `go heavy block` says so. A spoiled V-G7 is ruled by the coordinator (session rerun), not by the developer | D-R9-52 |
