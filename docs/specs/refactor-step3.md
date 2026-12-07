# Refactor step 3: the wakeup carries a `PaneId`, only the pane's window is processed and redrawn - implementation specification

Status: **draft 5 (2026-12-07), review rounds 1-3 and D-R3-82..84 applied.** Step 3 of the 13-step migration
(`docs/specs/target-architecture.md`, row 3). Scope approved by the owner (relayed verbatim by the
coordinator): step 3 only, "the wakeup carries a PaneId and only the changed window is redrawn";
extended by the owner on 2026-12-04 (answer "3 + klaviatura, atomic ayri (Recommended)") with
"a key marks only the focused pane", limited to the `KeyboardInput` / `Ime` handling in
`inkterm-app` (D-R3-41). Step 4 and later, and the future step 3b, are out of scope. Decisions
**D-R3-1..D-R3-85** (section 14). Section 21 lists the coordinator items, all closed.

**Owner rule (in force from 2026-12-03): the spec decides everything before the build** (names,
paths, contents, commands, expected numbers); the developer never chooses. A point this spec does
not close is a gap: **the developer stops and reports it** (section 19.3).

Claims marked **(verified)** were checked on 2026-12-04 in `~/Documents/inkterm`, branch
`session-server`, HEAD `d906e07` (`docs: step 2 part B, measurements`), by reading the files cited
(no build, no test and no app was run for this spec). **(sourced)** = taken from the step 2 record
(`docs/specs/refactor-step2.md` section 12, `target/r2-tree-artifacts/`), not re-measured.
**(unverified)** = not yet run; section 15 collects those. Line numbers are of that tree; **the
quoted anchor text is normative, the line number is a hint**. An anchor that is not found exactly
as often as stated is a gap (stop and report).

---

## 0. Parts, files and order

| Part | What | Files written |
|---|---|---|
| A | The wake probe (test hook, `e2e-hooks` only), its real-path test and its ci stage. **No behaviour change**: the sweep of BASE stays | `crates/inkterm-app/src/win/wake_e2e.rs` (new), `crates/inkterm-app/src/win/mod.rs` (2 lines), `crates/inkterm-app/src/app.rs`, `crates/inkterm-app/tests/it/wake_e2e.rs` (new), `crates/inkterm-app/tests/it/main.rs` (1 line), `crates/inkterm-app/tests/it/hook_guard.rs` (1 test), `justfile` (1 recipe), `scripts/ci/run.sh` (3 lines), `docs/specs/ci.md` (4 edits), `docs/MAP.md` (2 lines, 4.7), `docs/specs/refactor-step3.md` (this spec) |
| B | The behaviour: `UserEvent::Wakeup(PaneId)`, one waker function, per-pane event processing, a key or IME event marks only the focused pane (5.6) with its key probe and real-path test T-KEY (5.7, D-R3-66), the tightened test, the living docs | `crates/inkterm-app/src/app.rs`, `crates/inkterm-app/src/win/events.rs`, `crates/inkterm-app/src/win/panes.rs`, `crates/inkterm-app/src/win/mod.rs`, `crates/inkterm-app/src/win/key_e2e.rs` (new), `crates/inkterm-app/tests/it/wake_e2e.rs`, `crates/inkterm-app/tests/it/hook_guard.rs` (1 test), `ARCHITECTURE.md`, `docs/STACK.md`, `docs/MAP.md` (2 replacements, 1 line, 5.5), `docs/specs/ci.md` (1 replacement, 5.5), `justfile` (1 replacement, 5.5; D-R3-77); plus `docs/specs/refactor-step3.md` only when a D-R3 ruling was recorded after commit A (D-R3-53) |
| C | Measurements and their record | `docs/PERF.md` (append "Refactor step 3"), `docs/specs/refactor-step3.md` (section 17) |

Order (D-R3-30, amended by D-R3-83): preconditions, AC-0 capture; Part A, its fast gates,
review, commit A; Part B on the tree at commit A, R-KEY and its fast gates, review, commit B;
then every heavy gate once on the final tree (step 9); Part C, review, commit D. Three commits
(A, B, D); four when a heavy-gate fix lands as commit C (H-STOP, section 11).

**Not touched by any part (D-R3-2, D-R3-20):** every file of `crates/inkterm-term`,
`crates/inkterm-mux`, `crates/inkterm-mux-proto`, `crates/inkterm-render`,
`crates/inkterm-workspace`, `crates/inkterm-config`, `crates/inkterm-input`,
`crates/inkterm-audio`; `docs/specs/session-server.md`; the workspace `Cargo.toml`, `Cargo.lock`,
every crate manifest, `.gitignore`, `.github/`, `.config/nextest.toml`, `tests/tools/*`,
`scripts/ci/*` except the three lines of `scripts/ci/run.sh` in 4.6; every file of
`crates/inkterm-app/src/` not named above. Section 8 item 1 checks every one of these paths
mechanically (D-R3-49); the files of `crates/inkterm-app/src/` are checked by the exact file
lists of AC-6 and AC-9.

---

## 1. Facts this spec builds on

### 1.1 The wakeup and redraw path today (verified)

1. **The callback is built in the app, not in `inkterm-term`.** `Terminal::spawn`
   (`crates/inkterm-term/src/terminal.rs:113-120`) takes `wakeup: impl Fn() + Send + Sync +
   'static`, an opaque closure. The app builds it at exactly two places, both with the pane's id
   in scope:
   - `crates/inkterm-app/src/win/mod.rs:1007-1010` (the first pane of a new window; the id is
     `first`, used as `pane_id: first.0` at `:1015`):
     ```rust
                 let wakeup_proxy = proxy.clone();
                 let wakeup = move || {
                     let _ = wakeup_proxy.send_event(UserEvent::Wakeup);
                 };
     ```
   - `crates/inkterm-app/src/win/panes.rs:201-204` (`Win::spawn_slot(&self, id: PaneId, ..)`,
     every later pane: new tab, split, session restore):
     ```rust
             let proxy = self.proxy.clone();
             let wakeup = move || {
                 let _ = proxy.send_event(UserEvent::Wakeup);
             };
     ```
   No other production code passes a wakeup closure (D-R3-60): the other `Terminal::spawn` calls
   of `crates/inkterm-app/src` are in test modules (`keys.rs:626`, `lamp_pty.rs:49`,
   `image_e2e.rs:113`, `shell_inject_pty.rs:133`, `mark_pty.rs:60`, `sidebar_pty.rs:61`,
   `fall.rs:894`, `win/frame.rs:947`) and pass `|| {}`; the production `Terminal::headless`
   calls (`win/panes.rs:70` the tombstone pane, `export.rs:164`, `act/shell.rs:259`, `:282`)
   take no wakeup.
2. **The event.** `crates/inkterm-app/src/app.rs:47-48`:
   ```rust
       /// A pane has a new snapshot or events.
       Wakeup,
   ```
   `UserEvent` derives `Debug, Clone, PartialEq` (`:45`). `PaneId`
   (`crates/inkterm-app/src/layout/tree.rs:11-13`) derives `Debug, Clone, Copy, PartialEq, Eq,
   Hash, PartialOrd, Ord` and is already imported by `app.rs:25`.
3. **The handler** (`app.rs:1982-1986`, inside `fn user_event`):
   ```rust
               UserEvent::Wakeup => {
                   self.burst.wakeup(Instant::now());
                   self.pane_events(el);
                   self.session_tick();
               }
   ```
4. **The sweep** (`app.rs:1861-1894`, `fn pane_events`): for **every** window it calls
   `Win::process_events` and then `Win::on_pane_wakeup`. `Win::process_events`
   (`win/events.rs:51-72`) walks **every** pane of the window: `Win::pane_events` (`:79`) sets
   `self.pane.snapshot_due = true` (`:80`) and drains `term.take_events()` (`:82`).
   `Win::on_pane_wakeup` (`win/sidebar_glue.rs:418-423`) calls `window.request_redraw()`, or
   `occluded_output()` for an occluded window that is not rendered.
   So one wakeup of one pane costs `windows x panes` `take_events` calls, marks every pane of
   the process for a snapshot and asks every window for a redraw.
   `pane_events`, `process_events` and `on_pane_wakeup` each have exactly one caller (grep).
5. **The redraw.** `WindowEvent::RedrawRequested` (`app.rs:2071-2075`) calls `Win::redraw`
   (`win/frame.rs:568`): every visible pane runs `update_content`, which copies the snapshot only
   when `snapshot_due` (`win/frame.rs:135`); `note_background_output` (`:524-560`) snapshots the
   hidden panes that are `snapshot_due`. Every non-redraw `WindowEvent` sets `snapshot_due` on
   every pane of **its own** window (`app.rs:2055-2060`); step 3 narrows that for
   `KeyboardInput` and `Ime` events to the focused pane (1.7, 5.6, D-R3-42) and keeps it for
   every other event.
6. **Pane ids are process wide.** `layout::model::alloc_id` (`layout/model.rs:25-31`, one
   `AtomicU64`); session restore allocates through it (`session_glue.rs:185`). A pane id names at
   most one pane of at most one window.
7. **A pane is always inside a window of `App::wins` when an event is handled.** Tab moves
   between windows (`app.rs:442-475`, `:519-558`, `open_adopted` `:567-606`) take the source
   window out of the map and put it back inside one handler call; a moved pane gets
   `snapshot_due = true` (`win/panes.rs:629`, `win/mod.rs:1001`). `Win::has_pane`
   (`win/panes.rs:110-112`) says whether a window holds a pane (loaded or parked).

### 1.2 The pane side in `inkterm-term` (verified; read only, never edited)

- `Shared::wake` (`crates/inkterm-term/src/pane.rs:189-193`) runs the callback once and sets
  `wake_pending`; it runs again only after `ack_wakeup` (`:195-197`), which `Terminal::take_events`
  (`terminal.rs:605-608`) and `Terminal::snapshot_into` (`:556-557`) call. The coalescing is
  **per pane**: each pane has its own flag and its own callback.
- Every event a pane queues is followed by `wake()` of the same pane: `post_event`
  (`pane.rs:263-266`), the PTY loop (`:367-373`, `:437-439`), `run_source` (`:456-461`), mirror
  `feed` (`terminal.rs:314-318`). One exception: `snapshot_into` calls `self.shared.tick(..)`
  and drops its result (`terminal.rs:558`); events an image decode finished there are queued
  without a wake and are taken at the pane's next wakeup (D-R3-12; its fix belongs to the future
  step 3b, D-R3-41).
- Main-thread calls that change what a pane shows wake that pane themselves: `resize`
  (`terminal.rs:550`), `scroll`, `jump_to_prompt`, `clear_history`, `set_search_query`,
  `search_next`, `search_next_range` (`:632-708`), `end_replay` (`:393`).

### 1.3 Session-server code and the wakeup path: every interaction point (verified)

| # | Place | What it is | Touched by step 3 |
|---|---|---|---|
| S-1 | `crates/inkterm-term/src/pane.rs:151-156` `trait OutputTap`, `:170` `Shared.tap`, `:232-234` the `tap.bytes(slice)` call under the engine lock | the mux tap; independent of `wake` | no |
| S-2 | `crates/inkterm-term/src/terminal.rs:127-135` `Terminal::spawn_tapped(size, config, options, wakeup, tap)` | same `wakeup: impl Fn()` parameter as `spawn` | no |
| S-3 | `terminal.rs:249-270` `Terminal::mirror(size, config, writer, wakeup)`, `:204-211` `mirror_with_source` | mirror panes; `feed` wakes at `:317`, `end_replay` at `:393` | no |
| S-4 | `crates/inkterm-mux/src/server.rs:69` `pub wakeup: Box<dyn Fn() + Send + Sync>` (spawn request), `:307`, `:814`, `:1176` | the server builds its own closure and passes it to `spawn_tapped` | no |
| S-5 | `crates/inkterm-mux/tests/it/inproc.rs:357`, `tests/it/common/mod.rs:482`; `crates/inkterm-term/src/tests/mirror.rs`, `mirror_race.rs`, `pty.rs:398`; `crates/inkterm-term/benches/session_provisional.rs:85,111` | tests and bench of WP-SS1..3 | no |
| S-6 | `crates/inkterm-app` | does not depend on `inkterm-mux` or `inkterm-mux-proto` (`crates/inkterm-app/Cargo.toml:37-45`; `arch_rules` keeps it so) | no new edge |

The signature every one of these relies on is `wakeup: impl Fn() + Send + Sync + 'static` (or
its boxed form). Step 3 keeps it byte-identical because the pane id travels **inside the closure
the app builds** (D-R3-1). The compatibility plan is section 8.

### 1.4 Counts at BASE (sourced: step 2 section 12.1, `target/r2-tree-artifacts/`)

BASE is HEAD `d906e07`. Step 2 Part B changed no test, so the commit A numbers of step 2 hold:

| Selection | Tests listed | Ignored |
|---|---|---|
| default (`--workspace`) | 1811 | 50 |
| e2e (`-p inkterm-app --features e2e-hooks`) | 768 | 55 |
| soak (`-p inkterm-app --features soak --lib`) | 672 | 3 |

Stage lines: `stage test-unit PASS ... passed=1128 failed=0 ignored=4 runner=nextest`,
`stage test PASS ... passed=1766 failed=0 ignored=50`, `stage wanderer-hook-guard PASS ...
passed=12 failed=0 ignored=0`, `stage e2e-reopen PASS ... passed=1 failed=0 ignored=0`.
`arch_rules::` has 21 tests. AC-0 re-captures all of them; a difference is a gap.

### 1.5 Measurement tools and the lessons of step 2 (verified by reading; D-R2-88..D-R2-92)

- `just ci full bench` (`tests/tools/bench.sh` through `scripts/ci/run.sh`) took **489-502 s per
  run** in step 2 (`target/r2-rt3/progress.txt`, `target/r2-tree-artifacts/ci-full-last.txt`).
  Its stage line carries `mem=`, `latency-p50=`, `latency-p99=`, `latency-p999=`. It measures one
  window with one pane.
- `tests/tools/baseline.sh` (rows I1..I4, M1..M3) **hung in M2** in the BASE copy of step 2
  (D-R2-88) and needs 5 hours or more per side. Step 3 does not run it (D-R3-26).
- With the display asleep or the screen locked every bench run timed out at 1800 s on both sides
  (D-R2-89). Step 3 runs no measurement overnight (D-R3-27).
- A bench stage that is `FAIL` on the noisy row `throughput:_max_frame_gap_(worst_of_3)` still
  prints valid `mem=` and `latency-*` keys; step 2 lost all BASE rounds by requiring `PASS`
  (D-R2-90). Step 3 judges the keys, not the stage status (D-R3-28).
- A generator script whose `echo` lines contained the record headings made a later hand edit hit
  the script instead of the record (D-R2-92). Step 3 has no generator; the record headings are
  the unique tokens `R3-REC-1..3`, each present exactly once in this file (D-R3-29).

### 1.6 The load rule, quoted (D-R0-26a, `docs/specs/refactor-step0.md` 2.1)

> (1) No wait for load1. Every run starts immediately. load1 (field 2 of `sysctl -n vm.loadavg`) and the core count are still recorded for every run/round. (2) The guard stays: no other cargo/rustc of ours (pgrep check) runs during a measurement. If one runs, wait in 30 s samples, at most 20, and on exhaustion behave exactly as the old wait-exhausted rule. (3) A/B comparisons keep interleaved rounds and are judged on medians, as already specified. (4) An absolute-number gate (a comparison against fixed numbers or old baselines, not same-session A/B) does not block. It is reported with its loads and marked NOT VERIFIED. (5) Runs already made under D-R0-26 stay valid.

How this spec applies it: the driver of 10.2 never waits for load, records load1 and the cores
before every run, waits only while a `cargo` / `rustc` runs (20 samples, 30 s apart). Every
runtime comparison is commit A against commit B in one session, interleaved, on medians. Nothing
is compared with a fixed number or an old baseline as a gate. The five bench stages of `ci full`
(`bench`, `bench-wanderer`, `bench-mark`, `bench-sidebar`, `bench-stroke-gpu`) are such
absolute-number gates: AC-0 and AC-10 record them and do not stop on them (D-R3-50).

### 1.7 Key and input-method events today (verified)

1. `App::window_event` (`app.rs:2051`) marks, before it dispatches any event but
   `RedrawRequested`, every pane of the event's window `snapshot_due` (`app.rs:2055-2060`):
   ```rust
           if !matches!(event, WindowEvent::RedrawRequested) {
               // Input, focus, resize and scroll may change what the snapshot shows.
               for p in r.all_panes_mut() {
                   p.snapshot_due = true;
               }
           }
   ```
   The anchor lines occur once each in `app.rs`.
2. The key arm (`app.rs:2116-2127`) calls `Win::key` (`win/input.rs:274`); the four `Ime` arms
   (`app.rs:2129-2136`) call `ime_preedit_sel`, `ime_enabled`, `ime_commit`
   (`win/ime.rs:240`, `:277`, `:256`). All of them act on `Win::pane`, the **loaded** pane:
   outside `Win::with_pane` the loaded pane is the focused one (`win/panes.rs:4-7`, module
   header), and `window_event` runs outside `with_pane`.
3. The key paths that change what **another** pane shows mark that pane themselves, after the
   blanket mark of item 1 ran:
   - focus moves (`settle_focus`): the previous and the new pane, `win/panes.rs:270-285`;
   - tab and workspace switches: every pane of the shown tab, `win/panes.rs:846-852`,
     `:1143-1149`;
   - relayout (split, close, zoom, equalize, font zoom through `scale_changed`): every pane
     whose geometry changed or that is shown again, `win/panes.rs:420-436`;
   - a colour-policy change (config reload): every pane, `win/config.rs:120-127`.
   A look change (`Cmd+L`, `Cmd+Shift+L`, `Cmd+Shift+P`, lamp steps: `Win::apply_look`,
   `win/mod.rs:1179-1210`) changes renderer and skin state and the answer palette
   (`set_palette`, which stores the palette for OSC replies only: `inkterm-term`
   `engine.rs:521-523`), not the snapshot; BASE's mark of the other panes reconverted no row
   either (rows are converted only when damaged or `reconvert`, `win/frame.rs:135-151`).
4. `winit::event::KeyEvent` cannot be built outside winit: its field `platform_specific` is
   `pub(crate)` (`winit-0.30.13/src/event.rs:655`). `WindowEvent::Ime(..)`,
   `WindowEvent::Focused(..)`, `WindowEvent::Resized(..)`, `WindowEvent::RedrawRequested` and
   `WindowEvent::ModifiersChanged(Modifiers::default())` can be (`Modifiers` derives `Default`,
   `event.rs:659-660`). A real key reaches `window_event` in the `bench` stage: the hidden
   key-latency driver posts `keyDown:` to the window's view (`win/latency_e2e.rs:173-190`) and
   the stage line carries `latency-n=` and `latency-lost=` (`scripts/ci/run.sh:702-711`).

---

## 2. Goal

- `UserEvent::Wakeup` carries the `PaneId` of the pane that woke.
- On a wakeup the main thread looks up the one window that holds the pane, takes the events of
  **that pane only**, marks **that pane only** `snapshot_due`, and asks **that window only** for
  a redraw (or runs its occluded feed).
- A window none of whose panes woke gets no `take_events` call, no `snapshot_due` flag and no
  redraw request from a wakeup.
- A `KeyboardInput` or `Ime` event marks only the focused pane of its window `snapshot_due`;
  every other window event keeps marking every pane of its window (D-R3-42).
- Measured directly: the number of wake-driven redraw requests per window in a fixed two-window
  scenario, commit A (sweep) against commit B (targeted), through the real event loop (section 10).

## 3. Scope and non-goals

In scope: the event variant, the two closures, the handler, `Win::process_pane_events`, the
key / IME marking of `App::window_event` (5.6) with its key probe and test T-KEY (5.7), the wake
probe and its test, one ci stage, the living-doc passages, the measurements.

Non-goals:

- **No edit in `inkterm-term`, `inkterm-mux`, `inkterm-mux-proto`** (D-R3-1, D-R3-2, D-R3-41).
  The owner expected step 3 to change `pane.rs` and `terminal.rs` of `inkterm-term`; 1.1 item 1
  shows it does not have to. The owner ruled on the architecture row (D-R3-41):
  - "a key marks only the focused pane": **in step 3**, limited to the `KeyboardInput` / `Ime`
    handling in `inkterm-app` (5.6, D-R3-42). Focus, resize, scroll, pointer and every other
    window event keep marking every pane of their window.
  - "hidden panes use a flag" (no snapshot of a hidden pane; activity from a per-pane atomic):
    **not in step 3**; it moves to a future step 3b with its own spec (D-R3-41). A hidden pane
    that wakes still gets its snapshot in `note_background_output`, as today, but only its own
    window is redrawn.
  - The fix of "events queued without a wake" (D-R3-12): **not in step 3**; future step 3b
    (D-R3-41).
- No pane-to-window index, no `HashMap<PaneId, WindowId>` (D-R3-6): steps 5 and 6 own the pane
  model. The lookup is a scan of `App::wins` with `Win::has_pane`.
- No change to `Burst`, `BURST_WAKEUPS`, `session_tick`, `reap_closed`, `Win::pane_events` (the
  per-pane body), `Win::on_pane_wakeup`, `wake_step`, `occluded_output`,
  `note_background_output`, `update_content`, `MapReady`.
- No change to what a default build contains beyond the behaviour: both probes exist only with
  `e2e-hooks`.
- No new crate, dependency or feature; `Cargo.lock` byte-identical; no `pub` item added.
- No change to historical records (`SPEC.md`, `docs/DEVIATIONS.md`, finished specs,
  `docs/specs/refactor-step0.md`, `-step1.md`, `-step2.md`, earlier sections of `docs/PERF.md`).
  `docs/MAP.md` gets exactly the lines of 4.7 (Part A) and 5.5 (Part B) (D-R3-52); its line for
  `app.rs` stays true and is not edited.
- Steps 4 and later.

---

## 4. Part A: the wake probe (no behaviour change)

Part A adds the instrument first, on the old sweep, so that the same instrument measures commit A
(before) and commit B (after) (D-R3-21). Everything of Part A in `src/` is behind
`#[cfg(feature = "e2e-hooks")]`; a default build is unchanged (AC-6).

### 4.1 `crates/inkterm-app/src/win/wake_e2e.rs` (new, exact text)

