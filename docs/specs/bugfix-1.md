# Bugfix 1: the crash and data-loss bugs, inline rename, zoom focus and the title-bar band, with a real-window test layer - implementation specification

Status: **draft 3, 2026-12-08: written and spiked; the coordinator's rulings on O-1..O-6 and on
the review of draft 2 recorded (D-BF1-71..D-BF1-79); draft 3 reviewed on 2026-12-08: PASS; the
reviewer's text notes N1 and U-12 are applied (the SK-4 row of section 21, U-12 of section 15).
Amendment A1 (section 23, 2026-12-09: history rewrite and repo-only inputs) added and reviewed
on 2026-12-09: PASS after the corrections of D-BF1-80, D-BF1-81 and D-BF1-82. Where A1 restates a check,
A1 is the text in force.** Draft 2 failed
its independent review with two regressions in the patches (Part B gave every restored pane the
focused pane's size; Part E left the title strip over the expanded sidebar dead); draft 3 fixes
both, adds the review's other rulings and regenerates every patch, manifest and count
(D-BF1-79). The bug hunt of 2026-12-08
(`~/.local/share/inkterm-refactor/bughunt/ALL.md`, 29 findings: TS-1..TS-8, SK-1..SK-7,
SS-1..SS-5, MR-1..MR-7, VS-1, VS-2) is fixed in two specs. **This spec fixes 14 of them in five
code parts** (A to E) and adds the test layer the owner asked for (section 4); the other 15 are
decided here and built by `bugfix-2` (section 21, with the reason for the split). Decisions
**D-BF1-1..D-BF1-79** (section 14; the numbers are not consecutive, the code comments of the
patches cite them). Section 22 lists the items raised for the coordinator, O-1..O-6, all closed by the
coordinator's rulings D-BF1-71..D-BF1-75, D-BF1-77 and D-BF1-78.

**Owner rule (in force from 2026-12-03): the spec decides everything before the build** (names,
paths, contents, commands, expected numbers); the developer never chooses. A point this spec does
not close is a gap: **the developer stops and reports it** (section 19.3).

Claims marked **(verified)** were checked on 2026-12-08 in `~/Documents/inkterm`, branch
`session-server`, HEAD `bcd62f7` (`docs: step 9 records`), by reading the files cited or by the
read-only command named. **(spike)** = proven on 2026-12-08 in a throw-away copy of `bcd62f7`
(`git archive`, outside the repository, own `CARGO_TARGET_DIR`): all five parts were written and
applied there as five commits; on every commit `cargo fmt --all -- --check`, the three `cargo
clippy` runs of `just clippy`, `just test`, `just test-unit` and `just e2e-window` (the hidden
tests) ran; every new real-path test was run once more with its fix taken out and failed there
(section 10). **(sourced)** = taken from the bug hunt's files or from a record of an earlier
step, not re-checked. **NOT VERIFIED** = could not be checked; section 15 collects these.

**The visible proof (spike): of draft 2 only.** At the end of the draft 2 spike the screen was
unlocked and the three `visible_*` tests ran on the tree of its commit E, on a real, key window:
**3 passed**; with the title-bar fix switched off (`claim_presses` not called, the title text
left shown) **3 failed** (the band received one press of two; the tab drag did not reorder; the
second press on a tab opened no rename); the commands of AC-9 ran through the ci driver
(`stage e2e-window PASS`, `dbl=zoom`). **On the draft 3 tree no visible test ran: NOT
VERIFIED.** The screen was locked when the draft 3 gates ended (`/usr/sbin/ioreg -n Root -d1 |
grep -c '"IOConsoleLocked" = Yes'` printed `1`). What draft 3 changed under the visible tests is
the new case `strip-side` of the third test and D-BF1-45; its hidden form passes and fails
without the fix (section 10). The numbers `passed=18` and `3 passed` of AC-9 are therefore
counted (15 hidden + 3 visible), not measured (U-1). Also **NOT VERIFIED** (section 15): the
window following the pointer during a real drag on the empty band (U-3), and that the control
run did not reproduce the zoom itself (U-2).

## 0. Parts, files and order

BASE is `bcd62f7`. The working tree at BASE has exactly these 3 pre-existing lines in
`git status --short`, which stay as they are: ` M .gitignore`, `?? docs/specs/refactor-handoff.md`,
`?? docs/specs/refactor-step1-progress.md`.

| Part | Fixes | Patch (normative text) | Files | Commit |
|---|---|---|---|---|
| A | SK-1, SK-2; the test layer of section 4 | `target/bf1-base-keep/bf1-part-a.patch` (1030 lines; 758 lines in, 23 out) | list A, 13 | A |
| B | SS-1, SS-2, SS-3, SS-4; the copy guard D-BF1-24 | `bf1-part-b.patch` (520 lines; 350 in, 8 out) | list B, 6 | B |
| C | TS-3, TS-2, TS-8 | `bf1-part-c.patch` (199 lines; 118 in, 5 out) | list C, 4 | C |
| D | SK-3 | `bf1-part-d.patch` (80 lines; 39 in, 0 out) | list D, 3 | D |
| E | TS-1, TS-4, VS-1, TS-7 | `bf1-part-e.patch` (1000 lines; 677 in, 30 out) | list E, 13 | E |
| R | records (section 17) | none: this file only | this spec | F |

List A (2 new files marked `+`):

```
crates/inkterm-app/src/app.rs
crates/inkterm-app/src/win/ime.rs
crates/inkterm-app/src/win/input.rs
crates/inkterm-app/src/win/mod.rs
crates/inkterm-app/src/win/panes.rs
crates/inkterm-app/src/win/window_e2e.rs        +
crates/inkterm-app/tests/it/hook_guard.rs
crates/inkterm-app/tests/it/main.rs
crates/inkterm-app/tests/it/window_e2e.rs       +
docs/MAP.md
docs/specs/ci.md
justfile
scripts/ci/run.sh
```

List B: `crates/inkterm-app/src/app.rs`, `crates/inkterm-app/src/layout/model.rs`,
`crates/inkterm-app/src/session_glue.rs`, `crates/inkterm-app/src/win/panes.rs`, `crates/inkterm-app/src/win/window_e2e.rs`,
`crates/inkterm-app/tests/it/window_e2e.rs`.

List C: `crates/inkterm-app/src/app.rs`, `crates/inkterm-app/src/tab_editor.rs`, `crates/inkterm-app/src/win/tabbar.rs`,
`crates/inkterm-app/src/win/window_e2e.rs`, `crates/inkterm-app/tests/it/window_e2e.rs`.

List D: `crates/inkterm-app/src/win/panes.rs`, `crates/inkterm-app/src/win/window_e2e.rs`,
`crates/inkterm-app/tests/it/window_e2e.rs`.

List E (1 new file marked `+`):

```
crates/inkterm-app/src/audit_b_tests.rs
crates/inkterm-app/src/sidebar_record_tests.rs
crates/inkterm-app/src/win/input.rs
crates/inkterm-app/src/win/mod.rs
crates/inkterm-app/src/win/panes.rs
crates/inkterm-app/src/win/sidebar_input.rs
crates/inkterm-app/src/win/tabbar.rs
crates/inkterm-app/src/win/window_e2e.rs
crates/inkterm-app/tests/it/window_e2e.rs
crates/inkterm-core/src/sidebar/rename.rs
crates/inkterm-macos/src/lib.rs
crates/inkterm-macos/src/titlebar.rs            +
docs/MAP.md
```

No `Cargo.toml`, no `Cargo.lock`, no workflow file and no test fixture changes. Every part is a
patch from the spike, applied with `git apply` and checked against a sha256 manifest of the
files it touches (`bf1-part-<x>.sha256`, one line per file of the list); the developer writes no
code. The keep files exist twice, byte for byte the same (verified: `cmp` of the two `shasum`
listings): `target/bf1-base-keep/` in the repository and
`~/.local/share/inkterm-refactor/bf1-base-keep/`.

Order (D-BF1-60): preconditions -> Part A -> fast gates -> commit A -> Part B -> gates -> commit
B -> ... -> commit E -> the heavy block on the committed tree (`ci full` without the bench
stages, then the visible stage) -> records (commit F). **Crash and data loss first** (A, B), then
the rename feature (C), then SK-3 (D), and the title-bar band last (E). The owner's list put the
title bar before SK-3; they are swapped because Part E is the one part whose proof on a real
title bar is still open: everything before it is proven and can be kept if E stops (section 18).
Parts depend on each other only through the two test-layer files (`win/window_e2e.rs`,
`tests/it/window_e2e.rs`), which every part extends, so the patches apply only in this order.

## 1. Facts this spec builds on

### 1.1 The bugs of this spec, where they sit at BASE (sourced: `ALL.md`; lines re-read where marked)

| Bug | What the user sees | Root at BASE |
|---|---|---|
| SK-1 | A key typed into a pane that shows its exit message quits the whole application | the held branch of `Win::key` returned `true`, and `true` means Quit to the caller (`crates/inkterm-app/src/win/input.rs`, verified; same for an IME commit, `win/ime.rs`) |
| SK-2 | Escape during a drag of the sidebar's width handle quits the application | the Escape-during-drag branch of `Win::key` returned `true` (verified) |
| SS-1 | A window with a zoomed tab is not restored; its saved layout is then overwritten | `Win::restore_layout` needs a size for every pane from `layout_now().resize`; a zoomed tab lays out only its zoomed pane (`crates/inkterm-app/src/win/panes.rs:1305-1310`, `layout/model.rs:446-476`, verified) |
| SS-2 | `inkterm --working-directory DIR` as the first instance destroys the saved session | `restore_session` returned early on `working_directory`, the saver still wrote (`app.rs:1205`, `app.rs:2651`, verified) |
| SS-3 | A change made less than 1 s before the last window closes is never saved | the debounced write comes after the window is gone; a state without windows is never written (`session_glue.rs` `should_write`, verified); nothing flushed before the removal |
| SS-4 | A damaged or newer-version `session.json` is overwritten without a copy | `Session::load` returns `None`, a fresh window opens, the saver writes 1 s later (verified) |
| TS-3 | Every inline rename (tab bar, menu, sidebar row) closes itself as it opens | `tab_editor.rs:127-134`: `makeFirstResponder:` then `selectText:`; the second ends the edit the first began, and that end cancels the rename (verified by reading; spike) |
| TS-2 | Window > Rename Tab does nothing with one tab | the editor needs a tab cell; without a tab bar there is none (`layout/model.rs:602-605`, sourced) |
| TS-8 | Return on an untouched rename freezes the automatic title | the editor opens with the automatic label and the commit stores it (`win/tabbar.rs`, verified) |
| SK-3 | In a zoomed tab a focus change by keyboard or sidebar un-zooms the model but not the screen; keys go to a hidden pane | `Tab::focus` clears `zoomed` (`layout/tab.rs:287-293`, verified); `focus_pane` / `change_focus` never lay out again (`win/panes.rs`, verified) |
| TS-1 | A double-click on a tab zooms the window | the tab bar lies in the band of a transparent title bar with full-size content (`win/mod.rs:857-858`, verified); winit 0.30.13's content view does not override `mouseDownCanMoveWindow`, so AppKit treats presses there as title-bar presses (sourced: the hunt's probe printed `mouseDownCanMoveWindow=true`; the zoom was seen on a visible window, run 1 and run 3) |
| TS-4 | A drag that starts on a tab moves the window | same root (sourced; the hunt could not reproduce the window move with posted events: PLAUSIBLE) |
| VS-1 | A click on the left part of the tab bar does not select the tab | AppKit's title text field (x 82..474 pt, y 8..24 pt in the band) takes the press (sourced: visible run 2 and run 3) |
| TS-7 | Tab and row double-clicks use a fixed 500 ms | `inkterm-core/src/sidebar/rename.rs:14` `DOUBLE_CLICK`, used by `win/tabbar.rs` and by `is_row_double` (verified) |

### 1.2 What a hidden window can and cannot show (spike)

- A window started with `--bench-hidden` is its own first responder: an `NSEvent` posted to the
  application's queue or given to `-[NSWindow sendEvent:]` does not reach winit's view. Mouse
  events given straight to the content view's `mouseDown:` / `mouseDragged:` / `mouseUp:` and key
  events given to the first responder's `keyDown:` / `keyUp:` do, and run the same winit and
  application code a real event runs from that point on.
- The title bar is not on that path: `-[NSApplication sendEvent:]`, the window's hit test and the
  title-bar view are skipped. **A hidden run proves what the application does with a press it
  receives; only a visible run proves that it receives it.**
- An inline rename works in a hidden window: the field editor becomes the first responder and
  takes typed letters and Return (spike: `rename-one-tab`).
- `-[NSWindow performZoom:]` zooms a hidden window (spike: `zoomed=true` after `band-double`).
- An automation run (`--exit-after`, `--bench-hidden`) takes no instance lock, forwards to no
  running instance and neither reads nor writes the session file (`session_enabled`,
  `app.rs:2651`, verified). The session tests need the save and restore paths, so `session-*`
  scenarios switch them on inside the `e2e-hooks` build only (D-BF1-12).

### 1.3 Counts at BASE (sourced: step 9 record R9-REC-1, `docs/handoff/artifacts/ci-full-last.txt`)

