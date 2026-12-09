Copied from the bug hunt of 2026-12-08; scratch paths are placeholders, those files are not in the repo.

# Bug hunt, merged and independently verified (HEAD bcd62f7, baseline 82634d8)

Sources: tabs-sidebar.md (TS), split-keyboard.md (SK), session-settings.md (SS), macos-render.md (MR).
Every cited file:line was re-read at bcd62f7; SK-1, SK-2, SK-4, SS-1, SS-4 probe outputs were re-read in the
hunters' scratch runs (`SKPROBE quit_all called`, `session restore: a restored pane has no room`,
`unsupported version, ignored version=2`). Verdicts: CONFIRMED = code unambiguous and/or probe output observed;
PLAUSIBLE = consistent with the code, needs a real window or human input. No finding was REJECTED.
Severity scale: critical > major > minor > cosmetic (re-graded where noted).

| id | title | severity | verdict | regression | needs-visible-window | root cause |
|---|---|---|---|---|---|---|
| SK-1 | Any key in a held (exited) pane quits the whole app, Cmd+W included | critical | CONFIRMED | no | no | `win/input.rs:357-359` held pane returns `true`, which the caller treats as quit: `app.rs:2274-2276` -> `quit_all` (`app.rs:1090`); IME commit path same (`win/ime.rs` ime_commit, `app.rs:2283-2285`). Single-window semantics (D32 "closes the window") never updated for splits/tabs |
| SK-2 | Esc during a sidebar handle/row drag quits the whole app | critical | CONFIRMED | no | no | `win/input.rs:345-354` returns `true` after `sidebar_escape()`; must return `false` (same bool contract as SK-1) |
| SS-1 | A zoomed tab makes its window fail to restore; session.json is then overwritten | critical (data-loss) | CONFIRMED | no | no | `win/panes.rs:1305-1307` needs every restored pane in `relayout().resize`, but a zoomed tab lays out only its focused pane (`layout/tab.rs:308-311`, `layout/model.rs:446-476`) -> Err, window dropped (`app.rs:1237-1239`), saver writes the default window |
| TS-3 | Every inline rename (tab bar, menu, sidebar row) cancels itself as it opens | major | CONFIRMED | no | no | `tab_editor.rs:127-134` `makeFirstResponder:` then `selectText:` ends the first edit -> `controlTextDidEndEditing:` (`tab_editor.rs:35-50`) with the current generation -> `cancel_tab_rename` (`app.rs:2108-2120`) |
| TS-2 | Window > Rename Tab... does nothing with one tab (default config) | major | CONFIRMED | no | no | `act/workspace.rs:32-42` falls to `begin_tab_rename`, which needs a tab cell; `tab_cells()` is empty without a bar (`layout/model.rs:602-605`; `TabBarMode::Auto` shows it only for >1 tab, `layout/window.rs:25-31`); bool result ignored |
| TS-1 | Double-click on a tab zooms the window | major | CONFIRMED (owner-observed; AppKit inputs probed) | no | yes (fix check) | transparent title bar + full-size content (`win/mod.rs:857-858`); winit 0.30.13 WinitView does not override `mouseDownCanMoveWindow` (probe: true) so the tab bar in the 32 pt title band is a title-bar region for AppKit |
| SS-2 | `--working-directory` launch skips restore but still saves over session.json | major (data-loss) | CONFIRMED | no | no | `restore_session` returns early on `working_directory` (`app.rs:1200`) but `session_enabled` (`app.rs:2591-2593`) ignores it, so the Saver stays on |
| SK-3 | Zoomed tab: keyboard/sidebar focus change unzooms the model but not the screen; keys go to a hidden pane | major | CONFIRMED | no | no | `Tab::focus` clears `zoomed` (`layout/tab.rs:287-293`) but `focus_pane`/`change_focus` (`win/panes.rs:1208-1227`) -> `settle_focus` (`win/panes.rs:338-361`) never call `relayout_panes` |
| TS-4 | A drag starting on a tab moves the window; reorder and tear-off cannot start | major | PLAUSIBLE | no | yes | same root as TS-1 (`mouseDownCanMoveWindow` true over the tab bar); e2e bypasses the mouse path (`win/sidebar_e2e.rs:580`) |
| SK-5 | Pointer capture stays set after a context menu; next wheel/click goes to the old pane | major | PLAUSIBLE | no | yes | capture set on press (`win/input.rs:1061-1063`), cleared only on a Release (`win/input.rs:1073-1075`) that the NSMenu tracking loop eats (`act/app.rs:124-125`) |
| MR-1 | Secure Keyboard Entry is off while typing in the hotkey window over another app | major (security) | PLAUSIBLE | no | yes | panel is non-activating (`hotkey_panel.rs:228`, `makeKeyWindow` at `:936`); `inkterm-macos/src/secure_input.rs` applies only while `NSApp.isActive` and tracks only DidBecome/DidResignActive |
| MR-2 | Quit Apple Event while an app-modal alert is open can panic in winit (abort) | major (crash) | PLAUSIBLE | no | yes | `inkterm-macos/src/apple_events.rs:254-262` calls `terminate:` while the winit handler is borrowed by the alert caller -> `applicationWillTerminate` -> `internal_exit` -> winit-0.30.13 `event_handler.rs:135` re-entrancy panic; depends on AppKit delivering the event and terminating inside the modal loop |
| SS-3 | A change made <1 s before the last window closes is never saved | minor (data-loss, narrow) | CONFIRMED | no | no | `close_win`/`remove_win` (`app.rs:1075-1124`) do not flush; the later write has no windows and `should_write` (`session_glue.rs:145-148`) keeps the older file |
| SS-4 | Corrupt or newer-version session.json is overwritten without a backup | minor (data-loss) | CONFIRMED | no | no | `Session::from_json` -> None (`layout/session.rs:383-392`), default window opens, Saver replaces the file; no `.bad`/versioned copy kept |
| SK-4 | Consumed-key set is per pane; a focus-moving shortcut leaks its release and leaves a stale entry | minor | CONFIRMED | no | no | press recorded/released on `panes.active_mut().pane.consumed` (`win/input.rs:333-341`, `:348-353`, `:403-408`); the active pane changes between press and release |
| TS-7 | Tab/row double-click uses fixed 500 ms, not the system interval | minor | CONFIRMED | no | no | `inkterm-core/src/sidebar/rename.rs:14` `DOUBLE_CLICK = 500ms`, used by `win/tabbar.rs:168-177` |
| TS-8 | Enter on an untouched rename freezes the automatic title | minor | CONFIRMED | no | no | editor pre-filled with the auto label (`win/tabbar.rs:186-189`); commit stores it as an override (`layout/window.rs:143-146`); no unchanged-text check |
| MR-4 | Drag-select autoscroll stalls while output streams in a paced window (spec R-5 claim is wrong) | minor | PLAUSIBLE | yes (step 9) | yes | `autoscroll_step` runs only in `handle_deadlines` (`app.rs:1886-1894`) on `ResumeTimeReached` (`app.rs:2055`); `skin_deadline` is None while a frame waits (`win/frame.rs:74`), the watchdog is reset every frame (`win/frame.rs:118-123`), and `frame_tick` (`win/frame.rs:130-139`) only redraws, never steps autoscroll (R-5 in docs/specs/refactor-step9.md:432,489-493 says it does). Same starvation for the wanderer deadline |
| MR-3 | Display link ticks at display rate for as long as a modal alert is open | minor | PLAUSIBLE | yes (step 9) | yes | link stops only in `Pacer::tick` via `UserEvent::FrameTick` (`win/pace.rs:80`); link runs in common modes but winit dispatches no user event while the handler is in use |
| MR-5 | Link rate not re-asked after a move to a faster display while running | minor | PLAUSIBLE | yes (step 9) | yes | `inkterm-macos/src/display_link.rs:174-188` sets `preferredFrameRateRange` only on a stopped->running change |
| MR-6 | No GPU device-loss handling | minor (re-graded from major: rare on Apple Silicon) | PLAUSIBLE | no | yes | no device-lost callback anywhere; `win/frame.rs` handles only surface Outdated/Lost; `win/mod.rs:888-889` logs uncaptured errors per frame |
| SK-6 | Cmd-hover / pointer icon on modifier change uses the focused pane, not the hovered one | minor | PLAUSIBLE | no | yes | `app.rs:2261-2264` ModifiersChanged calls `update_pointer_icon`/`update_link_hover` for `panes.active_id()` |
| SK-7 | Tab spawn failure leaves the keys on a pane of a hidden tab | minor | PLAUSIBLE | no | no | `win/panes.rs:846-850` Err arm calls `model.close_pane` + relayout but not `settle_focus` (the Ok arm at `:841` does) |
| TS-6 | Tear-off drop point mixes the scale factors of two screens | minor | PLAUSIBLE | unknown | yes (mixed-DPI) | point built in the source window's physical px (`app.rs:466-470`), divided by each target's scale in `pick_drop_target` (`win/tabbar.rs:93-99`) |
| SS-5 | Tab moved/torn off to another window is saved with that window's profile | minor | PLAUSIBLE | no | no | profile is per window: `win/panes.rs:1270-1272` writes `self.profile` for every pane; `open_adopted` passes profile None (`app.rs:647-660`); restore uses the first pane's (`app.rs:1217-1228`) |
| MR-7 | Hotkey slide stats grow for the life of the process | cosmetic | CONFIRMED | no | no | `app.rs:1706` extends `slide_log` every housekeeping pass; read only by the self-test (`app.rs:1777-1782`) |
| TS-5 | New tab can keep the label "env — <dir>" | cosmetic | CONFIRMED | unknown | no | child starts as `/usr/bin/env` (`inkterm-term/src/sys.rs:233`); title read once at creation (`win/panes.rs:468-486`), only the focused pane is re-polled (`win/panes.rs:458-463`) |

