# Bugfix 2: the remaining 15 findings of the bug hunt - implementation specification

Status: draft 1, 2026-12-09, written on the tip of bugfix-1 (`db656e2`, commit F).
Decisions D-BF2-1..D-BF2-15 below come from `docs/specs/bugfix-1.md` section 21; this spec adds
the parts, the tests and the gates. The spec decides; the builder stops at a gap.

Scope: MR-1..MR-7, SK-4..SK-7, SS-5, TS-5, TS-6, VS-2. Not in scope: anything bugfix-1 fixed,
`SPEC.md` behaviour, new configuration keys, dependency changes.

## Parts

| Part | Fixes | Commit |
|---|---|---|
| P1 | MR-1 (Secure Keyboard Entry follows the key window), MR-2 (Quit Apple Event during a modal alert) | `fix: secure input follows the key window, quit waits for a modal alert` |
| P2 | SK-4 (consumed keys belong to the window), SK-5 (pointer capture cleared before a context menu and on resign key), SK-6 (a modifier change updates the hovered pane), SK-7 (a failed tab spawn settles the focus) | `fix: keys, pointer capture and focus survive a focus change` |
| P3 | SS-5 (a pane keeps its profile when its tab moves), TS-5 (an automatic label is read again after the shell starts), MR-5 (the link rate follows the screen), MR-7 (the slide log only while the self-test asks) | `fix: a moved tab keeps its profile, a started shell names its pane` |
| P4 | MR-6 (a lost GPU device is logged once and the session saved; no recovery) | `fix: a lost GPU device is logged and the session saved` |
| P5 | MR-4 (autoscroll while dragging above the top with streaming output), TS-6 (the tear-off drop point in points), MR-3 and VS-2 (the modal spin attributed and removed) | `fix: the modal alert spins nothing and the drop point uses points` |

Order: P1 (security and crash), P2, P3, P4, P5. Each part ends with `just clippy` clean,
`cargo fmt --all -- --check` clean, its unit tests, and `just ci full test e2e-window e2e-audit`
when it touches the window or the sidebar.

## Decisions

| Id | Decision | Basis |
|---|---|---|
| D-BF2-1 | MR-1: Secure Keyboard Entry follows "an Inkterm window is key" (window did-become-key / did-resign-key, the hotkey panel included) instead of "the application is active" | bugfix-1 section 21 |
| D-BF2-2 | MR-2: the Quit Apple Event never calls `terminate:` while `NSApp.modalWindow` is set: it records "quit asked" and replies; the code that ran the alert quits after the alert returns | bugfix-1 section 21 |
| D-BF2-3 | SK-4: the consumed-key set moves from `Pane` to `Win`; a repeat of a key whose press Inkterm consumed is swallowed too | bugfix-1 section 21 |
| D-BF2-4 | SK-5: the pointer capture is cleared before a context menu opens and when the window resigns key | bugfix-1 section 21 |
| D-BF2-5 | SK-6: a modifier change updates the pointer icon and the link hover of the hovered pane, not the focused one | bugfix-1 section 21 |
| D-BF2-6 | SK-7: the failure arm of a tab spawn settles the focus as the success arm does | bugfix-1 section 21 |
| D-BF2-7 | SS-5: the profile is saved per pane; a pane keeps the profile it was created with when its tab moves to another window | bugfix-1 section 21 |
| D-BF2-8 | TS-5: a new pane's automatic label is read again when its child has replaced `/usr/bin/env` (first output, or 300 ms after the start, whichever is first), for unfocused panes too | bugfix-1 section 21 |
| D-BF2-9 | MR-5: the link's preferred rate is asked again on `NSWindowDidChangeScreenNotification` | bugfix-1 section 21 |
| D-BF2-10 | MR-7: the hotkey slide log is kept only while the self-test asks for it | bugfix-1 section 21 |
| D-BF2-11 | MR-6: no recovery from a lost GPU device; the callback logs once and writes the session, so a relaunch restores the layout | bugfix-1 section 21, D-BF1-75 |
| D-BF2-12 | MR-4: a hidden `window_e2e` scenario first: drag above the top while output streams, count the autoscroll steps; code changes only if it fails | bugfix-1 section 21 |
| D-BF2-13 | TS-6: the tear-off drop point is converted once to screen points and compared in points per target window; a unit test of the pure function with two scales | bugfix-1 section 21 |
| D-BF2-14 | VS-2, MR-3: first a spike that attributes the spin; if stopping the display links ends it, every `runModal` goes through one helper that stops all links before and restarts them after; if not, the alerts become sheets | bugfix-1 section 21 |
| D-BF2-15 | A finding that cannot be proven without hardware (a second display, a GPU device loss, a visible run over another application) is implemented with its unit test and recorded NOT VERIFIED; it is never called fixed | house rule, bugfix-1 section 15 |

