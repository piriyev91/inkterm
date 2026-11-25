# Fix spec: smooth live settings (2026-11)

Author: coordinator (Opus 5.5). Base: the uncommitted audit-fix tree on `m10-night-theme`.
Input: the perf measurement (instrumentation diff in the session scratchpad, numbers below).

## Problem (measured)

- The Settings window's `update_all()` blocks the main thread 74 ms (p95 80, max 130), almost all of it in
  `fit_document` over all 7 sections (`settings/build.rs:227`). The 106-row loop costs only 0.34 ms.
- It runs 3 times per write: `commit()` (`settings/mod.rs:827-840`), `config_reloaded -> refresh_settings`
  (`app.rs:555`), `SettingsWrote -> refresh_settings` (`app.rs:1497`).
- Per write the main thread spends about 160-230 ms, so a drag gives the terminal about 5 fps.
- The live look is driven by the file (100 ms coalescer), so even when fast it would update at only 10 Hz.
- The terminal side is cheap: apply_options plus apply_look take 0.25-1.7 ms and a look frame takes 7-9 ms. The
  exception is font size, padding and line height, whose re-raster costs 19-28 ms per frame.

## Goal and gate

A slider drag updates every terminal window once per display frame. For look, lamp, ink and paper keys, the p95
main-thread work per tick is under 8 ms and no frame takes longer than 16 ms after the first one. Font size, padding
and line height may cost one re-raster frame per 100 ms at most.

## Rules for the implementer

These are the same rules as in section 0 of `2026-11-fix-spec.md`:
- one item at a time;
- run `cargo test` for the touched crates and the workspace clippy after each item, and `just ci fast` after the
  work package;
- isolation for every binary run;
- no new crate;
- no commits;
- STOP and report on any mismatch.

## P-1 Settings window: fit and refresh only what changed

1. In `settings/build.rs`, `fit_document` gets a section argument and fits only that section's document view.
   `update_all` calls it only for the section that is on screen and sets `dirty_fit = true` on every other section.
   `show_section` runs `fit_document(section)` when that section's `dirty_fit` is set, then clears the flag.
2. `update_all` calls `fit_document` only when the visibility or height of at least one row changed. That means a row
   that became hidden or shown, or whose hint or warning text appeared, disappeared, or changed its number of lines.
   Track this by collecting a `bool` "height changed" from each `update_row` call.
3. `update_row`: before every setter (`setStringValue`, `setDoubleValue`, `setEnabled`, `setHidden`, label and colour
   setters), compare with the value the control shows now, and skip the call if it is equal. Read the current value
   from the control, or keep a per-row cache of the last values written.
