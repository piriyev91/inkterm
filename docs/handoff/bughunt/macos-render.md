# Bug hunt: macOS glue + render (repo HEAD bcd62f7, branch session-server)

Method: code reading of crates/inkterm-macos/src/*, inkterm-app win/{pace,frame,mod}.rs,
app.rs event/deadline paths, hotkey_panel.rs, menu_glue.rs; winit 0.30.13 appkit sources in the
cargo registry. Runs only in a `git archive HEAD` copy (<tmp>), own
CARGO_TARGET_DIR/HOME/TMPDIR. Screen was LOCKED for the whole session (IOConsoleLocked=Yes),
so no visible window was opened: display-link pacing could not be exercised at run time.

## Runs (all in the copy)
- `cargo test -p inkterm-macos`: 30 passed, 1 ignored (system secure-input toggle).
- e2e (hidden, --features e2e-hooks): lamp_e2e x3, reopen_e2e x1, wake_e2e x2: 6 passed.
  `key e2e: focused_marks=2 other_marks=0`; `window=busy wakes=104 redraws=227 frames=88`;
  `window=idle wakes=0 redraws=87 frames=0` (same wakes as the step 8 record).
- `--bench-hidden --exit-after 240000 --bench-cat 66.7 MB` (debug): 9.2 MB/s, frames 287,
  `bench-acquire: calls 926 ... stalls 0`, `bench-pace: off` (hidden => no pacer, as designed).

## Findings

### MR-1 Secure Keyboard Entry is off while typing in the hotkey (quake) window over another app
- Severity: major (security). SUSPECTED (strong code evidence; not run: screen locked). Regression: no.
- Steps: enable Inkterm > Secure Keyboard Entry; make another app frontmost; press the global
  hotkey; type a password into the drop-down window.
- Expected: secure event input on while Inkterm's window has the keyboard (as Terminal/iTerm2).
- Actual (by code): the panel is non-activating (`hotkey_panel.rs:228` NonactivatingPanel;
  `:936` `makeKeyWindow` without activating the app; `:939` itself logs `app_active`), and the
  controller applies only while `NSApp.isActive` (`inkterm-macos/src/secure_input.rs` `sync`:
  `want = wanted && active`; `track` listens only to DidBecome/DidResignActive). So the
  enable is never issued while the quake window is key and the app is inactive.

### MR-2 Quit Apple Event while an app-modal alert is open can panic inside AppKit (abort)
- Severity: crash. SUSPECTED (depends on AppKit running terminate: inside a modal session;
  not run: needs a visible alert). Regression: no.
- Steps: open any runModal alert (multi-line paste confirm `macos.rs:156`, IPC command confirm
  `:340`, clipboard-read `:218`) with no program running; send quit (Dock menu Quit, logout,
  `osascript -e 'quit app "Inkterm"'`).
- Path: `apple_events.rs` `handle_quit` -> busy false -> `NSApplication::terminate` ->
  winit `applicationWillTerminate` -> `internal_exit` -> `handle_event(LoopExiting)` while the
  winit handler is borrowed by the alert's caller -> winit-0.30.13
  `platform_impl/macos/event_handler.rs:135` `panic!("tried to handle event while another
  event is currently being handled")` inside an Objective-C callback.

### MR-3 Display link keeps ticking at display rate for as long as a modal alert is open
- Severity: minor (idle wakes/energy). SUSPECTED (code-traced). Regression: YES (step 9).
- Steps: a frame waits (link running) when a runModal alert opens (Cmd+Q confirm, close
  confirm, paste confirm) - e.g. a program is printing.
- Expected: no wakeups while nothing is drawn.
- Actual (by code): the link is stopped only by `Pacer::tick` when the app processes
  `UserEvent::FrameTick` (`win/pace.rs` `tick`); the link is in kCFRunLoopCommonModes
  (`display_link.rs` `new`) so it fires inside the modal loop, but winit dispatches no user
  event while its handler is in use (`app_state.rs` `cleared`/`wakeup` return when
  `!ready()`; the proxy source perform is empty, `event_loop.rs:487`). Result: 60-120
  CPU wakeups/s plus an unbounded FrameTick backlog in the proxy channel for the whole dialog,
  drained in a burst afterwards.

### MR-4 Drag-select autoscroll stalls while output streams in a paced window
- Severity: minor. SUSPECTED (code-traced; spec R-5 claims the opposite). Regression: YES.
- Steps: output faster than the refresh rate (e.g. `yes`, a build log); drag a selection
  past the top/bottom edge and hold.
- Expected: autoscroll steps every AUTOSCROLL_EVERY (spec R-5: "served by the same tick").
- Actual (by code): `autoscroll_step` runs only from `App::handle_deadlines`
  (`app.rs:1886-1894`), which runs only on `StartCause::ResumeTimeReached` (`app.rs:2055`).
  While a frame waits, `skin_deadline` (which carries `autoscroll_at`) is `None`
  (`win/frame.rs:74`), so `about_to_wait` schedules only the 2-interval watchdog; under a
  stream every turn ends with a waiting frame and the next tick arrives before the watchdog
  (WaitCancelled), so `handle_deadlines` never runs and the tick (`frame_tick` -> `redraw`)
  does not step autoscroll. Same starvation for `wan_tick` (wanderer start, `app.rs:1897`).

### MR-5 Link rate is not re-asked when the window moves to a faster display while it runs
- Severity: minor (perf). SUSPECTED. Regression: YES.
- `display_link.rs` `set_running`: `setPreferredFrameRateRange` only on a stopped->running
  change. A window moved 60 Hz -> 120 Hz while the link runs continuously (flood/animation)
  keeps range {30,60,60}, while `interval()` already reads 8.3 ms: frames capped at 60 fps
  until the link happens to stop and restart. (Spec U-14 notes the move is unobserved.)

### MR-6 No GPU device-loss handling
- Severity: major (rare: eGPU unplug / GPU switch / driver reset). SUSPECTED. Regression: no.
- No `set_device_lost_callback` anywhere; `win/frame.rs` handles only surface Outdated/Lost by
  `surface.configure` + `request_redraw`; `win/mod.rs:889` logs every uncaptured error. After
  a device loss each window (own `Gpu::new` per window, `win/mod.rs:888`) stays frozen and
  logs an error per frame; no recreate path.

### MR-7 Hotkey slide stats grow without bound in normal runs
- Severity: cosmetic (small leak). CONFIRMED by code. Regression: no.
- `app.rs:1706` `self.slide_log.extend(hotkey_panel::take_slide_stats())` every housekeeping
  pass; `slide_log` is read only by the hotkey self-test (`app.rs:1777-1782`); one
  `SlideStats` per show/hide slide is kept for the life of the process.

## Checked, no defect found
- Registry (step 8): diff 82634d8..HEAD is mechanical (thread_locals -> 5 RefCell slots); every
  callback clones out before calling (deliver, handle_quit); dock_menu/set_windows borrows do
  not call out; new `inkterm::*` log targets pass the app's filter (`logging.rs:60`).
- Dock reopen decision and ShowWindow (deminiaturise + activate) paths; reopen e2e passes.
- Pacing core: a tick always draws (`step(tick=true)`), occluded/no-drawable/live-resize never
  wait, watchdog 2 intervals, link stops at the first tick with nothing waiting, DisplayLink
  Drop invalidates (no retain cycle), FrameTick for a closed window is ignored.

## Not tested (screen locked the whole session; visible windows forbidden)
- Any on-screen pacing behaviour (bench-cat with a drawable, `bench-pace` counts, idle wakes
  of a visible window, link start/stop, minimise/hide/occlusion, display move, live resize).
  Every e2e/bench stage runs `--bench-hidden`, where the pacer is never created
  (`win/mod.rs:1094`), so ci does not cover step 9 pacing at all.
- Modal alerts, quit dialog, Dock menu/click, Finder services, open URL, hotkey window, Secure
  Keyboard Entry with the real system switch, HiDPI scale change, font/theme redraw, cursor
  blink/scrollbar on screen, GPU loss, per-pane memory growth (bench-sidebar ~12 min, skipped).