```rust
//! Wake probe (refactor step 3, `docs/specs/refactor-step3.md` 4.1; `e2e-hooks` only).
//!
//! With `INKTERM_WAKE_E2E=two-windows` in a `--bench-hidden` run the app opens a second window,
//! lets both settle, types a loop of 100 `echo` lines into the first window's shell and counts
//! for [`SPAN`], per window, the pane wakeups the window was served (`Win::on_pane_wakeup`
//! calls) and its `RedrawRequested` events. It then prints one `wake e2e:` line per window and a
//! summary line to stderr and ends the run. The app drives the steps (`App::wake_poll`); this
//! module keeps the schedule, the counters and the report.

use std::collections::HashMap;
use std::time::{Duration, Instant};
use winit::window::WindowId;

/// Environment variable: the scenario name (only `two-windows`).
pub(crate) const ENV: &str = "INKTERM_WAKE_E2E";

/// The second window is asked for this long after the probe is created.
const WARM: Duration = Duration::from_millis(1500);
/// Both windows exist for this long before the counters start.
const SETTLE: Duration = Duration::from_millis(3000);
/// The counted span.
const SPAN: Duration = Duration::from_millis(5000);

/// Typed into the busy window's shell at the start of the span: 100 lines, 10 ms apart.
pub(crate) const INPUT: &[u8] =
    b"i=0; while [ $i -lt 100 ]; do echo wake-$i; sleep 0.01; i=$((i+1)); done\r";

/// One step the app performs for the probe.
pub(crate) enum Act {
    /// Ask for the second window.
    OpenWindow,
    /// The span starts: the counters are zeroed and [`INPUT`] is typed.
    Start,
    /// The span ended: print the report and leave.
    Report,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Warm,
    Opening,
    Settling,
    Measuring,
    Done,
}

#[derive(Default, Clone, Copy)]
struct Counts {
    wakes: u64,
    redraws: u64,
    frames_at_start: u64,
}

pub(crate) struct Probe {
    phase: Phase,
    /// When the current phase began.
    since: Instant,
    /// The window that gets [`INPUT`]: the only window when the second one was asked for.
    busy: Option<WindowId>,
    counts: HashMap<WindowId, Counts>,
    /// `UserEvent::Wakeup` events handled in the span.
    events: u64,
}

impl Probe {
    /// The probe of `INKTERM_WAKE_E2E`, when it is set. An unknown scenario is an error of the
    /// run (exit 2).
    pub(crate) fn from_env(now: Instant) -> Option<Self> {
        let scenario = std::env::var(ENV).ok()?;
        if scenario != "two-windows" {
            eprintln!("wake e2e: error=unknown-scenario");
            std::process::exit(2);
        }
        Some(Self {
            phase: Phase::Warm,
            since: now,
            busy: None,
            counts: HashMap::new(),
            events: 0,
        })
    }

    /// The step due at `now`; `windows` is the number of open windows.
    pub(crate) fn poll(&mut self, now: Instant, windows: usize) -> Option<Act> {
        let waited = now.duration_since(self.since);
        match self.phase {
            Phase::Warm if waited >= WARM => {
                self.phase = Phase::Opening;
                Some(Act::OpenWindow)
            }
            Phase::Opening if windows == 2 => {
                self.phase = Phase::Settling;
                self.since = now;
                None
            }
            Phase::Settling if waited >= SETTLE => {
                self.phase = Phase::Measuring;
                self.since = now;
                Some(Act::Start)
            }
            Phase::Measuring if waited >= SPAN => {
                self.phase = Phase::Done;
                Some(Act::Report)
            }
            _ => None,
        }
    }

    /// When the event loop must wake for the probe.
    pub(crate) fn next_due(&self) -> Option<Instant> {
        match self.phase {
            Phase::Warm => Some(self.since + WARM),
            Phase::Settling => Some(self.since + SETTLE),
            Phase::Measuring => Some(self.since + SPAN),
            Phase::Opening | Phase::Done => None,
        }
    }

    /// The window that will get the input (called with [`Act::OpenWindow`]).
    pub(crate) fn set_busy(&mut self, id: Option<WindowId>) {
        self.busy = id;
    }

    /// The window that gets the input.
    pub(crate) fn busy(&self) -> Option<WindowId> {
        self.busy
    }

    /// Zeroes the counters; `frames` is every window with its frame count now.
    pub(crate) fn start(&mut self, frames: impl IntoIterator<Item = (WindowId, u64)>) {
        self.events = 0;
        self.counts = frames
            .into_iter()
            .map(|(id, frames_at_start)| {
                (
                    id,
                    Counts {
                        frames_at_start,
                        ..Counts::default()
                    },
                )
            })
            .collect();
    }

    /// A `UserEvent::Wakeup` was handled.
    pub(crate) fn note_event(&mut self) {
        if self.phase == Phase::Measuring {
            self.events += 1;
        }
    }

    /// `Win::on_pane_wakeup` ran on window `id`.
    pub(crate) fn note_wake(&mut self, id: WindowId) {
        if self.phase == Phase::Measuring {
            self.counts.entry(id).or_default().wakes += 1;
        }
    }

    /// Window `id` got a `RedrawRequested`.
    pub(crate) fn note_redraw(&mut self, id: WindowId) {
        if self.phase == Phase::Measuring {
            self.counts.entry(id).or_default().redraws += 1;
        }
    }

    /// The report line of window `id`, whose frame count is `frames` now.
    pub(crate) fn line(&self, id: WindowId, frames: u64) -> String {
        let c = self.counts.get(&id).copied().unwrap_or_default();
        let role = if self.busy == Some(id) { "busy" } else { "idle" };
        format!(
            "wake e2e: window={role} wakes={} redraws={} frames={}",
            c.wakes,
            c.redraws,
            frames.saturating_sub(c.frames_at_start)
        )
    }

    /// The last report line.
    pub(crate) fn summary(&self, windows: usize) -> String {
        format!("wake e2e: done events={} windows={windows}", self.events)
    }
}
```

The metric (D-R3-22): `wakes` of a window = the number of times a pane wakeup made the main
thread serve that window (`Win::on_pane_wakeup`: a redraw request, or the occluded feed) in the
5 s span. `redraws` = its `RedrawRequested` events, `frames` = frames it rendered (`Win.frames`,
`win/frame.rs:759`), both from any source. In a `--bench-hidden` run `--bench-hidden` implies
`--render-occluded` (`cli.rs:905`), so every `on_pane_wakeup` is a `request_redraw`.

### 4.2 `crates/inkterm-app/src/win/mod.rs` (2 lines)

The module list is alphabetical. Directly before the line `mod wanderer;` (`:37`, occurs once)
insert:

```rust
#[cfg(feature = "e2e-hooks")]
pub(crate) mod wake_e2e;
```

### 4.3 `crates/inkterm-app/src/app.rs` (Part A edits A1..A8)

Each anchor occurs exactly once in `app.rs` unless stated (P-4 checks the counts).

- **A1** (struct `App`). After the line
  `    perf_burst: Option<crate::settings::burst::Burst>,` insert:
  ```rust
      /// The wake probe (`INKTERM_WAKE_E2E`, `e2e-hooks` only; `win/wake_e2e.rs`).
      #[cfg(feature = "e2e-hooks")]
      wake_probe: Option<crate::win::wake_e2e::Probe>,
  ```
- **A2** (`App::new`). After the line
  `            perf_burst: crate::settings::burst::Burst::from_env(Instant::now()),` insert:
  ```rust
              #[cfg(feature = "e2e-hooks")]
              wake_probe: crate::win::wake_e2e::Probe::from_env(Instant::now()),
  ```
  (The doubled `#[cfg(feature = "e2e-hooks")]` above `perf_burst:` at `:326-327` is BASE text and
  stays.)
- **A3** (`fn next_deadline`). After the line `        let burst = None;` insert:
  ```rust
          #[cfg(feature = "e2e-hooks")]
          let wake = self.wake_probe.as_ref().and_then(crate::win::wake_e2e::Probe::next_due);
          #[cfg(not(feature = "e2e-hooks"))]
          let wake = None;
  ```
  and replace the line `            title, scroll, preview, burst, sidebar,` with
  `            title, scroll, preview, burst, sidebar, wake,`.
- **A4** (`fn about_to_wait`). After the two lines
  `        #[cfg(feature = "e2e-hooks")]` / `        self.burst_poll(el);` insert:
  ```rust
          #[cfg(feature = "e2e-hooks")]
          self.wake_poll(el);
  ```
- **A5** (`fn user_event`). In the arm of 1.1 item 3, after the line
  `                self.burst.wakeup(Instant::now());` (occurs once) insert:
  ```rust
                  #[cfg(feature = "e2e-hooks")]
                  if let Some(p) = self.wake_probe.as_mut() {
                      p.note_event();
                  }
  ```
- **A6** (`fn pane_events`). After the line `            r.on_pane_wakeup();` insert:
  ```rust
              #[cfg(feature = "e2e-hooks")]
              if let Some(p) = self.wake_probe.as_mut() {
                  p.note_wake(id);
              }
  ```
- **A7** (`fn window_event`). Between the lines `            WindowEvent::RedrawRequested => {`
  and `                r.redraw();` (the pair occurs once) insert:
  ```rust
                  #[cfg(feature = "e2e-hooks")]
                  if let Some(p) = self.wake_probe.as_mut() {
                      p.note_redraw(id);
                  }
  ```
- **A8** (new method of `impl App`). Directly before the line
  ``    /// Shows `text` as the config banner of every open window.`` insert:
  ```rust
      /// The wake probe's step due now (`INKTERM_WAKE_E2E`): opens the second window, starts the
      /// counters and types the input, or prints the report and leaves. Only with `e2e-hooks`.
      #[cfg(feature = "e2e-hooks")]
      fn wake_poll(&mut self, el: &ActiveEventLoop) {
          use crate::win::wake_e2e::{Act, INPUT};
          let Some(mut probe) = self.wake_probe.take() else {
              return;
          };
          match probe.poll(Instant::now(), self.wins.len()) {
              Some(Act::OpenWindow) => {
                  probe.set_busy(self.wins.keys().next().copied());
                  let _ = self
                      .proxy
                      .send_event(UserEvent::Open(OpenRequest::NewWindow));
              }
              Some(Act::Start) => {
                  probe.start(self.wins.iter().map(|(id, w)| (*id, w.frames)));
                  if let Some(w) = probe.busy().and_then(|id| self.wins.get(&id)) {
                      let _ = w.pane.term.write_input(INPUT);
                  }
              }
              Some(Act::Report) => {
                  for (id, w) in &self.wins {
                      eprintln!("{}", probe.line(*id, w.frames));
                  }
                  eprintln!("{}", probe.summary(self.wins.len()));
                  el.exit();
              }
              None => {}
          }
          self.wake_probe = Some(probe);
      }

  ```

`cargo fmt --all` is run after the edits. If it changes whitespace or line breaks of the text
above, its output is the accepted text; if it changes any other file, or a token, stop (D-R3-31).

### 4.4 `crates/inkterm-app/tests/it/wake_e2e.rs` (new, exact text at commit A)

```rust
//! T-WAKE (refactor step 3, `docs/specs/refactor-step3.md`): pane wakeups through the real
//! event path. The real debug binary runs HIDDEN (`--bench-hidden`, D133) with the cargo
//! feature `e2e-hooks`; the hook `INKTERM_WAKE_E2E=two-windows` (`src/win/wake_e2e.rs`) opens a
//! second window, types an `echo` loop into the first window's real `/bin/sh` and reports, per
//! window, how many pane wakeups it was served in 5 s.
//!
//! Needs a logged-in GUI session, so the test is ignored by `cargo test` and runs with
//! `just e2e-wake`. The run is isolated like the others: cleared environment, temporary HOME,
//! XDG folders and TMPDIR.

#![cfg(feature = "e2e-hooks")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::process::ExitStatusExt as _;
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_inkterm");

/// `key=<n>` of the report line of window `role`.
fn count(stderr: &str, role: &str, key: &str) -> u64 {
    let prefix = format!("wake e2e: window={role} ");
    let line = stderr
        .lines()
        .find(|l| l.starts_with(&prefix))
        .unwrap_or_else(|| panic!("no report line of the {role} window\n{stderr}"));
    line.split_whitespace()
        .find_map(|f| f.strip_prefix(&format!("{key}=")))
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("no {key}= in {line:?}"))
}

#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-wake`"]
fn a_pane_wakeup_serves_its_window() {
    let tmp = tempfile::Builder::new()
        .prefix("ik-wake-e2e-")
        .tempdir()
        .unwrap();
    let dir = tmp.path();
    for sub in ["home", "cfg", "state", "cache", "tmp", "work"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    std::fs::write(
        dir.join("cfg/inkterm.toml"),
        "[shell_integration]\ninject = false\n",
    )
    .unwrap();
    let out = Command::new(BIN)
        .current_dir(dir.join("work"))
        .env_clear()
        .env("HOME", dir.join("home"))
        .env("XDG_CONFIG_HOME", dir.join("cfg"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("XDG_CACHE_HOME", dir.join("cache"))
        .env("TMPDIR", dir.join("tmp"))
        .env("INKTERM_TEST_SHELL", "/bin/sh")
        .env("INKTERM_WAKE_E2E", "two-windows")
        .env("PATH", "/usr/bin:/bin:/usr/sbin")
        .env("RUST_BACKTRACE", "1")
        .arg("--config")
        .arg(dir.join("cfg/inkterm.toml"))
        .args([
            "--bench-hidden",
            "--exit-after",
            "30000",
            "--cursor-blink",
            "off",
            "--no-flicker",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .expect("start inkterm");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.signal().is_none() && out.status.code() == Some(0),
        "inkterm ended with {:?}\n{stderr}",
        out.status.code()
    );
    assert!(!stderr.contains("panicked"), "panic\n{stderr}");
    for l in stderr.lines().filter(|l| l.starts_with("wake e2e:")) {
        println!("{l}");
    }
    assert!(
        stderr.contains("wake e2e: done events=") && stderr.contains(" windows=2"),
        "no summary line of two windows\n{stderr}"
    );
    let busy = count(&stderr, "busy", "wakes");
    assert!(busy >= 20, "the busy window was served {busy} wakeups\n{stderr}");
    assert!(
        count(&stderr, "busy", "redraws") >= 1,
        "the busy window got no redraw\n{stderr}"
    );
    // The idle window's count is printed above; refactor step 3 Part B asserts it.
    let _ = count(&stderr, "idle", "wakes");
}
```

`crates/inkterm-app/tests/it/main.rs`: directly before the line `mod wanderer_cpu;` (occurs
once) insert the line `mod wake_e2e;` (the list stays sorted).

### 4.5 `crates/inkterm-app/tests/it/hook_guard.rs` (1 test)

Appended at the end of the file (after the closing `}` of `default_build_has_no_latency_e2e_hook`),
preceded by one blank line:

```rust
/// The wake probe (`INKTERM_WAKE_E2E`, `src/win/wake_e2e.rs`, refactor step 3) is compiled in
/// only with the cargo feature `e2e-hooks`.
#[test]
fn default_build_has_no_wake_e2e_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    let has = contains(&bin, b"INKTERM_WAKE_E2E");
    assert_eq!(
        has,
        cfg!(feature = "e2e-hooks"),
        "hook string present: {has}, feature e2e-hooks: {}",
        cfg!(feature = "e2e-hooks")
    );
}
```

### 4.6 The recipe and the stage (D-R3-23)

`justfile`: directly before the comment line that starts
`# Shell integration without an rc edit (` (occurs once; it follows the `e2e-reopen` recipe and
one blank line) insert these 5 lines (4 lines and one blank line):

```
# Pane wakeups (refactor step 3): the real binary, hidden, two windows; an echo loop in one window's real
# /bin/sh; each window reports the pane wakeups it was served (needs a GUI session).
e2e-wake:
    cargo test --locked --offline -p inkterm-app --features e2e-hooks --test it -- --ignored --nocapture --test-threads=1 wake_e2e::

```

`--nocapture` is required (D-R3-44): without it libtest swallows the `println!` of a passing test
and the stage log has no `wake e2e:` line for AC-4, AC-11 and the driver of 10.2.

`scripts/ci/run.sh`, three replacements (each left text occurs exactly once in the file, on
`:24`, `:54`, `:71`):

| Line | Replace | With |
|---|---|---|
| `:24` (`FULL_STAGES`) | `e2e-reopen e2e-si ` | `e2e-reopen e2e-wake e2e-si ` |
| `:54` (`stage_timeout`) | `e2e-reopen \| e2e-si \| e2e-settings \| e2e-hotkey) echo 600 ;;` | `e2e-reopen \| e2e-wake \| e2e-si \| e2e-settings \| e2e-hotkey) echo 600 ;;` |
| `:71` (`stage_needs_gui`) | `e2e-reopen \| e2e-si \| e2e-settings \| e2e-audit` | `e2e-reopen \| e2e-wake \| e2e-si \| e2e-settings \| e2e-audit` |

(`\|` in the table is a plain `|` in the file.) The stage is parsed as `libtest` by the existing
`e2e-*` pattern of `:167`; nothing else in `run.sh` names single e2e stages. `ci-meta` then
accepts the new recipe (it is a `full` stage).

`docs/specs/ci.md`, four edits:

1. After the table row that starts `| 28 | `e2e-reopen` |` insert the row
   ``| 29 | `e2e-wake` | T-WAKE `wake_e2e` (`docs/specs/refactor-step3.md`): the real binary, hidden, `e2e-hooks`, two windows; an `echo` loop in one window's real `/bin/sh`; a pane wakeup must serve only the window that holds the pane | gui | 600 s | 15 s (unverified) |``
2. In the paragraph of 2.3 item 1, replace `and `e2e-reopen` (D-APP-REOPEN-1) since M10` with
   `and `e2e-reopen` (D-APP-REOPEN-1) since M10, `e2e-wake` (`docs/specs/refactor-step3.md`) since refactor step 3`.
3. In the `gui` row of the SKIP table, replace `` `e2e-reopen`, `bench-sidebar` |`` with
   `` `e2e-reopen`, `e2e-wake`, `bench-sidebar` |``.
4. No other line. The "Estimated total" sentence is not edited.

Each left text occurs exactly once in `docs/specs/ci.md` (P-4).

### 4.7 `docs/MAP.md` (2 lines, D-R3-52)

Directly after the line that starts `- crates/inkterm-app/tests/it/sidebar_e2e.rs - T-SB-E2E:`
(`:86`, occurs once; the precedent of the hook module line `:84` and the test line `:86`) insert
these two lines:

```
- crates/inkterm-app/src/win/wake_e2e.rs - `e2e-hooks` only: the wake probe `INKTERM_WAKE_E2E=two-windows` (refactor step 3): opens a second window, types an echo loop into the first window's shell and counts per window for 5 s the pane wakeups it was served (`Win::on_pane_wakeup`), its `RedrawRequested` events and its frames; `wake e2e: ...` lines on stderr; driven by `App::wake_poll`
- crates/inkterm-app/tests/it/wake_e2e.rs - T-WAKE: real binary hidden with the wake hook, two windows, an echo loop in one window's real `/bin/sh`: the busy window is served at least 20 wakeups; the idle window's count is printed (ignored; `just e2e-wake`)
```

---

## 5. Part B: the behaviour

### 5.1 `crates/inkterm-app/src/app.rs` (edits B1..B6)

- **B1** (the variant, `:47-48`). Replace the two lines of 1.1 item 2 with:
  ```rust
      /// A pane has a new snapshot or events; the id names the pane (refactor step 3).
      Wakeup(PaneId),
  ```
- **B2** (new functions). Directly before the line
  `/// PTY quiet time after which a finished output burst releases free memory.` (occurs once)
  insert:
  ```rust
  /// The wakeup callback of pane `id` for `Terminal::spawn`: posts [`UserEvent::Wakeup`] with
  /// the pane's id through `send` (the event-loop proxy). The pane thread calls it, coalesced
  /// per pane (refactor step 3).
  pub(crate) fn pane_waker(
      send: impl Fn(UserEvent) + Send + Sync + 'static,
      id: PaneId,
  ) -> impl Fn() + Send + Sync + 'static {
      move || send(UserEvent::Wakeup(id))
  }

  /// The window a pane wakeup is for: the one that holds the pane. `wins` gives every window
  /// with whether it holds the pane; pane ids are process wide (`layout::model::alloc_id`), so
  /// at most one does. `None`: no window holds it (the pane closed while the event was queued).
  fn wake_owner<K>(wins: impl IntoIterator<Item = (K, bool)>) -> Option<K> {
      wins.into_iter()
          .find_map(|(window, holds)| holds.then_some(window))
  }

  ```
- **B3** (the handler). The arm of 1.1 item 3 as Part A left it becomes:
  ```rust
              UserEvent::Wakeup(pane) => {
                  self.burst.wakeup(Instant::now());
                  #[cfg(feature = "e2e-hooks")]
                  if let Some(p) = self.wake_probe.as_mut() {
                      p.note_event();
                  }
                  self.pane_wakeup(el, pane);
                  self.session_tick();
              }
  ```
- **B4** (`fn pane_events` is replaced). The whole function `fn pane_events(&mut self, el:
  &ActiveEventLoop) { ... }` (BASE `:1861-1894` plus the A6 lines), from its `fn` line to its
  closing brace, is replaced with:
  ```rust
      /// A wakeup of pane `pane`: the window that holds it takes that pane's events and is
      /// asked for a frame; no other window is touched (refactor step 3). A pane no window
      /// holds is ignored.
      fn pane_wakeup(&mut self, el: &ActiveEventLoop, pane: PaneId) {
          let owner = wake_owner(self.wins.iter().map(|(id, w)| (*id, w.has_pane(pane))));
          let Some(id) = owner else {
              tracing::trace!(pane = pane.0, "wakeup of a pane no window holds");
              return;
          };
          let Some(r) = self.wins.get_mut(&id) else {
              return;
          };
          match r.process_pane_events(pane, self.opts.on_exit) {
              Outcome::None => {}
              Outcome::Bench(report) => {
                  println!("{report}");
                  el.exit();
                  return;
              }
              Outcome::WindowClosed(status) => {
                  if self.hotkey_win == Some(id) {
                      // The hotkey window's shell ended: a new session on the next show.
                      self.drop_hotkey_win();
                      self.apply_hotkey(el);
                  } else if self.regular_wins() > 1 || self.keeps_running() {
                      // Only this window closes.
                      self.remove_win(id);
                  } else {
                      self.exit_code = status.unwrap_or(1);
                      self.finish(el);
                      return;
                  }
                  self.reap_closed(el);
                  return;
              }
          }
          r.on_pane_wakeup();
          #[cfg(feature = "e2e-hooks")]
          if let Some(p) = self.wake_probe.as_mut() {
              p.note_wake(id);
          }
          self.reap_closed(el);
      }
  ```
  Per window this is the BASE control flow: `Bench` prints and exits; a closed hotkey window is
  dropped and re-applied; a closed regular window is removed when another stays or the app keeps
  running, else the app finishes with the child's status (no `reap_closed`, as BASE's `return`);
  in every other case `reap_closed` runs once at the end.
- **B5** (module header). In the `//!` header replace the line
  `//! [`EventLoopProxy`]; the main thread takes the pane's events and asks for a redraw. A redraw`
  with
  `//! [`EventLoopProxy`] with its pane id; the main thread takes that pane's events and asks the`
  `//! pane's window for a redraw. A redraw`
  (one line becomes two; the text after `A redraw` on the following lines is not rewrapped).
- **B6** (unit tests). The line `    use inkterm_config::keys::Action;` occurs twice in
  `app.rs`; the second occurrence (inside `mod tests`, `:2379`; the first is `:115`, outside
  `mod tests`) is the anchor (D-R3-54). Directly after it insert a blank line and the five tests
  of 7.1, in the order of 7.1.