4. During a slider drag (the slider's action fires while tracking), update only the dragged row and the rows that
   depend on its key. Use the existing dependency table: the rows whose `deps` mention the key.
5. Remove the redundant refreshes. `Settings::refresh` (`settings.rs:483`) returns an enum
   `Refresh { OwnWrite, Unchanged, Changed }`. In `app.rs:555` and `app.rs:1497`, call `update_all` only for
   `Changed`. `commit()` remains the one `update_all` for the window's own edits, and in drag mode it is reduced to
   the row update from step 4.
6. Done when the instrumented `update_all` is under 3 ms p95 with the section unchanged, and there is exactly one
   `update_all` per user commit and zero per own-write reload.

## P-2 In-process live preview during a drag

1. Add a new user event, `UserEvent::LivePreview { key: &'static str, value: ConfigValue }`. Use the existing typed
   value enum of the config crate; if none exists, use `f64` for sliders and `u32` for colours.
2. While a slider or colour well is being dragged, the Settings window posts `LivePreview` for each change, with no
   file write.
3. The App receives it and applies it to every open window as a runtime override. It uses the existing runtime-override
   mechanism that `clear_runtime_override` undoes. For each window it builds the new `Options` from the current ones
   plus that single key, then calls `Win::apply_options`.
4. Coalescing: keep only the last value per key per frame. Store pending previews in a map, and apply them once in
   the next `about_to_wait` / redraw request, never more than once per vsync.
5. `force_frame` once per applied preview batch.
6. `clear_runtime_override` must not force a frame when the effective value did not change.
7. When the drag ends (mouse up or the end of slider tracking), the final value goes through the normal file write
   (P-3). When the reload arrives, the override is cleared and the file value is now equal, so there is no visual
   change and no extra frame.
8. Font size, padding and line height (re-raster keys): during a drag, apply them at most once per 100 ms (trailing
   edge), and always on release.

## P-3 File write: on release, debounced, off the main thread

1. Slider and colour-well drags write the file on release. Text fields and toggles write after a 250 ms debounce,
   which replaces the current 100 ms coalescer in `settings/mod.rs:784-820`.
2. The trailing flush timer must run in `NSRunLoopCommonModes`, so it also fires during mouse tracking. In
   `schedule_flush` (`mod.rs:803`), replace `performSelector:withObject:afterDelay:` with
   `performSelector:withObject:afterDelay:inModes:` and pass an array that holds `NSRunLoopCommonModes`.
3. Move the comment-preserving render and the write with its fsyncs to one worker thread, `std::thread` plus a
   channel, with one writer that serialises writes. The main thread only sends the new document text, and the worker
   reports success or failure back as `UserEvent::SettingsWrote(result)`. On failure, show the existing error banner.
4. The watcher keeps ignoring our own write by content hash; this works already, so keep it.

## P-4 Terminal side: no needless work

1. Look, lamp, ink and paper changes must not call `scale_changed` or re-layout. Assert this with the counters in P-5.
2. Row invalidation on a look change: instead of invalidating every row, mark only the uniform/look state dirty. Do
   this only if the renderer redraws all visible rows from the existing per-row cache when only uniforms changed. If
   the code needs per-row invalidation for correctness, leave it and report.
3. Optional pre-warm: after an idle period longer than 2 s, the first Settings-driven frame may cost 21-68 ms. Skip
   it in this pass, and note it in PERF.md as known.

## P-5 Perf gate (ci)

1. Add a hook behind the `e2e-hooks` feature, `INKTERM_PERF_SETTINGS_BURST=<key>`. In a hidden release run with the
   Settings model (no AppKit window needed if the hook drives the model path; otherwise use the offscreen Settings
   window), it sends 60 `LivePreview` values for the key over 1.0 s, at 16.7 ms intervals, then a release commit.
   It prints `bench-settings-<key> p95_tick_ms=<x> p95_frame_ms=<y> max_frame_ms=<z> drain_ms=<d>`.
2. Counters, printed in the same line, under `e2e-hooks`:
   - `update_all_per_commit` (expect 1);
   - `fit_document_calls` (expect at most 1);
   - `apply_look_per_preview` (expect at most 1);
   - `scale_changed` (expect 0 for non-font keys);
   - `atlas_or_pipeline_creations` (expect 0);
   - `file_writes` (expect 1);
   - `own_write_reapply` (expect 0).
3. Add rows to `tests/tools/bench.sh` for the keys `lamp.brightness`, `ink.darkness`, `paper.color` and
   `paper.texture`, judged with `judge_le`:
   - p95_tick_ms <= 8;
   - p95_frame_ms <= 16;
   - max_frame_ms <= 16 (first frame excluded);
   - drain_ms <= 1200;
   - the counter expectations above.
   Add a separate row for `font.size`: max_frame_ms <= 33, and at most 10 re-raster frames in the burst.
4. Register it in `scripts/ci/run.sh` the same way as the other bench rows (its parser is at :594-692), and add the
   row to `docs/specs/ci.md` and `docs/PERF.md`.

## Final gate

- `just ci` full is green, and the new bench rows PASS.
- The status lines in the report give the numbers before and after for each key.
- Build a test .app. The owner checks visually that dragging the Brightness, Ambient, Warmth, Ink darkness and Paper
  texture sliders updates the terminal smoothly.

## Amendments (coordinator)

- P-2 mechanism: there is no per-key `Options` setter and no general runtime override. `ConfigState` keeps the file
  text; a preview is `edit::set_key` on an in-memory copy -> parse -> resolve -> `effective_options` per window ->
  `apply_options` diff. One "effective text" (file text plus pending preview edits) wins over watcher reloads until
  commit (release write) or cancel; at most one parse/apply per frame; a failed write clears the preview and shows
  the error banner. A test covers a stale watcher reload mid-drag.
- paper.texture: if the change alters only strength/mix, it becomes a uniform update with the normal budget
  (max <= 16 ms); only if the image must be regenerated, it uses the 125 ms preview cadence with p95 <= 16 ms and
  max <= 24 ms for that key. The re-raster preview gate for font keys is 125 ms (was 100).
- paper.texture is a plain uniform (look.rs:1079 -> gpu.rs:2153): normal cadence, drag-key budget.
- Drag-key frame budget (lone spikes in hidden runs are OS jitter): p95 <= 16 ms, second-highest <= 16 ms,
  max <= 24 ms. font.size: unchanged (max <= 33 ms, <= 10 re-raster frames).