## MR-1: Secure Keyboard Entry follows the key window

`inkterm-macos/src/secure_input.rs` `track` observes `NSApplicationDidBecomeActive` /
`NSApplicationDidResignActive`. It must instead observe the key window: the enabled state is
"an Inkterm window is key" (main window, regular window, or the hotkey `NSPanel`). The change:

- `SecureInput::sync(enabled_by_user, any_window_key)`; `any_window_key` is fed from the
  window did-become-key / did-resign-key notifications of every `Win` (the panel included),
  not from the application activation.
- The existing manual toggle and the sound mute keep their meaning.
- The system switch is on exactly while one of our windows is key and the user has not turned
  it off; leaving the panel or the window turns it off, entering it turns it on.

Tests: unit tests of the pure decision (`secure_input::tests`): a window key with the user
toggle on enables; leaving disables; the panel counts; a manual off stays off. The real system
switch is checked by hand (recorded NOT VERIFIED here).

## MR-2: a Quit Apple Event during a modal alert

`inkterm-macos/src/apple_events.rs` `handle_quit`: when `NSApp.modalWindow` is set (an alert
runs its modal loop), do not call `terminate:` and do not run `quit_all` inside the modal
session. Store the request (`App::quit_asked`), reply with `userCanceledErr` as today, and when
the modal returns (`macos::confirm_close` etc. return), the call site runs `quit_all` once if
`quit_asked` is set. `quit_asked` is cleared before the retry so a user-cancelled retry does
not loop.

Tests: unit test of the decision function (`quit_during_modal(modal_window, asked) ->
Defers`), and the Apple Event path through the existing harness if it has one; a visible run
with a real event is recorded NOT VERIFIED.

## SK-4: the consumed-key set belongs to the window

`keys::Consumed` moves from `Pane` (`pane.rs`) to `Win`; `Win::key` consults it before the
pane. A press is recorded when Inkterm consumes it (shortcut, lamp carry key, held-pane close
of bugfix-1); its release, and any repeat of the same physical key, is swallowed by the window
whatever pane has the focus. The set holds the physical key ids ring-buffered (16 entries).

Tests: unit tests: a consumed press then a release with the focus moved swallows the release;
a repeat is swallowed; an unrelated key is not.

## SK-5: pointer capture before a context menu and on resign key

`Win::mouse_button` (right button) and the control-click path clear the capture before
`show_context_menu`. The window's `focused(false)` (resign key) clears the capture and the
sidebar drag state. No pointer capture outlives the menu or the key status.

Tests: unit test of the state: capture set, context menu opened, capture none; capture set,
window resigns key, capture none.

## SK-6: a modifier change updates the hovered pane

`app.rs` modifiers changed: use the pane under the pointer (`Win::hovered_pane()` from the
last cursor position) when there is one, else the focused pane.

Tests: unit test: pointer over pane A while B is focused, a modifier change updates A's icon
and link hover only.

## SK-7: a failed tab spawn settles the focus

`Win::new_tab_at` failure arm closes the pane and then calls the same `settle_focus` the
success arm calls.

Test: unit test with a spawn that fails (the test hook that makes `spawn` fail already exists in
the tests): the focused pane is the previous one and the layout is laid out.

## SS-5: a pane keeps its profile when its tab moves

`PaneState` carries the profile; `move_tab` copies the source window's profile into the
`PaneState` of every moved pane (it is already copied at creation in `panes.rs`). The target
window's other panes keep their own profile.

Test: session round-trip: two windows with different profiles, move a tab, save and restore;
the moved panes report the source profile.

## TS-5: an automatic label is read again after the shell starts

`poll_title` reads the pane's process name every second. A new pane's label is read again on
its first output or 300 ms after the spawn, whichever comes first, also when the pane is not
focused (the unfocused pane's title poll runs on the window's tick).

Tests: unit test of the schedule (`title_due(started, first_output, now)`), and the existing
window e2e title report unchanged.

## MR-5: the link rate follows the screen

Observe `NSWindowDidChangeScreenNotification`; on the change, `display_link::set_running` asks
the new screen's rate again (the existing `screen_fps`). No new timer.