| What | BASE |
|---|---|
| `just ci full` stage `test` | `passed=1817 failed=0 ignored=50` |
| listings default / e2e / soak (tests/ignored) | 1862/50, 726/56, 626/2 |
| `unsafe` tokens (files/tokens): workspace, `crates/inkterm-app/src`, `crates/inkterm-macos` | 34/304, 20/204, 5/66 |
| `just ci full`: stages | 29 (23 non-bench, 6 bench) |

### 1.4 How the ci driver runs (verified: `scripts/ci/run.sh:24`, `:54`, `:71`)

`FULL_STAGES` lists the stages of `just ci full`; a stage runs in a cleared environment (`env
-i`) with a fixed pass-through; `stage_timeout` gives the `e2e-*` stages 600 s; `stage_needs_gui`
skips them (`reason=gui`) without a logged-in GUI session. `e2e-hotkey` is `SKIP reason=visible`
unless `CI_VISIBLE=1`. `ci-meta` fails when a `justfile` recipe named `e2e-*` is not a stage, and
the test `bug_b_026_the_ci_spec_table_lists_every_full_stage`
(`crates/inkterm-app/tests/it/audit_e2e_features.rs:968`) fails when a stage has no row in
`docs/specs/ci.md`. Part A therefore adds the recipe, the stage and the row together.

## 2. Goal

1. No key, and no Escape, ends the application unless it is the Quit shortcut.
2. The session file survives a zoomed tab, a folder launch, a quick close of the last window
   and a file this build cannot read; a file the restore cannot bring back in full is copied
   before it is overwritten.
3. Inline rename works: it opens, stays open, takes text, and works without a tab bar.
4. A zoomed tab that loses its zoom shows every pane again.
5. The tab bar owns its presses: a click selects, a double-click renames, a drag reorders; the
   empty part of the band behaves as a title bar (drag moves the window, double-click runs the
   user's title-bar action).
6. Every one of these has a regression test through the real binary and a real `NSWindow`; a
   bug of this kind found later by the owner counts as a missing test of this layer.

## 3. Scope and non-goals

In scope: the 14 bugs of 1.1 and the test layer. Not in scope, decided in section 21 and built
by `bugfix-2`: MR-1, MR-2, MR-3, MR-4, MR-5, MR-6, MR-7, SK-4, SK-5, SK-6, SK-7, SS-5, TS-5,
TS-6, VS-2.

Why two specs (D-BF1-61): Parts A to E are all reachable by one test layer and one heavy block,
and every one of them could be proven in the spike except the visible half of E. The other 15
need different instruments (a non-activating panel over another application for MR-1, an Apple
Event during a modal alert for MR-2 and VS-2, a display move for MR-5, two screens of different
scale for TS-6, a GPU device loss for MR-6) or a design that depends on a measurement not yet
made (VS-2, MR-3, MR-4). Putting them here would hold the crash and data-loss fixes back behind
spikes that cannot run on a locked screen. VS-2 was on the owner's list for this spec; it moved
because its cause is not attributed (D-BF1-72).

Not changed by this spec: the session file format, any key binding, any configuration key, the
tab bar's look, the sidebar, the renderer, the session server (`crates/inkterm-mux`,
`crates/inkterm-mux-proto`), any dependency.

## 4. The real-window test layer T-WIN (Part A; D-BF1-10..D-BF1-17)

### 4.1 The hook

A new module `crates/inkterm-app/src/win/window_e2e.rs`, compiled only with the cargo feature
`e2e-hooks` (`#[cfg(feature = "e2e-hooks")] pub(crate) mod window_e2e;` in `win/mod.rs`), in the
pattern of `win/wake_e2e.rs`:

- `ENV = "INKTERM_WINDOW_E2E"`; its value names a scenario. `script(scenario)` returns the
  scenario's steps, each with the time in ms it waits after the step before. An unknown name
  prints `window e2e: error=unknown-scenario` and the run ends with exit code 2.
- `Step`: `NewTab`, `Act(Action)` (a configured action, run as its shortcut would), `Type(bytes)`
  (bytes typed into the focused pane's shell), `Press(Spot, clicks)`, `Move(Spot)`,
  `Release(Spot, clicks)` (left button), `Key(Key)` (a press and its release), `Report(label)`,
  `Exit`. `Spot`: `Handle(dx)` (the sidebar's width handle), and from Part E `Tab(i)`, `BarEmpty`,
  `Strip` (the title strip without a tab bar, 60 pt from the window's right edge) and
  `StripSide` (the same strip over the expanded sidebar, 30 pt left of the sidebar's right
  edge: right of the window buttons, left of the width handle). `Key`: `Char(c)`, `Escape`, and
  from Part C `Return`.
- `Probe` (`from_env`, `at_start`, `poll`, `next_due`) is an `App` field; `App::window_poll`
  runs in `about_to_wait`, `window` is one of the deadlines of `next_deadline`. The probe drives
  the oldest regular window. `Report(label)` prints one line
  `window e2e: <label> windows=<n> <state>`; `Exit` prints `window e2e: done` and ends the loop;
  a step that cannot run prints `window e2e: error=step` and ends the loop.
- The state of a report line (`Win::window_e2e_state`), fields in this order, each `key=value`
  without spaces: `frame` (WxH of the window frame, points), from Part E `origin` and
  `title_text`, `zoomed`, `mini`, `tabs`, `active`, `order` (tab ids), `titles` (a tab's fixed
  title or `-`), `rename`, `editor`, `panes`, `shown` (the laid-out pane ids), `focused`,
  `tab_zoomed`, `hold`, `sidebar` (its width in points), `ghost` (a sidebar drag is shown), from
  Part B `sizes` (one entry per pane, comma-separated: `<pane id>:<cols>x<rows>/<cols>x<rows>`,
  the size the pane's terminal has, then the size the last layout gave the pane, `-` for a pane
  that is not laid out; the second half is read through `Model::laid_out_size`, a function of
  the `e2e-hooks` build only), and from Part E `band`, `band_actions`, `dbl`.
- Delivery (D-BF1-11). Events are made with `NSEvent` factory methods for the window and handed
  over from an `NSTimer` block 20 ms later, outside the winit handler that scheduled them. **On
  a visible window** mouse events are posted to the application's queue
  (`-[NSApplication postEvent:atStart:NO]`) and key events go to `-[NSWindow sendEvent:]`.
  **On a hidden window** mouse events go to the content view's `mouseDown:` / `mouseDragged:` /
  `mouseUp:` and key events to the first responder's `keyDown:` / `keyUp:` (the content view
  when the window itself is the first responder). The owner asked for `NSWindow sendEvent:`
  for both; the queue is used for the mouse because AppKit's own tracking loops read the
  following events from the queue and `NSApp.currentEvent` must be the press when the
  application starts a window drag (section 8). The pointer and the keyboard of the machine are
  never touched: no `CGEvent`, no `CGWarpMouseCursorPosition`.
- `Win::window_e2e_front`: a window that is on screen is brought to the front and made key at
  the first poll (`activateIgnoringOtherApps:`, `makeKeyAndOrderFront:`); a hidden one stays
  hidden.
- `session_run()` (Part B; D-BF1-12): `true` when the scenario name starts with `session-`.
  Only then, and only in the `e2e-hooks` build, `session_enabled` returns `opts.restore` and
  `keeps_running` returns `true` for the automation run, so the run reads and writes the session
  file of its (temporary) HOME and stays open without a window, as a launch by hand does.

`tests/it/hook_guard.rs` gains `default_build_has_no_window_e2e_hook` (the default binary does
not contain the string `INKTERM_WINDOW_E2E`), in the pattern of the other hook guards.

### 4.2 The tests

`crates/inkterm-app/tests/it/window_e2e.rs` (`#![cfg(feature = "e2e-hooks")]`), module
`window_e2e` of the test target `it`. `start(run, prepare)` lays out a temporary folder
(`home`, `cfg`, `state`, `cache`, `tmp`, `work`), writes the run's own `inkterm.toml`
(`[sidebar] mode`, `[shell_integration] inject = false`) and starts the debug binary with a
cleared environment (`HOME`, `XDG_*`, `TMPDIR` in that folder, `INKTERM_TEST_SHELL=/bin/sh`,
`INKTERM_WINDOW_E2E`, a fixed `PATH`), `--config`, `--exit-after 30000`, `--cursor-blink off`,
`--no-flicker`, and `--bench-hidden` unless the run is visible. It asserts exit code 0, no
`panicked`, no `window e2e: error=`, and the line `window e2e: done` (a run that ends early, as
the two crash bugs did, fails here). `Ran::field(label, key)` reads one value of one report
line; `Ran::again(run)` starts another run in the same folders (a relaunch, for the session
tests). Every test is `#[ignore]` and named `hidden_*` or `visible_*`.

### 4.3 Where it runs (D-BF1-13..D-BF1-16)

- Recipe `just e2e-window`: runs the filter `window_e2e::hidden_`; with `CI_VISIBLE=1` in its
  environment it first checks the screen and **fails closed** (D-BF1-15): it reads
  `reg="$(/usr/sbin/ioreg -n Root -d1)"`; when that command fails the recipe prints
  `e2e-window: cannot read the screen state` and fails; when `grep -c '"IOConsoleLocked" = Yes'`
  on `$reg` does not print `0` it prints `e2e-window: the screen is locked; the visible tests
  need an unlocked screen` and fails. A locked screen, and a screen whose state cannot be read,
  are never a silent skip. Then it also runs `window_e2e::visible_`. Each filter must list at
  least one test (D-R1-24). `--test-threads=1`.
- Stage `e2e-window` of `just ci full`: after `e2e-wake` in `FULL_STAGES` (30 stages, 24
  non-bench), 600 s, a `gui` stage. `scripts/ci/run.sh` passes `CI_VISIBLE=1` through to this
  stage only, and only when the caller set it.
- **`CI_VISIBLE=1` without a logged-in GUI session** never reaches the recipe: the driver skips
  the stage as it skips every `gui` stage (`stage e2e-window SKIP reason=gui`), so the lock
  check does not run and nothing fails. That skip is not a pass of the visible tests: AC-9
  greps for `stage e2e-window PASS ... passed=18` and prints `0` on a SKIP line, which is
  H-STOP (D-BF1-15).
- **Default ci** (`just ci full`, the pre-push hook, the heavy block): the hidden tests. No
  window appears; nothing new is asked of the machine.
- **By hand, on an unlocked screen**: `CI_VISIBLE=1 just ci full e2e-window`. A window appears
  for a few seconds per visible test, takes the keyboard focus while it is up, and is driven
  only by events made inside its own process. This is the only form in which the visible tests
  run. GitHub Actions never runs an `e2e-*` stage (`.github/workflows/ci.yml`, unchanged).
- Between commit A and commit D there is no `visible_*` test, so `CI_VISIBLE=1 just e2e-window`
  fails there by design ("filter ... matches no test"). No step of this spec runs it before
  commit E.

### 4.4 The rule for later bugs (D-BF1-17)

A bug in window, tab-bar, title-bar, focus, rename or session behaviour that reaches the owner
is fixed together with a scenario and a test in this layer that fails without the fix. A new
`Step`, `Spot` or `Key` variant is added in the same commit as its first use.

## 5. Part A: a key never quits (SK-1, SK-2)

Normative text: `bf1-part-a.patch`. Behaviour (normative):

- **D-BF1-1 (SK-1).** In a pane that shows its exit message (FR-PTY-4, "until a key press"), a
  key press closes **that pane**, through the path Close Pane uses after its confirmation
  (`Win::close_held_pane` -> `close_pane_id`). The last pane of a tab closes the tab, the last
  tab closes the window through `close_requested`, and the application then follows its normal
  last-window rule. This is what Ghostty does ("press any key to close") and what SPEC FR-PTY-4
  says.
- **D-BF1-2.** Not every key counts (`hold_key_closes(modifier_only, cmd, elsewhere, repeat)`):
  a bare modifier does nothing; a key with Cmd stays a shortcut or a menu key (Terminal.app and
  iTerm2 keep their shortcuts in a finished session); a key typed while the pane's search field
  is open, or while the sidebar has the keyboard, goes there. An IME commit follows the same
  rule (`Win::ime_commit` now returns nothing).
- **D-BF1-4.** A key **repeat** never closes a held pane (`repeat` of the key event; the fourth
  argument of `hold_key_closes`): a key held down while the shell ends, or held after it closed
  one exited pane, does not close the exited panes behind it one after the other. The key that
  closed the pane is recorded in the consumed-key set of the pane that has the focus afterwards
  (`consumed.press(physical_key)` on the active pane, skipped when the close ended the window),
  so its release is swallowed there and not sent to that pane's program. The unit test asserts
  the repeat rule; the consumed-key line has no test of its own in this spec (spike: it
  compiles and every existing test passes; the general case is SK-4, `bugfix-2`).
- **D-BF1-3 (SK-2).** Escape during a drag of the sidebar's width handle ends the drag (the
  width goes back) and returns `false`. `Win::key` returns `true` only for the Quit shortcut;
  its doc comment says so.
- SK-4 in general (the consumed-key set is per pane, so the release of a key whose press moved
  the focus by a shortcut can reach the next pane) is unchanged here and fixed by `bugfix-2`;
  D-BF1-4 closes only the case this part creates.

## 6. Part B: the session file is not lost (SS-1..SS-4)

Normative text: `bf1-part-b.patch`.

- **D-BF1-20 (SS-1).** `Win::restore_layout`: **every restored pane starts at its own size**,
  the one `layout_now().resize` holds for it. Only a pane that has no size there because it is
  behind the zoomed pane of its tab (`Tab::is_zoomed`) falls back to the size of that tab's
  focused pane, which is the zoomed one; the layout that ends the zoom gives it its own size
  (`Model::relayout` reports a resize for a pane it has no size for). A pane with neither is
  the old failure (`a restored pane has no room`). The zoom itself is restored as saved.
  (Draft 2 used the focused pane's size for every pane of every tab: a split came back with all
  its shells at one size until the next window resize. The test `session-split` holds this.) Other terminals do not persist a
  zoom at all; Inkterm's session format does, so the restore honours it.
- **D-BF1-21 (SS-2).** A first-instance launch with `--working-directory DIR` restores the
  saved session **and** opens one more window in `DIR`. This is what macOS applications with
  window restoration do when opened with a document (U-5). The alternative (open only `DIR` and stop saving for that
  run) keeps the file but silently stops persisting a working session, so it was not taken.
  User-visible change, ruled by D-BF1-73.
- **D-BF1-22 (SS-3).** `App::remove_win` writes the session (`Saver::flush`) before it removes
  the last regular window (not the hotkey window). It covers every way a window goes: the red
  button, Close Window, the shell of the last pane ending, a tab moved out.
- **D-BF1-23 (SS-4).** When the session file exists as a regular file and cannot be read
  (damaged, too large, or a newer `version`), `restore_session` moves it to `session.json.bad`
  next to it (`session_glue::keep_unreadable`), replacing an older `.bad`, before the saver can
  write. One generation is kept, as Chrome keeps `Preferences.bad`. A missing file, a file that
  reads, a symlink and anything else that is not a regular file are left alone. The log line is
  `session: unreadable file kept aside` with the new path.
- **D-BF1-24 (the general guard).** When the file reads but the restore brings back **fewer
  windows than the file holds**, `restore_session` **copies** `session.json` to
  `session.json.bad` before the saver can write (`session_glue::keep_if_incomplete(path,
  opened)`: it loads the file once more, counts its `windows`, and calls `keep_copy` when
  `restore_incomplete(opened, saved)`, that is `opened < saved`). It runs in both places a
  window can be lost: when `load_restored` gives nothing although the file reads (`opened` is
  0), and after the loop over the restored windows (a window the restore dropped, or one whose
  `add_win_with` failed). The copy is written to `session.json.bad.part` and renamed, replaces
  an older `.bad` (the one generation of D-BF1-23), and leaves `session.json` in place. A file
  that holds no window has nothing to lose and is not copied, so an empty session never
  replaces a kept `.bad`. The log line is `session: not fully restored, a copy is kept` with
  the copy's path. This is the net under SS-1 and under any later bug of its kind: a layout
  the restore cannot bring back is on disk once more before it is overwritten.

## 7. Part C: inline rename works (TS-3, TS-2, TS-8)

Normative text: `bf1-part-c.patch`.

- **D-BF1-30 (TS-3).** `TabEditor::open` no longer sends `makeFirstResponder:`; `selectText:`
  alone starts the edit and selects the text.
- **D-BF1-31 (TS-2).** When no tab cell shows the tab (one tab under `tab_bar = "auto"`, or
  `"never"`, and the sidebar not expanded), the editor opens in the title strip
  (`barless_editor(view_w, sidebar_w, strip_h)`): 220 pt wide, the full height of the strip
  (`TITLEBAR_PT`, 28 pt), centred over the content right of the sidebar, never left of 78 pt
  (the window buttons), never narrower than 120 pt. macOS renames a document in its title bar
  the same way. With the sidebar expanded the row of the tab is renamed, as before.
- **D-BF1-32 (TS-8).** A commit whose text equals the text the editor opened with (after
  trimming) stores nothing (`rename_unchanged`): an automatic title stays automatic. This is
  the rule the sidebar rows already have (`sidebar::rename::commit_unchanged`).

## 8. Part E: the title-bar band (TS-1, TS-4, VS-1, TS-7)

Normative text: `bf1-part-e.patch`. This is option (b) of the bug hunt.

- **D-BF1-40.** `inkterm_macos::titlebar::claim_presses(view)` adds the method
  `mouseDownCanMoveWindow` (answer NO) to the class of winit's content view with
  `class_addMethod`, once per window creation (`Win::new`; a second call is a no-op because the
  class then has the method). It returns whether the view answers NO afterwards; `false` is
  logged as a warning. No winit code is patched and no class is replaced. Chromium keeps
  its tab strip in the title bar by the same answer (U-4).
- **D-BF1-41.** The application moves the window itself. A left press is a **band press** when
  it lands (a) in the tab bar outside every tab cell, or (b) with no tab bar shown, in the top
  28 pt of the window (`in_title_strip`; any other button there is swallowed, as the title bar
  swallowed it before). Not in full screen and not in the hotkey window (`plain_window`). A band
  press that is not the second of a double-click calls `titlebar::drag(window)`:
  `-[NSWindow performWindowDragWithEvent:]` with `NSApp.currentEvent`, only when that event is a
  left press of this window.
- **D-BF1-42.** Two band presses within `NSEvent.doubleClickInterval` are a double-click
  (`is_band_double`) and run the action of System Settings > Desktop & Dock > "Double-click a
  window's title bar to" (`double_click_action`: `AppleActionOnDoubleClick` = `Maximize`,
  `Minimize` or `None`, else the older `AppleMiniaturizeOnDoubleClick`; anything else, the
  value `Fill` of newer systems among it, zooms) with `performZoom:` or `performMiniaturize:`.
  This is what Terminal.app, Ghostty and every native title bar do.