- **B7** (the marking classifier, 5.6). After B2 is applied: directly before the line
  `/// PTY quiet time after which a finished output burst releases free memory.` (occurs once;
  the B2 text now ends right above it with a blank line) insert:
  ```rust
  /// Which panes of its window a window event marks `snapshot_due` (refactor step 3).
  #[derive(Debug, Clone, Copy, PartialEq, Eq)]
  enum Marks {
      /// None (`RedrawRequested`).
      Nothing,
      /// The focused pane only: a key or an input-method event reaches no other pane.
      Focused,
      /// Every pane of the window: focus, resize, scroll and pointer events may change what any
      /// pane shows.
      Every,
  }

  /// The [`Marks`] of `event`.
  fn snapshot_marks(event: &WindowEvent) -> Marks {
      match event {
          WindowEvent::RedrawRequested => Marks::Nothing,
          WindowEvent::KeyboardInput { .. } | WindowEvent::Ime(_) => Marks::Focused,
          _ => Marks::Every,
      }
  }

  /// Marks `snapshot_due` on the panes of `w` that `marks` names; with `e2e-hooks` it also
  /// counts each mark for the key probe (`win/key_e2e.rs`).
  fn mark_snapshots(w: &mut Win, marks: Marks) {
      match marks {
          Marks::Nothing => {}
          // Outside `Win::with_pane` the loaded pane is the focused one (`win/panes.rs`
          // header); an action that shows another pane marks it itself (refactor step 3).
          Marks::Focused => {
              w.pane.snapshot_due = true;
              #[cfg(feature = "e2e-hooks")]
              crate::win::key_e2e::note_mark(w.loaded);
          }
          Marks::Every => {
              for p in w.all_panes_mut() {
                  p.snapshot_due = true;
              }
              #[cfg(feature = "e2e-hooks")]
              for id in w.model.all_panes() {
                  crate::win::key_e2e::note_mark(id);
              }
          }
      }
  }

  ```
  `mark_snapshots` is a private free function of `app.rs` (D-R3-85), as
  `restore_after_failed_open(src: &mut Win, ...)` already is; `Win` is imported at `app.rs:32`
  (`use crate::win::{Adopted, Outcome, Taken, Win};`); `pane`, `loaded`, `model`
  (`win/mod.rs:334-338`) are `pub(crate)` and `all_panes_mut` is `pub(crate)`
  (`win/panes.rs:105`); `Marks` is `Copy`.