Tests: unit test on the shim's state: old screen 60, notification, new screen 120, the asked
rate is 120. Two displays by hand: NOT VERIFIED.

## MR-7: the slide log only while the self-test asks

The slide's per-frame `trace!`, the slow-frame `debug!` and the stats line are emitted only when
`INKTERM_HOTKEY_SELFTEST` is set; the failure lines stay always.

Test: unit test of the predicate (`slide_log_enabled(env)`).

## MR-6: a lost GPU device is logged once and the session saved

`Gpu` installs `wgpu::Device::set_device_lost_callback` (or the error scope's lost arm), which
sets an `Arc<AtomicBool>`; `Win` checks it on the frame tick, logs `gpu: device lost` once and
routes `UserEvent::SaveSession` so `session_glue` writes; no recovery, the window keeps showing
its last frame. The flag is per process.

Tests: unit test of the one-shot latch; the real device loss is NOT VERIFIED (no way to drop
the device in the test harness).

## MR-4: autoscroll with streaming output

A hidden `window_e2e` scenario `autoscroll-stream`: start a command that streams (a loop in the
test shell), press and hold above the top, let the probe step for 300 ms, report the selection
anchor row; the test asserts at least two autoscroll steps happened. If the scenario shows the
autoscroll does not step during the frame tick, `frame_tick` steps it.

## TS-6: the tear-off drop point

`pick_drop_target` converts the drag point per window with that window's scale. It must convert
once to screen points and compare in points: `frame.origin + point/scale` per window. The pure
function takes the drag point in points and each window's frame in points.

Test: unit test with two windows of different scales: a point over the second window's tab bar
targets the second window.

## MR-3 and VS-2: the modal spin

Spike first: with an alert open, sample the process (`sample <pid> 2`) with the display links
stopped and with them running; count the `frame_tick`/`present` samples. If stopping the links
removes the spin, one helper `macos::with_links_stopped(app, f)` wraps every `runModal`: stop
all links, run the alert, restart them. If not, the alerts become window sheets
(`beginSheetModalForWindow`) driven by the event loop; `confirm_close` keeps a synchronous
answer via a nested `runModal` on the sheet window only if the sheet path cannot answer.

The spike result and the chosen route are written into this spec before the code; a finding
that the spin is elsewhere is recorded and the code is not changed.

## Gates

After each part: `cargo fmt --all -- --check`, `just clippy`, the part's unit tests, and
`caffeinate -dimsu just ci full test e2e-audit e2e-window` for parts that touch the window.
Final: the full non-bench heavy block (`just ci full` without the bench stages), the visible
stage only with the owner's hands-off word, and `just bundle` for the hand-over build.

## Results

Built on 2026-12-09 on `session-server` from `db656e2`.

| Part | Commit | State |
|---|---|---|
| P1 MR-1, MR-2 | `e0573c2` | done; the real system switch and a real quit event during an alert: NOT VERIFIED (need a visible session) |
| P2 SK-4..SK-7 | `57dae30` | done; the window parts tested through their pure seams |
| P3 SS-5, TS-5, MR-5, MR-7 | `5940e10` | done; two displays: NOT VERIFIED |
| P4 MR-6 | `bb0980e` | done; a real device loss: NOT VERIFIED |
| P5 MR-4, TS-6 | `d1a795b` | done; the hidden scenario passed (16 hidden tests in `e2e-window`) |
| P5 MR-3, VS-2 | none | NOT VERIFIED: no attribution was measured. Static reading: every window owns a display link that presents on the main thread; a nested `runModal` loop keeps dispatching it, so the links keep presenting while an alert is open. The fix needs the attribution spike of D-BF2-14 on a visible screen; the code was not changed on a guess |

Gates: `cargo fmt --all -- --check` clean, `just clippy` clean, `cargo test -p inkterm-app --lib`
637 passed, `-p inkterm-macos --lib` 36 passed, `-p inkterm-render --lib` 172 passed,
`just ci full e2e-window` PASS passed=16.

Heavy block (2026-12-09, all non-bench stages): 23 of 24 PASS; `e2e-sound` failed its
first-stroke latency once and passed on the single D-R8-27 rerun (`4.195 ms`); `e2e-hotkey`
SKIP reason=visible as designed. `stage test passed=1844`, `stage e2e-window passed=16`,
`stage e2e-audit passed=24`, `stage esc passed=267 known-fail=257 notrun=43`.