- **D-BF1-43 (VS-1).** While the tab bar is shown the window's title text is hidden
  (`NSWindowTitleVisibilityHidden`; `Win::sync_title_text`, called from every layout), so no
  AppKit text field lies over the tabs; Ghostty (tabs in the title bar), Chrome and VS Code show
  no title text over their tabs either. Without a tab bar the title text is shown as before. The
  title itself (Window menu, Mission Control, accessibility) is unchanged.
- **D-BF1-45 (the strip over the sidebar).** With no tab bar shown, the top 28 pt are the
  title bar **over the expanded sidebar too**. `Win::mouse_button` tests this before it offers
  the press to the sidebar (`Win::strip_over_sidebar`: no pointer capture, the sidebar's hit
  test says neither `Outside` nor `Handle`, and `in_title_strip`): a left press there is a
  band press (D-BF1-41, D-BF1-42), any other button is swallowed, and the release of either is
  swallowed (`swallow_release`). The sidebar has no control in that strip: its header starts
  below it (`title_inset`, `crates/inkterm-workspace/src/sidebar.rs:338`, verified). The width
  handle keeps its presses over its whole height, the strip included. A point of the strip
  outside the sidebar goes the way of D-BF1-41 as before (after the quick bar and the search
  pill). (In draft 2 the sidebar took these presses and did nothing with them: the window
  could not be moved or zoomed by the strip above the sidebar.)
- **A tab cell never moves or zooms the window**: a press on a cell selects it and arms the tab
  drag, a second press within the interval opens the rename (D-FIX-15, unchanged), the close
  button closes.
- **D-BF1-44 (TS-7).** The double-click time of tabs, of the band and of the sidebar's rows is
  `NSEvent.doubleClickInterval`, read at each press (`titlebar::double_click_interval`).
  `is_double_click` (tab bar) and `inkterm_core::sidebar::rename::is_row_double` take the
  interval as a parameter; the constant `DOUBLE_CLICK` (500 ms) stays as the value the tests
  pass.
- `inkterm-macos` gains the module `titlebar` (one new `pub mod`); it uses only `objc2`,
  `objc2-app-kit` and `objc2-foundation` features the crate already enables.

What a hidden run proves of this part, and what only AC-9 proves: 1.2.

## 9. Part D: a zoomed tab that loses its zoom is laid out again (SK-3)