- **B8** (`fn window_event`, D-R3-85). Replace the six lines of 1.7 item 1 with this one line:
  ```rust
          mark_snapshots(r, snapshot_marks(&event));
  ```
  Nothing else of `window_event` changes. `r` is the `&mut Win` of
  `let Some(r) = self.wins.get_mut(&id) else {` (`wins: HashMap<WindowId, Win>`, `app.rs:261`);
  the call reborrows it, and `r` is used again by the `match event` below. The two
  `#[cfg(feature = "e2e-hooks")]` statements of `mark_snapshots` are the mark counter of the key
  probe (5.7, D-R3-67); a default build has neither. Line budget (`clippy::too_many_lines`,
  limit 100, counted without blank and comment lines): `window_event` has 87 lines at commit B
  (the draft-5 inline `match` gave 103; its 17 counted lines are replaced by 1; counted on the
  edited tree on 2026-12-07).
  **On a tree that already holds the draft-5 B8** (the 19-line `match snapshot_marks(&event) {`
  block in `window_event`, as the builder's tree on 2026-12-07): insert the `mark_snapshots` text
  above (its doc comment through its closing `}` and one blank line) directly after the blank
  line that follows the closing `}` of `fn snapshot_marks`, and replace that 19-line block (from
  `        match snapshot_marks(&event) {` through its closing `        }`, the line before
  `        match event {`) with the one B8 line. Then `cargo fmt --all` and continue at AC-7.
- **B9** (struct `App`, the key probe). After the line
  `    wake_probe: Option<crate::win::wake_e2e::Probe>,` (added by A1, occurs once) insert:
  ```rust
      /// The key-mark probe (`INKTERM_KEY_E2E`, `e2e-hooks` only; `win/key_e2e.rs`).
      #[cfg(feature = "e2e-hooks")]
      key_probe: Option<crate::win::key_e2e::Probe>,
  ```
- **B10** (`App::new`). After the line
  `            wake_probe: crate::win::wake_e2e::Probe::from_env(Instant::now()),` (added by A2,
  occurs once) insert:
  ```rust
              #[cfg(feature = "e2e-hooks")]
              key_probe: crate::win::key_e2e::Probe::from_env(Instant::now()),
  ```
- **B11** (`fn next_deadline`). After the line `        let wake = None;` (added by A3, occurs
  once) insert:
  ```rust
          #[cfg(feature = "e2e-hooks")]
          let key = self.key_probe.as_ref().and_then(crate::win::key_e2e::Probe::next_due);
          #[cfg(not(feature = "e2e-hooks"))]
          let key = None;
  ```
  and in the array of `next_deadline` replace the element sequence `sidebar, wake,` with
  `sidebar, wake, key,`. Verified (D-R3-75): with rustfmt at `max_width` 100 the A3 line keeps
  `sidebar, wake,` on one line. If it is not found exactly once, stop (19.3).
- **B12** (`fn about_to_wait`). After the line `        self.wake_poll(el);` (added by A4,
  occurs once) insert:
  ```rust
          #[cfg(feature = "e2e-hooks")]
          self.key_poll(el);
  ```
- **B13** (new method of `impl App`). Directly before the line
  ``    /// The wake probe's step due now (`INKTERM_WAKE_E2E`): opens the second window, starts the``
  (added by A8, occurs once) insert:
  ```rust
      /// The key-mark probe's step due now (`INKTERM_KEY_E2E`): splits the first window and gives
      /// its first pane the focus again, schedules the key, or leaves. Only with `e2e-hooks`.
      #[cfg(feature = "e2e-hooks")]
      fn key_poll(&mut self, el: &ActiveEventLoop) {
          use crate::win::key_e2e::{self, Act};
          let Some(mut probe) = self.key_probe.take() else {
              return;
          };
          let first_win = self.wins.keys().next().copied();
          match probe.poll(Instant::now()) {
              Some(Act::Split) => {
                  if let Some(w) = first_win.and_then(|id| self.wins.get_mut(&id)) {
                      let one = w.model.focused();
                      probe.set_first(one);
                      w.split(crate::layout::geom::Direction::Right);
                      w.focus_pane(one);
                  }
              }
              Some(Act::Key) => {
                  let ready = first_win.and_then(|id| self.wins.get(&id)).and_then(|w| {
                      let panes = w.model.all_panes();
                      let one = probe.first()?;
                      let other = panes.iter().copied().find(|p| *p != one)?;
                      let ok = panes.len() == 2 && w.model.focused() == one;
                      ok.then(|| crate::hotkey_panel::ns_window(&w.window))
                          .flatten()
                          .map(|window| (window, one, other))
                  });
                  if let Some((window, one, other)) = ready {
                      key_e2e::schedule_key(window, one, other);
                  } else {
                      eprintln!("key e2e: error=setup");
                      el.exit();
                  }
              }
              Some(Act::Exit) => el.exit(),
              None => {}
          }
          self.key_probe = Some(probe);
      }

  ```

### 5.2 `crates/inkterm-app/src/win/events.rs`

- **E1** Replace the first line of the file with
  `//! Terminal events of one pane of a window: titles, bells, child exits, clipboard writes.`
- **E2** Replace the whole function `process_events` (`:51-72`, from its `///` line
  `    /// Takes the events of every pane (the wakeup does not say which pane it was for).` to
  its closing brace) with:
  ```rust
      /// Takes the events of pane `id`, the pane a wakeup named (refactor step 3). A pane this
      /// window does not hold gives [`Outcome::None`].
      pub(crate) fn process_pane_events(&mut self, id: PaneId, on_exit: OnExit) -> Outcome {
          let focused_tab = self.model.active().panes().contains(&id);
          match self.with_pane(id, |w| w.pane_events(id, on_exit, focused_tab)) {
              Some(Flow::Bench(report)) => Outcome::Bench(report),
              Some(Flow::Close(status)) => {
                  if matches!(self.close_pane_id(id), Some(Closed::Window(_))) {
                      Outcome::WindowClosed(status)
                  } else {
                      Outcome::None
                  }
              }
              Some(Flow::Keep) | None => Outcome::None,
          }
      }
  ```
  `fn pane_events` (`:79`), `enum Flow`, `enum Outcome` and every import stay as they are.
  `process_events` has no other caller (1.1 item 4); it is deleted, not kept (D-R3-8).

### 5.3 The two closures

- **W1** `crates/inkterm-app/src/win/mod.rs`: replace the four lines of 1.1 item 1 (first
  bullet) with:
  ```rust
              let wakeup_proxy = proxy.clone();
              let wakeup = crate::app::pane_waker(
                  move |event| {
                      let _ = wakeup_proxy.send_event(event);
                  },
                  first,
              );
  ```
- **W2** `crates/inkterm-app/src/win/panes.rs`: replace the four lines of 1.1 item 1 (second
  bullet) with:
  ```rust
          let proxy = self.proxy.clone();
          let wakeup = crate::app::pane_waker(
              move |event| {
                  let _ = proxy.send_event(event);
              },
              id,
          );
  ```
  and delete the line `use crate::app::UserEvent;` (`:10`; `UserEvent` then has no other use in
  `panes.rs`, verified: 2 occurrences today). `win/mod.rs` keeps its import (7 occurrences).

The `Terminal::spawn(.., wakeup)` calls (`win/mod.rs:1021`, `win/panes.rs:215`) are unchanged.

- **W3** `crates/inkterm-app/src/win/mod.rs`: directly before the line `mod lamp_e2e;` (`:20`,
  occurs once; the module list stays alphabetical) insert:
  ```rust
  #[cfg(feature = "e2e-hooks")]
  pub(crate) mod key_e2e;
  ```

### 5.4 `crates/inkterm-app/tests/it/wake_e2e.rs` (Part B edit)

Replace the last two lines of the test body
```rust
    // The idle window's count is printed above; refactor step 3 Part B asserts it.
    let _ = count(&stderr, "idle", "wakes");
```
with
```rust
    let idle = count(&stderr, "idle", "wakes");
    assert_eq!(
        idle, 0,
        "the idle window was served {idle} wakeups of the other window's pane\n{stderr}"
    );
```

Then append at the end of the file (after the closing `}` of `a_pane_wakeup_serves_its_window`),
preceded by one blank line, the key test T-KEY (D-R3-66, D-R3-68):

```rust
/// `key=<n>` of the key report line of `src/win/key_e2e.rs`.
fn key_count(stderr: &str, key: &str) -> u64 {
    let line = stderr
        .lines()
        .find(|l| l.starts_with("key e2e: focused_marks="))
        .unwrap_or_else(|| panic!("no key report line\n{stderr}"));
    line.split_whitespace()
        .find_map(|f| f.strip_prefix(&format!("{key}=")))
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("no {key}= in {line:?}"))
}

/// T-KEY (refactor step 3): a real key (`keyDown:` / `keyUp:` on the window's content view, the
/// path of the step 0 latency harness) in a window with two panes, the first one focused, marks
/// only the focused pane for a snapshot. The hook `INKTERM_KEY_E2E=split`
/// (`src/win/key_e2e.rs`) splits the window, focuses the first pane again, types the key and
/// prints the mark changes of both panes across it.
#[test]
#[ignore = "needs a logged-in GUI session (hidden windows); run with `just e2e-wake`"]
fn a_key_marks_only_the_focused_pane() {
    let tmp = tempfile::Builder::new()
        .prefix("ik-key-e2e-")
        .tempdir()
        .unwrap();
    let dir = tmp.path();
    for sub in ["home", "cfg", "state", "cache", "tmp", "work"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    std::fs::write(
        dir.join("cfg/inkterm.toml"),
        "[shell_integration]\ninject = false\n",
    )
    .unwrap();
    let out = Command::new(BIN)
        .current_dir(dir.join("work"))
        .env_clear()
        .env("HOME", dir.join("home"))
        .env("XDG_CONFIG_HOME", dir.join("cfg"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("XDG_CACHE_HOME", dir.join("cache"))
        .env("TMPDIR", dir.join("tmp"))
        .env("INKTERM_TEST_SHELL", "/bin/sh")
        .env("INKTERM_KEY_E2E", "split")
        .env("PATH", "/usr/bin:/bin:/usr/sbin")
        .env("RUST_BACKTRACE", "1")
        .arg("--config")
        .arg(dir.join("cfg/inkterm.toml"))
        .args([
            "--bench-hidden",
            "--exit-after",
            "30000",
            "--cursor-blink",
            "off",
            "--no-flicker",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .expect("start inkterm");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.signal().is_none() && out.status.code() == Some(0),
        "inkterm ended with {:?}\n{stderr}",
        out.status.code()
    );
    assert!(!stderr.contains("panicked"), "panic\n{stderr}");
    for l in stderr.lines().filter(|l| l.starts_with("key e2e:")) {
        println!("{l}");
    }
    let focused = key_count(&stderr, "focused_marks");
    assert!(focused >= 1, "the key did not mark the focused pane\n{stderr}");
    let other = key_count(&stderr, "other_marks");
    assert_eq!(other, 0, "the key marked the other pane {other} times\n{stderr}");
}
```

### 5.5 Living docs

- `ARCHITECTURE.md:29`: replace
  `coalesced wake. The main thread receives `UserEvent::Wakeup`, `pane_events` walks the panes,`
  with
  `coalesced wake that names the pane. The main thread receives `UserEvent::Wakeup(PaneId)`,`
  `` `pane_wakeup` takes that pane's events in the one window that holds it,``
  and on the next line (`:30`) replace `the window asks for a redraw,` with
  `that window asks for a redraw,`. No rewrap of other lines.
- `docs/STACK.md:610-612`: replace
  `  `UserEvent::Wakeup` through winit's `EventLoopProxy` (it is `Send + Sync` in 0.30.13). On a`
  `  wakeup the app drains `take_events` and calls `request_redraw`; `RedrawRequested` copies the`
  with
  `  `UserEvent::Wakeup(PaneId)` through winit's `EventLoopProxy` (it is `Send + Sync` in 0.30.13). On a`
  `  wakeup the app drains `take_events` of that pane and calls `request_redraw` on the window that`
  `  holds it (refactor step 3); `RedrawRequested` copies the`
- `docs/MAP.md` (D-R3-52), two replacements:
  1. In the line that starts `- crates/inkterm-app/src/win/events.rs (131) - ` (`:62`) replace
     `terminal events of every pane` with `terminal events of one pane of a window`.
  2. In the line that starts `- crates/inkterm-app/tests/it/wake_e2e.rs - T-WAKE:` (added in 4.7)
     replace `the idle window's count is printed` with the text of this block (one line):
     ```
     the idle window is served 0; T-KEY: a real key (`keyDown:` on the content view, hook `INKTERM_KEY_E2E=split`) in a window with two panes marks only the focused pane
     ```
  3. Directly after the line that starts `- crates/inkterm-app/src/win/wake_e2e.rs - ` (added in
     4.7, occurs once) insert this line (D-R3-69):
     ```
     - crates/inkterm-app/src/win/key_e2e.rs - `e2e-hooks` only: the key-mark probe `INKTERM_KEY_E2E=split` (refactor step 3): splits the first window, gives its first pane the focus again, types one `a` with `keyDown:` / `keyUp:` on the content view from an `NSTimer` (the step 0 latency harness path), counts the snapshot marks `App::window_event` gives each pane (`note_mark`) and prints `key e2e: focused_marks=<n> other_marks=<n>` on stderr; driven by `App::key_poll`
     ```

- `docs/specs/ci.md` (D-R3-77), one replacement: in the row that starts `| 29 | `e2e-wake` |`
  (added in 4.6) replace `a pane wakeup must serve only the window that holds the pane |` with
  this text (one line):
  ```
  a pane wakeup must serve only the window that holds the pane; from refactor step 3 Part B also T-KEY: a real key in a two-pane window marks only the focused pane |
  ```
- `justfile` (D-R3-77), one replacement: the `e2e-wake` comment line 2 (added in 4.6)
  ```
  # /bin/sh; each window reports the pane wakeups it was served (needs a GUI session).
  ```
  becomes
  ```
  # /bin/sh; each window reports the pane wakeups it was served; T-KEY: a real key marks only the focused pane (needs a GUI session).
  ```
  The recipe line itself is not edited: its filter `wake_e2e::` already runs T-KEY.

Each left text occurs exactly once in its file (P-4).

### 5.6 A key or an IME event marks only the focused pane (D-R3-42)

B7 and B8 implement it; it is part of Part B and of commit B (D-R3-42). The rules are R-15 and
R-16 of section 6. Tests: the fourth and fifth unit test of 7.1 and the real-path test T-KEY
(5.4, 5.7; D-R3-66). Facts: 1.7. The key and IME handlers (`win/input.rs`, `win/ime.rs`) and the
actions of 1.7 item 3 are not edited. The files the behaviour adds for its test are 5.7 (the
probe), W3 (its module line), B9..B13 (its app glue), 5.4 (T-KEY), 5.8 (its hook guard) and the
MAP.md lines of 5.5.

### 5.7 `crates/inkterm-app/src/win/key_e2e.rs` (new in Part B, exact text; D-R3-66, D-R3-67)

The key enters as in the step 0 latency harness: an `NSEvent` from
`keyEventWithType:location:modifierFlags:timestamp:windowNumber:context:characters:charactersIgnoringModifiers:isARepeat:keyCode:`
(`win/latency_e2e.rs:153-170`), sent with `keyDown:` / `keyUp:` to the window's content view
(`win/latency_e2e.rs:173-190`) from an `NSTimer` callback outside any winit handler
(`win/latency_e2e.rs:238-250`), because `NSWindow::sendEvent` reaches no view of a hidden window
and the content view's `keyDown:` runs `Win::key` synchronously inside the call
(`docs/specs/refactor-step0.md:926-938`, D-R0-30 at `:883`). The counts read right before
`keyDown:` and right after `keyUp:` therefore enclose exactly the window events of this key.

```rust
//! Key-mark probe (refactor step 3, `docs/specs/refactor-step3.md` 5.7; `e2e-hooks` only).
//!
//! With `INKTERM_KEY_E2E=split` in a `--bench-hidden` run the app splits its first window,
//! gives the first pane the focus again and, from an `NSTimer` callback (outside any winit
//! handler), types one `a` into the window's content view with `keyDown:` / `keyUp:`, the path
//! of the step 0 latency harness (`latency_e2e.rs`, D-R0-30). It counts the snapshot marks
//! `App::window_event` gives each pane and prints the change of both panes across the key; the
//! run then ends. The app drives the steps (`App::key_poll`).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType, NSWindow};
use objc2_foundation::{NSPoint, NSString, NSTimer};

use crate::layout::tree::PaneId;

/// Environment variable: the scenario name (only `split`).
pub(crate) const ENV: &str = "INKTERM_KEY_E2E";

/// The split is asked for this long after the probe is created.
const WARM: Duration = Duration::from_millis(1500);
/// Both panes exist and the first one has the focus this long before the key.
const SETTLE: Duration = Duration::from_millis(2000);
/// The report is looked for this often after the key was scheduled.
const LINGER: Duration = Duration::from_millis(500);
/// The key is typed this many seconds after it is scheduled.
const KEY_DELAY_S: f64 = 0.05;
/// ANSI virtual key code of `a` (D-R0-13).
const KEY_A: u16 = 0;

thread_local! {
    /// Snapshot marks `App::window_event` gave each pane (pane id to count; main thread only).
    static MARKS: RefCell<HashMap<u64, u64>> = RefCell::new(HashMap::new());
    /// The timer callback printed its report.
    static REPORTED: Cell<bool> = const { Cell::new(false) };
}

/// `App::window_event` marked pane `pane` `snapshot_due`.
pub(crate) fn note_mark(pane: PaneId) {
    MARKS.with(|m| *m.borrow_mut().entry(pane.0).or_default() += 1);
}

/// The marks of pane `pane` so far.
fn marks(pane: PaneId) -> u64 {
    MARKS.with(|m| m.borrow().get(&pane.0).copied().unwrap_or(0))
}

/// One step the app performs for the probe.
pub(crate) enum Act {
    /// Split the first window's focused pane to the right, then focus the first pane again.
    Split,
    /// Schedule the key ([`schedule_key`]).
    Key,
    /// The report is printed: end the run.
    Exit,
}

#[derive(Clone, Copy)]
enum Phase {
    Warm,
    Settling,
    Keyed,
    Done,
}

pub(crate) struct Probe {
    phase: Phase,
    /// When the current phase began (in `Keyed`: the last look for the report).
    since: Instant,
    /// The pane that had the focus before the split: it gets the key.
    first: Option<PaneId>,
}

impl Probe {
    /// The probe of `INKTERM_KEY_E2E`, when it is set. An unknown scenario is an error of the
    /// run (exit 2).
    pub(crate) fn from_env(now: Instant) -> Option<Self> {
        let scenario = std::env::var(ENV).ok()?;
        if scenario != "split" {
            eprintln!("key e2e: error=unknown-scenario");
            std::process::exit(2);
        }
        Some(Self {
            phase: Phase::Warm,
            since: now,
            first: None,
        })
    }

    /// The step due at `now`.
    pub(crate) fn poll(&mut self, now: Instant) -> Option<Act> {
        let waited = now.duration_since(self.since);
        match self.phase {
            Phase::Warm if waited >= WARM => {
                self.phase = Phase::Settling;
                self.since = now;
                Some(Act::Split)
            }
            Phase::Settling if waited >= SETTLE => {
                self.phase = Phase::Keyed;
                self.since = now;
                Some(Act::Key)
            }
            Phase::Keyed if waited >= LINGER => {
                self.since = now;
                if REPORTED.with(Cell::get) {
                    self.phase = Phase::Done;
                    Some(Act::Exit)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// When the event loop must wake for the probe.
    pub(crate) fn next_due(&self) -> Option<Instant> {
        match self.phase {
            Phase::Warm => Some(self.since + WARM),
            Phase::Settling => Some(self.since + SETTLE),
            Phase::Keyed => Some(self.since + LINGER),
            Phase::Done => None,
        }
    }

    /// The pane that had the focus before the split (called with [`Act::Split`]).
    pub(crate) fn set_first(&mut self, id: PaneId) {
        self.first = Some(id);
    }

    /// The pane that gets the key.
    pub(crate) fn first(&self) -> Option<PaneId> {
        self.first
    }
}

/// A key event of `a` for `window`.
fn key_event(window: &NSWindow, kind: NSEventType) -> Option<Retained<NSEvent>> {
    let text = NSString::from_str("a");
    let none: Option<&AnyObject> = None;
    // SAFETY: the documented NSEvent factory with plain arguments, on the main thread.
    unsafe {
        msg_send![class!(NSEvent),
            keyEventWithType: kind,
            location: NSPoint::new(0.0, 0.0),
            modifierFlags: NSEventModifierFlags::empty(),
            timestamp: super::latency_e2e::now_ns() as f64 / 1e9,
            windowNumber: window.windowNumber(),
            context: none,
            characters: &*text,
            charactersIgnoringModifiers: &*text,
            isARepeat: false,
            keyCode: KEY_A]
    }
}

/// Types one `a` into `window` from an `NSTimer` callback [`KEY_DELAY_S`] from now and prints
/// how many snapshot marks the focused pane `focused` and the other pane `other` got across it:
/// the counts are read right before `keyDown:` and right after `keyUp:`, which both run the
/// app's key handling synchronously.
pub(crate) fn schedule_key(window: Retained<NSWindow>, focused: PaneId, other: PaneId) {
    let block = RcBlock::new(move |_timer: NonNull<NSTimer>| {
        let before = (marks(focused), marks(other));
        if let Some(view) = window.contentView() {
            if let Some(down) = key_event(&window, NSEventType::KeyDown) {
                // SAFETY: `keyDown:` takes one NSEvent; main thread, the view is alive.
                let _: () = unsafe { msg_send![&*view, keyDown: &*down] };
            }
            if let Some(up) = key_event(&window, NSEventType::KeyUp) {
                // SAFETY: as above for `keyUp:`.
                let _: () = unsafe { msg_send![&*view, keyUp: &*up] };
            }
        }
        let after = (marks(focused), marks(other));
        eprintln!(
            "key e2e: focused_marks={} other_marks={}",
            after.0.saturating_sub(before.0),
            after.1.saturating_sub(before.1)
        );
        REPORTED.with(|r| r.set(true));
    });
    // SAFETY: the block is only run by the main run loop, the thread that created it; a
    // one-shot timer is retained by the run loop.
    let _timer =
        unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(KEY_DELAY_S, false, &block) };
}
```

Expected report line (stderr, once per run): `key e2e: focused_marks=<f> other_marks=0` with
`f >= 1`; at commit B `f` is 2 (one `KeyboardInput` for the press and one for the release), or 3
when an `Ime(Disabled)` is queued (D-R3-74, U-13 closed); only `f >= 1` and `o == 0` are
asserted. The counter is app-only: `MARKS` lives in this
`e2e-hooks` file and is incremented only by the two `#[cfg(feature = "e2e-hooks")]` statements
of `mark_snapshots` (B7, B8, D-R3-85); `inkterm-term`, `inkterm-mux`, `inkterm-mux-proto` are untouched (D-R3-67).

### 5.8 `crates/inkterm-app/tests/it/hook_guard.rs` (Part B, 1 test; D-R3-69)

Appended at the end of the file (after the closing `}` of `default_build_has_no_wake_e2e_hook`,
added in 4.5), preceded by one blank line:

```rust
/// The key-mark probe (`INKTERM_KEY_E2E`, `src/win/key_e2e.rs`, refactor step 3) is compiled in
/// only with the cargo feature `e2e-hooks`.
#[test]
fn default_build_has_no_key_e2e_hook() {
    let bin = std::fs::read(Path::new(env!("CARGO_BIN_EXE_inkterm"))).expect("read the binary");
    let has = contains(&bin, b"INKTERM_KEY_E2E");
    assert_eq!(
        has,
        cfg!(feature = "e2e-hooks"),
        "hook string present: {has}, feature e2e-hooks: {}",
        cfg!(feature = "e2e-hooks")
    );
}
```

---

## 6. Behaviour rules (normative)

"Served" = `process_pane_events` then `on_pane_wakeup`.

| # | Case | Rule |
|---|---|---|
| R-1 | Pane P of window W wakes; other windows exist | Only W is served: only P gets `take_events` and `snapshot_due = true`; only W gets `request_redraw` (or its occluded feed). Other windows: nothing |
| R-2 | W has several visible panes (splits), P wakes | W is redrawn once; only P is `snapshot_due`, so only P copies a snapshot in `update_content`; the other panes of W reuse their last snapshot |
| R-3 | P is hidden (another tab, or zoomed away) | W is served as in R-1; the redraw's `note_background_output` takes P's snapshot and marks tab activity, as today. No other window is redrawn. (The "flag instead of a snapshot" is the future step 3b, D-R3-41) |
| R-4 | W is occluded and not rendered | `on_pane_wakeup` runs `occluded_output` on W only (`wake_step`, unchanged) |
| R-5 | P is the hotkey window's pane | The hotkey window is a `Win` of `App::wins` (`app.rs:1531`); same path |
| R-6 | Unknown `PaneId`, or P closed while its event was queued | `wake_owner` gives `None`: one `trace` log line, no window is touched, `reap_closed` is not run; `burst.wakeup` and `session_tick` still run (B3). No sweep fallback (D-R3-9) |
| R-7 | P's child exits (`ChildExit`) and P is closed by the event | `process_pane_events` closes P (`close_pane_id`). Window stays: `Outcome::None`, W is redrawn. Last pane: `WindowClosed`, handled as B4. A later queued `Wakeup(P)` is R-6 |
| R-8 | A wakeup arrives while a window closes (`remove_win`, `close_win`, `quit_all` in the same or an earlier handler) | Handlers never interleave (one main thread); the event is handled after the close and is R-6 for every pane of the closed window |
| R-9 | P moved to another window (tab drag, tear-off, workspace move) while its event was queued | The lookup is done when the event is handled, so the new window is served (1.1 item 7). The move itself sets `snapshot_due` on the moved panes (BASE) |
| R-10 | Ordering | Events are handled in the order the proxy delivers them. Within one pane, events are taken in stream order (`take_events`). There is no ordering between panes beyond delivery order; BASE had none either (its sweep followed `HashMap` order) |
| R-11 | Coalescing | Unchanged and per pane (1.2): a pane posts at most one `Wakeup` until its `take_events` or `snapshot_into` runs. Two panes that wake in the same instant post two events; each serves its own window. winit coalesces the `request_redraw` calls of one window into one `RedrawRequested` |
| R-12 | `Burst` | Counts every `Wakeup` event, as today (B3 keeps the call first). With several busy panes it sees the same number of events as BASE |
| R-13 | Events queued without a wake (`snapshot_into`'s own `tick`, 1.2) | Taken at P's next wakeup. BASE took them at the next wakeup of **any** pane; with one pane the behaviour is identical. Accepted (D-R3-12); the fix is the future step 3b (D-R3-41) |
| R-14 | A redraw from another source (key, resize, `MapReady`, deadline) | Unchanged: `MapReady` still asks every window (`app.rs:2003-2008`); the marking of window events is R-15 and R-16 |
| R-15 | A `KeyboardInput` or `Ime` event on window W | Before the handler runs, only W's focused pane (`Win::pane`, the loaded pane) is marked `snapshot_due`; no other pane of W is marked. An action of the key that shows another pane marks that pane itself (1.7 item 3). Other windows: nothing, as BASE. Checked on the real path by T-KEY (D-R3-66) |
| R-16 | Any other window event on W but `RedrawRequested` (focus, resize, scale, scroll, pointer, modifiers, theme, occlusion, close, drop) | Every pane of W is marked `snapshot_due`, as BASE. `RedrawRequested` marks nothing, as BASE |

---

## 7. Tests

### 7.1 Unit tests (Part B; `crates/inkterm-app/src/app.rs`, `mod tests`; exact text)

```rust
    #[test]
    fn wake_owner_is_the_window_that_holds_the_pane() {
        use super::wake_owner;
        assert_eq!(wake_owner([(1, false), (2, true), (3, false)]), Some(2));
        assert_eq!(wake_owner([(7, true)]), Some(7));
    }

    #[test]
    fn wake_owner_of_a_pane_no_window_holds_is_none() {
        use super::wake_owner;
        assert_eq!(wake_owner([(1, false), (2, false)]), None);
        assert_eq!(wake_owner(std::iter::empty::<(u8, bool)>()), None);
    }

    /// Two panes on their real pane threads (`Terminal::with_source`): each posts
    /// `Wakeup` with its own id, once, however many times it wakes before it is taken.
    #[test]
    fn pane_waker_posts_its_pane_id_once_until_taken() {
        use super::{UserEvent, pane_waker};
        use crate::layout::tree::PaneId;
        use inkterm_term::{TermEvent, TermSize, Terminal, TerminalConfig};
        use std::time::{Duration, Instant};

        let (tx, rx) = std::sync::mpsc::channel::<UserEvent>();
        let spawn = |id: u64| {
            let tx = tx.clone();
            Terminal::with_source(
                TermSize::new(4, 20),
                TerminalConfig::default(),
                std::io::Cursor::new(b"hello".to_vec()),
                std::io::sink(),
                pane_waker(
                    move |event| {
                        let _ = tx.send(event);
                    },
                    PaneId(id),
                ),
            )
            .expect("source pane")
        };
        let (a, b) = (spawn(7), spawn(9));
        // Each pane wakes twice (its output, then the end of its source) before anything is taken.
        let start = Instant::now();
        while a.is_alive() || b.is_alive() {
            assert!(start.elapsed() < Duration::from_secs(10), "panes never ended");
            std::thread::sleep(Duration::from_millis(5));
        }
        // The end-of-source event is queued right after `alive` clears.
        std::thread::sleep(Duration::from_millis(200));
        let mut got: Vec<UserEvent> = rx.try_iter().collect();
        got.sort_by_key(|e| match e {
            UserEvent::Wakeup(p) => p.0,
            _ => u64::MAX,
        });
        assert_eq!(
            got,
            vec![UserEvent::Wakeup(PaneId(7)), UserEvent::Wakeup(PaneId(9))]
        );
        // Both wakes of a pane were one event; after the take nothing is pending.
        for t in [&a, &b] {
            assert!(
                t.take_events()
                    .iter()
                    .any(|e| matches!(e, TermEvent::ChildExit(None)))
            );
        }
        assert!(rx.try_recv().is_err());
    }

    /// A key reaches only the focused pane: every input-method event marks only that pane
    /// (refactor step 3). A `KeyboardInput` event cannot be built outside winit (spec 1.7).
    #[test]
    fn an_input_method_event_marks_only_the_focused_pane() {
        use super::{Marks, snapshot_marks};
        use winit::event::{Ime, WindowEvent};
        for ime in [
            Ime::Enabled,
            Ime::Preedit("k".into(), Some((0, 1))),
            Ime::Commit("k".into()),
            Ime::Disabled,
        ] {
            assert_eq!(snapshot_marks(&WindowEvent::Ime(ime)), Marks::Focused);
        }
    }

    #[test]
    fn other_window_events_mark_every_pane_and_a_redraw_marks_none() {
        use super::{Marks, snapshot_marks};
        use winit::dpi::PhysicalSize;
        use winit::event::{Modifiers, WindowEvent};
        assert_eq!(
            snapshot_marks(&WindowEvent::RedrawRequested),
            Marks::Nothing
        );
        assert_eq!(snapshot_marks(&WindowEvent::Focused(true)), Marks::Every);
        assert_eq!(
            snapshot_marks(&WindowEvent::Resized(PhysicalSize::new(800, 600))),
            Marks::Every
        );
        assert_eq!(
            snapshot_marks(&WindowEvent::ModifiersChanged(Modifiers::default())),
            Marks::Every
        );
    }
```

Expected: 5 new tests, all pass, in the `default`, `e2e` and `soak` listings. The fourth and
fifth test cover `snapshot_marks` for every event kind that can be built in a unit test; the
`KeyboardInput` arm is covered through the real event path by T-KEY (7.2, D-R3-66). The third test
rests on facts read in 1.2 but not run (section 15, U-3): a source pane wakes once for its output
(`pane.rs:456-461`) and once more for `ChildExit(None)` (`:466-468`), and the second wake is
coalesced because nothing acknowledged the first. If the test does not compile or does not pass
as written: stop and report; the developer does not rewrite it.

### 7.2 The real event path (Part A adds, Part B tightens)

`wake_e2e::a_pane_wakeup_serves_its_window` (4.4, 5.4), stage `e2e-wake`: real binary, real
winit loop, two real hidden windows, two real `/bin/sh` PTYs, the real proxy.

| At | Command | Expected |
|---|---|---|
| commit A (AC-4 and the base side of 10.2) | `just ci full e2e-wake` | `stage e2e-wake PASS ... passed=1 failed=0 ignored=0`; the stage log has `wake e2e: window=busy wakes=<b>` with `b >= 20` and `wake e2e: window=idle wakes=<i>` with **`i = b`** (the sweep serves every window on every wakeup). `i < 20` or `i != b`: stop and report (the probe does not see the sweep) |
| commit B (step 9: the `just ci full` of AC-10 and the tree side of 10.2) | same | `stage e2e-wake PASS ... passed=2 failed=0 ignored=0`; `b >= 20`, **`i = 0`**; T-KEY `wake_e2e::a_key_marks_only_the_focused_pane` passes and the log has `key e2e: focused_marks=<f> other_marks=0` with `f >= 1` |

The stage runs the test with `--nocapture` (4.6, D-R3-44), so libtest writes `test
wake_e2e::a_pane_wakeup_serves_its_window ... ` without a newline and the first `wake e2e:` line
of the log may start with that prefix (the same case `scripts/ci/run.sh:90-91` handles with
`LIBTEST_PREFIX`). Every command of this spec that reads a `wake e2e:` line therefore uses
`grep -o` and never anchors the line with `^`.

### 7.3 Guards and existing tests that cover the path

- `hook_guard::default_build_has_no_wake_e2e_hook` (4.5) and, from commit B,
  `hook_guard::default_build_has_no_key_e2e_hook` (5.8): in `just test` (debug) and in stage
  `wanderer-hook-guard` (release), `passed=13` at A and `passed=14` at B.
- Unchanged and still required green: `sidebar_glue` tests of `wake_step` and the occluded feed
  (`win/sidebar_glue.rs:726`, `:906-914`), the `Burst` tests (`app.rs:2466-2490`), and the
  real-path stages `e2e-sidebar` (a tab with a long-running child moves between windows: R-9),
  `e2e-reopen` (every window closes and one reopens: R-6, R-8), `e2e-fall`, `e2e-lamp`,
  `e2e-mark`, `e2e-si`, `e2e-audit`, `bench` (`--bench-cat` ends through `Outcome::Bench`; its
  hidden key-latency driver sends real `keyDown:` events through `window_event`'s `KeyboardInput`
  arm, 1.7 item 4).

### 7.4 Expected listing counts

| Listing | BASE | commit A | commit B |
|---|---|---|---|
| default | 1811 / 50 ignored | 1812 / 50 (`hook_guard::default_build_has_no_wake_e2e_hook`) | 1818 / 50 (+5 unit tests of 7.1, +`hook_guard::default_build_has_no_key_e2e_hook`) |
| e2e | 768 / 55 | 770 / 56 (the hook guard test; `wake_e2e::a_pane_wakeup_serves_its_window`, ignored) | 777 / 57 (+5 unit tests, the key hook guard test, `wake_e2e::a_key_marks_only_the_focused_pane`, ignored) |
| soak (`--lib`) | 672 / 3 | 672 / 3 | 677 / 3 |

Stage lines: `test-unit passed=1128` at A, `1133` at B; `test passed=1767` at A, `1773` at B
(`ignored=50` both); `wanderer-hook-guard passed=13` at A, `14` at B; `e2e-wake passed=1` at A,
`2` at B.

---

## 8. WP-SS compatibility plan (D-R3-1, D-R3-2, D-R3-20)

Step 3 avoids the collision the owner named by **not editing the files at all**. The proof is
mechanical:

1. **Empty diff** over every path of the "not touched" list of section 0 (D-R3-49). `U` is the
   list; the array form works in `bash` and in `zsh`:
   ```bash
   BASE=d906e07
   U=(crates/inkterm-term crates/inkterm-mux crates/inkterm-mux-proto crates/inkterm-render crates/inkterm-workspace crates/inkterm-config crates/inkterm-input crates/inkterm-audio crates/inkterm-app/Cargo.toml Cargo.toml Cargo.lock docs/specs/session-server.md .github .config/nextest.toml tests/tools scripts/ci/meta.sh scripts/ci/selftest.sh scripts/ci/temp-dir-allow.txt scripts/ci/fixtures)
   git diff "$BASE" --stat -- "${U[@]}" | wc -l | tr -d ' '                         # W-1: 0 (working tree against BASE)
   git status --porcelain --untracked-files=all -- "${U[@]}" | wc -l | tr -d ' '     # W-2: 0 (no new file there)
   git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '         # H-1: 0 (committed; run after each commit)
   ```
   W-1 and W-2 run before each commit (AC-6, AC-12, before commit C or the amend, and in
   step 10 before commit D); H-1 runs after each commit (13.1, 13.2, 13.3 when it runs, 13.4).
   `.gitignore` is in H-1 only: its ` M` at BASE
   (pre-existing, never staged) makes the working-tree form non-empty by design.
2. **The signatures the mux relies on are still there** (read-only grep, each prints `1`):
   ```bash
   grep -c 'pub fn spawn_tapped(' crates/inkterm-term/src/terminal.rs
   grep -c 'pub trait OutputTap: Send + Sync {' crates/inkterm-term/src/pane.rs
   grep -c 'pub wakeup: Box<dyn Fn() + Send + Sync>,' crates/inkterm-mux/src/server.rs
   ```
3. **Their tests still run and pass with the same counts as BASE** (AC-0 captures the BASE
   numbers `<m>`, `<p>`, `<t>` from the same commands; they must be identical at B):
   ```bash
   cargo test -p inkterm-mux --locked --offline 2>&1 | grep '^test result'          # same lines as BASE
   cargo test -p inkterm-mux-proto --locked --offline 2>&1 | grep '^test result'    # same lines as BASE
   cargo test -p inkterm-term --lib --locked --offline -- tests::mirror tests::pty 2>&1 | grep '^test result'   # same line as BASE
   ```
   The named tests that prove the tap and mirror paths: `inkterm-term` `tests::pty` (the
   `spawn_tapped` test at `src/tests/pty.rs:398`), `tests::mirror::*`, `tests::mirror_race::*`;
   `inkterm-mux` `it` (`inproc::*`, which spawns through `spawn_tapped` at
   `tests/it/inproc.rs:357`).
4. **The full gate.** `just ci full`: `stage test` covers all of the above again;
   `stage bench-session-prov` stays `PASS` (`provisional=session-prov`).
5. **`arch_rules`** keeps the app free of a mux dependency (section 9).

The per-pane atomic of the architecture row belongs to the future step 3b (D-R3-41); that step edits
`inkterm-term` and owns the WP-SS risk; step 3 hands it an unchanged crate.

## 9. `arch_rules` impact

None. No crate, target, dependency or feature changes; no rule text changes; `src/main.rs` is not
touched (R-M1); the new module is private to `win` and feature-gated. Gate:
`cargo test -p inkterm-app --lib --locked --offline arch_rules::` prints `running 21 tests` and
`test result: ok. 21 passed; 0 failed; 0 ignored` at commit A and commit B.

---

## 10. Part C: measurements

Sides: **base = commit A** (the probe on the old sweep), **tree = `HEAD` at step 9: commit B, or
commit C / the amended commit B after a fix (H-STOP, D-R3-83)** (D-R3-21). Commit A
differs from `d906e07` only in `e2e-hooks` code, test files, a recipe, a stage and docs, so it is
the fair "before" of the behaviour change and carries the same instrument.

### 10.1 What is measured and what is not

| Row | Source | Gate |
|---|---|---|
| W1 idle-window wakes (count / 5 s) | `wake e2e: window=idle wakes=` | **base: equals the busy count of the same run and is >= 20, in every round; tree: `0` in every round** |
| W2 busy-window wakes | `wake e2e: window=busy wakes=` | tree median >= 20; recorded |
| W3 idle-window redraws, W4 idle-window frames | `redraws=`, `frames=` of the idle line | recorded, no gate (other sources may redraw, R-14) (D-R3-25) |
| W5 wakeup events | `wake e2e: done events=` | recorded |
| B1 `mem` (MB), B2..B4 `latency-p50/p99/p999` (ms) | keys of the `stage bench` line | regression guard: `t <= B x 1.05` (mem), `B x 1.15` (p50, p99), `B x 1.25` (p999); medians per side, limit rounded to 2 decimals |
| I1..I4, M1..M3 (`baseline.sh`) | - | **not run** (D-R3-26): `baseline.sh` hung in M2 in step 2 (D-R2-88) and needs 5 h or more per side. Recorded as `NOT MEASURED (baseline.sh M2 hang, D-R2-88; D-R3-26)` |

The step's claimed benefit is W1: it is a count from the real event loop, not a timing, so it
does not depend on the machine's load. No CPU percentage is claimed by step 3 (D-R3-22).

Validity (D-R3-28, D-R3-48): a **base** wake round is valid when its stage line is
`stage e2e-wake PASS` and the log has the two window lines and the `done` line; a **tree** wake
round is valid when its log has the two window lines and the `done` line, whatever the stage
status (an idle count above 0 fails the tree's test and must still reach the verdict as
`REGRESSION`). A tree wake run whose `END` line has `rc=` other than 0 is a stop of 10.2 item 5. A bench round's key is valid when the
`stage bench` line carries the key and does not say `latency=not-verified` (for the latency
keys), **whatever the stage status** (`PASS` or `FAIL`); the `fail bench` lines are recorded.
A row with fewer than 2 valid rounds on a side is `NOT-VERIFIED` and gets round 4 once (D-R3-39).

### 10.2 Procedure

Preconditions of Part C: commit B exists (or its fix, H-STOP); the full parts of AC-10, AC-11
and AC-12 of step 9 passed (D-R3-83); the coordinator sent the line `run measurements`
(the owner is at the Mac, the display is awake and stays awake for about 90 minutes). **Never
started in the evening for the night, never left running with the screen locked** (D-R3-27).

1. **Copies** (never a `git worktree`):
   ```bash
   A="$(cat target/r3-commit-a.txt)"; Bc="$(git rev-parse HEAD)"
   BD="$(mktemp -d /tmp/r3-base.XXXXXX)"; TD="$(mktemp -d /tmp/r3-tree.XXXXXX)"
   git archive "$A" | tar -x -C "$BD"; git archive "$Bc" | tar -x -C "$TD"
   printf '%s\n%s\n' "$BD" "$TD" > target/r3-dirs.txt
   ```
2. **Driver `target/r3-rt.sh`**, mode 755, exact text:
   ```bash
   #!/usr/bin/env bash
   # Measurement driver of refactor step 3 (docs/specs/refactor-step3.md 10.2): scratch, never committed.
   # usage: target/r3-rt.sh [4]   rounds 1 2 3 (default) or the single extra round 4.
   REPO="$(cd "$(dirname "$0")/.." && pwd)"
   cd "$REPO" || exit 2
   OUT=target/r3-rt
   B="$(sed -n 1p target/r3-dirs.txt)"; T="$(sed -n 2p target/r3-dirs.txt)"
   args="${*:-1 2 3}"
   if [ "$args" = "4" ]; then
     if [ "$(tail -n 1 "$OUT/progress.txt" 2>/dev/null)" != "DONE rounds 1 2 3" ] || ls "$OUT"/*-r4* >/dev/null 2>&1; then echo "r3-rt: STOP round 4 not allowed"; exit 3; fi
   elif [ "$args" = "1 2 3" ]; then
     if [ -e "$OUT" ]; then echo "r3-rt: STOP exists $OUT"; exit 3; fi
   else
     echo "usage: target/r3-rt.sh [4]"; exit 2
   fi
   for d in "$B" "$T"; do
     if [ -z "$d" ] || [ ! -x "$d/scripts/ci/run.sh" ]; then echo "r3-rt: STOP copies not ready"; exit 3; fi
   done
   [ "$args" = "4" ] || mkdir "$OUT"
   P="$REPO/$OUT/progress.txt"
   order_of() { case "$1" in 1|3) echo "base tree" ;; 2|4) echo "tree base" ;; esac; }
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
   if [ "$args" = "1 2 3" ]; then
     echo "BEGIN $(date +%F) $(date +%T)" >> "$P"
     for p in base tree; do
       D="$(dir_of "$p")"
       echo "BUILD $p $(date +%T)" >> "$P"
       if ! ( cd "$D" && cargo build --release --locked --offline -q -p inkterm-app -p inkterm-term --bin inkterm --bin echo-loop \
              && cargo build --release --locked --offline -q -p inkterm-app --features e2e-hooks --bin inkterm --target-dir "$D/target/bench-e2e" \
              && cargo test --locked --offline -q -p inkterm-app --features e2e-hooks --test it --no-run ) > "$REPO/$OUT/build-$p.out" 2>&1; then
         echo "BUILD-FAILED $p $(date +%T): STOP" >> "$P"; echo "EXIT" >> "$P"; exit 3
       fi
     done
   fi
   for k in $args; do
     for part in wake bench; do
       for p in $(order_of "$k"); do
         D="$(dir_of "$p")"
         wait_quiet "$part" "$p" "r$k" || exit 3
         t0="$(date +%s)"
         echo "START $part $p round $k $(date +%T) load=$(/usr/sbin/sysctl -n vm.loadavg | awk '{print $2}') cores=$cores" >> "$P"
         rm -f "$D/target/ci/last.txt"
         if [ "$part" = wake ]; then stage=e2e-wake; else stage=bench; fi
         ( cd "$D" && just ci full "$stage" ) > "$REPO/$OUT/$part-$p-r$k.out" 2>&1; rc=$?
         if [ -f "$D/target/ci/last.txt" ]; then
           cp "$D/target/ci/last.txt" "$REPO/$OUT/$part-$p-r$k-last.txt"
           logs="$(awk '$1 == "logs" { print $2 }' "$D/target/ci/last.txt")"
           [ "$part" = wake ] && [ -f "$D/$logs$stage.log" ] && cp "$D/$logs$stage.log" "$REPO/$OUT/wake-$p-r$k.log"
         fi
         el=$(( $(date +%s) - t0 ))
         echo "END $part $p round $k rc=$rc secs=$el $(date +%T)" >> "$P"
         if [ "$part" = bench ] && [ "$el" -ge 1700 ]; then
           echo "TIMEOUT bench $p round $k: display asleep or locked? STOP" >> "$P"; echo "EXIT" >> "$P"; exit 3
         fi
       done
     done
   done
   echo "DONE rounds $args" >> "$P"
   exit 0
   ```
   Run (D-R3-51):
   `nohup caffeinate -dimsu target/r3-rt.sh > target/r3-rt.out 2>&1; echo "EXIT=$?" >> target/r3-rt.out`.
   Expected duration (from step 2: a bench run 489-502 s): builds about 25 min (unverified),
   6 wake runs about 20 s each (unverified), 6 bench runs about 50 min; **about 80 minutes** in
   all. Order: round 1 and 3 `base tree`, round 2 (and 4) `tree base`; in a round first the wake
   part of both sides, then the bench part of both sides. The stage log path
   `<copy>/<logs dir>e2e-wake.log` follows `scripts/ci/run.sh` (`logs target/ci/<run>/` in
   `last.txt`, one `<stage>.log` per stage; D253).
3. **Verdict**, exact command after `DONE rounds 1 2 3` (prints 9 `r3:` lines):
   ```bash
   med() { grep . | sort -n | awk '{a[NR]=$1} END { if (!NR) print "-"; else if (NR % 2) printf "%.2f\n", a[(NR+1)/2]; else printf "%.2f\n", (a[NR/2] + a[NR/2+1]) / 2 }'; }
   wk() { # SIDE ROLE KEY: valid round values, one per line
     local f
     for f in target/r3-rt/wake-"$1"-r*.log; do [ -f "$f" ] || continue
       [ "$1" = tree ] || grep -q '^stage e2e-wake PASS ' "${f%.log}-last.txt" 2>/dev/null || continue
       grep -q 'wake e2e: done events=' "$f" || continue
       grep -o "wake e2e: window=$2 .*" "$f" | head -1 | tr ' ' '\n' | sed -n "s/^$3=//p"
     done
   }
   ev() { local f; for f in target/r3-rt/wake-"$1"-r*.log; do [ -f "$f" ] && grep -o 'wake e2e: done events=[0-9]*' "$f" | head -1 | sed 's/.*=//'; done; }
   bk() { # SIDE KEY: valid round values of a bench key
     local f
     for f in target/r3-rt/bench-"$1"-r*-last.txt; do [ -f "$f" ] || continue
       awk -v k="$2" '$1 == "stage" && $2 == "bench" { v = ""; nv = 0
         for (i = 3; i <= NF; i++) { split($i, kv, "="); if (kv[1] == k) { v = kv[2]; sub(/(ms|MB)$/, "", v) }; if ($i == "latency=not-verified") nv = 1 }
         if (v != "" && !(nv && k ~ /^latency/)) print v }' "$f"
     done
   }
   {
     bi="$(wk base idle wakes)"; bb="$(wk base busy wakes)"; ti="$(wk tree idle wakes)"; tb="$(wk tree busy wakes)"
     n() { printf '%s\n' "$1" | grep -c .; }
     ok=ok
     [ "$(n "$bi")" -ge 2 ] && [ "$(n "$ti")" -ge 2 ] || ok=NOT-VERIFIED
     if [ "$ok" = ok ]; then
       [ "$bi" = "$bb" ] && [ "$(printf '%s\n' "$bi" | sort -n | head -1)" -ge 20 ] || ok=BASE-NOT-SWEEP
       [ -z "$(printf '%s\n' "$ti" | grep -v '^0$')" ] || ok=REGRESSION
     fi
     echo "r3: W1 idle-wakes base=$(printf '%s\n' "$bi" | med) [$(echo $bi)] tree=$(printf '%s\n' "$ti" | med) [$(echo $ti)] status=$ok"
     s=ok; [ "$(n "$tb")" -ge 2 ] && [ "$(printf '%s\n' "$tb" | med | cut -d. -f1)" -ge 20 ] || s=NOT-VERIFIED
     echo "r3: W2 busy-wakes base=$(printf '%s\n' "$bb" | med) tree=$(printf '%s\n' "$tb" | med) status=$s"
     echo "r3: W3 idle-redraws base=$(wk base idle redraws | med) tree=$(wk tree idle redraws | med) status=recorded"
     echo "r3: W4 idle-frames base=$(wk base idle frames | med) tree=$(wk tree idle frames | med) status=recorded"
     echo "r3: W5 events base=$(ev base | med) tree=$(ev tree | med) status=recorded"
     for row in mem latency-p50 latency-p99 latency-p999; do
       b="$(bk base "$row")"; t="$(bk tree "$row")"
       awk -v r="$row" -v b="$(printf '%s\n' "$b" | med)" -v t="$(printf '%s\n' "$t" | med)" \
           -v bn="$(n "$b")" -v tn="$(n "$t")" 'BEGIN {
         if (b == "-" || t == "-" || bn + 0 < 2 || tn + 0 < 2) { printf "r3: %s base=%s tree=%s limit=- rounds=%s/%s status=NOT-VERIFIED\n", r, b, t, bn, tn; exit }
         if (r == "mem") lim = b * 1.05; else if (r == "latency-p999") lim = b * 1.25; else lim = b * 1.15
         lim = sprintf("%.2f", lim) + 0
         printf "r3: %s base=%s tree=%s limit=%.2f rounds=%s/%s status=%s\n", r, b, t, lim, bn, tn, (t + 0 <= lim) ? "ok" : "REGRESSION" }'
     done
   } | tee target/r3-rt/verdict.txt
   grep -h '^fail bench ' target/r3-rt/bench-*-last.txt | awk '{print $4}' | sort | uniq -c > target/r3-rt/bench-fails.txt; cat target/r3-rt/bench-fails.txt
   ```
4. **Round 4.** Only if a line of `verdict.txt` says `NOT-VERIFIED`, once:
   `nohup caffeinate -dimsu target/r3-rt.sh 4 > target/r3-rt-4.out 2>&1; echo "EXIT=$?" >> target/r3-rt-4.out`,
   then the verdict command of item 3 again (it overwrites `verdict.txt` and `bench-fails.txt`).
   No other re-run.
5. **Stop conditions.** `W1` is not `ok`; `W2` is not `ok`; any `REGRESSION`; a row still
   `NOT-VERIFIED` after round 4; a driver exit other than 0 (the last `EXIT=` line of
   `target/r3-rt.out`, and of `target/r3-rt-4.out` when round 4 ran); `TIMEOUT`, `BUILD-FAILED`
   or `WAIT-EXHAUSTED` in `progress.txt`; any `END wake tree ... rc=` other than 0 in
   `progress.txt` (`grep -E '^END wake tree round [0-9]+ rc=[1-9]' target/r3-rt/progress.txt`
   prints a line; D-R3-48); a `fail bench` subject that appears for `tree` files and for no
   `base` file, i.e. this command prints a line:
   `comm -13 <(grep -h '^fail bench ' target/r3-rt/bench-base-*-last.txt | awk '{print $4}' | sort -u) <(grep -h '^fail bench ' target/r3-rt/bench-tree-*-last.txt | awk '{print $4}' | sort -u)`. On any of them **the developer stops before commit D (H-STOP of section 11) and
   reports `verdict.txt`, `bench-fails.txt`, `progress.txt`**. He does not re-run, edit code or
   judge the row; the coordinator's ruling line goes under the PERF.md table.
6. **Cleanup.** The developer removes nothing under `/tmp`. He reports this exact line for the
   owner: `printf 'rm -rf -- %s %s\n' "$(sed -n 1p target/r3-dirs.txt)" "$(sed -n 2p target/r3-dirs.txt)"`.

### 10.3 `docs/PERF.md`

One section appended after the last line of the file; nothing above it is edited. Exact shape
(the developer fills each `<...>` from `target/r3-rt/verdict.txt`, `progress.txt`,
`bench-fails.txt`; nothing else is typed). Sources of the placeholders (D-R3-57):

| Placeholder | Source |
|---|---|
| `<YYYY-MM-DD of the run>` | the date field of the `BEGIN` line of `target/r3-rt/progress.txt` |
| commit A `<short sha>` | `git rev-parse --short "$(cat target/r3-commit-a.txt)"` |
| commit B `<short sha>` | `git rev-parse --short HEAD` (step 10 runs on commit B) |
| `<3\|4>` | `3`, or `4` when round 4 ran (10.2 item 4) |
| load1 `<min>-<max>` | `grep '^START ' target/r3-rt/progress.txt \| sed 's/.* load=\([^ ]*\) .*/\1/' \| sort -n \| sed -n '1p;$p'` (first line min, last line max) |
| `cores=<n>` | the `cores=` value of the first `START` line |
| wake table, row "idle-window wakes" | `base=` median, the bracket after it, `tree=` median, the bracket after it, `status=` of the `r3: W1` line |
| wake table, rows 2 to 5 | `base=`, `tree=` and `status=` of the `r3: W2` .. `r3: W5` lines, in order |
| bench table, rows mem .. latency-p999 | `base=`, `tree=`, `limit=`, `rounds=` and `status=` of the `r3: mem` .. `r3: latency-p999` lines |
| Bench stage failures | the lines of `target/r3-rt/bench-fails.txt`, joined with `; `, or the word `none` when the file is empty |

A row whose verdict status is `NOT-VERIFIED` is written with `-` in each median cell and in the
limit cell, and Status `NOT VERIFIED` (D-R2-73, D-R3-57); its valid-rounds cell is still
`<bn>/<tn>`. The coordinator-ruling line of such a row is required (10.2 item 5).

```markdown

## Refactor step 3 (the wakeup carries a PaneId, <YYYY-MM-DD of the run>)

Machine and rule: as "Refactor step 2"; load rule D-R0-26a (no load wait, load1 recorded,
no concurrent cargo / rustc). Sides: base = commit A `<short sha>` (wake probe on the old sweep),
tree = commit B `<short sha>`; same session, <3|4> alternating rounds, medians. load1 at START
<min>-<max>, cores=<n>.

### Pane wakeups in a two-window run (`just e2e-wake`, 5 s span, 100 echo lines in one window)

| Row | Base median [rounds] | Tree median [rounds] | Status |
|---|---|---|---|
| idle-window wakes | <b> [<..>] | <t> [<..>] | <status> |
| busy-window wakes | <b> | <t> | <status> |
| idle-window redraws | <b> | <t> | recorded |
| idle-window frames | <b> | <t> | recorded |
| wakeup events | <b> | <t> | recorded |

### Bench keys, base vs tree

| Row | Base median | Tree median | Limit | Valid rounds | Status |
|---|---|---|---|---|---|
| mem (MB) | <b> | <t> | <l> | <bn>/<tn> | <status> |
| latency-p50 (ms) | <b> | <t> | <l> | <bn>/<tn> | <status> |
| latency-p99 (ms) | <b> | <t> | <l> | <bn>/<tn> | <status> |
| latency-p999 (ms) | <b> | <t> | <l> | <bn>/<tn> | <status> |
| I1..I4, M1..M3 | - | - | - | - | NOT MEASURED (baseline.sh M2 hang, D-R2-88; D-R3-26) |

Bench stage failures (count, subject): <the lines of bench-fails.txt, or "none">.
<one line "Coordinator ruling <date> on <row>: <text>" per row that is not ok or recorded; else nothing>
```

---

## 11. Order of steps

Preconditions (any that fails: stop and report):

- **P-1** `git rev-parse --short HEAD` prints `d906e07` and `git log -1 --format=%s` prints
  `docs: step 2 part B, measurements`. That commit is **BASE**.
- **P-2** `git status --short` prints exactly these 4 lines (D-R3-47):
  ```
   M .gitignore
  ?? docs/specs/refactor-handoff.md
  ?? docs/specs/refactor-step1-progress.md
  ?? docs/specs/refactor-step3.md
  ```
- **P-3** `git worktree list | wc -l | tr -d ' '` prints `1`; `cargo nextest --version | head -1`
  prints `cargo-nextest 0.9.152`; `test -x target/r2-list.sh && echo ok` prints `ok`.
- **P-4** every anchor of 4.2, 4.3, 4.4 (the `main.rs` line), 4.6, 4.7, 5.1 (B1..B13), 5.2, 5.3
  (W1..W3), 5.4, 5.5 and 5.8 is found exactly as often as stated (once, unless the text says
  otherwise). The anchors that Part A creates (B9..B13, the 5.4 test end, the two 5.5 MAP.md
  lines of 4.7, the 5.5 `ci.md` row 29 and `justfile` comment line of 4.6, the 5.8 test end) exist only after commit A and are counted in step 6, before
  the Part B edits.
- **P-5** `git config --get core.hooksPath; ls .git/hooks | grep -v '\.sample$'` prints nothing.
- **P-6** holds (D-R3-61): the owner approved, for step 3, "commit review-dan sonra lokal edilir,
  push yoxdur" (answer "Beli, bashlasin (Recommended)", relayed by the coordinator on
  2026-12-04). Each commit is made locally after the Opus review of its staged diff says PASS,
  with no push and no trailer. The developer runs the staging block of 13.x, stops and hands
  off; the coordinator runs the commit block of 13.x after the review PASS (the procedure of
  `docs/specs/refactor-handoff.md`, "Recipes").

The coordinator line `go ci full` (D-R3-51) means the owner is at the Mac with the display awake
for the run. The developer starts the `just ci full` of AC-0 and of AC-10 only after that line,
and the driver of 10.2 only after the line `run measurements`.

Execution order (D-R3-83, owner request: all code first, heavy gates once): Parts A and B run
only the fast gates before their commits: `just fmt-check`, the builds (`cargo check` of AC-1 /
AC-7, `just clippy`, the release build of AC-6 / AC-13), the listings (AC-2 / AC-8, compile only)
and `just ci fast` (`fmt-check`, `clippy-fast`, `test-unit`: 30-60 s per `docs/specs/ci.md:131`),
plus `arch_rules` (21 tests). Part A also runs AC-4 (the single stage `e2e-wake`, D-R3-84). The `test` stage (3-5 min,
`docs/specs/ci.md:98`), every other `e2e-*` run, `wanderer-hook-guard`, the bench stages, the `SS` run and the driver of 10.2 run only in
step 9, once, on the final tree. Commit A's `test` stage is not run on its own: commit B's
`test` stage contains every commit A test.

| # | Step | Done when |
|---|---|---|
| 1 | Live-app listing `before` (19.1) | file written |
| 2 | AC-0 (BASE capture); its `just ci full` after the line `go ci full` | as AC-0 |
| 2a | Live-app check `after-1` | `cmp` exits 0 |
| 3 | Part A edits 4.1..4.7, then `cargo fmt --all` | `just fmt-check` exits 0; `git status --short` prints exactly the 14 lines of block S-A below (D-R3-57) |
| 4 | Gates of Part A: AC-1, AC-2, AC-3, AC-4, AC-5, AC-6 (D-R3-83, D-R3-84; the only `just ci full` is the single stage `e2e-wake` of AC-4) | as stated |
| 4a | Live-app check `after-2` | `cmp` exits 0 |
| 5 | Hand-off of Part A; the staging block of 13.1; stop. The coordinator has the staged diff reviewed and, after review PASS, runs the commit block of 13.1 (P-6) | commit A exists; `target/r3-commit-a.txt` holds its sha |
| 6 | The Part-A-created anchor counts (P-4); Part B edits 5.1..5.8, then `cargo fmt --all` | `just fmt-check` exits 0; `git status --short` prints exactly the 15 lines of block S-B below (16 when a D-R3 ruling was recorded in this spec after commit A, the test of D-R3-53: then ` M docs/specs/refactor-step3.md` follows ` M docs/specs/ci.md` and precedes ` M justfile`) |
| 7 | Item 0: the T-KEY red check (block R-KEY below, D-R3-73), then the live-app check `after-red` (19.1); then the fast gates of Part B: AC-7, AC-8, AC-9, the fast part of AC-10, the fast part of AC-12, AC-13 (D-R3-83; no `just ci full`) | every R-KEY line prints its expected value; `cmp` exits 0; the rest as stated |
| 7a | Live-app check `after-3` | `cmp` exits 0 |
| 8 | Hand-off of Part B; the staging block of 13.2; stop. After review PASS the coordinator runs the commit block of 13.2 | commit B exists |
| 9 | Final heavy block on the committed tree (D-R3-83), each gate once: after the line `go ci full`, the full part of AC-10 (`caffeinate -dimsu just ci full`; its `e2e-wake` stage runs T-WAKE and T-KEY), then AC-11, then the full part of AC-12; then, after the coordinator's `run measurements`, 10.2 items 1 to 5 (the driver `r3-rt`, AC-14); then the final-block report to the coordinator (the outputs of AC-10, AC-11, AC-12, AC-14 named there) | every gate as stated; any failure: H-STOP below |
| 9a | Live-app check `after-4` | `cmp` exits 0 |
| 10 | 10.3 PERF.md, section 17 of this spec, AC-15, section 8 item 1 W-1 and W-2 (`0`, `0`); report the rm line (10.2 item 6) | as stated |
| 11 | Hand-off of Part C; the staging block of 13.4; stop. After review PASS the coordinator runs the commit block of 13.4 | commit D exists |

**H-STOP (D-R3-83).** A heavy gate of step 9 that fails (a stop of AC-10, AC-11 or AC-12, or of
10.2 item 5): the developer stops, reports the failing output and the files named in that gate,
and changes nothing. The coordinator rules the fix: its exact edits, the counts it changes, and
whether it lands as **(a)** a fix-up amend of commit B or **(b)** a new **commit C** (13.3).
The developer then:

1. makes exactly the ruled edits, `cargo fmt --all`, and runs the fast gates of step 7 (without
   R-KEY unless the ruling names it) with the counts of the ruling;
2. runs the staging block of 13.3 with the paths the ruling names; stops; the coordinator has the
   staged diff reviewed and, after review PASS, runs the 13.3 commit block of the ruled form
   (a) or (b);
3. moves the artifacts of the failed try aside, with `n` = 1 for the first fix, 2 for the
   second, and so on (exactly):
   ```bash
   n=1; mkdir target/r3-final-try$n && for x in target/r3-b-artifacts/ci-full-last.txt target/r3-b-artifacts/loadavg-ci-full.txt target/r3-b-artifacts/e2e-sound-rerun.txt target/r3-b-artifacts/loadavg-e2e-sound-rerun.txt target/r3-b-artifacts/e2e-wake.log target/r3-b-artifacts/ss-tests.txt target/r3-rt target/r3-rt.out target/r3-rt-4.out target/r3-dirs.txt; do if [ -e "$x" ]; then mv "$x" target/r3-final-try$n/; fi; done; ls target/r3-final-try$n
   ```
4. runs step 9 again from its start (after a new `go ci full`); a second failure is H-STOP again.

Block S-A (`git status --short` after step 3):

```
 M .gitignore
 M crates/inkterm-app/src/app.rs
 M crates/inkterm-app/src/win/mod.rs
 M crates/inkterm-app/tests/it/hook_guard.rs
 M crates/inkterm-app/tests/it/main.rs
 M docs/MAP.md
 M docs/specs/ci.md
 M justfile
 M scripts/ci/run.sh
?? crates/inkterm-app/src/win/wake_e2e.rs
?? crates/inkterm-app/tests/it/wake_e2e.rs
?? docs/specs/refactor-handoff.md
?? docs/specs/refactor-step1-progress.md
?? docs/specs/refactor-step3.md
```

Block S-B (`git status --short` after step 6):

```
 M .gitignore
 M ARCHITECTURE.md
 M crates/inkterm-app/src/app.rs
 M crates/inkterm-app/src/win/events.rs
 M crates/inkterm-app/src/win/mod.rs
 M crates/inkterm-app/src/win/panes.rs
 M crates/inkterm-app/tests/it/hook_guard.rs
 M crates/inkterm-app/tests/it/wake_e2e.rs
 M docs/MAP.md
 M docs/STACK.md
 M docs/specs/ci.md
 M justfile
?? crates/inkterm-app/src/win/key_e2e.rs
?? docs/specs/refactor-handoff.md
?? docs/specs/refactor-step1-progress.md
```

Block R-KEY (step 7 item 0, D-R3-73): it shows that T-KEY can fail. Run after the Part B edits and
`cargo fmt --all` of step 6 and before AC-7, exactly these lines; the comment after `#` is the
expected output:

```bash
cp crates/inkterm-app/src/app.rs target/r3-red-app.rs
grep -c '^        WindowEvent::KeyboardInput { .. } | WindowEvent::Ime(_) => Marks::Focused,$' crates/inkterm-app/src/app.rs   # 1
sed -i '' 's/^        WindowEvent::KeyboardInput { \.\. } | WindowEvent::Ime(_) => Marks::Focused,$/        WindowEvent::Ime(_) => Marks::Focused,/' crates/inkterm-app/src/app.rs
grep -c '^        WindowEvent::Ime(_) => Marks::Focused,$' crates/inkterm-app/src/app.rs   # 1
caffeinate -dimsu cargo test --locked --offline -p inkterm-app --features e2e-hooks --test it -- --ignored --nocapture --test-threads=1 wake_e2e::a_key_marks_only_the_focused_pane > target/r3-red-tkey.txt 2>&1; echo "rc=$?"   # rc=101
grep -o 'other_marks=[0-9]*' target/r3-red-tkey.txt | sed 's/.*=//' | sort -u   # one line, >= 1 (the value appears twice: the println and the panic message)
grep -c 'the key marked the other pane' target/r3-red-tkey.txt   # >= 1
cp target/r3-red-app.rs crates/inkterm-app/src/app.rs && cmp target/r3-red-app.rs crates/inkterm-app/src/app.rs && echo restored   # restored
```

The temporary edit of `app.rs` is allowed only here (the `KeyboardInput` arm then falls to
`_ => Marks::Every`, so the key marks the other pane too). Any other output of any line is a
stop: the original is restored with the last line and the stop is reported. The developer copies
`target/r3-red-tkey.txt` into the Part B hand-off, then runs the live-app check `after-red`. The
message `the key marked the other pane` is the T-KEY assertion text of 5.4.

Nothing is committed between the steps of one part. A live-app step is never skipped.

---

## 12. Acceptance criteria

Every cargo command that builds, checks, tests, lints or lists is written in full below and
carries `--locked --offline` (D-R3-55); `cargo fmt --all` and `cargo nextest --version` take
neither flag (they resolve and fetch nothing) and are written as shown.
`BASE=d906e07`: every command that uses `$BASE` runs in the same shell call as the assignment
`BASE=d906e07`, and every command that uses `${U[@]}` in the same shell call as the `U=(...)`
line of section 8 item 1.

Shared shell definitions used below: every shell call that uses `X` or `SS` first runs that
definition line of this block in the same call.

```bash
X='^(bench|bench-wanderer|bench-mark|bench-sidebar|bench-stroke-gpu) '      # the five absolute-number bench stages (D-R3-50)
SS() { cargo test -p inkterm-mux --locked --offline 2>&1 | grep '^test result'; cargo test -p inkterm-mux-proto --locked --offline 2>&1 | grep '^test result'; cargo test -p inkterm-term --lib --locked --offline -- tests::mirror tests::pty 2>&1 | grep '^test result'; }   # section 8 item 3
```

- **AC-0 BASE capture (before the first edit).** In this order:
  1. `test ! -e target/r3-base-artifacts && echo ok` prints `ok` (else stop).
  2. `target/r2-list.sh target/r3-base-artifacts lib` prints exactly
     `default tests=1811 ignored=50`, `e2e tests=768 ignored=55`, `soak tests=672 ignored=3`.
  3. `just ci fast; cp target/ci/last.txt target/r3-base-artifacts/ci-fast-last.txt`; the file
     has `stage test-unit PASS ... passed=1128 failed=0 ignored=4 runner=nextest`.
  4. After the line `go ci full` (D-R3-51):
     `caffeinate -dimsu just ci full; cp target/ci/last.txt target/r3-base-artifacts/ci-full-last.txt; /usr/sbin/sysctl -n vm.loadavg > target/r3-base-artifacts/loadavg-ci-full.txt`.
     The file has `stage test PASS ... passed=1766 failed=0 ignored=50` and
     `stage wanderer-hook-guard PASS ... passed=12 failed=0 ignored=0`, and
     `awk '$1=="stage"{print $2, $3}' target/r3-base-artifacts/ci-full-last.txt | grep -Ev "$X" | grep -v ' PASS$'`
     prints exactly `e2e-hotkey SKIP` (D119 default SKIP, `docs/specs/ci.md:114`, D252; every
     other stage except the five bench stages is `PASS`; D-R3-72), or exactly the two lines
     `e2e-sound FAIL` and `e2e-hotkey SKIP` (in this order); then item 4a runs (D-R3-82).
     4a. `e2e-sound` is a real-device stage (`src/sound.rs:1174`, the real audio device;
     D-R3-82). Only when the check above printed `e2e-sound FAIL`, rerun that one stage once,
     right away, with exactly:
     `caffeinate -dimsu just ci full e2e-sound; cp target/ci/last.txt target/r3-base-artifacts/e2e-sound-rerun.txt; /usr/sbin/sysctl -n vm.loadavg > target/r3-base-artifacts/loadavg-e2e-sound-rerun.txt`.
     `awk '$1=="stage"{print $2, $3}' target/r3-base-artifacts/e2e-sound-rerun.txt` prints
     exactly `e2e-sound PASS` or exactly `e2e-sound FAIL` (anything else: stop). Then, in every
     case (rerun or not), write BASE's final `e2e-sound` status:
     ```bash
     if test -f target/r3-base-artifacts/e2e-sound-rerun.txt; then f=target/r3-base-artifacts/e2e-sound-rerun.txt; else f=target/r3-base-artifacts/ci-full-last.txt; fi; awk '$1=="stage" && $2=="e2e-sound"{print $2, $3}' "$f" > target/r3-base-artifacts/e2e-sound-final.txt; cat target/r3-base-artifacts/e2e-sound-final.txt
     ```
     It prints exactly `e2e-sound PASS` (item 4 satisfied) or exactly `e2e-sound FAIL`. On
     `e2e-sound FAIL` the Part A hand-off records the line
     `e2e-sound NOT VERIFIED (audio device, machine state)` with the content of
     `loadavg-e2e-sound-rerun.txt`, and the developer continues; item 4 then accepts exactly
     `e2e-sound FAIL` plus `e2e-hotkey SKIP`. The five bench stages are
     absolute-number gates (D-R0-26a (4)): their status lines
     (`awk '$1=="stage"{print $2, $3}' target/r3-base-artifacts/ci-full-last.txt | grep -E "$X"`),
     their `fail` subjects
     (`grep -E '^fail (bench|bench-wanderer|bench-mark|bench-sidebar|bench-stroke-gpu) ' target/r3-base-artifacts/ci-full-last.txt | awk '{print $2, $4}' | sort -u`)
     and `loadavg-ci-full.txt` go into the Part A hand-off as the BASE reference, marked NOT
     VERIFIED; they never stop the work (D-R3-50).
  5. `SS > target/r3-base-artifacts/ss-tests.txt` (3 `test result` lines or more, in the order of
     the three commands).
  6. `cargo build --release --locked --offline -q -p inkterm-app --bin inkterm && cp target/release/inkterm target/r3-base-artifacts/inkterm-release`.
  Any other number, or any other stage that is not `PASS` (beyond `e2e-hotkey SKIP` and the
  `e2e-sound` rule of item 4a): stop and report.
- **AC-1 (A) Builds clean.** Each of these three lines prints `rc=0` and then `0`:
  ```bash
  cargo check --locked --offline -p inkterm-app --all-targets > target/r3-check-default.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r3-check-default.txt
  cargo check --locked --offline -p inkterm-app --all-targets --features e2e-hooks > target/r3-check-e2e.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r3-check-e2e.txt
  cargo check --locked --offline -p inkterm-app --all-targets --features soak > target/r3-check-soak.txt 2>&1; echo "rc=$?"; grep -c '^warning' target/r3-check-soak.txt
  ```
  and `just clippy` exits 0 (its three lines carry `--locked --offline`, `justfile:83-85`).
- **AC-2 (A) Listings.** `target/r2-list.sh target/r3-a-artifacts lib` prints
  `default tests=1812 ignored=50`, `e2e tests=770 ignored=56`, `soak tests=672 ignored=3`.
  `diff target/r3-base-artifacts/list-default.txt target/r3-a-artifacts/list-default.txt | grep '^[<>]'`
  prints exactly `> inkterm-app hook_guard::default_build_has_no_wake_e2e_hook`; the same
  command for `list-e2e.txt` prints exactly that line and
  `> inkterm-app wake_e2e::a_pane_wakeup_serves_its_window`, in this order; for `list-soak.txt`
  it prints nothing.
- **AC-3 (A) Fast gate (D-R3-83).** `just ci fast; cp target/ci/last.txt target/r3-a-artifacts/ci-fast-last.txt`:
  every stage `PASS`; the file has `stage test-unit PASS ... passed=1128 failed=0 ignored=4
  runner=nextest`. Part A runs no other `just ci full` than the `e2e-wake` stage of AC-4
  (D-R3-84): commit A's `test` and `wanderer-hook-guard` are covered in step 9 (commit B's
  `test passed=1773` contains every commit A test; `wanderer-hook-guard passed=14` contains the
  commit A guard).