## Merges (same root, one fix)
- SK-1 + SK-2: `Win::key`/`ime_commit` return `true` = quit app. Hold should close only the held pane; Esc-drag should return `false`.
- TS-1 + TS-4 (+ TS-7): title-bar band owns presses over the tab bar. Answer NO to `mouseDownCanMoveWindow` for the view, call `drag_window()` on empty bar space, use `NSEvent.clickCount`/`doubleClickInterval` and `AppleActionOnDoubleClick` ourselves.
- TS-3 + TS-2 (+ TS-8): rename feature dead end-to-end. TS-3 fix verified by the hunter in a copy (drop `makeFirstResponder:`); TS-2 needs an editor anchor without a bar; TS-8 after that.
- SS-1, SS-2, SS-4 share "saver overwrites a file it did not restore"; separate root causes, but one guard (keep a backup / do not overwrite until a successful restore or an explicit user change) limits all three.
- SS-5 is not a tabs duplicate: different root (per-window profile), same feature area as TS-4/TS-6 (B-009).
- MR-4 contradicts step 9 spec R-5: by code the tick does not serve autoscroll; the spec text must be corrected with the fix.

## Not covered (visible-window pass checklist; screen was locked, IOConsoleLocked=Yes)
- Tabs/sidebar: double-click zoom on a tab (TS-1 fix check), tab drag reorder and tear-off with a real mouse (TS-4), mixed-DPI drop (TS-6), rename editor typing/Enter/Escape/focus loss in a real window, rename editor position after resize.
- Split/keyboard: context-menu dismissal then wheel/click in another pane (SK-5), Cmd-hover links in an unfocused pane (SK-6), divider drag, drag-autoscroll timing, trackpad pixel scrolling, Option-as-Meta with real layouts, real IME/dead-key composition across a pane switch.
- Session/settings: frame placement and clamp on real monitors, full-screen restore, AppKit Cmd+Q / red X / Dock Quit / logout ordering, Settings window font/theme live apply beyond the selftest.
- macOS glue: modal alerts (MR-2, MR-3), quit dialog, Dock menu/click, Finder services, open URL, hotkey window incl. Secure Keyboard Entry with the real system switch (MR-1), HiDPI scale change, cursor blink/scrollbar on screen, GPU loss (MR-6), per-pane memory growth (bench-sidebar).
- Step 9 pacing (whole area): every e2e/bench stage runs `--bench-hidden`, where no pacer exists (`win/mod.rs:1094`), so CI covers none of it: bench-cat with a drawable and `bench-pace` counts, idle wakes of a visible window, link start/stop, minimise/hide/occlusion, display move (MR-5), live resize, autoscroll under a stream (MR-4).