Normative text: `bf1-part-d.patch`. **D-BF1-50.** `Win::focus_pane` and `Win::change_focus`
remember whether the active tab was zoomed; when the focus change ended the zoom they call
`relayout_panes` after `settle_focus` (`relayout_after_zoom`). The model's rule stays: a focus
change ends the zoom (tmux does the same when another pane is selected; the
model's rule is the older decision and is kept).

## 10. Tests

Every test below is new. "Fails without the fix" was run in the spike: the fix lines were taken
out of the tree of the part, the test was run and failed with the message quoted, and the lines
were put back.

| Part | Test | Kind | Bug | Fails without the fix (spike) |
|---|---|---|---|---|
| A | `win::input::tests::a_key_closes_an_exited_pane_unless_it_belongs_elsewhere` (asserts the key repeat of D-BF1-4 too) | unit | SK-1 | new function; no BASE form |
| A | `hook_guard::default_build_has_no_window_e2e_hook` | default-build guard | - | guard of the hook |
| A | `window_e2e::hidden_a_key_in_an_exited_pane_closes_only_that_pane` (`hold-key`) | hidden | SK-1 | yes: the run ends before `window e2e: done` |
| A | `window_e2e::hidden_escape_during_a_sidebar_drag_only_ends_the_drag` (`esc-drag`) | hidden | SK-2 | yes: the run ends before `window e2e: done`; the scenario also ran once on a visible window in the spike, before the screen locked: PASS with the fix |
| B | `session_glue::tests::an_unreadable_session_file_is_kept_aside` | unit | SS-4 | new function |
| B | `session_glue::tests::a_session_that_is_not_fully_restored_is_kept_as_a_copy` (`restore_incomplete`, `keep_copy`, `keep_if_incomplete`) | unit | D-BF1-24 | new functions |
| B | `window_e2e::hidden_restored_panes_start_at_their_own_sizes` (`session-split`: Split Right, Split Down, quit; `session-report`: every entry of `sizes` has two equal halves, and at least two panes differ) | hidden, two launches | SS-1 (D-BF1-20) | yes, on the Part B code of draft 2: `a pane's terminal has another size: 2:48x14/48x30,3:48x14/48x13,4:48x14/48x14`; with the fix `2:48x30/48x30,3:48x13/48x13,4:48x14/48x14` |
| B | `window_e2e::hidden_a_session_that_is_not_fully_restored_is_kept_as_a_copy` (`session-report` on a file of one window whose only tab has a split with one child and no ratio) | hidden | D-BF1-24 | yes: no `session.json.bad` (the file reads, so D-BF1-23 does not move it) |
| B | `window_e2e::hidden_a_zoomed_tab_comes_back_from_the_session` (`session-zoom`, `session-report`) | hidden, two launches | SS-1 | yes: `the split is gone`, 1 pane instead of 2 |
| B | `window_e2e::hidden_a_folder_launch_keeps_the_saved_session` (`session-tabs`, `session-report` twice) | hidden, three launches | SS-2 | yes: `restored + the folder`, 1 window instead of 2 |
| B | `window_e2e::hidden_a_change_just_before_the_last_window_closes_is_saved` (`session-last-close`, `session-report`) | hidden, two launches | SS-3 | yes: `the second tab was lost` |
| B | `window_e2e::hidden_an_unreadable_session_file_is_kept_aside` (`session-report`) | hidden | SS-4 | yes: no `session.json.bad` |
| C | `win::tabbar::rename_tests::the_editor_without_a_bar_is_centred_in_the_title_strip`, `..::a_rename_that_keeps_the_opening_text_changes_nothing` | unit | TS-2, TS-8 | new functions |
| C | `window_e2e::hidden_rename_tab_works_with_one_tab_and_no_bar` (`rename-one-tab`) | hidden | TS-2, TS-3 | yes, each fix alone: `no rename is open` |
| C | `window_e2e::hidden_return_on_an_untouched_rename_keeps_the_automatic_title` (`rename-untouched`) | hidden | TS-3, TS-8 | yes: `the editor is gone` (TS-3), `a title was stored` (`-,env`, TS-8) |
| D | `window_e2e::hidden_a_focus_change_in_a_zoomed_tab_shows_every_pane_again` (`zoom-focus`) | hidden | SK-3 | yes: `shown=4` with the focus on pane 1 |
| E | `inkterm_macos::titlebar::tests::the_double_click_action_follows_the_two_preference_keys` | unit | D-BF1-42 | new function |
| E | `win::tabbar::rename_tests::the_title_strip_is_the_top_of_a_plain_window_without_a_bar`, `..::a_band_double_click_is_two_presses_within_the_interval` | unit | D-BF1-41, D-BF1-42 | new functions |
| E | `audit_b_tests::tab_double_click_needs_the_same_tab_within_500_ms` (extended: a shorter interval refuses a slow pair) | unit | TS-7 | extended assertion |
| E | `window_e2e::hidden_the_empty_tab_bar_is_the_title_bar` (`band-double`) | hidden | D-BF1-41, D-BF1-42 | yes: `the band took no press` |
| E | `window_e2e::hidden_the_title_strip_without_a_bar_is_the_title_bar` (`strip-double`) | hidden | D-BF1-41..D-BF1-43 | yes: `the band took no press` |
| E | `window_e2e::hidden_the_title_strip_over_the_sidebar_is_the_title_bar` (`strip-side`, `[sidebar] mode = "always"`: `band=2`, `band_actions=1`) | hidden | D-BF1-45 | yes: `the band took no press` (`band=0`) |
| E | `window_e2e::hidden_a_tab_takes_its_click_double_click_and_drag` (`tab-double`, `tab-drag`) | hidden | VS-1 (title text), the tab path | yes: `VS-1: the title text` |
| E | `window_e2e::visible_a_tab_takes_its_click_and_double_click_from_the_title_bar` (`tab-double`) | visible | TS-1, VS-1 | yes (draft 2 spike, visible): PASS with the fix; without it the second press opens no rename (`rename=false`) and the title text is shown |
| E | `window_e2e::visible_a_tab_drag_reorders_and_never_moves_the_window` (`tab-drag`) | visible | TS-4 | yes (draft 2 spike, visible): PASS with the fix; without it `no reorder` (order stays `3,5`) |
| E | `window_e2e::visible_a_double_click_on_the_empty_band_runs_the_system_action` (`band-double`, `strip-double`, `strip-side`) | visible | D-BF1-42 | yes (draft 2 spike, visible): PASS with the fix (`zoomed=true`, frame 928x626 -> 1512x896, `dbl=zoom`); without it `the band took no press` (`band=1`). The `strip-side` case is new in draft 3 and has not run on a visible window: NOT VERIFIED (U-1) |

What the visible tests assert: a click on tab 0 (which lies under the place of the title text)
makes it the active tab; two more presses within the interval open the rename editor; the
window's frame is the same in every report, it is neither zoomed nor minimised, and the band
counted no press; a press on tab 0 dragged to tab 1 swaps the tab order and leaves the window's
origin and size alone; a double-click on the empty band, on the title strip and on the title
strip over the expanded sidebar is each counted once, and the window is zoomed exactly when the
reported `dbl` is `zoom`, minimised exactly when it is `minimize`.

What no test covers: the window following the pointer during a band drag (the window server
runs that drag; synthetic events cannot drive it: the bug hunt's finding for TS-4). By hand,
once, after AC-9 (D-BF1-74).

Counts (spike; section 12 uses them): hidden tests 2 / 8 / 10 / 11 / 15 after parts A / B / C / D /
E; visible tests 3 after E.

## 11. Order of steps

| # | Step | Gate |
|---|---|---|
| 1 | Preconditions P-1..P-7; the live-app listing `before` | all as stated |
| 2 | Part A: apply, AC-1 | all lines of AC-1 |
| 3 | Hand-off A to the coordinator (diff, AC outputs); independent review; **the coordinator makes commit A** (13.1) | review PASS |
| 4 | Parts B, C, D, E the same way: AC-2..AC-5, commits B..E (13.2..13.5) | each as stated |
| 5 | Live-app listing `after-1`; `cmp` with `before` | no difference |
| 6 | Wait for the coordinator's line `go heavy block` | - |
| 7 | AC-6 (`ci full`, the 24 non-bench stages), AC-7 (listings), AC-8 (unsafe counts, untouched paths) | H-STOP |
| 8 | Wait for the coordinator's line `go visible` (given only with the screen unlocked and the owner not typing) | - |
| 9 | AC-9 (the visible stage) | H-STOP |
| 10 | Live-app listing `after-2`; `cmp`; the final report; records (section 17); **the coordinator makes commit F** (13.6) | - |

**H-STOP.** A gate of rows 7 or 9 that fails stops the work: nothing is rerun (except by the
`e2e-sound` rule of AC-6), nothing is edited, nothing is reverted. The developer reports the
command, its full output, `target/ci/last.txt` and the stage log. The coordinator rules; the
ruling is written into section 14 before the work continues. For a failing AC-9 the two
rulings prepared here are: (1) the spec is amended (the visible finding is a gap of section 8)
and a commit G fixes it, or (2) commit E is reverted with `git revert` and Parts A to D stand
(section 18).

## 12. Acceptance criteria

Shared shell functions (bash; pasted once per shell):

```bash
RT8() { cargo test --locked --offline -p "$1" --lib "$2" 2>&1 | grep '^test result' | sed -E 's/; [0-9]+ measured.*//'; }
UN8() { for d in "$@"; do find "$d" -name '*.rs' -type f 2>/dev/null; done | LC_ALL=C sort | while read -r f; do n=$(grep -vE '^[[:space:]]*//' "$f" | grep -ow unsafe | wc -l | tr -d ' '); [ "$n" != 0 ] && echo "$n $f"; done; }
UNS() { UN8 "$@" | awk '{s+=$1} END {print NR "/" s}'; }
ST() { awk -v s="$1" '$1=="stage" && $2==s' target/ci/last.txt | sed -E 's/ t=[0-9]+s//'; }
AP() { git apply --check "target/bf1-base-keep/bf1-part-$1.patch" && git apply "target/bf1-base-keep/bf1-part-$1.patch"; echo "rc=$?"; shasum -a 256 -c "target/bf1-base-keep/bf1-part-$1.sha256" | grep -vc ': OK$'; }
```

Preconditions:

- **P-1** `git rev-parse --abbrev-ref HEAD; git rev-parse --short HEAD; git status --short`
  prints `session-server`, `bcd62f7`, then the 3 lines of section 0 and `?? docs/specs/bugfix-1.md`.
- **P-2** `shasum -a 256 target/bf1-base-keep/*` prints exactly the 10 lines of section 17
  "Keep files"; `( cd ~/.local/share/inkterm-refactor/bf1-base-keep && shasum -a 256 * ) | cut -c1-64`
  prints the same 10 hashes in the same order.
- **P-3** `sed -n 1p target/r9-b-artifacts/ci-full-last.txt | grep -c ' sha=3b386eb '` prints `1`
  (the reference heavy block of BASE: step 9's, taken one docs-only commit before `bcd62f7`).
- **P-4** `launchctl managername` prints `Aqua`.
- **P-5** `echo "${CI_VISIBLE:-unset} ${CI_SKIP:-unset}"` prints `unset unset`.
- **P-6** The live-app listing `before` (19.1) is written.
- **P-7** The items of section 22 are ruled and the rulings are recorded in section 14 as new
  D-BF1 ids. **Holds:** D-BF1-71..D-BF1-79. The build starts only after this
  spec's independent review says PASS.

Criteria:

- **AC-1 (Part A).**
  ```bash
  AP a                                              # rc=0, then 0
  git status --short | grep -vc 'gitignore\|refactor-\|bugfix-1.md'     # 13
  cargo fmt --all -- --check; echo "rc=$?"          # rc=0
  just clippy > target/bf1-a-clippy.log 2>&1; echo "rc=$?"              # rc=0
  RT8 inkterm-app a_key_closes_an_exited_pane       # test result: ok. 1 passed; 0 failed; 0 ignored
  caffeinate -dimsu just ci fast; sed -n 1p target/ci/last.txt | grep -c '^ci fast PASS .* pass=3 fail=0 skip=0$'   # 1
  ST test-unit                                      # stage test-unit PASS passed=1178 failed=0 ignored=4 runner=nextest
  caffeinate -dimsu just ci full ci-meta test wanderer-hook-guard e2e-window
  ST ci-meta                                        # stage ci-meta PASS placeholders=13
  ST test                                           # stage test PASS passed=1819 failed=0 ignored=50
  ST wanderer-hook-guard                            # stage wanderer-hook-guard PASS passed=15 failed=0 ignored=0
  ST e2e-window                                     # stage e2e-window PASS passed=2 failed=0 ignored=0
  ```
- **AC-2 (Part B).** `AP b` (rc=0, then 0);
  `git status --short | grep -vc 'gitignore\|refactor-\|bugfix-1.md'` prints `6`;
  `cargo fmt --all -- --check` (rc=0); `just clippy` (rc=0);
  `RT8 inkterm-app session_glue::tests::a` prints
  `test result: ok. 2 passed; 0 failed; 0 ignored`; `caffeinate -dimsu just ci fast`, then
  `ST test-unit` prints `stage test-unit PASS passed=1180 failed=0 ignored=4 runner=nextest`;
  `caffeinate -dimsu just ci full test e2e-window`, then `ST test` prints
  `stage test PASS passed=1821 failed=0 ignored=50` and `ST e2e-window` prints
  `stage e2e-window PASS passed=8 failed=0 ignored=0`.
- **AC-3 (Part C).** The same commands with `c`; the status count prints `4`;
  `RT8 inkterm-app rename_tests` prints `test result: ok. 2 passed; 0 failed; 0 ignored` (this
  line replaces the `RT8` line of AC-2); `test-unit` `passed=1182`; `test` `passed=1823`;
  `e2e-window` `passed=10`.
- **AC-4 (Part D).** The same with `d`; the status count prints `3`; no `RT8` line (the part
  adds no unit test); `test-unit` `passed=1182`; `test` `passed=1823`; `e2e-window`
  `passed=11`.
- **AC-5 (Part E).** The same with `e`; the status count prints `13`;
  `RT8 inkterm-app rename_tests` prints `test result: ok. 4 passed; 0 failed; 0 ignored`;
  `RT8 inkterm-macos titlebar` prints `test result: ok. 1 passed; 0 failed; 0 ignored`;
  `test-unit` `passed=1185`; `test` `passed=1826`; `e2e-window` `passed=15` (the hidden tests
  only: `CI_VISIBLE` is unset).

The status count of AC-1..AC-5 is the number of files of the part's list: the parts before it
are committed when it runs, and the three pre-existing lines and this spec are filtered out.

In AC-1..AC-5 the compiler prints no warning and `clippy` no finding (spike, on every one of the
five trees); any is a stop.

- **AC-6 (row 7) The heavy block: `ci full` without the bench stages.** On the committed tree
  (commits A..E), after the line `go heavy block`, exactly these two lines:
  ```bash
  echo "${CI_VISIBLE:-unset} ${CI_SKIP:-unset}"   # unset unset (else stop)
  caffeinate -dimsu just ci full ci-meta ci-selftest fmt-check clippy test esc deny single-pane-guard net-guard fuzz-check wanderer-hook-guard e2e-fall e2e-lamp e2e-wanderer e2e-mark e2e-sidebar e2e-reopen e2e-wake e2e-window e2e-si e2e-settings e2e-sound e2e-audit e2e-hotkey; mkdir -p target/bf1-artifacts; cp target/ci/last.txt target/bf1-artifacts/ci-full-last.txt; { /usr/sbin/sysctl -n vm.loadavg; /usr/sbin/sysctl -n hw.ncpu; } > target/bf1-artifacts/loadavg-ci-full.txt
  ```
  Then, with `B=target/r9-b-artifacts/ci-full-last.txt` and `N=target/bf1-artifacts/ci-full-last.txt`:
  ```bash
  sed -n 1p $N | grep -c '^ci full .* subset=1$'                                   # 1
  grep -c '^stage ' $N                                                             # 24
  awk '$1=="stage"{print $2}' $N | grep -c '^bench'                                # 0
  diff <(awk '$1=="stage"{print $2, $3}' $B | grep -v '^bench\|^e2e-sound ') <(awk '$1=="stage"{print $2, $3}' $N | grep -v '^e2e-sound \|^e2e-window ') | grep -c '^[<>]'
  #   0 (the 22 other stages have the status they had at BASE; e2e-hotkey SKIP on both sides)
  diff <(awk '$1=="stage"{for (i = 4; i <= NF; i++) if ($i ~ /^(passed|failed|ignored|notrun)=/) print $2, $i}' $B | grep -v '^bench\|^e2e-sound \|^test \|^wanderer-hook-guard ') <(awk '$1=="stage"{for (i = 4; i <= NF; i++) if ($i ~ /^(passed|failed|ignored|notrun)=/) print $2, $i}' $N | grep -v '^e2e-sound \|^test \|^wanderer-hook-guard \|^e2e-window ') | grep -c '^[<>]'
  #   0 (every other stage ran the same number of tests with the same results)
  grep -c '^stage test PASS .* passed=1826 failed=0 ignored=50' $N               # 1
  grep -c '^stage wanderer-hook-guard PASS .* passed=15 failed=0 ignored=0' $N # 1
  grep -c '^stage e2e-window PASS .* passed=15 failed=0 ignored=0' $N              # 1
  awk '$1=="stage" && $2=="e2e-sound"{print $2, $3}' $N                            # e2e-sound PASS, or e2e-sound FAIL: the rule below
  ```
  **The `e2e-sound` rule is D-R8-27** (`docs/specs/refactor-step8.md`, AC-10), word for word,
  with the artifact folder `target/bf1-artifacts/` and the record line prefix `BF1-S:`: a FAIL is
  rerun alone with `caffeinate -dimsu just ci full e2e-sound`, at most twice; a PASS on a rerun
  is recorded as real-device timing; a third FAIL is H-STOP.
- **AC-7 (row 7) Listings.** `target/r2-list.sh target/bf1-artifacts lib` prints
  `default tests=1871 ignored=50`, `e2e tests=752 ignored=74`,
  `soak tests=633 ignored=2`.
- **AC-8 (row 7) Unsafe counts and untouched paths.**
  ```bash
  UNS crates                       # 37/317
  UNS crates/inkterm-app/src       # 22/207
  UNS crates/inkterm-macos         # 6/76
  git diff bcd62f7 HEAD --stat -- crates/inkterm-mux crates/inkterm-mux-proto crates/inkterm-term crates/inkterm-render crates/inkterm-workspace crates/inkterm-input crates/inkterm-audio Cargo.toml Cargo.lock .github tests .gitignore | wc -l | tr -d ' '   # 0
  git diff bcd62f7 HEAD --name-only | wc -l | tr -d ' '                          # 24 (the 23 paths of lists A..E, and this spec)
  ```
- **AC-9 (row 9) The visible stage.** After the line `go visible`, exactly:
  ```bash
  echo "${CI_SKIP:-unset}"                                            # unset
  reg="$(/usr/sbin/ioreg -n Root -d1)" || echo "cannot read the screen state"   # prints nothing (else stop)
  printf '%s\n' "$reg" | grep -c '"IOConsoleLocked" = Yes'           # 0 (else stop: the screen is locked)
  CI_VISIBLE=1 caffeinate -dimsu just ci full e2e-window; cp target/ci/last.txt target/bf1-artifacts/ci-visible-last.txt
  RUN=$(sed -n 1p target/bf1-artifacts/ci-visible-last.txt | grep -o 'run=[^ ]*' | sed 's/run=//'); cp target/ci/$RUN/e2e-window.log target/bf1-artifacts/e2e-window-visible.log
  grep -c '^stage e2e-window PASS .* passed=18 failed=0 ignored=0' target/bf1-artifacts/ci-visible-last.txt   # 1 (15 hidden + 3 visible); 0 also for a SKIP line (reason=gui, no GUI session): H-STOP
  grep -c '^test result: ok. 15 passed; 0 failed' target/bf1-artifacts/e2e-window-visible.log    # 1 (hidden)
  grep -c '^test result: ok. 3 passed; 0 failed' target/bf1-artifacts/e2e-window-visible.log     # 1 (visible)
  grep -o 'dbl=[a-z]*' target/bf1-artifacts/e2e-window-visible.log | sort -u                     # one line: the owner's setting, recorded
  ```
  While this stage runs (about one minute) nobody types or clicks: a visible test window is
  key. Any other output: H-STOP.

## 13. Commits

All commits are made by the coordinator, after the independent review of the part, on
`session-server`; no push. No commit message, file or hand-off carries an AI attribution of any
kind (no `Co-Authored-By`, no "Generated with"). After each commit `git status --short` prints
exactly the 3 pre-existing lines of section 0, or a 4th line ` M docs/specs/bugfix-1.md` after
a mid-run ruling was written into this spec (19.3); that change goes into commit F.

For each commit the staging block is the one `git add --` line below, then
`git diff --cached --numstat -- . ':(exclude)docs/specs/bugfix-1.md' | awk '{a+=$1; d+=$2} END {print NR, a, d}'`,
which prints the numstat given in the heading (anything else: stop, nothing is committed).

### 13.1 Commit A (numstat `13 758 23`)

```bash
git add -- crates/inkterm-app/src/app.rs crates/inkterm-app/src/win/ime.rs crates/inkterm-app/src/win/input.rs crates/inkterm-app/src/win/mod.rs crates/inkterm-app/src/win/panes.rs crates/inkterm-app/src/win/window_e2e.rs crates/inkterm-app/tests/it/hook_guard.rs crates/inkterm-app/tests/it/main.rs crates/inkterm-app/tests/it/window_e2e.rs docs/MAP.md docs/specs/ci.md justfile scripts/ci/run.sh docs/specs/bugfix-1.md
git commit -F - <<'EOF'
fix: a key in an exited pane closes that pane, Escape ends only the sidebar drag

Two keys ended the whole application: any key typed into a pane that
shows its exit message (SK-1), and Escape during a drag of the
sidebar's width handle (SK-2). Both branches of Win::key returned
true, which the caller reads as Quit.

- A key in a held pane closes that pane only; a bare modifier, a Cmd
  key, a key repeat, a key for the open search field or the focused
  sidebar do not. The release of the closing key is swallowed.
- Escape during the width drag ends the drag and nothing else.
- New test layer T-WIN: the hook INKTERM_WINDOW_E2E (e2e-hooks only)
  drives a real window with AppKit events; stage e2e-window of ci full
  runs the hidden tests, CI_VISIBLE=1 adds the visible ones.

Spec: docs/specs/bugfix-1.md (sections 4 and 5, D-BF1-1..D-BF1-4,
D-BF1-10..D-BF1-17).
EOF
```

### 13.2 Commit B (numstat `6 350 8`)

```bash
git add -- crates/inkterm-app/src/app.rs crates/inkterm-app/src/layout/model.rs crates/inkterm-app/src/session_glue.rs crates/inkterm-app/src/win/panes.rs crates/inkterm-app/src/win/window_e2e.rs crates/inkterm-app/tests/it/window_e2e.rs
git commit -F - <<'EOF'
fix: the session file survives a zoomed tab, a folder launch, a quick close and an unreadable file

- SS-1: a pane behind the zoomed pane of its tab is restored (it
  starts at the zoomed pane's size, every other pane at its own); the
  window no longer fails to restore and the file is no longer
  overwritten by a fresh window.
- SS-2: a launch with --working-directory restores the session and
  opens its folder in one more window.
- SS-3: the session is written before the last window is removed.
- SS-4: a session file this build cannot read is kept as
  session.json.bad before the saver writes a new one.
- A file that reads but is not restored in full (fewer windows opened
  than it holds) is copied to session.json.bad first.

Spec: docs/specs/bugfix-1.md (section 6, D-BF1-20..D-BF1-24).
EOF
```

### 13.3 Commit C (numstat `5 123 7`)

```bash
git add -- crates/inkterm-app/src/app.rs crates/inkterm-app/src/tab_editor.rs crates/inkterm-app/src/win/tabbar.rs crates/inkterm-app/src/win/window_e2e.rs crates/inkterm-app/tests/it/window_e2e.rs
git commit -F - <<'EOF'
fix: inline rename stays open, works without a tab bar and keeps an untouched title automatic

- TS-3: the editor no longer cancels itself as it opens (selectText:
  alone starts the edit).
- TS-2: Rename Tab with no tab bar opens the editor in the title strip.
- TS-8: a commit of the text the editor opened with stores nothing.

Spec: docs/specs/bugfix-1.md (section 7, D-BF1-30..D-BF1-32).
EOF
```

### 13.4 Commit D (numstat `3 39 0`)

```bash
git add -- crates/inkterm-app/src/win/panes.rs crates/inkterm-app/src/win/window_e2e.rs crates/inkterm-app/tests/it/window_e2e.rs
git commit -F - <<'EOF'
fix: a focus change that ends a tab's zoom lays the tab out again

SK-3: Focus Pane and a sidebar row un-zoomed the model but not the
screen, so keys went to a pane that was not shown.

Spec: docs/specs/bugfix-1.md (section 9, D-BF1-50).
EOF
```

### 13.5 Commit E (numstat `13 677 30`)

```bash
git add -- crates/inkterm-app/src/audit_b_tests.rs crates/inkterm-app/src/sidebar_record_tests.rs crates/inkterm-app/src/win/input.rs crates/inkterm-app/src/win/mod.rs crates/inkterm-app/src/win/panes.rs crates/inkterm-app/src/win/sidebar_input.rs crates/inkterm-app/src/win/tabbar.rs crates/inkterm-app/src/win/window_e2e.rs crates/inkterm-app/tests/it/window_e2e.rs crates/inkterm-core/src/sidebar/rename.rs crates/inkterm-macos/src/lib.rs crates/inkterm-macos/src/titlebar.rs docs/MAP.md
git commit -F - <<'EOF'
fix: the tab bar owns its presses, the empty band is the title bar

The tab bar lies in the band of the transparent title bar, and AppKit
took its presses: a double-click on a tab zoomed the window (TS-1), a
drag from a tab was the title bar's (TS-4), and the title text field
swallowed clicks on the first tabs (VS-1).

- The content view answers NO to mouseDownCanMoveWindow.
- A press on the empty band starts the system window drag; a
  double-click there runs the user's title-bar action. Without a tab
  bar the band is the top strip of the window, over the sidebar too.
- The title text is hidden while the tab bar is shown.
- Tab, band and sidebar-row double-clicks use the system interval
  (TS-7).

Spec: docs/specs/bugfix-1.md (section 8, D-BF1-40..D-BF1-45).
EOF
```

### 13.6 Commit F (records)

```bash
git add -- docs/specs/bugfix-1.md
git commit -F - <<'EOF'
docs: bugfix 1 records

Spec: docs/specs/bugfix-1.md (section 17).
EOF
```

## 14. Decisions

| Id | Decision | Basis |
|---|---|---|
| D-BF1-1 | A key in a held pane closes that pane only | SPEC FR-PTY-4; Ghostty |
| D-BF1-2 | A bare modifier, a Cmd key, a key for the open search field or the focused sidebar do not close it; an IME commit follows the same rule | Terminal.app, iTerm2 keep shortcuts in a finished session |
| D-BF1-3 | Escape during the sidebar width drag ends the drag only; `Win::key` returns `true` for Quit alone | the function's contract |
| D-BF1-4 | A key repeat never closes a held pane; the closing key is recorded in the consumed-key set of the pane focused afterwards, so its release is swallowed | review of draft 2 (F4); coordinator, 2026-12-08 |
| D-BF1-10 | The test layer is a hook module of the `e2e-hooks` build plus tests of the target `it`, in the pattern of `wake_e2e` | house pattern (refactor step 3) |
| D-BF1-11 | Delivery: queue post (mouse) and `NSWindow sendEvent:` (keys) on a visible window; content view and first responder on a hidden one; never the machine's pointer or keyboard | 1.2 (spike); the owner's hands-off rule |
| D-BF1-12 | `session-*` scenarios switch the session paths on for an automation run, in the `e2e-hooks` build only | 1.2 |
| D-BF1-13 | One new ci stage `e2e-window`, after `e2e-wake`; hidden tests always | D251 pattern |
| D-BF1-14 | The visible tests run only with `CI_VISIBLE=1`, passed through to this stage only | the existing `e2e-hotkey` convention |
| D-BF1-15 | A locked screen fails the visible run; it is never skipped. The check fails closed: `/usr/sbin/ioreg` by absolute path, and a failing `ioreg` fails the recipe. `CI_VISIBLE=1` without a GUI session gives `SKIP reason=gui` from the driver, which AC-9's grep reads as a failure | a skip would read as a pass; review of draft 2 (F5, F6) |
| D-BF1-16 | The visible run is a separate, explicit step (AC-9), not part of the default heavy block | it takes the keyboard focus for a minute |
| D-BF1-17 | A later owner-found bug of this kind gets a scenario and a test here | the owner's rule |
| D-BF1-20 | SS-1: every restored pane starts at its own size; only a pane hidden by the zoom of its tab falls back to the zoomed pane's size | section 6; review of draft 2 (F1) |
| D-BF1-21 | SS-2: restore the session and open the folder window | section 6; D-BF1-73 |
| D-BF1-22 | SS-3: flush in `remove_win` before the last regular window goes | section 6 |
| D-BF1-23 | SS-4: an unreadable file moves to `session.json.bad`, one generation | Chrome's `Preferences.bad` |
| D-BF1-24 | A file that reads but restores fewer windows than it holds is copied to `session.json.bad` (one generation, shared with D-BF1-23) before the saver writes; a file without windows is not copied | review of draft 2 (F3); coordinator, 2026-12-08 |
| D-BF1-30 | TS-3: no `makeFirstResponder:` before `selectText:` | spike; the bug hunt's own check |
| D-BF1-31 | TS-2: without a tab cell the editor sits in the title strip, 220 pt, centred over the content | macOS document-title rename |
| D-BF1-32 | TS-8: a commit of the opening text stores nothing | the sidebar rows' existing rule |
| D-BF1-40 | The content view answers NO to `mouseDownCanMoveWindow`, by `class_addMethod` | option (b) of the bug hunt |
| D-BF1-41 | Band press = empty tab bar, or the top 28 pt without a tab bar; it starts the system window drag; not in full screen, not in the hotkey window | native title bar |
| D-BF1-42 | Band double-click runs the user's title-bar action; unknown values zoom | System Settings; native title bar |
| D-BF1-43 | VS-1: the title text is hidden while the tab bar is shown | Ghostty, Chrome, VS Code |
| D-BF1-44 | TS-7: tab, band and row double-clicks use `NSEvent.doubleClickInterval` | native behaviour |
| D-BF1-45 | Without a tab bar the title strip is the title bar over the expanded sidebar too, tested before the sidebar gets the press; the width handle keeps its presses | review of draft 2 (F2); coordinator, 2026-12-08 |
| D-BF1-50 | SK-3: a focus change that ends the zoom lays out again; the model's rule (focus change ends zoom) stays | tmux |
| D-BF1-60 | Order A, B, C, D (SK-3), E (title bar): proven parts first, the part with an open visible proof last | section 0 |
| D-BF1-61 | Two specs: 14 bugs here, 15 in `bugfix-2` with their decisions made in section 21 | section 3 |
| D-BF1-62 | The developer applies patches and runs gates; the coordinator commits after an independent review of each part | house process |
| D-BF1-63 | The reference of the heavy block is step 9's summary `docs/handoff/artifacts/ci-full-last.txt` | BASE differs from it by one docs commit |
| D-BF1-70 | The `e2e-sound` rule of the heavy block is D-R8-27 | step 8 |
| D-BF1-71 | O-1 closed: AC-9 is the gate of Part E; U-2 (no zoom on a real double-click on a tab) and U-3 (the window follows a drag on the empty band) are checked by hand in the session of D-BF1-74; a failing AC-9 is H-STOP with the two prepared rulings | coordinator, 2026-12-08 |
| D-BF1-72 | O-2 closed: VS-2 is built by `bugfix-2` (section 21), not here | coordinator, 2026-12-08 |
| D-BF1-73 | O-3 closed: SS-2 as D-BF1-21 (restore the session and open the folder window) | coordinator, 2026-12-08 |
| D-BF1-74 | O-4 closed: after AC-9 the owner looks at the six points of O-4 once, in a session of about five minutes by hand; it is a note in BF1-REC-2, not a gate, and does not hold commit F | coordinator, 2026-12-08 |
| D-BF1-75 | O-5 closed: MR-6 is deferred beyond `bugfix-2`; `bugfix-2` adds only the device-lost callback that logs once and writes the session | coordinator, 2026-12-08 |
| D-BF1-76 | D-BF1-71..D-BF1-75, D-BF1-77..D-BF1-79 are pre-build rulings: they live in this table only and are not repeated in BF1-REC-3, which lists only rulings made during the run (as D-R8-53) | coordinator, 2026-12-08 |
| D-BF1-77 | O-6 closed, first half: MR-1 (Secure Keyboard Entry in the hotkey window) is the **first commit** of `bugfix-2` | coordinator, 2026-12-08 |
| D-BF1-78 | O-6 closed, second half: MR-2 (a quit event during a modal alert) is built by `bugfix-2` | coordinator, 2026-12-08 |
| D-BF1-79 | The review of draft 2 (FAIL, findings F1..F9) is ruled: F1 -> D-BF1-20, F2 -> D-BF1-45, F3 -> D-BF1-24, F4 -> D-BF1-4, F5 and F6 -> D-BF1-15, F7 -> D-BF1-77 and D-BF1-78, F8 -> R-5, O-3 and the by-hand list of O-4, F9 -> section 13 and the status counts of AC-2..AC-5. Every patch, manifest, hash and count of this spec is of draft 3 | coordinator, 2026-12-08 |
| D-BF1-80 | The build uses the rustup toolchain 1.98.1: every build command and every ci stage runs with `/opt/homebrew/opt/rustup/bin` first in the `PATH`, `CI_PATH=/opt/homebrew/opt/rustup/bin:/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin` and `RUSTUP_TOOLCHAIN=1.98.1`; `rustup default` is not changed. Homebrew's `rust` formula now ships 1.100.1; it stays installed and is not used. P-0's `cargo --version` therefore reads `cargo 1.98.1 (797e8a9bc 2026-08-05)` without the ` (Homebrew)` suffix; every other P-0 value is unchanged | owner's ruling, 2026-12-09 (a Homebrew upgrade since the spec was recorded) |
| D-BF1-81 | The review of amendment A1 (2026-12-09) found three items; their corrections are written into this spec under this ruling instead of a new BASE commit: the P-0 cargo line (D-BF1-80), the A1 review note in the status header and section 23, and the two `target/r9-b-artifacts/` references (section 1.3, D-BF1-63). The corrected text is staged with commit A (13.1); the tree at BASE stays `db5f49f`. D-BF1-82 adjusts the two clean-tree lines of P-0 and P-1 to tolerate exactly this one modified file | review of A1, 2026-12-09 |
| D-BF1-82 | The clean-tree lines of P-0 (23.3) and P-1 (23.4) read `git status --short | grep -vc '^ M docs/specs/bugfix-1.md$'` and expect `0`: the A1 review corrections (D-BF1-81) are the one line allowed before commit A, as in section 13 and the AC-1..AC-5 status filter. Every other line is a STOP | review of A1, second round, 2026-12-09 |
| D-BF1-83 | AC-3 stopped at `stage e2e-window FAIL passed=9 failed=1`: `hidden_a_change_just_before_the_last_window_closes_is_saved` failed with `the window stayed; left "1", right "0"` (the `closed` report saw the window still up; the other 9 tests passed, the same tree passed the stage in AC-2). The scenario's fixed waits of U-9 were too short under the build's load: in `session-last-close` the wait before `Act(CloseWindow)` goes 300 -> 1000 ms and the wait before `Report("closed")` goes 700 -> 1500 ms (`crates/inkterm-app/src/win/window_e2e.rs`). The stage is rerun as AC-3 states; the Part C manifest (`bf1-part-c.sha256`) is a spike artifact and is not re-checked after this ruling; no other part changes | owner's ruling, 2026-12-09 (AC-3 H-STOP; the fix is the timing, not the code path) |
| D-BF1-84 | The second AC-3 stop: the test failed again with the same `the window stayed` after the timing change of D-BF1-83, so the waits are not the cause. `Act(CloseWindow)` sets `Win::close_requested`, but `App::reap_closed` runs only at the end of `user_event` and `window_event`; the probe runs in `about_to_wait`, and a hidden window that emits no further event never reaps the close. Fix: after `self.window_poll(el)` in `about_to_wait`, the e2e build calls `self.reap_closed(el)` (two gated lines in `crates/inkterm-app/src/app.rs`; the production build is unchanged). Part C gains that file (list C, 5 files), and the AC-3 status count in 23.4 becomes 5; the numstat is the one measured at 13.3. The D-BF1-83 waits stay | owner's ruling, 2026-12-09 (do what the builder recommends) |
| D-BF1-85 | The manifests of Parts D and E (`bf1-part-d.sha256`, `bf1-part-e.sha256`) list the post-apply hash of `crates/inkterm-app/src/win/window_e2e.rs` from the spike; after D-BF1-83 that file holds the longer `session-last-close` waits, so its manifest line fails on every later part while the patch itself applies cleanly and every other line is OK. Those two lines are not gates after this ruling: `git apply --check` rc=0 and `git apply -R --check` rc=0 on the applied tree are the checks, and the timing lines are the only difference | owner's ruling, 2026-12-09 (the manifest is a spike artifact; the diff is the recorded D-BF1-83 change) |

## 15. Unverified statements (collected)

| # | Statement | Why not verified | Where it is settled |
|---|---|---|---|
| U-1 | The three `visible_*` tests pass on the committed tree | in the draft 2 spike they ran twice on the tree of its commit E (directly, and as `CI_VISIBLE=1 just ci full e2e-window`: `stage e2e-window PASS`, 12 hidden + 3 visible, `dbl=zoom`); on the draft 3 tree they did not run (screen locked), so the visible `strip-side` case and the sum `passed=18` are unmeasured; never on the repository tree | AC-9 |
| U-2 | A double-click on a tab by a real hand no longer zooms the window | the visible control without the fix did not zoom either (the synthetic second press was swallowed instead); the zoom was seen only by the owner and by the bug hunt's run 1 and run 3. With the fix the tab receives both presses and the band counts none, which is the cause removed | by hand, D-BF1-74 |
| U-3 | `performWindowDragWithEvent:` called from the press handler moves the window with the pointer | a window-server drag cannot be synthesised | by hand, D-BF1-74 |
| U-4 | Chromium answers NO to `mouseDownCanMoveWindow` for its tab strip | from memory | not a gate |
| U-5 | macOS applications with window restoration restore and open the requested document; what Ghostty, iTerm2 and Terminal.app do for a folder launch | from memory | D-BF1-73 |
| U-6 | The value of `AppleActionOnDoubleClick` on systems that offer "Fill" | no such system at hand; the value falls to zoom | recorded by AC-9 (`dbl=`) |
| U-7 | The path of a stage log is `target/ci/<run>/e2e-window.log`, and how the stage line sums `passed=` over the two `cargo test` runs of a `CI_VISIBLE=1` run | - | both verified in the draft 2 spike (`ls target/ci/<run>/`; the stage line summed the hidden and the visible run): closed |
| U-8 | After an SS-1 restore, ending the zoom resizes the pane that started at the zoomed size | read from `Model::relayout` (a pane without a recorded size is reported), not run; the spike's report of the restored zoomed tab shows the hidden pane at the zoomed size with no layout size (`sizes=2:100x30/-,3:100x30/100x30`) | by hand in the session of D-BF1-74 |
| U-11 | The release of the key that closed a held pane is swallowed in the pane focused afterwards (D-BF1-4, second half) | no test drives a key-up into the next pane; the line compiles and no existing test changed | `bugfix-2` (SK-4's scenario) |
| U-12 | D-BF1-24 after the loop (a window the restore dropped while others came back, or a failing `add_win_with`) | run once in the review of draft 3 (two-window file, one unrestorable): windows=1, .bad equal to the file | not a gate |
| U-9 | The fixed waits of the scripts (0.3 to 1.5 s between steps) hold on a heavily loaded machine | ran only at load averages of about 3 to 5 on 10 cores | a failing hidden test in AC-6 is H-STOP, not a rerun |
| U-10 | The claims about Ghostty, iTerm2, Terminal.app, tmux, Chrome and VS Code in sections 5 to 9 | from memory | not gates |

## 16. Risks

- **R-1** `claim_presses` changes winit's view class for every window of the process, the hotkey
  panel included. The panel has no title bar and is never dragged by its content; the band rules
  exclude it (`plain_window`).
- **R-2** A winit upgrade that defines `mouseDownCanMoveWindow` itself makes `class_addMethod` a
  no-op; `claim_presses` then reports winit's answer and a warning is logged when it is YES. The
  visible tests would fail: that is their job.
- **R-3** The top 28 pt of a window without a tab bar now reach the application and are
  swallowed there. Before, the title bar took them, so no pane ever saw them: no change for the
  pane. Over the expanded sidebar the same strip is taken before the sidebar sees the press
  (D-BF1-45): a row scrolled under the strip cannot be clicked there (at BASE the title bar
  took presses in the band: sourced, 1.1), and the sidebar's header and rows start below the
  strip. The width handle is the one sidebar element that still takes a press in the strip.
- **R-4** `remove_win` writes the session file on the main thread when the last window closes
  (one small file, the write the Quit path already does).
- **R-5** SS-2 opens one more window than before on a folder launch with a saved session.
  **That folder window is then part of the session**: it is saved with the others, so every
  cold `--working-directory` launch adds one window to the saved session permanently, until
  the user closes it. D-BF1-73 stands; the owner sees it once in the session of D-BF1-74.
- **R-8** D-BF1-24 reads the session file a second time at the start (one small file) and
  replaces an older `session.json.bad`, the one D-BF1-23 kept included, when a later start
  restores fewer windows than its file holds.
- **R-6** The visible tests take the keyboard focus for about a minute; they run only on the
  coordinator's `go visible`.
- **R-7** Timing-based scripts can flake under extreme load (U-9).

## 17. Results

Filled by the developer after AC-9; `<...>` are the only placeholders.

### Keep files (P-2; verified at the time of writing)

```
943e1ab2e226a2e3a6bd24e22a864f6e6b60a3a246362ab885ef5d172635f3c3  target/bf1-base-keep/bf1-part-a.patch
fe674c1fc8ace7081c953ae52714ae31ca21b49156a359d0278aba7ab5a27507  target/bf1-base-keep/bf1-part-a.sha256
98dcbcdf937a2488768941cad56e29697b0c330cfb7d45795b8f113489e82a95  target/bf1-base-keep/bf1-part-b.patch
67450cfcc4851befde5e5eb548d85158fc34296f91069bc39215b169c0c70d2e  target/bf1-base-keep/bf1-part-b.sha256
772da102f1596c581101bae4df64c936bc180d150957c6908341cf4988bf92b4  target/bf1-base-keep/bf1-part-c.patch
77efe1013318f72e51580f449d7add8e090d43e1f6077318fcb979a8c810ea66  target/bf1-base-keep/bf1-part-c.sha256
818a9de78e7870927690e745644241275adffd2c5cca88c95c7fcf485aa5add0  target/bf1-base-keep/bf1-part-d.patch
32b1d11e21245f559cb3a25bf86ee3b218d69e3255f9ffd5728f461d3607c5fb  target/bf1-base-keep/bf1-part-d.sha256
fe0671ab9ffcbd963911b0fca579b9eaca6b3eacb689fa881112234a3adfd3fb  target/bf1-base-keep/bf1-part-e.patch
ce73975155ecdd429581421ff628e9e8b1edaa8545c3d463d34504f58e22907f  target/bf1-base-keep/bf1-part-e.sha256
```

### BF1-REC-1 Commits and counts

BASE `db5f49f`; commit A `2bff9dd`; B `3ea1e63`; C `a24415d`; D `17f5d6e`; E `64ddfcb`; G none.

| | BASE | A | B | C | D | E |
|---|---|---|---|---|---|---|
| stage `test` passed | 1817 | 1819 | 1821 | 1823 | 1823 | 1826 |
| stage `test-unit` passed | 1177 | 1178 | 1180 | 1182 | 1182 | 1185 |
| stage `e2e-window` passed (hidden) | - | 2 | 8 | 10 | 11 | 15 |

Listings at commit E (default, e2e, soak): `default tests=1871 ignored=50`, `e2e tests=752
ignored=74`, `soak tests=633 ignored=2`. Unsafe counts at commit E: `37/317` (crates),
`22/207` (crates/inkterm-app/src), `6/76` (crates/inkterm-macos); the untouched-path diff is
0 lines and the changed-path count is 23. Heavy block header: `ci full FAIL
run=20261209T072237Z-40027 sha=64ddfcb dirty=1 t=446s pass=22 fail=1 skip=1 subset=1` (the
single FAIL is `e2e-sound`, handled by the D-R8-27 rule below); loadavg and cores
`{ 3.50 4.16 4.07 }` / `10`. `BF1-S:` `e2e-sound rerun 2026-12-09T07:30:23Z
run=20261209T073011Z-53794`, `stage e2e-sound PASS`, `mech key path latency (down, up; first
then second stroke): [(Down, 15.035ms), (Up, 633µs), (Down, 258µs), (Up, 1.882ms)]`.

### BF1-REC-2 The visible stage

`ci full PASS run=20261209T073351Z-58087 sha=64ddfcb dirty=1 t=97s pass=1 fail=0 skip=0
subset=1`; `stage e2e-window PASS t=97s passed=18 failed=0 ignored=0`; the two `test result`
lines `ok. 15 passed; 0 failed` and `ok. 3 passed; 0 failed`; `dbl=zoom`; the by-hand checks of
D-BF1-74 are `open` (the owner has not run the five-minute session yet; a note, not a gate).

### BF1-REC-3 Rulings of the run

- D-BF1-83: the AC-3 stop (the `session-last-close` waits raised; the cause was not the waits).
- D-BF1-84: the second AC-3 stop and its fix (the e2e build reaps a window closed by a probe
  step; Part C gains `app.rs`).
- D-BF1-85: the `window_e2e.rs` manifest lines of Parts D and E are not gates after D-BF1-83.

(The pre-build rulings D-BF1-71..D-BF1-82 are not repeated here: D-BF1-76.)

## 18. Rollback

- Before a commit: `git apply -R target/bf1-base-keep/bf1-part-<x>.patch` on the uncommitted
  part; `git status --short` then shows the tree of the commit before.
- After commits: `git revert` from the tip backwards only (E, then D, ...): every part extends
  the two test-layer files, so a part cannot be reverted from under a later one. Reverting E
  alone leaves Parts A to D complete and green (the state the spike had at commit D).
- No data migration: the session file format is unchanged. A `session.json.bad` left by Part B
  is never read and can stay.
- Verification of a rollback: `just ci fast` PASS, and `caffeinate -dimsu just ci full test
  e2e-window` with the counts of the commit now at the tip (section 17 table).

## 19. Constraints for the implementer

### 19.1 The live app

- The live app is **any process whose executable path is under `/Applications/Inkterm.app`**.
  It, its config (`~/.config/inkterm/`, `inkterm.toml` among it), its state
  (`~/Library/Application Support/Inkterm/`, `session.json` among it), its socket, its logs and
  `$(getconf DARWIN_USER_TEMP_DIR)inkterm-<uid>/` are hands-off: not written, not signalled, not
  opened, not read beyond the listing below. **The owner's `session.json` is never opened,
  copied or listed**; every session test of this spec runs under a temporary HOME.
- Listing, taken when no test of ours runs (`<name>` is `before`, `after-1`, `after-2`):
  ```bash
  { for p in $(pgrep -x inkterm); do printf '%s %s\n' "$p" "$(ps -o comm= -p "$p")"; done; ls -l "$(getconf DARWIN_USER_TEMP_DIR)inkterm-$(id -u)/" 2>/dev/null; } > target/bf1-liveapp-<name>.txt
  cmp target/bf1-liveapp-before.txt target/bf1-liveapp-after-<n>.txt
  ```
  A difference: stop and report; nothing is "fixed".
- No `pkill`, `killall` or `kill` by name. `kill <pid>` only for a pid whose `ps -o comm= -p
  <pid>` path is under this repository's `target/`, and only on a coordinator ruling. **Never a
  pid whose path is under `/Applications`.**
- No `inkterm` binary is started by hand. App starts happen only through `just ci ...`
  (isolated HOME, configuration and TMPDIR; automation runs, which take no instance lock and
  forward to no running instance).
- `cargo test` with `--ignored` or `--include-ignored` is never typed by hand (the ignored test
  `secure_input::tests::system_switch_round_trip` flips the real system switch); the recipe
  `just e2e-window` uses `--ignored` with the filters `window_e2e::hidden_` and
  `window_e2e::visible_` on the target `it` only, and runs only inside `just ci full`.
- `CI_VISIBLE=1` is set for exactly one command: the third line of AC-9.
- Load rule: no waiting for a quiet machine; every long run is wrapped in `caffeinate -dimsu`;
  the load average is recorded where an AC says so.

### 19.2 Repository rules

- The developer makes no commit; the coordinator makes the commits of section 13. No push, no
  stash, no `git worktree`, no `--no-verify`, no `CI_SKIP`.
- No crate, no dependency, no feature: no `Cargo.toml` and no `Cargo.lock` change; no tool
  install; no `cargo update`.
- Only the files of section 0 are written in the repository, and only by `git apply`; scratch
  only under `target/` (names `bf1-*`). `target/bf1-base-keep/` is read only.
- No commit message, file or hand-off carries an AI attribution of any kind.

### 19.3 STOP rule

The developer stops, changes nothing further and reports to the coordinator (what was run, the
exact output, the state of the tree) when: a precondition fails; a command prints something
other than its expected output and the spec names no next action; a patch does not apply or a
manifest line is not `OK`; the compiler, `clippy` or `rustfmt` reports anything; an existing
test or an `arch_rules` rule fails; anything requires a choice between two ways of doing it. A
stop is never resolved by the developer's own judgement, by a rerun "to see" (the `e2e-sound`
reruns of AC-6 are the only ones he starts himself), or by editing an expectation, a test, a
script or a file outside section 0. The coordinator's ruling is written into section 14 as a
new D-BF1 id before the work continues.

## 20. Definition of done

1. Commits A to E exist on `session-server`, each reviewed independently against this spec
   before it was made; `git status --short` prints the 3 pre-existing lines.
2. AC-1 to AC-8 printed their expected values; the heavy block is recorded.
3. AC-9 printed its expected values on an unlocked screen, or the coordinator's ruling on its
   H-STOP is recorded and carried out. **Until AC-9 has printed them, TS-1, TS-4 and VS-1 are not called fixed.**
4. The by-hand session of D-BF1-74 is noted in BF1-REC-2 as `done <date>` or `open`; it is not a
   gate.
5. Section 17 is filled; commit F exists. The live-app listings are identical.
6. `docs/MAP.md` and `docs/specs/ci.md` carry the new files and the new stage (Parts A and E).

## 21. `bugfix-2`: the other 15 findings, decided

`bugfix-2` is written after this spec's commit F, on its tip, with its own spike. Order: **MR-1
is its first commit** (D-BF1-77), then MR-2 (D-BF1-78) and the other crash items.

| Bug | Decision | Proof it needs |
|---|---|---|
| MR-1 | Secure Keyboard Entry follows "an Inkterm window is key" (window did-become-key / did-resign-key, the hotkey panel included) instead of "the application is active" | a visible run: the panel over another application, `IsSecureEventInputEnabled` read by the probe |
| MR-2 | The Quit Apple Event never calls `terminate:` while a modal session runs (`NSApp.modalWindow` is set): it records "quit asked" and replies; the code that ran the alert quits after the alert returns | an Apple Event sent to the test binary while a test alert is up (visible) |
| VS-2, MR-3 | First a spike that attributes the spin: sample the main thread with the display links stopped before `runModal`, and with nothing queued through winit's `queue_closure`. If stopping the links ends it: every `runModal` goes through one helper that stops all links before and restarts them after. If not: the alerts become window sheets driven by the event loop (no nested modal loop) | the spike, on an unlocked screen; `top` and `sample` as in the bug hunt |
| MR-4 | Not reproduced by the hunt's visible run. A hidden `window_e2e` scenario first (drag above the top while output streams, count the autoscroll steps); code changes only if it fails (then `frame_tick` also steps the autoscroll). Step 9's sentence R-5 is corrected to what the code does either way | the scenario |
| MR-5 | The link's preferred rate is asked again on `NSWindowDidChangeScreenNotification` | unit test on the shim's state; two displays by hand |
| MR-6 | Deferred beyond `bugfix-2`: recovery from a lost GPU device needs its own design (device, surfaces, atlases, pipelines rebuilt). `bugfix-2` adds only a device-lost callback that logs once and writes the session, so a relaunch restores the layout | D-BF1-75 |
| MR-7 | The hotkey slide log is kept only while the self-test asks for it | unit test |
| SK-4 | The consumed-key set moves from `Pane` to `Win` (a key press and its release belong to the window, whatever pane has the focus); a repeat of a key whose press Inkterm consumed is swallowed too | a hidden scenario: a focus-moving shortcut, then the release; the scenario covers the held-pane close of D-BF1-4 (U-11) |
| SK-5 | The pointer capture is cleared before a context menu opens and when the window resigns key | a visible scenario (a menu must open) |
| SK-6 | A modifier change updates the pointer icon and link hover of the hovered pane, not the focused one | hidden scenario |
| SK-7 | The failure arm of a tab spawn settles the focus as the success arm does | unit test with a failing spawn |
| SS-5 | The profile is saved per pane (a pane keeps the profile it was created with when its tab moves to another window) | hidden session scenario, two windows |
| TS-5 | A new pane's automatic label is read again when its child has replaced `/usr/bin/env` (first output, or 300 ms after the start, whichever is first), for unfocused panes too | hidden scenario |
| TS-6 | The tear-off drop point is converted once to screen points and compared in points per target window | unit test of the pure function with two scales; two screens by hand, else NOT VERIFIED |

## 22. Items raised for the coordinator (all closed)

All six items are closed by the coordinator's rulings of 2026-12-08 (D-BF1-71..D-BF1-75,
D-BF1-77, D-BF1-78; D-BF1-76 records where the pre-build rulings live).

| # | Item | Recommendation | Closed by |
|---|---|---|---|
| O-1 | Part E was proven on a visible window only at the end of the spike (U-1); two things can only be checked by hand (U-2: no zoom on a real double-click on a tab; U-3: the window follows a drag on the empty band) | Accept AC-9 as the gate of the build and do the two by-hand checks in the session of O-4. If AC-9 fails, the two prepared rulings of H-STOP apply | D-BF1-71 |
| O-2 | VS-2 (about 84 % CPU while a modal alert is open) was on the owner's list for this spec and moved to `bugfix-2` | Accept: its cause is not attributed, and a fix designed without the visible spike would be a guess (section 21) | D-BF1-72 |
| O-3 | SS-2 changes what `inkterm --working-directory DIR` does at a cold start with a saved session: the session comes back and `DIR` opens in one more window (before: only `DIR`, and the session was destroyed). The folder window is saved with the session from then on: every cold `--working-directory` launch adds one window to the saved session permanently (R-5) | Accept. The alternative that keeps today's single window (do not restore, and do not save in that run) loses nothing either but stops persisting a working session without telling the user | D-BF1-73 |
| O-4 | Visible changes the owner should see once, on the build of commit E: (1) the window's title text is no longer shown while the tab bar is shown; (2) Rename Tab with one tab opens its field in the title strip; (3) a drag on the empty band moves the window (U-3); (4) after restoring a zoomed tab, un-zoom shows both panes at their sizes (U-8); (5) with one tab and the sidebar expanded, the strip above the sidebar moves the window by a drag and runs the title-bar action by a double-click, and the width handle still resizes (D-BF1-45); (6) quit, start with `--working-directory DIR`, quit, start plainly: the folder window comes back with the session (R-5). Also there: U-2 (a real double-click on a tab does not zoom) | A five-minute session by hand after AC-9, recorded in BF1-REC-2 | D-BF1-74 |
| O-5 | MR-6 (GPU device loss) is deferred beyond `bugfix-2`, with only a log-and-save callback there | Accept: rare on Apple Silicon, and a real recovery is a design of its own | D-BF1-75 |
| O-6 | MR-1 (Secure Keyboard Entry stays off in the hotkey window over another application: typed secrets can be read by other processes) and MR-2 (a quit event during a modal alert) are security and crash findings left to `bugfix-2` by this spec | Raised by the review of draft 2 | D-BF1-77 (MR-1 is the first commit of `bugfix-2`), D-BF1-78 (MR-2 in `bugfix-2`) |

## 23. Amendment A1 (2026-12-09): history rewrite and repo-only inputs

Status: added 2026-12-09, reviewed 2026-12-09: PASS after the corrections of D-BF1-80,
D-BF1-81 and D-BF1-82. Where this section restates a check, this text is
in force and the earlier text of that check is replaced; everything not named here is unchanged.

### 23.1 Why

- An author-email rewrite of the branch moved `bcd62f7` (`docs: step 9 records`) to `9a3cc82`.
  The two commits have the same tree `87be47c349c6cf38ae6dafa391c1a862220b09a5` (verified:
  `git rev-parse bcd62f7^{tree} 9a3cc82^{tree}`). `bcd62f7` is on no branch and does not exist
  in a fresh clone.
- The build must run from a fresh clone of the repository alone. The inputs that lived only
  outside git (`target/bf1-base-keep/`, `~/.local/share/inkterm-refactor/bf1-base-keep/`,
  `target/r9-b-artifacts/ci-full-last.txt`, `target/r2-list.sh`) are committed under
  `docs/handoff/` and read from there.

### 23.2 BASE

**BASE = HEAD at build start**: the commit that adds `docs/handoff/` and this section and
commits every change that was open in the working tree. Its tree differs from `9a3cc82` in exactly
these 23 paths: 22 under `docs/` and `.gitignore` (the `dist/` line). Verified 2026-12-09 on a
tree built from the working tree in a temporary index (`git write-tree`, the real index
untouched), the same files the commit is to hold; **NOT VERIFIED on the commit itself**: P-1
checks it.

```
.gitignore
docs/handoff/HANDOFF.md
docs/handoff/artifacts/ci-full-last.txt
docs/handoff/artifacts/r2-list.sh
docs/handoff/bughunt/ALL.md
docs/handoff/bughunt/macos-render.md
docs/handoff/bughunt/session-settings.md
docs/handoff/bughunt/split-keyboard.md
docs/handoff/bughunt/tabs-sidebar.md
docs/handoff/bughunt/visible-progress.md
docs/handoff/patches/bf1/bf1-part-a.patch
docs/handoff/patches/bf1/bf1-part-a.sha256
docs/handoff/patches/bf1/bf1-part-b.patch
docs/handoff/patches/bf1/bf1-part-b.sha256
docs/handoff/patches/bf1/bf1-part-c.patch
docs/handoff/patches/bf1/bf1-part-c.sha256
docs/handoff/patches/bf1/bf1-part-d.patch
docs/handoff/patches/bf1/bf1-part-d.sha256
docs/handoff/patches/bf1/bf1-part-e.patch
docs/handoff/patches/bf1/bf1-part-e.sha256
docs/specs/bugfix-1.md
docs/specs/refactor-handoff.md
docs/specs/refactor-step1-progress.md
```

**The working tree at BASE is clean: `git status --short` prints nothing.** The 3 pre-existing
lines of section 0 are gone (all three are committed in BASE); every place of this spec that
names them is restated in 23.4. `docs/handoff/artifacts/r2-list.sh` is committed with mode
`100755` (verified in the same temporary tree).
The BASE id is written once by P-0 to `target/bf1-base.txt`; every check below that needs BASE
reads it from there as `"$(cat target/bf1-base.txt)"`. Wherever earlier sections say BASE is
`bcd62f7` (sections 0, 17 BF1-REC-1, the `(verified)` note at the top), the BASE of the build
is this one; `bcd62f7` there names the tree the spike and the hunt ran on (= `9a3cc82`'s tree).

### 23.3 New step P-0 (runs first, before P-1)

**Tool checks** (read only; each line: the expected value, else STOP). The build is specified
for the owner's Mac; the values recorded here are that Mac's (2026-12-09). On any other Mac
these tools must be present first, and installing them needs the owner's OK.

```bash
command -v just cargo-nextest cargo-deny python3 | wc -l | tr -d ' '   # 4
cargo --version                                                        # cargo 1.98.1 (797e8a9bc 2026-08-05) (the D-BF1-80 environment, see below)
rustup toolchain list | grep -c nightly-2026-11-15                     # 1
PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH" cargo +nightly-2026-11-15 fuzz --version; echo "rc=$?"   # cargo-fuzz 0.13.2, then rc=0
launchctl managername                                                  # Aqua (a logged-in GUI session)
```

Recorded on the owner's Mac (2026-12-09, D-BF1-80): `command -v` printed `/opt/homebrew/bin/just`,
`/opt/homebrew/bin/cargo-nextest`, `/opt/homebrew/bin/cargo-deny`, `/opt/homebrew/bin/python3`;
`cargo` is the rustup toolchain 1.98.1, so every build command and every ci stage runs with
`PATH=/opt/homebrew/opt/rustup/bin:...`, `CI_PATH=/opt/homebrew/opt/rustup/bin:/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin`
and `RUSTUP_TOOLCHAIN=1.98.1` exported; `rustup default` is not changed. Homebrew's `rust`
formula now ships 1.100.1; it stays installed and is not used (`cargo --version` from it reads
`cargo 1.100.1 (3acc79c0c 2026-11-05) (Homebrew)`). The other lines printed exactly the values
above. The fuzz line sets `PATH` as the recipe
`fuzz-check` does (`justfile:140`): the `cargo` first on the default `PATH` is Homebrew's,
which has no `+toolchain` support (`cargo +nightly-2026-11-15 fuzz --version` without that
`PATH` printed `error: no such command: +nightly-2026-11-15` and exited 101). A logged-in GUI
session is needed for `e2e-sound`, for P-4 and for the visible stage (AC-9).

**Gate: `just setup` downloads dependencies and esctest2. It runs only after the owner's
explicit OK for that download; without it, STOP.** `just setup` (`justfile:15-20`) runs
`cargo fetch --locked`, clones the pinned esctest2 into the git-ignored `tools/esctest2` and
needs the network once. Without `tools/esctest2` the recipe `esc` exits 1 (`justfile:109`) and
AC-6 stops at stage `esc`.

```bash
just setup; echo "rc=$?"                                          # last lines: setup: esctest2 at 2798f12149a19c3295e9b4853ab2da4b2eff1b2b in tools/esctest2, then rc=0
cargo fetch --locked --offline >/dev/null 2>&1; echo "rc=$?"     # rc=0
git status --short | grep -vc '^ M docs/specs/bugfix-1.md$'     # 0 (D-BF1-82: the A1 review corrections are the one allowed line)
mkdir -p target/bf1-base-keep && cp -p docs/handoff/patches/bf1/* target/bf1-base-keep/
cp -p docs/handoff/artifacts/r2-list.sh target/bf1-r2-list.sh
git rev-parse --short HEAD > target/bf1-base.txt
ls target/bf1-base-keep | wc -l | tr -d ' '                       # 10
cmp docs/handoff/artifacts/r2-list.sh target/bf1-r2-list.sh; echo "rc=$?"   # rc=0
test -x target/bf1-r2-list.sh; echo "rc=$?"                       # rc=0
```

Every `rc=` above expects `0`; any other rc is a STOP. The fetch matters because `RT8` and
`target/bf1-r2-list.sh` run cargo with `--offline`; `--locked` keeps `Cargo.lock` unchanged.
The pinned esctest2 revision is `esctest2_rev` of `justfile:12`.

P-0 is the only write to `target/bf1-base-keep/`; after it the folder is read only (19.2). The
script is copied to `target/` and not run in place because it changes into the parent of its
own folder (`cd "$(dirname "$0")/.."`): run from `target/` it works in the repository root, run
from `docs/handoff/artifacts/` it would not. Both new names follow the `bf1-*` rule of 19.2.

### 23.4 Restated checks (old -> new)

- **P-1** (replaces the whole item):
  ```bash
  git rev-parse --abbrev-ref HEAD                                   # session-server
  git status --short | grep -vc '^ M docs/specs/bugfix-1.md$'     # 0 (D-BF1-82: the tree is clean but for the A1 review corrections)
  git diff --name-only 9a3cc82 "$(cat target/bf1-base.txt)" -- . ':(exclude)docs' ':(exclude).gitignore' | wc -l | tr -d ' '   # 0
  git diff --name-only 9a3cc82 "$(cat target/bf1-base.txt)" | wc -l | tr -d ' '                                               # 23 (the list of 23.2)
  ```
  Old expected: `session-server`, `bcd62f7`, the 3 lines and `?? docs/specs/bugfix-1.md`.
  New: as above. P-1 runs after P-0, whose files are all under the ignored `target/`.
- **P-2** (replaces the whole item): `shasum -a 256 target/bf1-base-keep/*` prints exactly the
  10 lines of section 17 "Keep files" (unchanged); `( cd docs/handoff/patches/bf1 && shasum -a
  256 * ) | cut -c1-64` prints the same 10 hashes in the same order (replaces the
  `~/.local/share/...` command; verified 2026-12-09: all 10 match).
- **P-3** (replaces the whole item): `sed -n 1p docs/handoff/artifacts/ci-full-last.txt | grep -c
  ' sha=3b386eb '` prints `1` (verified 2026-12-09). `3b386eb` is an id from before the
  rewrite; the check reads the file's text only.
- **P-7** (added sentence): the build also needs a review PASS of this amendment.
- **AC-1..AC-5** status count line (replaces
  `git status --short | grep -vc 'gitignore\|refactor-\|bugfix-1.md'` in all five ACs):
  ```bash
  git status --short | grep -vc '^ M docs/specs/bugfix-1.md$'
  ```
  Expected counts unchanged: `13` (A), `6` (B), `5` (C, D-BF1-84 adds `app.rs`), `3` (D), `13` (E). Rule: the count is
  the number of files in the part's list of section 0; BASE is clean and the earlier parts are
  committed, so only the part's own files show, plus at most one line ` M docs/specs/bugfix-1.md`
  after a mid-run ruling, which the filter drops. Any other line (`.gitignore`, `docs/handoff/`,
  a `refactor-` spec) makes the count differ and is a STOP. **NOT VERIFIED** until each AC runs.
  The sentence after AC-5 ("the three pre-existing lines and this spec are filtered out") reads:
  "a ruling's change of this spec is filtered out".
- **Section 0**, "The working tree at BASE has exactly these 3 pre-existing lines": replaced by
  23.2 (the tree at BASE is clean).
- **Section 13**, "After each commit `git status --short` prints exactly the 3 pre-existing
  lines of section 0, or a 4th line ` M docs/specs/bugfix-1.md` ...": reads "prints nothing, or
  the one line ` M docs/specs/bugfix-1.md` after a mid-run ruling was written into this spec
  (19.3); that change goes into commit F".
- **Section 20, item 1**: "`git status --short` prints nothing" (was: prints the 3
  pre-existing lines).
- **AC-6**: `B=docs/handoff/artifacts/ci-full-last.txt` (was
  `B=target/r9-b-artifacts/ci-full-last.txt`); every expected value unchanged. D-BF1-63 reads
  the same: the reference is this file.
- **AC-7**: `target/bf1-r2-list.sh target/bf1-artifacts lib` (was `target/r2-list.sh
  target/bf1-artifacts lib`); expected unchanged: `default tests=1871 ignored=50`,
  `e2e tests=752 ignored=74`, `soak tests=633 ignored=2`.
- **AC-8** lines 4 and 5 (the three `UNS` lines are unchanged: `37/317`, `22/207`, `6/76`):
  ```bash
  git diff "$(cat target/bf1-base.txt)" HEAD --stat -- crates/inkterm-mux crates/inkterm-mux-proto crates/inkterm-term crates/inkterm-render crates/inkterm-workspace crates/inkterm-input crates/inkterm-audio Cargo.toml Cargo.lock .github tests .gitignore | wc -l | tr -d ' '   # 0 (unchanged)
  git diff "$(cat target/bf1-base.txt)" HEAD --name-only -- . ':(exclude)docs/specs/bugfix-1.md' | wc -l | tr -d ' '   # 23 (was 24: the spec is now in BASE and excluded)
  ```
- **AC-9**: unchanged (it names no BASE and no outside file).
- **Section 17, BF1-REC-1**: `BASE <the id in target/bf1-base.txt>` replaces `BASE bcd62f7`.
  The "Keep files" block is unchanged (the paths are those P-0 writes).
- Other text that names `~/.local/share/inkterm-refactor/` (the top status note, section 0's
  "The keep files exist twice") is history; the copies the build reads are
  `docs/handoff/patches/bf1/` and `docs/handoff/bughunt/ALL.md`.

### 23.5 What this amendment does not verify

- That BASE has exactly the 23 paths of 23.2 and a clean tree: P-1 checks it.
- That the patches still apply at BASE. Evidence: `git apply --check --cached` of Part A passed
  on the temporary tree of 23.2 (verified 2026-12-09); no patch touches `.gitignore`,
  `docs/handoff/` or the two `refactor-` specs, the only paths BASE adds or changes besides
  this spec. AC-1's `AP a` checks it on BASE.
- That every stage of AC-6 passes in a fresh clone without the git-ignored folders of the
  owner's checkout (`docs/reference/`, `assets/lottie-src/`, `assets/sounds-src/`,
  `fuzz/artifacts/`): NOT VERIFIED; AC-6 checks it, a failure is H-STOP.
- Every count of AC-1..AC-9: unchanged by this amendment and still measured only by the build.