- **AC-4 (A) The probe sees the sweep (before commit A; D-R3-84).** No `go ci full` line is
  needed for it:
  ```bash
  caffeinate -dimsu just ci full e2e-wake; cp target/ci/last.txt target/r3-a-artifacts/ci-wake-last.txt
  awk '$1=="stage" && $2=="e2e-wake"{print $2, $3}' target/r3-a-artifacts/ci-wake-last.txt              # e2e-wake PASS
  grep -o '^stage e2e-wake PASS .* passed=[0-9]*' target/r3-a-artifacts/ci-wake-last.txt | sed 's/.*passed=//'   # 1
  log="$(awk '$1 == "logs" { print $2 }' target/r3-a-artifacts/ci-wake-last.txt)e2e-wake.log"
  grep -o 'wake e2e: window=busy wakes=[0-9]*' "$log" | sed 's/.*=//'     # b: one line, b >= 20
  grep -o 'wake e2e: window=idle wakes=[0-9]*' "$log" | sed 's/.*=//'     # i: one line, i = b
  grep -o 'wake e2e: done events=[0-9]*' "$log" | wc -l | tr -d ' '       # 1
  cp "$log" target/r3-a-artifacts/e2e-wake.log
  ```
  Any other output (`i < 20`, `i != b`, a stage other than `e2e-wake PASS`, `passed` other than
  `1`): stop before commit A and report (the probe does not see the sweep).