## Visible pass 2026-12-08 (16:09-16:19, unlocked screen, HEAD bcd62f7 copy <tmp>, debug build)

Method: throw-away probe `App::vis_probe` (env `INKTERM_VIS_PROBE`, copy only) posting in-process NSEvents
(`NSApp postEvent:atStart:NO`) and calling actions; logs `run*.log`, shots `*.png`, sample `run8.sample` in
<tmp>. Control: a synthetic click at y=5 pt from the top on tab 0 selected it
(active_idx 1 -> 0, run3), so posted events reach winit. Each run had its own HOME/TMPDIR/config.

| id | visible verdict | evidence |
|---|---|---|
| TS-1 | CONFIRMED | double-click on tab 0 label: frame 928x626 -> 1512x896, isZoomed=true (run1); same on tab 1 label at a WinitView point (540,611): zoomed (run3). Empty band double-click also zooms (control, expected) |
| TS-4 | NOT REPRODUCED (inconclusive) | press on tab 1 + 10-20 LeftMouseDragged + up: window frame unchanged, no reorder (active_idx stayed 1) (run1-3). Posted drag events may not drive AppKit/WindowServer window dragging; needs a real mouse |
| TS-3 | CONFIRMED | menu Rename Tab: editor gone at next check 1.5 s later, typed text went to the shell (run1); direct `begin_tab_rename(0)` = true, rename+editor present right after, both gone 1.5 s later with no input (run2) |
| TS-2 | NOT TESTED | masked by TS-3 (editor never survives) |
| SK-3 | CONFIRMED | split, zoom left pane, `FocusPaneRight` while zoomed: screen still shows left pane (sk3-after-typing.png), typed `xxx` landed in the hidden right pane; the next Zoom Pane zooms the right pane instead of unzooming (sk3-unzoomed.png shows bbb+xxx) (run6) |
| SK-5 | NOT REPRODUCED | right-click left pane + Esc + left click right pane: focus moved to the right pane, capture None (run14). Menu opening was not proven |
| MR-4 | NOT REPRODUCED | drag above the top, held 3 s: autoscroll ~20 steps/s with streaming output (frames ~118/s) and idle alike; same with the probe's wake clamp at 1 s (run10-13) |
| MR-3 | CONFIRMED in a stronger form, see VS-2 | pace counts frozen during the alert (no FrameTick dispatched) |
| Step 9 bench-cat (drawable) | data | debug build: 240.7 MB in 25.3 s, frames 2916, max frame gap 138.1 ms, bench-pace now 55 ticked 2888 waits 5958 ticks 2912 (~115 fps, one frame per refresh) (run4) |
| Step 9 idle wakes | data | visible idle window 21 s: frames 138, pacing now=6 ticked=135 waits=242 ticks=138; 0.28 s user CPU, 5 voluntary ctx switches (run4); lamp flicker on (default) |
| Step 9 minimise | NOT REPRODUCED | minimised 4.5 s while output arrived: frames frozen (33), after deminiaturize frames 116 and mini-after.png shows MARKER-END (run5) |
| live resize, display move (MR-5), mixed DPI (TS-6), MR-1, MR-2, MR-6, SK-6 | NOT TESTED | no synthetic path in the time box; MR-2 by code only (no quit Apple Event sent) |