- **AC-5 (A) `arch_rules`.** Section 9 command: `running 21 tests`, `21 passed`.
- **AC-6 (A) Default build unchanged, WP-SS untouched.**
  `cargo build --release --locked --offline -q -p inkterm-app --bin inkterm`, then
  `diff <(strings - target/r3-base-artifacts/inkterm-release | grep -E '^INKTERM_[A-Z0-9_]+$' | sort -u) <(strings - target/release/inkterm | grep -E '^INKTERM_[A-Z0-9_]+$' | sort -u)`
  prints nothing and `strings - target/release/inkterm | grep -c 'wake e2e'` prints `0`;
  `strings - target/release/inkterm | grep -c 'INKTERM_WAKE_E2E\|INKTERM_KEY_E2E'` prints `0`
  (D-R3-78).
  Section 8 item 1 W-1 and W-2 print `0` and `0`; section 8 item 2 prints `1`, `1`, `1`.
  `git diff "$BASE" --name-only | LC_ALL=C sort` (working tree, before commit A) prints exactly
  these 9 lines (the 8 tracked Part A paths and `.gitignore`, modified at BASE and never staged):
  ```
  .gitignore
  crates/inkterm-app/src/app.rs
  crates/inkterm-app/src/win/mod.rs
  crates/inkterm-app/tests/it/hook_guard.rs
  crates/inkterm-app/tests/it/main.rs
  docs/MAP.md
  docs/specs/ci.md
  justfile
  scripts/ci/run.sh
  ```
- **AC-7 (B) Builds clean.** The three lines of AC-1 (they overwrite the three files) each print
  `rc=0` and `0`; `just clippy` exits 0.
- **AC-8 (B) Listings.** `target/r2-list.sh target/r3-b-artifacts lib` prints
  `default tests=1818 ignored=50`, `e2e tests=777 ignored=57`, `soak tests=677 ignored=3`.
  For each `n` of `default`, `e2e`, `soak`,
  `diff target/r3-a-artifacts/list-$n.txt target/r3-b-artifacts/list-$n.txt | grep '^[<>]'`
  prints exactly these 5 lines for `soak`:
  ```
  > inkterm-app app::tests::an_input_method_event_marks_only_the_focused_pane
  > inkterm-app app::tests::other_window_events_mark_every_pane_and_a_redraw_marks_none
  > inkterm-app app::tests::pane_waker_posts_its_pane_id_once_until_taken
  > inkterm-app app::tests::wake_owner_is_the_window_that_holds_the_pane
  > inkterm-app app::tests::wake_owner_of_a_pane_no_window_holds_is_none
  ```
  for `default` these 5 lines followed by
  `> inkterm-app hook_guard::default_build_has_no_key_e2e_hook` (6 lines), and for `e2e` these 6
  lines followed by `> inkterm-app wake_e2e::a_key_marks_only_the_focused_pane` (7 lines).
- **AC-9 (B) The code is the spec's.**
  `grep -rn 'UserEvent::Wakeup' crates/inkterm-app/src | grep -v '///' | grep -vc 'Wakeup('`
  prints `0` (D-R3-45; the doc comment of `pane_waker` names the variant without a pattern);
  `grep -rc 'fn process_events\|fn pane_events(&mut self, el' crates/inkterm-app/src | grep -vc ':0$'`
  prints `0`; `grep -c 'pane_waker(' crates/inkterm-app/src/win/mod.rs crates/inkterm-app/src/win/panes.rs`
  prints `crates/inkterm-app/src/win/mod.rs:1` and `crates/inkterm-app/src/win/panes.rs:1`;
  `grep -c 'fn process_pane_events' crates/inkterm-app/src/win/events.rs` prints `1`;
  `grep -c 'if !matches!(event, WindowEvent::RedrawRequested) {' crates/inkterm-app/src/app.rs`
  prints `0`; `grep -c '^        mark_snapshots(r, snapshot_marks(&event));$' crates/inkterm-app/src/app.rs`
  prints `1`; `grep -c '^fn mark_snapshots(w: &mut Win, marks: Marks) {$' crates/inkterm-app/src/app.rs`
  prints `1`; `grep -c 'match snapshot_marks(&event) {' crates/inkterm-app/src/app.rs` prints
  `0` (D-R3-85); `grep -c 'key_e2e::note_mark(' crates/inkterm-app/src/app.rs` prints `2`;
  `test -f crates/inkterm-app/src/win/key_e2e.rs && echo ok` prints `ok`;
  `git diff "$(cat target/r3-commit-a.txt)" --name-only | LC_ALL=C sort` prints exactly
  these 12 lines (D-R3-53, D-R3-77), plus the line `docs/specs/refactor-step3.md` after
  `docs/specs/ci.md` only when a D-R3 ruling was recorded in this spec after commit A (the test of D-R3-53):
  ```
  .gitignore
  ARCHITECTURE.md
  crates/inkterm-app/src/app.rs
  crates/inkterm-app/src/win/events.rs
  crates/inkterm-app/src/win/mod.rs
  crates/inkterm-app/src/win/panes.rs
  crates/inkterm-app/tests/it/hook_guard.rs
  crates/inkterm-app/tests/it/wake_e2e.rs
  docs/MAP.md
  docs/STACK.md
  docs/specs/ci.md
  justfile
  ```
- **AC-10 (B) Gates.** Fast part (step 7): `just ci fast; cp target/ci/last.txt target/r3-b-artifacts/ci-fast-last.txt`:
  every stage `PASS`; `test-unit passed=1133 failed=0 ignored=4`. Full part (step 9, on the
  committed tree, D-R3-83), after the line `go ci full` (D-R3-51):
  `caffeinate -dimsu just ci full; cp target/ci/last.txt target/r3-b-artifacts/ci-full-last.txt; /usr/sbin/sysctl -n vm.loadavg > target/r3-b-artifacts/loadavg-ci-full.txt`.
  `test passed=1773 failed=0 ignored=50`; `wanderer-hook-guard passed=14`; `e2e-wake passed=2`.
  Stages `bench`, `bench-wanderer`, `bench-mark`, `bench-sidebar`, `bench-stroke-gpu` are
  absolute-number gates (D-R0-26a (4)). A status or `fail bench` subject differing from BASE is
  recorded in the hand-off as NOT VERIFIED with loadavg, and the developer continues. Every other
  stage except `e2e-sound` must match BASE exactly, or stop (D-R3-50); `e2e-sound` follows the
  rule after the block (D-R3-82). The commands:
  ```bash
  X='^(bench|bench-wanderer|bench-mark|bench-sidebar|bench-stroke-gpu) '
  diff <(awk '$1=="stage"{print $2, $3}' target/r3-base-artifacts/ci-full-last.txt | grep -Ev "$X" | grep -v '^e2e-sound ') <(awk '$1=="stage"{print $2, $3}' target/r3-b-artifacts/ci-full-last.txt | grep -Ev "$X" | grep -v '^e2e-sound ') | grep '^[<>]'
  #   prints exactly: > e2e-wake PASS          (anything else: stop; `e2e-hotkey SKIP` is on both sides, D-R3-72)
  diff target/r3-base-artifacts/e2e-sound-final.txt <(awk '$1=="stage" && $2=="e2e-sound"{print $2, $3}' target/r3-b-artifacts/ci-full-last.txt)
  #   prints nothing: e2e-sound equals BASE's final status (D-R3-82); otherwise the rerun below
  diff <(awk '$1=="stage"{print $2, $3}' target/r3-base-artifacts/ci-full-last.txt | grep -E "$X") <(awk '$1=="stage"{print $2, $3}' target/r3-b-artifacts/ci-full-last.txt | grep -E "$X")
  diff <(grep -E '^fail (bench|bench-wanderer|bench-mark|bench-sidebar|bench-stroke-gpu) ' target/r3-base-artifacts/ci-full-last.txt | awk '{print $2, $4}' | sort -u) <(grep -E '^fail (bench|bench-wanderer|bench-mark|bench-sidebar|bench-stroke-gpu) ' target/r3-b-artifacts/ci-full-last.txt | awk '{print $2, $4}' | sort -u)
  #   the last two outputs and both loadavg-ci-full.txt files go into the final-block report (step 9), marked NOT VERIFIED
  ```
  The `e2e-sound` rule (D-R3-82): when the `e2e-sound-final.txt` diff above printed anything,
  rerun that one stage once, right away, with exactly
  `caffeinate -dimsu just ci full e2e-sound; cp target/ci/last.txt target/r3-b-artifacts/e2e-sound-rerun.txt; /usr/sbin/sysctl -n vm.loadavg > target/r3-b-artifacts/loadavg-e2e-sound-rerun.txt`,
  then `awk '$1=="stage"{print $2, $3}' target/r3-b-artifacts/e2e-sound-rerun.txt` prints
  exactly `e2e-sound PASS` or exactly `e2e-sound FAIL` (anything else: stop). With
  `cat target/r3-base-artifacts/e2e-sound-final.txt` as BASE:

  | BASE final | Tree (first run, else the rerun) | Result |
  |---|---|---|
  | `e2e-sound PASS` | `e2e-sound PASS` | pass |
  | `e2e-sound PASS` | `e2e-sound FAIL` after the rerun | **stop** and report |
  | `e2e-sound FAIL` | `e2e-sound FAIL` | continue; the final-block report records `e2e-sound NOT VERIFIED (audio device, machine state)` with target/r3-base-artifacts/loadavg-e2e-sound-rerun.txt and target/r3-b-artifacts/loadavg-ci-full.txt |
  | `e2e-sound FAIL` | `e2e-sound PASS` | pass; the final-block report notes that BASE failed |

- **AC-11 (B, step 9) Only the pane's window is served.** Right after the full part of AC-10:
  ```bash
  log="$(awk '$1 == "logs" { print $2 }' target/r3-b-artifacts/ci-full-last.txt)e2e-wake.log"
  grep -o 'wake e2e: window=busy wakes=[0-9]*' "$log" | sed 's/.*=//'     # b: one line, b >= 20
  grep -o 'wake e2e: window=idle wakes=[0-9]*' "$log" | sed 's/.*=//'     # one line: 0
  grep -o 'key e2e: focused_marks=[0-9]* other_marks=[0-9]*' "$log"       # one line (D-R3-68)
  grep -o 'key e2e: focused_marks=[0-9]*' "$log" | sed 's/.*=//'          # f: one line, f >= 1
  grep -o 'other_marks=[0-9]*' "$log" | sed 's/.*=//'                    # one line: 0
  grep -o 'key e2e: error=[a-z-]*' "$log" | wc -l | tr -d ' '              # 0
  cp "$log" target/r3-b-artifacts/e2e-wake.log
  ```
  This is the real-path check of 5.6 (T-KEY, D-R3-66): a key typed into pane 1 of a two-pane
  window changes pane 2's mark count by 0 and pane 1's by at least 1.
- **AC-12 (B) WP-SS compatibility.** Fast part (step 7): section 8 item 1 W-1 and W-2 print `0`
  and `0`; section 8 item 2 prints `1`, `1`, `1`. Full part (step 9, after AC-11, D-R3-83):
  `SS > target/r3-b-artifacts/ss-tests.txt; diff <(sed -E 's/finished in [0-9.]+s//' target/r3-base-artifacts/ss-tests.txt) <(sed -E 's/finished in [0-9.]+s//' target/r3-b-artifacts/ss-tests.txt)`
  prints nothing; `grep -c '^stage bench-session-prov PASS ' target/r3-b-artifacts/ci-full-last.txt`
  prints `1`.
- **AC-13 (B) `arch_rules` and default build.** As AC-5 and the two `strings` checks of AC-6;
  and `strings - target/release/inkterm | grep -c 'key e2e'` prints `0` and
  `strings - target/release/inkterm | grep -c 'INKTERM_WAKE_E2E\|INKTERM_KEY_E2E'` prints `0`
  (D-R3-78) (after the AC-6 `cargo build` line is run again on the Part B tree).
- **AC-14 (C, step 9) Measurement.** `target/r3-rt/verdict.txt` has 9 `r3:` lines; `W1` and `W2` are
  `status=ok`; no `REGRESSION`; no `NOT-VERIFIED` (or a coordinator ruling per such row).
- **AC-15 (C) Record.** `grep -c '^### R3-REC-[123] ' docs/specs/refactor-step3.md` prints `3` and
  `grep -c '<' <(sed -n '/^## 17\. Results/,/^## 18\. Rollback/p' docs/specs/refactor-step3.md)`
  prints `0` (no placeholder left); `grep -c '^## Refactor step 3 ' docs/PERF.md` prints `1`; `git diff HEAD --name-only | LC_ALL=C sort` prints `.gitignore`, `docs/PERF.md`,
  `docs/specs/refactor-step3.md`.
- **AC-16 (all parts) Live app.** Every `cmp` of 19.1 exits 0.

---

## 13. Commits

Three commits (A, B, D), four when a heavy-gate fix lands as commit C (H-STOP, D-R3-83), local
only: no push, no trailer of any kind; never staged: `.gitignore`,
`docs/specs/refactor-step1-progress.md`, `docs/specs/refactor-handoff.md` (D-R3-47), anything
under `target/`. No `git add -A`, `git add .` or `git commit -a`. Each lands only after its
acceptance criteria are met and the independent review of its staged diff against this spec says
PASS (P-6, D-R3-61). Each subsection has a **staging block** (the developer runs it, checks its
output, then stops and hands off) and a **commit block** (the coordinator runs it after the
review PASS; every line of it, in order).

### 13.1 Commit A

Staging block:

```bash
git add -- crates/inkterm-app/src/win/wake_e2e.rs crates/inkterm-app/src/win/mod.rs crates/inkterm-app/src/app.rs crates/inkterm-app/tests/it/wake_e2e.rs crates/inkterm-app/tests/it/main.rs crates/inkterm-app/tests/it/hook_guard.rs justfile scripts/ci/run.sh docs/specs/ci.md docs/MAP.md docs/specs/refactor-step3.md
git diff --cached --name-only | LC_ALL=C sort
```

The second command prints exactly these 11 lines (anything else: stop, nothing is committed):

```
crates/inkterm-app/src/app.rs
crates/inkterm-app/src/win/mod.rs
crates/inkterm-app/src/win/wake_e2e.rs
crates/inkterm-app/tests/it/hook_guard.rs
crates/inkterm-app/tests/it/main.rs
crates/inkterm-app/tests/it/wake_e2e.rs
docs/MAP.md
docs/specs/ci.md
docs/specs/refactor-step3.md
justfile
scripts/ci/run.sh
```

Commit block:

```bash
git commit -F - <<'EOF'
test: step 3 part A, wake probe and e2e-wake stage

Add the wake probe (INKTERM_WAKE_E2E=two-windows, e2e-hooks only): a
hidden run opens a second window, types an echo loop into the first
window's shell and reports per window the pane wakeups it was served,
its redraw events and its frames over 5 s.

tests/it gains wake_e2e (real binary, real PTYs, real event loop) and
hook_guard checks that a default build carries no trace of the probe.
New recipe e2e-wake, a full ci stage. docs/MAP.md lists both files.

No behaviour change: every wakeup still sweeps every window, and the
probe shows it (the idle window is served as often as the busy one).

Spec: docs/specs/refactor-step3.md (section 4, D-R3-21..D-R3-25).
EOF
git log -1 --format=%s    # test: step 3 part A, wake probe and e2e-wake stage
git rev-parse HEAD > target/r3-commit-a.txt
BASE=d906e07; U=(crates/inkterm-term crates/inkterm-mux crates/inkterm-mux-proto crates/inkterm-render crates/inkterm-workspace crates/inkterm-config crates/inkterm-input crates/inkterm-audio crates/inkterm-app/Cargo.toml Cargo.toml Cargo.lock docs/specs/session-server.md .github .config/nextest.toml tests/tools scripts/ci/meta.sh scripts/ci/selftest.sh scripts/ci/temp-dir-allow.txt scripts/ci/fixtures); git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

### 13.2 Commit B

Staging block:

```bash
git add -- crates/inkterm-app/src/app.rs crates/inkterm-app/src/win/events.rs crates/inkterm-app/src/win/key_e2e.rs crates/inkterm-app/src/win/mod.rs crates/inkterm-app/src/win/panes.rs crates/inkterm-app/tests/it/hook_guard.rs crates/inkterm-app/tests/it/wake_e2e.rs ARCHITECTURE.md docs/STACK.md docs/MAP.md docs/specs/ci.md justfile docs/specs/refactor-step3.md
git diff --cached --name-only | LC_ALL=C sort
```

Exactly these 13 lines (anything else: stop, nothing is committed):

```
ARCHITECTURE.md
crates/inkterm-app/src/app.rs
crates/inkterm-app/src/win/events.rs
crates/inkterm-app/src/win/key_e2e.rs
crates/inkterm-app/src/win/mod.rs
crates/inkterm-app/src/win/panes.rs
crates/inkterm-app/tests/it/hook_guard.rs
crates/inkterm-app/tests/it/wake_e2e.rs
docs/MAP.md
docs/STACK.md
docs/specs/ci.md
docs/specs/refactor-step3.md
justfile
```

(`docs/specs/refactor-step3.md` is staged in B only if it changed since commit A, by a
coordinator ruling recorded in section 14 (the test of D-R3-53); if it did not change, the list has 12 lines,
without that line, and the `git add` reports nothing for it.)

Commit block:

```bash
git commit -F - <<'EOF'
refactor: step 3 part B, the wakeup carries a PaneId

UserEvent::Wakeup carries the id of the pane that woke. The main thread
looks up the one window that holds the pane, takes that pane's events,
marks only that pane for a snapshot and asks only that window for a
redraw. A wakeup of a pane no window holds is ignored.

Before, every wakeup took the events of every pane of every window and
asked every window for a redraw.

A key or an input-method event now marks only the focused pane of its
window for a snapshot; every other window event still marks every pane
of its window. A key-mark probe (INKTERM_KEY_E2E=split, e2e-hooks only)
types a real key into a two-pane window for the new wake_e2e case
a_key_marks_only_the_focused_pane; hook_guard covers its absence in a
default build.

The pane id travels inside the closure the app hands to Terminal::spawn
(app::pane_waker), so inkterm-term, inkterm-mux and inkterm-mux-proto
are not changed. Win::process_events is replaced by
Win::process_pane_events.

Tests: five unit tests (wake_owner, pane_waker on real pane threads,
snapshot_marks); wake_e2e now requires that the idle window is served
0 wakeups, and that a real key marks only the focused pane.

Spec: docs/specs/refactor-step3.md (sections 5 and 6, D-R3-1..D-R3-19,
D-R3-41..D-R3-42, D-R3-66..D-R3-69, D-R3-73, D-R3-77, D-R3-79).
EOF
git log -1 --format=%s    # refactor: step 3 part B, the wakeup carries a PaneId
BASE=d906e07; U=(crates/inkterm-term crates/inkterm-mux crates/inkterm-mux-proto crates/inkterm-render crates/inkterm-workspace crates/inkterm-config crates/inkterm-input crates/inkterm-audio crates/inkterm-app/Cargo.toml Cargo.toml Cargo.lock docs/specs/session-server.md .github .config/nextest.toml tests/tools scripts/ci/meta.sh scripts/ci/selftest.sh scripts/ci/temp-dir-allow.txt scripts/ci/fixtures); git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

### 13.3 Commit C, or the fix-up amend of commit B (only on an H-STOP ruling, D-R3-83)

Runs only when the coordinator ruled a fix under H-STOP; the ruling names the form, (a) amend or
(b) commit C, and the paths. Staging block (the developer):

```bash
git add -- <each path the ruling names, in the ruling's order>
git diff --cached --name-only | LC_ALL=C sort    # exactly the ruling's paths, LC_ALL=C sorted
BASE=d906e07; U=(crates/inkterm-term crates/inkterm-mux crates/inkterm-mux-proto crates/inkterm-render crates/inkterm-workspace crates/inkterm-config crates/inkterm-input crates/inkterm-audio crates/inkterm-app/Cargo.toml Cargo.toml Cargo.lock docs/specs/session-server.md .github .config/nextest.toml tests/tools scripts/ci/meta.sh scripts/ci/selftest.sh scripts/ci/temp-dir-allow.txt scripts/ci/fixtures); git diff "$BASE" --stat -- "${U[@]}" | wc -l | tr -d ' '; git status --porcelain --untracked-files=all -- "${U[@]}" | wc -l | tr -d ' '    # W-1: 0, W-2: 0 (before form (a) or (b), D-R3-84)
```

Commit block, form (a), fix-up amend of commit B (the coordinator):

```bash
git commit --amend --no-edit
git log -1 --format=%s    # refactor: step 3 part B, the wakeup carries a PaneId
BASE=d906e07; U=(crates/inkterm-term crates/inkterm-mux crates/inkterm-mux-proto crates/inkterm-render crates/inkterm-workspace crates/inkterm-config crates/inkterm-input crates/inkterm-audio crates/inkterm-app/Cargo.toml Cargo.toml Cargo.lock docs/specs/session-server.md .github .config/nextest.toml tests/tools scripts/ci/meta.sh scripts/ci/selftest.sh scripts/ci/temp-dir-allow.txt scripts/ci/fixtures); git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

Commit block, form (b), commit C (the coordinator; the two angle-bracket fields are copied
verbatim from the ruling: its one-line summary and its D-R3 id):

```bash
git commit -F - <<'EOF'
fix: step 3, <the ruling's one-line summary>

Fix of a heavy gate of step 9 (H-STOP), as ruled by the coordinator.