New bugs:

| id | title | severity | verdict | regression | needs-visible-window | root cause |
|---|---|---|---|---|---|---|
| VS-1 | Clicks on the left part of the tab bar hit the window's title NSTextField, not the tab | major | CONFIRMED | unknown | yes | hit-test at the tab label row returns AppKit's title `NSTextField` (frame x 82..474 pt, y 8..24 pt in the title band, mouseDownCanMoveWindow=true); a single click on tab 0 at (108,611) did not select it (active_idx stayed 1), the same tab at y=5 pt did (run2/run3). Same root family as TS-1/TS-4 (title band owns presses); fix must also hide/disable the title view over the bar |
| VS-2 | Main thread spins ~84% CPU for the whole time an app-modal alert is open | major (power) | CONFIRMED | unknown | yes | `NSAlert runModal` inside a winit handler: top shows 83-84% CPU, idle wakeups flat for 8 s, back to 0.2% after close; same with --no-flicker --reduce-motion (run7, run9). `sample` (run8.sample): main thread in `-[NSApplication _doModalLoop:peek:]` -> `__CFRunLoopRun` -> `__CFRunLoopDoBlocks` (CFEqual mode compares), i.e. the run loop keeps re-running without sleeping; likely winit `queue_closure` blocks queued for kCFRunLoopDefaultMode (winit-0.30.13 observer.rs:198-201) plus a source signalled each pass. Not fully attributed. App code uses runModal (inkterm-macos/src/macos.rs, export.rs) |