Spec: docs/specs/refactor-step3.md (D-R3-83, <the ruling's D-R3 id>).
EOF
git log -1 --format=%s    # fix: step 3, <the ruling's one-line summary>
BASE=d906e07; U=(crates/inkterm-term crates/inkterm-mux crates/inkterm-mux-proto crates/inkterm-render crates/inkterm-workspace crates/inkterm-config crates/inkterm-input crates/inkterm-audio crates/inkterm-app/Cargo.toml Cargo.toml Cargo.lock docs/specs/session-server.md .github .config/nextest.toml tests/tools scripts/ci/meta.sh scripts/ci/selftest.sh scripts/ci/temp-dir-allow.txt scripts/ci/fixtures); git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

### 13.4 Commit D (Part C)

Staging block:

```bash
git add -- docs/PERF.md docs/specs/refactor-step3.md
git diff --cached --name-only | LC_ALL=C sort    # exactly docs/PERF.md and docs/specs/refactor-step3.md
```

Commit block:

```bash
git commit -F - <<'EOF'
docs: step 3 part C, measurements

Pane wakeups per window in a two-window run and the bench keys, commit A
against commit B in one session, in docs/PERF.md and in section 17 of
the spec. baseline.sh rows are not measured (D-R3-26).

Spec: docs/specs/refactor-step3.md (section 10, D-R3-26..D-R3-29).
EOF
git log -1 --format=%s    # docs: step 3 part C, measurements
BASE=d906e07; U=(crates/inkterm-term crates/inkterm-mux crates/inkterm-mux-proto crates/inkterm-render crates/inkterm-workspace crates/inkterm-config crates/inkterm-input crates/inkterm-audio crates/inkterm-app/Cargo.toml Cargo.toml Cargo.lock docs/specs/session-server.md .github .config/nextest.toml tests/tools scripts/ci/meta.sh scripts/ci/selftest.sh scripts/ci/temp-dir-allow.txt scripts/ci/fixtures); git diff "$BASE" HEAD --stat -- "${U[@]}" .gitignore | wc -l | tr -d ' '    # H-1: 0
git status --short        # exactly the 3 lines " M .gitignore", "?? docs/specs/refactor-handoff.md", "?? docs/specs/refactor-step1-progress.md"
```

---

## 14. Decisions

| # | Decision | Reason |
|---|---|---|
| D-R3-1 | The pane id travels inside the closure the app builds for `Terminal::spawn`; the callback type `impl Fn() + Send + Sync + 'static` is unchanged | The app builds the closure at two places and knows the id at both (1.1 item 1); a typed callback would change `spawn`, `spawn_tapped`, `with_source`, `mirror*` and the mux's `SpawnRequest.wakeup` for no gain |
| D-R3-2 | No file of `inkterm-term`, `inkterm-mux`, `inkterm-mux-proto` is edited, tests included | Removes the WP-SS collision the owner named instead of managing it |
| D-R3-3 | **Replaced by D-R3-41.** (Was: "hidden panes use a flag" is not part of step 3.) | Superseded by the owner's ruling of 2026-12-04 |
| D-R3-4 | **Replaced by D-R3-41 and D-R3-42.** (Was: "a key marks only the focused pane" is not part of step 3.) | Superseded by the owner's ruling of 2026-12-04 |
| D-R3-5 | The variant is the tuple variant `Wakeup(PaneId)`; it carries no `WindowId` | A pane can move to another window while its event is queued (R-9); the pane id stays valid |
| D-R3-6 | The window is found by scanning `App::wins` with `Win::has_pane`; no index is kept | A handful of windows; an index would be a second copy of the pane model that steps 5 and 6 remove |
| D-R3-7 | Inside the window only the woken pane is processed (`process_pane_events`), not every pane of the window | Each pane posts its own wakeup (1.2), so nothing is lost; the cost stops scaling with panes as well as windows |
| D-R3-8 | `Win::process_events` is deleted | It has no caller left; dead code fails `-D warnings` |
| D-R3-9 | A wakeup whose pane no window holds is ignored (one `trace` line); there is no fallback sweep | The only known case is a closed pane; a sweep would hide routing bugs and redraw every window |
| D-R3-10 | `pane_waker` takes the send function (`impl Fn(UserEvent)`) instead of the proxy, and lives in `app.rs` next to `UserEvent`; `wake_owner` is generic over the key | Both can be unit-tested without a winit event loop; one function for both spawn sites |
| D-R3-11 | `App::pane_events` is renamed `App::pane_wakeup`; `Win::pane_events` keeps its name and body | The App function no longer walks panes; the Win function is not changed at all |
| D-R3-12 | Events queued by `snapshot_into`'s own `tick` without a wake are taken at that pane's next wakeup | Identical to BASE with one pane; BASE's earlier pick-up with several panes was a side effect of the sweep; fixing the missing wake is an `inkterm-term` edit (D-R3-2) |
| D-R3-13 | `burst.wakeup` and `session_tick` run for every `Wakeup` event, also when no window holds the pane | Keeps `Burst` counting exactly the events BASE counted |
| D-R3-14 | `reap_closed` is not run when no window holds the pane | Nothing was processed, so no window can have asked to close |
| D-R3-15 | `MapReady`, the deadline redraws and `Accessibility` are not changed; of `window_event` only the marking of 1.7 item 1 changes (B8, D-R3-42) | Out of the scope sentence; each is its own fan-out with its own reason |
| D-R3-16 | The log line is `tracing::trace!(pane = pane.0, "wakeup of a pane no window holds")` | One closed pane can leave one queued event; `trace` keeps the default log silent |
| D-R3-17 | No de-duplication of queued `Wakeup` events in the app | The pane already coalesces (1.2); a second event for the same pane is one cheap `take_events` |
| D-R3-18 | No ordering guarantee is added between panes | BASE had none (R-10) |
| D-R3-19 | The hotkey window uses the same path | It is a `Win` in `App::wins` |
| D-R3-20 | WP-SS compatibility is proven by an empty diff, three signature greps and identical test result lines (section 8) | A mechanical proof; nothing to review by eye |
| D-R3-21 | Part A adds the probe on the old sweep and is committed alone; the measurement's base side is commit A | The same instrument measures before and after; the test is shown red-capable (AC-4: `i = b`) before it is made strict |
| D-R3-22 | The metric of the step's benefit is "pane wakeups a window was served in a 5 s span of a fixed two-window scenario"; no CPU figure is claimed | A count from the real event loop is independent of the permanent machine load; the idle-CPU rows cannot be measured (D-R3-26) |
| D-R3-23 | The test runs as its own recipe `e2e-wake` and its own `full` stage (number 29) | `ci-meta` requires every `e2e-*` recipe to be a stage; folding it into `e2e-reopen` would mislabel it |
| D-R3-24 | The probe is `crates/inkterm-app/src/win/wake_e2e.rs`, driven by `App::wake_poll`; scenario `two-windows`; `WARM` 1500 ms, `SETTLE` 3000 ms, `SPAN` 5000 ms; 100 `echo` lines 10 ms apart in `/bin/sh` | Same shape as `settings::burst` (schedule in a module, the app performs the steps); the constants leave the second shell's prompt a wide margin |
| D-R3-25 | The test asserts only `idle wakes == 0` (plus `busy wakes >= 20`, `busy redraws >= 1`); the idle window's `redraws` and `frames` are recorded, never asserted | `MapReady` and deadlines may redraw any window (R-14) |
| D-R3-26 | `tests/tools/baseline.sh` is not run; rows I1..I4 and M1..M3 are `NOT MEASURED` | It hung in M2 in step 2 (D-R2-88) and needs 5 h or more per side |
| D-R3-27 | Measurements start only on the coordinator's `run measurements`, never overnight; a bench run of 1700 s or more ends the driver | Display asleep: every bench timed out (D-R2-89) |
| D-R3-28 | A bench key counts whatever the stage status; the limits are step 2's (1.05, 1.15, 1.25) | Step 2 lost every BASE round to a noisy frame row (D-R2-90) |
| D-R3-29 | No record generator; section 17 is a template with the unique headings `R3-REC-1..3` filled by hand from named files | A generator's `echo` lines matched a heading search in step 2 (D-R2-92) |
| D-R3-30 | Three parts, three commits: A probe, B behaviour, C measurements | Each commit is green alone and small |
| D-R3-31 | After `cargo fmt --all` its layout of the new lines is the accepted text; any token change or a change in another file is a stop | The spec cannot predict every line break of rustfmt |
| D-R3-32 | Commits need review PASS and the owner's approval relayed by the coordinator (P-6) | Global rule: commits always need explicit approval; step 2's advance approval (D-R2-50) named step 2 only |
| D-R3-33 | **Coordinator ruling (2026-12-04), amended by D-R3-56:** the live app is any process whose executable path is under `/Applications/Inkterm.app`; no pid is hardcoded; the 19.1 script is normative (`pgrep -x inkterm` plus `ps -o comm=` per pid); no step ever signals such a process | The owner restarted the app; its pid changes |
| D-R3-34 | Measurement copies are `git archive` trees under `/tmp/r3-*`; only the owner removes them | No `git worktree`; step 2 D-R2-44 |
| D-R3-35 | Docs edited: `ARCHITECTURE.md`, `docs/STACK.md`, `docs/specs/ci.md`, `docs/PERF.md`, `docs/MAP.md` (amended by D-R3-52); not `docs/TESTING.md`, `SPEC.md` | Only passages that would become false, and the file map of the new files, are changed |
| D-R3-36 | `hook_guard` gains `default_build_has_no_wake_e2e_hook` | Every hook variable has its guard test |
| D-R3-37 | The probe has no close scenario; a closed or unknown pane is covered by `wake_owner_of_a_pane_no_window_holds_is_none` and by the stages that close panes and windows (7.3) | Keeps Part A small; the handler does nothing in that case |
| D-R3-38 | The waker's unit test uses real pane threads through `Terminal::with_source` | One test below the event loop but through real `inkterm-term` threading; the event loop itself is covered by `wake_e2e` |
| D-R3-39 | One extra round (4) only for a `NOT-VERIFIED` row; no other re-run | As step 2 D-R2-29 |
| D-R3-40 | Every expected count of sections 7.4 and 12 is exact; any other number is a stop | The developer never explains a difference away |
| D-R3-41 | **Owner ruling (2026-12-04, answer "3 + klaviatura, atomic ayri (Recommended)"):** step 3 = the PaneId wakeup routing plus "a key marks only the focused pane", the latter limited to the `KeyboardInput` / `Ime` handling in `inkterm-app`; `inkterm-term`, `inkterm-mux`, `inkterm-mux-proto` stay untouched and the empty-diff gate stays. "Hidden panes via a per-pane atomic" and the fix of "events queued without a wake" (D-R3-12) move to a future step 3b with its own spec. Replaces D-R3-3 and D-R3-4 | The owner's scope decision; the atomic needs `inkterm-term` edits (the WP-SS collision), the key marking does not |
| D-R3-42 | The key marking is a private classifier `snapshot_marks(&WindowEvent) -> Marks` (`Nothing`, `Focused`, `Every`) in `app.rs` (B7) and one `match` in `window_event` that replaces the blanket loop (B8): `KeyboardInput` and `Ime(_)` mark only `r.pane`, `RedrawRequested` nothing, every other event every pane of the window. It is Part B, in commit B | `r.pane` is the focused pane outside `with_pane` (1.7 item 2); every key action that shows another pane marks it itself (1.7 item 3); a pure classifier is unit-testable; commit B is the behaviour commit and the A/B measurement compares the whole behaviour |
| D-R3-43 | **Replaced by D-R3-66.** (Was: two unit tests of `snapshot_marks` and no dedicated real-path test.) | Superseded by the coordinator's ruling of 2026-12-04 (global rule: one real OS/IO path test per work package) |
| D-R3-44 | The `e2e-wake` recipe runs the test with `--nocapture`; every command that reads a `wake e2e:` line uses `grep -o` and no `^` anchor, because the first line may carry the libtest prefix (`scripts/ci/run.sh:90-91`) | Without `--nocapture` a passing test's `println!` never reaches the stage log (review round 1, finding 2) |
| D-R3-45 | AC-9's variant grep drops `///` lines: `grep -rn 'UserEvent::Wakeup' crates/inkterm-app/src \| grep -v '///' \| grep -vc 'Wakeup('` prints `0` | The doc comment of `pane_waker` names `UserEvent::Wakeup` without a pattern (finding 3) |
| D-R3-46 | Section 17's intro says "every angle-bracket placeholder below is replaced"; AC-15 is unchanged | The old intro text itself contained `<...>` and would fail AC-15 (finding 4) |
| D-R3-47 | `?? docs/specs/refactor-handoff.md` is part of P-2, of the three post-commit `git status --short` expectations and of the never-staged list of section 13 | The coordinator's untracked hand-off note exists in the tree (finding 5) |
| D-R3-48 | In the verdict's `wk`, only base rounds require `stage e2e-wake PASS` (`[ "$1" = tree ] \|\| grep -q ...`); any `END wake tree ... rc=` other than 0 in `progress.txt` is a stop of 10.2 item 5 | A tree round whose idle count is above 0 fails its test and must still show as `REGRESSION` (finding 6) |
| D-R3-49 | The empty-diff gate covers every path of the "not touched" list of section 0 in three forms: W-1 working tree against BASE, W-2 untracked files, H-1 `BASE..HEAD` after each commit (`.gitignore` in H-1 only) | The HEAD-only form could not see an unstaged or untracked edit before a commit (finding 7) |
| D-R3-50 | `bench`, `bench-wanderer`, `bench-mark`, `bench-sidebar`, `bench-stroke-gpu` are absolute-number gates (D-R0-26a (4)) in AC-0 and AC-10: their status and `fail` subjects are recorded with loadavg as NOT VERIFIED and never stop the work; every other stage must be `PASS` at AC-0 and match BASE exactly at AC-10 | The load rule in force; step 2 lost rounds to noisy bench rows (finding 8) |
| D-R3-51 | The driver runs as `nohup caffeinate -dimsu target/r3-rt.sh ...`; the `just ci full` of AC-0 and AC-10 runs as `caffeinate -dimsu just ci full`, after the coordinator's line `go ci full` (the owner is at the Mac) | Display sleep made every bench time out in step 2 (D-R2-89) (finding 9) |
| D-R3-52 | `docs/MAP.md`: Part A adds the lines of the two new files (4.7, after the `sidebar_e2e` precedent `:84`/`:86`); Part B changes `:62` "of every pane" to "of one pane of a window" and the T-WAKE line to "the idle window is served 0" (5.5). Part B also adds the key_e2e.rs line and the T-KEY text (5.5 items 2 and 3, D-R3-69) (D-R3-76). Replaces the "not `docs/MAP.md`" part of D-R3-35 | MAP.md lists every file and the `events.rs` line becomes false at B (finding 10) |
| D-R3-53 | `docs/specs/refactor-step3.md` is not in AC-9's list or section 0's Part B list; it is added to both, to block S-B and to the 13.2 list only when a D-R3 ruling was recorded after commit A, i.e. when `git diff --quiet "$(cat target/r3-commit-a.txt)" -- docs/specs/refactor-step3.md` exits 1 | A spec unchanged since commit A is not in `git diff` against commit A (finding 11) |
| D-R3-54 | B6's anchor `    use inkterm_config::keys::Action;` occurs twice; the second occurrence (inside `mod tests`, `:2379`) is the one | `:115` is outside `mod tests` (finding 12) |
| D-R3-55 | Every cargo command that builds, checks, tests, lints or lists is written in full with `--locked --offline`; `cargo fmt --all` and `cargo nextest --version` take neither | No abbreviated "as AC-1 with ..." forms (finding 13) |
| D-R3-56 | D-R3-33 is amended: the 19.1 script is normative (`pgrep -x inkterm` plus `ps -o comm=`) | D-R3-33 named `pgrep -l -x`, which the script does not run (finding 14) |
| D-R3-57 | Steps 3 and 6 check exact `git status --short` blocks (S-A, S-B); R3-REC-1 counts come from `wc -l` of the `list-` and `ign-` files; a `NOT-VERIFIED` row is written with `-` in the median and limit cells and Status `NOT VERIFIED` (D-R2-73); every PERF.md placeholder has a named source (10.3 table) | Each was a point where the developer had to choose (finding 15 and the sweep) |
| D-R3-58 | `bench-fails.txt` counts the subjects: `awk '{print $4}' \| sort \| uniq -c` | Whole `fail` lines carry the run's log path and never repeat (finding 16) |
| D-R3-59 | U-8 / O-3 closed as verified: winit 0.30.13 user events go to an mpsc channel (`platform_impl/macos/event_loop.rs:513-514`) and are drained by `receiver.try_iter()` (`event_loop.rs:169-180`) only when the handler is ready (`app_state.rs:376-382`); they are queued, never dropped, and never delivered re-entrantly | Read in the local registry copy `winit-0.30.13` (finding 17) |
| D-R3-60 | 1.1 item 1 says "no other production code passes a wakeup closure" (production `Terminal::headless` calls exist and take none) | The old sentence "no other production code calls a `Terminal` constructor" was false (finding 18) |
| D-R3-61 | **Owner approval (relayed 2026-12-04, answer "Beli, bashlasin (Recommended)" to "commit review-dan sonra lokal edilir, push yoxdur"):** the three commits of step 3 are made locally after the Opus review PASS, no push, no trailer; P-6 holds. The developer runs each staging block and stops; the coordinator runs each commit block | Closes O-2; the split follows `docs/specs/refactor-handoff.md` "Recipes" (builder stages and stops, coordinator commits) |
| D-R3-62 | `e2e-wake` is the 29th `full` stage, with `--nocapture` (D-R3-44) | Closes O-4 |
| D-R3-63 | Review round 1 is closed; every item of section 21 is closed with its D-ID | Closes O-6; the next review round reviews draft 2 |
| D-R3-64 | Sweep closures: AC-0 is an ordered list of exact commands; the shared definitions `X` and `SS` (section 12); AC-1 prints `rc=` and a warning count per check; AC-2 and AC-8 name the exact `diff ... \| grep '^[<>]'` command per listing; AC-4 and AC-11 read busy and idle counts with one `grep -o` each (the report order of the windows is `HashMap` order); AC-12 compares `ss-tests.txt` with one `diff`; 10.2 item 5 compares the `fail bench` subjects with `comm -13`; round 4 writes `target/r3-rt-4.out` | Each replaced a description the developer would have had to turn into a command |
| D-R3-65 | **Coordinator ruling (2026-12-04):** D-R3-61 is confirmed: the developer stages and stops; the coordinator commits with the spec heredoc | Closes the open item on D-R3-61 |
| D-R3-66 | **Coordinator ruling (2026-12-04):** the key marking gets a real-path test. T-KEY `wake_e2e::a_key_marks_only_the_focused_pane` (5.4; ignored, `e2e-hooks`, run by the `e2e-wake` stage through its `wake_e2e::` filter) starts the real binary hidden with `INKTERM_KEY_E2E=split`; the probe `win/key_e2e.rs` (5.7, new in Part B) splits the first window, focuses pane 1 again and types one `a` with `keyDown:` / `keyUp:` on the window's content view from an `NSTimer`, the step 0 harness mechanism (`win/latency_e2e.rs:153-190`, `:238-250`; `docs/specs/refactor-step0.md:926-938`, D-R0-30). Part B, commit B. Replaces D-R3-43 | Injection into the app process the test starts is possible and proven by step 0 (S-1a, S-1b PASS); `NSWindow::sendEvent` is not (`refactor-step0.md:926-929`) |
| D-R3-67 | The mark counter is `thread_local! static MARKS: RefCell<HashMap<u64, u64>>` (pane id to count) in `win/key_e2e.rs`, incremented by `key_e2e::note_mark(PaneId)` from the two `#[cfg(feature = "e2e-hooks")]` statements of `mark_snapshots` (B7, B8, D-R3-85): `w.loaded` in the `Focused` arm, every `w.model.all_panes()` id in the `Every` arm. App-only; a default build has neither | It counts exactly what `window_event` marks; the timer callback reads it without access to `App` |
| D-R3-68 | The probe reads both counts right before `keyDown:` and right after `keyUp:` (both synchronous, `refactor-step0.md:930-933`) and prints `key e2e: focused_marks=<f> other_marks=<o>`; T-KEY asserts `f >= 1` and `o == 0`; AC-11 checks the line with `grep -o`. `f` is 2, or 3 when an `Ime(Disabled)` is queued, and is not asserted (U-13 closed, D-R3-74) | The window encloses only this key's window events; an `Ime` event marks only the focused pane too |
| D-R3-69 | `hook_guard` gains `default_build_has_no_key_e2e_hook` (5.8); `docs/MAP.md` gains the `key_e2e.rs` line and the T-KEY text (5.5); counts at commit B: listings 1818/50, 777/57, 677/3; `test passed=1773`; `wanderer-hook-guard passed=14`; `e2e-wake passed=2` | D-R3-36 (every hook variable has its guard test) and D-R3-52 (MAP lists every file) |
| D-R3-70 | **Coordinator ruling (2026-12-04):** U-11 is closed: the rollback trigger of section 18 and T-KEY cover it | The real-path test checks the key's marks; a stale pane after a key action is a rollback trigger |
| D-R3-71 | **Coordinator ruling (2026-12-04):** U-12 stays open until the build (AC-7, AC-8, AC-10) | Expected: the spec's code is compiled only by the developer |
| D-R3-72 | **Coordinator ruling (2026-12-04):** AC-0 item 4 expects exactly `e2e-hotkey SKIP` among the non-bench stages (`grep -v ' PASS$'`); AC-10 compares statuses with BASE, so the SKIP is on both sides and needs no change | `e2e-hotkey` is SKIP by default (D119, D252); the old check `grep -vc` printing `0` could never pass |
| D-R3-73 | **Coordinator ruling (2026-12-04):** step 7 item 0 runs block R-KEY: the `KeyboardInput` arm is removed for one T-KEY run, which must fail with `other_marks >= 1`, then `app.rs` is restored byte-identical; then live-app check `after-red` | A real-path test is trusted only after it is seen to fail on the bug it guards |
| D-R3-74 | **Coordinator ruling (2026-12-04):** U-13 closed, verified: winit 0.30.13 `view.rs:477`, `:505` call `update_modifiers`, which returns at `:1042-1043` when the flags are unchanged (no `ModifiersChanged`); `view.rs:444-452` queues `Ime(Disabled)` on an input-source change (`app_state.rs:306-319`); so `f` is 2, or 3 with that event; T-KEY keeps `f >= 1` and `o == 0` | Read in the registry sources on 2026-12-04 |
| D-R3-75 | **Coordinator ruling (2026-12-04):** the B11 anchor `sidebar, wake,` is verified to stay on one line under rustfmt `max_width` 100; not found exactly once: stop (19.3) | Removes the "as `cargo fmt` laid it out" choice |
| D-R3-76 | **Coordinator ruling (2026-12-04):** D-R3-52 says Part B also adds the `key_e2e.rs` line and the T-KEY text (5.5 items 2 and 3, D-R3-69) | The old text "no further MAP line" contradicted D-R3-69 |
| D-R3-77 | **Coordinator ruling (2026-12-04):** Part B also edits `docs/specs/ci.md` row 29 and the `justfile` `e2e-wake` comment line 2 (5.5) to name T-KEY; section 0, S-B (15/16 lines), AC-9 (12 lines), 13.2 (13/12 lines) list them | The living docs of the stage would otherwise not mention the test it now runs |
| D-R3-78 | **Coordinator ruling (2026-12-04):** AC-6 and AC-13 also check `strings - target/release/inkterm \| grep -c 'INKTERM_WAKE_E2E\|INKTERM_KEY_E2E'` prints `0` | The default build must carry neither hook variable name |
| D-R3-79 | **Coordinator ruling (2026-12-04):** R-KEY line 6 pipes through `sort -u` | The `other_marks` value appears twice in the log (the `println` and the panic message), so without `sort -u` it prints two lines |
| D-R3-80 | **Coordinator ruling (2026-12-04):** the status line reads draft 4 with review rounds 1-3 applied; section 21 and O-6 name all three rounds | The status texts still said draft 2 and round 1 |
| D-R3-81 | **Coordinator ruling (2026-12-04):** the commit B message cites D-R3-41..D-R3-42, D-R3-66..D-R3-69, D-R3-73, D-R3-77, D-R3-79 | Commit B carries those rulings too |
| D-R3-82 | **Coordinator ruling (2026-12-07):** `e2e-sound` is a real-device stage. AC-0 item 4a: on `e2e-sound FAIL` rerun that stage once (`just ci full e2e-sound`, log `target/r3-base-artifacts/e2e-sound-rerun.txt`); PASS satisfies item 4, FAIL is recorded as `e2e-sound NOT VERIFIED (audio device, machine state)` with loadavg and item 4 accepts exactly `e2e-sound FAIL` plus `e2e-hotkey SKIP`. AC-10: the tree status must equal BASE's final status, otherwise one rerun; FAIL after the rerun where BASE passed is a stop | BASE d906e07 gave `e2e-sound FAIL` (`sound::tests::mech_key_path_reaches_the_real_device`, `src/sound.rs:1174`); the same symptom in step 1 passed on a rerun (machine state) |
| D-R3-83 | **Coordinator ruling (2026-12-07), owner request "tests take too long, write all the code first":** no scope or code change. AC-0 stays. Parts A and B run only fast gates before their commits (fmt-check, the builds, the listings, `just ci fast` with `test-unit`, `arch_rules`; Part B also R-KEY, AC-9 and the fast parts of AC-10 / AC-12). Every heavy gate runs once on the committed final tree in step 9: the `just ci full` of AC-10 (with `e2e-wake`: T-WAKE and T-KEY), AC-11, the `SS` part of AC-12, the driver of 10.2 (AC-14). Part A's `just ci full` subset is dropped as a duplicate (commit B's `test` contains commit A's tests). A heavy-gate failure is H-STOP: the coordinator rules the fix as a fix-up amend of commit B or a new commit C (13.3); the Part C commit is commit D (13.4). Amends D-R3-30 | The owner's request; each heavy gate ran up to twice per step before |
| D-R3-84 | **Coordinator ruling (2026-12-07), delta review of D-R3-83:** AC-4 is restored before commit A (`caffeinate -dimsu just ci full e2e-wake`, read from `target/r3-a-artifacts/ci-wake-last.txt`: `e2e-wake PASS`, `passed=1`, `b >= 20`, `i = b`, one `done` line; no `go ci full`), step 4 is AC-1..AC-6; the AC-10 FAIL/FAIL row names both loadavg files; the rollback text and the status line name the commits A, B, C (fix) and D; 13.3 runs W-1/W-2 before either form and expects the 3-line `git status` of 13.2 after it | A broken probe must stop the work before commit A, not after commit B; the other three were inconsistencies |
| D-R3-85 | **Coordinator ruling (2026-12-07):** no `#[allow]`; the B8 `match` (with its two `e2e-hooks` `note_mark` statements) moves into the private free function `fn mark_snapshots(w: &mut Win, marks: Marks)` of `app.rs`, inserted by B7 directly after `snapshot_marks`; B8 is the one line `mark_snapshots(r, snapshot_marks(&event));`; `window_event` is 87 counted lines (was 103); AC-9 checks both lines; listings and counts are unchanged (no test added); R-KEY is unaffected (its anchor is the `snapshot_marks` arm of B7, and without that arm `Every` still marks and counts the other pane) | `just clippy` failed AC-7 with `clippy::too_many_lines` on `App::window_event` (`app.rs:2128`, 103/100) |

## 15. Unverified statements (collected)

| # | Statement | Closed by |
|---|---|---|
| U-1 | The Part A and Part B code compiles and is clippy-clean as written (pedantic, `-D warnings`) | AC-1, AC-7; a finding is a stop |
| U-2 | A hidden window receives `RedrawRequested` after `request_redraw` (so `busy redraws >= 1`) | the full part of AC-10 (step 9, D-R3-83) |
| U-3 | A source pane posts exactly one wakeup before its first `take_events` (7.1 third test) | AC-8, AC-10 |
| U-4 | `SETTLE` 3000 ms is enough for the second `/bin/sh` to go quiet in a debug build under load (`idle wakes = 0` at B) | AC-11 and the 3 rounds of 10.2; a non-zero idle count at B is a stop, not a retry |
| U-5 | The idle window's `wakes` equals the busy window's at commit A | AC-4 (D-R3-84) and AC-14 (W1 base gate) |
| U-6 | `just ci full e2e-wake` works in a `git archive` copy and its log is `<logs dir>e2e-wake.log` | 10.2; a missing `wake-*.log` makes W1 `NOT-VERIFIED` and is reported |
| U-7 | Durations: builds about 25 min, a wake run about 20 s, the `e2e-wake` stage estimate 15 s | recorded in `progress.txt` |
| U-8 | winit never calls `user_event` re-entrantly, and delivers (does not drop) user events posted while a modal `NSAlert` runs | **closed, verified** (D-R3-59) |
| U-9 | The counts of 1.4 at `d906e07` | AC-0 |
| U-10 | `grep` counts of the anchors of 4.6 and 5.5 in `docs/specs/ci.md`, `ARCHITECTURE.md`, `docs/STACK.md` (read once, not counted by command); the 4.7 / 5.5 `docs/MAP.md` anchors and the B6, B7, B8 anchors were counted by command on 2026-12-04 | P-4 |
| U-11 | Every key action that changes what a non-focused pane shows marks that pane itself (1.7 item 3: an audit by reading `act/mod.rs`, `act/view.rs`, `win/panes.rs`, `win/config.rs`, `win/mod.rs`, `win/input.rs`; not run) | **closed** (D-R3-70): the rollback trigger of section 18 and T-KEY (D-R3-66) |
| U-12 | The five tests of 7.1, the key probe of 5.7, B9..B13 and T-KEY compile, are clippy-clean and pass as written (`Modifiers::default()`, `PhysicalSize::new(800, 600)` as `PhysicalSize<u32>`) | AC-7, AC-8, AC-10 (fast part: compile and the unit tests; full part, step 9: T-KEY); open until the build (D-R3-71) |
| U-13 | A real `keyDown:` / `keyUp:` of `a` on the hidden two-pane window yields no `ModifiersChanged` event and `focused_marks` 2, or 3 when an `Ime(Disabled)` is queued | **closed, verified** (D-R3-74) |

## 16. Risks

| Risk | Effect | Mitigation |
|---|---|---|
| Collision with the session-server code | WP-SS1..3 breaks | No file of the three crates is edited; section 8, AC-6, AC-12 |
| Something relied on the sweep (a pane changed without its own wakeup) | A pane shows stale content until its next wakeup or a window event | Audit of 1.2: every event push and every main-thread mutation wakes its own pane; the one exception is D-R3-12; every window event still marks all panes of its window; the e2e stages of 7.3 |
| A `Wakeup` event is lost during a modal dialog (U-8) | none: winit queues user events and delivers them after the handler returns (D-R3-59) | none |
| A key action changes a non-focused pane without marking it (U-11) | That pane shows stale content until its next wakeup or a non-key window event | The audit of 1.7 item 3; R-15; the unit tests of 7.1; T-KEY (D-R3-66); rollback trigger of section 18 (D-R3-70) |
| The probe scenario is timing sensitive (U-4) | A flaky `e2e-wake` | Wide constants; counts, not timings; a failure is reported with the log, never retried silently |
| A test starts the app outside its isolation | It could disturb the owner's running Inkterm | Every app start is `just ci` or `wake_e2e` (cleared environment, own `HOME` / `TMPDIR`); 19.1 listing before and after |
| Bench noise under the permanent load | A false regression | Same-session interleaved rounds, medians, keys judged whatever the stage status; the coordinator rules on a row that is not `ok` |
| The measurement runs with the display asleep | Every bench times out | D-R3-27 |

## 17. Results

Filled in step 10 by the developer from the named files only; every angle-bracket placeholder
below is replaced (D-R3-46), no other text is typed. The three headings below are unique in this
file.

### R3-REC-1 Commits and counts

BASE `d906e07`; commit A `5881a71`; commit B `f0b1222`; commit C `none`.

| Listing | BASE | Commit A | Commit B |
|---|---|---|---|
| default | 1811/50 | 1812/50 | 1818/50 |
| e2e | 768/55 | 770/56 | 777/57 |
| soak | 672/3 | 672/3 | 677/3 |

(each cell is tests/ignored: tests = `wc -l target/r3-SIDE-artifacts/list-NAME.txt | awk '{print $1}'`,
ignored = `wc -l target/r3-SIDE-artifacts/ign-NAME.txt | awk '{print $1}'`, with SIDE `base`,
`a`, `b` for the columns BASE, Commit A, Commit B and NAME `default`, `e2e`, `soak` for the rows
(D-R3-57); the short shas as in the 10.3 source table. This paragraph stays as written.)

### R3-REC-2 Wake metric and bench verdict

```text
r3: W1 idle-wakes base=103.00 [103 103 102] tree=0.00 [0 0 0] status=ok
r3: W2 busy-wakes base=103.00 tree=103.00 status=ok
r3: W3 idle-redraws base=191.00 tree=90.00 status=recorded
r3: W4 idle-frames base=0.00 tree=0.00 status=recorded
r3: W5 events base=103.00 tree=103.00 status=recorded
r3: mem base=146.00 tree=149.00 limit=153.30 rounds=3/3 status=ok
r3: latency-p50 base=17.43 tree=16.91 limit=20.04 rounds=3/3 status=ok
r3: latency-p99 base=27.19 tree=26.44 limit=31.27 rounds=3/3 status=ok
r3: latency-p999 base=31.05 tree=32.85 limit=38.81 rounds=3/3 status=ok
none
loads: 22.71 19.91 15.72 1.17 1.38 2.72 2.38 1.81 2.27 2.76 3.09 2.96
```

### R3-REC-3 Coordinator rulings and scratch paths

None

Owner's cleanup command: `rm -rf -- /tmp/r3-base.9Aas3j /tmp/r3-tree.YA0Ms3`

## 18. Rollback

Parts A and B are one commit each, Part C is commit D, and an H-STOP fix is commit C or an amend of B; there is no data or state migration; the shipped app
(`/Applications/Inkterm.app`) is not built, replaced or signalled by any step.

- **Triggers:** an AC count that differs; `idle wakes != 0` at commit B; a non-empty diff of
  section 8 item 1; a ci stage whose status differs from BASE's; a `REGRESSION` the coordinator
  does not accept; any behaviour report from the owner (a pane that stays stale, a window that
  does not redraw on output, a split pane that stays stale after a key).
- **Before a commit:** the developer does not restore anything on his own; he reports the state
  and the coordinator decides.
- **After commit B (behaviour):** `git revert --no-edit <commit B>` returns to the sweep and keeps
  the probe; about 2 minutes plus one rebuild. After commit D: revert D, then C when it exists,
  then B. Commit A is
  reverted only if the probe itself is unwanted (`git revert --no-edit <commit A>` after B's
  revert). A revert is a new commit: the developer only proposes the exact command; it runs
  after a fresh owner approval relayed by the coordinator.
- **Verify the rollback of B:** `grep -c 'Wakeup(PaneId)' crates/inkterm-app/src/app.rs` prints
  `0`; `grep -c 'fn snapshot_marks' crates/inkterm-app/src/app.rs` prints `0`; `just ci fast` gives `test-unit ... passed=1128`; `just ci full e2e-wake` passes with the
  commit A test and its log shows `idle wakes = busy wakes`.

## 19. Constraints for the implementer

### 19.1 The live app (D-R3-33)

- The live app is **any process whose executable path is under `/Applications/Inkterm.app`**. It,
  its config (`~/.config/inkterm/`), state, logs and
  `$(getconf DARWIN_USER_TEMP_DIR)inkterm-<uid>/` are hands-off: not written, not signalled, not
  read beyond the listing below. No pid is assumed anywhere.
- Listing, taken when no test of ours runs:
  ```bash
  { for p in $(pgrep -x inkterm); do printf '%s %s\n' "$p" "$(ps -o comm= -p "$p")"; done; ls -l "$(getconf DARWIN_USER_TEMP_DIR)inkterm-$(id -u)/" 2>/dev/null; } > target/r3-liveapp-<before|after-n>.txt
  cmp target/r3-liveapp-before.txt target/r3-liveapp-after-<n>.txt
  ```
  A difference: stop and report; nothing is "fixed". (If the owner restarts the app during the
  work the pid line differs: that is reported, and the coordinator rules a new `before`.)
- No `pkill`, `killall` or `kill` by name. `kill <pid>` only for a pid whose
  `ps -o comm= -p <pid>` path is under `/tmp/r3-` or under this repository's `target/`, and only
  on a coordinator ruling. **Never a pid whose path is under `/Applications`.**
- Not run in step 3: `cargo run`, `just run`, `just bundle`, `just dist`, `just bench` (bare),
  `just soak`, `just latency-owner`, `tests/tools/baseline.sh`, any `inkterm` binary by hand.
- App starts happen only through `just ci ...` (isolated) and `wake_e2e` inside it, and through
  the one `cargo test ... wake_e2e::a_key_marks_only_the_focused_pane` of block R-KEY (step 7
  item 0, D-R3-73), which starts the app the same isolated way.

### 19.2 Repository rules

- Only the three commits of section 13; no push, no stash, no `git worktree`, no `--no-verify`.
- No new crate or dependency; `Cargo.lock` byte-identical; no tool install.
- Only the files of section 0 are written in the repository; scratch only under `target/` and the
  two `/tmp/r3-*` copies.

### 19.3 STOP rule

The developer stops, changes nothing further and reports to the coordinator (what was run, the
exact output, the state of the tree) when:

- a precondition fails, or an anchor is not found exactly as often as stated;
- a command prints something other than its expected output and the spec names no next action;
- the compiler, `clippy` or `rustfmt` asks for a change this spec does not contain (an `#[allow]`,
  a visibility change, a different signature, an import, a rewritten test);
- the driver ends with exit 2 or 3, or a stop condition of 10.2 item 5 holds;
- anything requires a choice between two ways of doing it.

A stop is never resolved by the developer's own judgement, by a re-run "to see", or by editing a
file outside section 0.

## 20. Definition of done

- AC-0..AC-16 met; the outputs are in the hand-offs of Parts A and B, the final-block report of
  step 9 and the hand-off of Part C (with the NOT VERIFIED bench records of AC-0 and AC-10);
  section 17 filled.
- `docs/PERF.md` "Refactor step 3" appended; every row that is not `ok` or `recorded` carries a
  coordinator ruling.
- Independent review of each commit's diff against this spec says PASS; the commits as in
  section 13 (A, B, D, and C only after an H-STOP ruling).
- `inkterm-term`, `inkterm-mux`, `inkterm-mux-proto` byte-identical to BASE.
- The live-app listing is identical before and after.

---

## 21. Coordinator items (all closed, review rounds 1-3, D-R3-82, D-R3-83)

| # | Item | Closed by |
|---|---|---|
| O-1 | Scope against the architecture row ("hidden panes use a flag", "a key marks only the focused pane") | D-R3-41 (owner: key marking in step 3, atomic and the D-R3-12 fix in a future step 3b), D-R3-42, D-R3-66..D-R3-70 |
| O-2 | Commit approval for step 3 | D-R3-61, confirmed by D-R3-65 (owner approval recorded; P-6 holds) |
| O-3 | Whether winit 0.30.13 drops user events during a modal `NSAlert` (U-8) | D-R3-59 (verified: queued, never dropped, never re-entrant) |
| O-4 | `e2e-wake` as the 29th `full` stage | D-R3-62 (accepted, with `--nocapture`, D-R3-44) |
| O-5 | Events queued without a wake (D-R3-12) | D-R3-41 (future step 3b) |
| O-6 | No independent review yet | D-R3-63 (review round 1: D-R3-44..D-R3-60; coordinator rulings on author items: D-R3-65..D-R3-71; review round 2: D-R3-72..D-R3-78; review round 3: D-R3-79..D-R3-81) |
| O-7 | Owner request (2026-12-07): the tests take too long; write all the code first | D-R3-83 (fast gates per part, every heavy gate once in step 9, H-STOP with commit C or an amend of B) |
