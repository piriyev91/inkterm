# Bug hunt: session restore + settings/config (HEAD bcd62f7, base 82634d8)

Status: done 2026-12-08.

## Findings

### SS-1 A zoomed tab makes its whole window fail to restore; the saved layout is then overwritten
- Severity: crash/data-loss. CONFIRMED (model probe + real binary). Regression: no (same in 82634d8).
- Steps: split a tab (Cmd+D), zoom a pane (toggle_zoom), quit (Cmd+Q), relaunch.
- Expected: the window comes back with its tabs, splits and the zoom.
- Actual: `Win::restore_layout` (crates/inkterm-app/src/win/panes.rs:1305-1310) looks up every restored
  pane in `layout_now().resize`; `Model::relayout` (layout/model.rs:446-476) lays out a zoomed tab
  with its focused pane only (tab.rs:306-312), so the hidden siblings have no entry ->
  `Err("a restored pane has no room")`, `add_win_with` drops the window (app.rs:1240-1243). With no
  window restored a fresh default window opens and the saver writes it over session.json 1 s later:
  every tab, split, name and space of that window is gone. Other windows of a multi-window session
  restore, the zoomed one is lost and the file is rewritten without it.
- Evidence: probe `layout/probe_ss.rs` (scratch copy): zoom-shown panes=2 missing=1, zoom-background
  panes=3 missing=1, control 0; base copy: panes=2 missing=1. Real binary (`--bench-hidden`, isolated
  HOME, saver enabled by a probe-only env patch): log `WARN inkterm::app: session restore: a restored
  pane has no room`; session.json before: 2 tabs (zoomed split + one), after: 1 tab, 1 pane. Same file
  without `zoomed: true` round-trips intact. The r6 fixtures contain a zoomed tab but
  session_file_tests never spawns panes, so no test sees this.

### SS-2 A launch with `--working-directory` skips the restore but still saves: the saved session is overwritten
- Severity: data-loss. CONFIRMED (real binary). Regression: no (same in 82634d8).
- Steps: have a saved multi-tab session; start `inkterm --working-directory /tmp` as the first instance.
- Expected: either restore, or leave session.json alone (the launch asked for a folder, not a new layout).
- Actual: `restore_session` returns early on `working_directory` (app.rs:1199-1201) but
  `session_enabled` (app.rs:2591-2593) ignores it, so the Saver writes the single new window over the
  file after 1 s. Next normal launch restores one pane.
- Evidence: harness run r-wd: session.json before = 2 tabs (split + pane), after = `[[(None,'pane')]]`.

### SS-3 A change made less than ~1 s before the last window closes is never saved
- Severity: data-loss (narrow window). CONFIRMED (unit probe). Regression: no.
- Steps: rename a tab / close a tab / close window A of two, then within 1 s close the last window
  (red X or Cmd+W; the app keeps running), later Cmd+Q or Dock reopen.
- Expected: the file holds the state just before the last window closed.
- Actual: the debounced write fires after the window is gone; the snapshot has no windows and
  `should_write` (session_glue.rs:145-148) keeps the older file. `close_win`/`remove_win`
  (app.rs:1081-1124) never flush before removing the last window. Result: the rename is lost, or a
  window closed just before the last one comes back on reopen/relaunch.
- Evidence: probe_glue.rs: "rename on disk = false"; "windows on disk = 2" (expected 1).

### SS-4 A corrupt or newer-version session.json is overwritten without a backup
- Severity: minor (data-loss on downgrade/corruption). CONFIRMED (real binary). Regression: no.
- Steps: session.json from a newer build (`"version": 2`) or truncated; launch.
- Expected: start fresh but keep the unreadable file (e.g. rename to session.json.bad / .v2) so a
  newer build or the user can still use it.
- Actual: `Session::load` -> None (layout/session.rs:376-388), a default window opens, and the
  Saver replaces the file 1 s later. Log: "unsupported version, ignored version=2" /
  "corrupt file, ignored"; file after = version 1, one pane, no other file kept.

### SS-5 A tab torn off into a new window (or moved into another window) is saved with that window's profile
- Severity: minor. SUSPECTED (code reading only). Regression: no (open_adopted same in 82634d8).
- Steps: window opened with profile "work"; drag a tab out to a new window; quit; relaunch.
- Expected: the tab's panes come back with "work" (SPEC FR-WIN-2 "per-pane profile").
- Actual: the profile is per window: `session_state` writes `self.profile` for every pane
  (win/panes.rs:1270-1272), `open_adopted` builds the new Win from `self.opts` with `profile`
  None (app.rs:654-656), restore uses the first pane's profile for the whole window (app.rs:1216-1227).

## Checked, no defect found
- Spaces/sidebar/names/active tab/order: r6 spaces fixture (zoom removed) round-trips through the
  real binary identical except frame/cwd (and an undefined profile dropped, as designed).
- Atomic write (tmp+fsync+rename+dir fsync, 0600/0700), O_NOFOLLOW load, size cap, legacy format.
- Config watcher: plain write, atomic rename, symlinked config dir, symlinked file (atomic save of
  target, ln -sfn retarget, old target ignored), config dir deleted and recreated: all reload.
- Invalid config at start: located errors/warnings, defaults kept, no crash. No unwrap/expect in
  non-test config/session code.
- CLI layer vs base 82634d8: 13 edge argument sets identical except `--cursor-blink-timeout` > u32
  capped at u32::MAX (documented in cli.rs Take::Seconds). precedence golden + 170 app, 90+25+7+94
  config/workspace tests pass. `--settings-selftest` (offscreen): 40/40 PASS.
- `[keybindings] "cmd+shift+r" = "rename_tab"` parses; the chord becomes the menu key equivalent,
  so it takes the same path as Window > Rename Tab (see tabs area for that item).
- Session-server seam: the app has no backend seam yet (inkterm-mux is not wired); nothing to test.

## Not tested
- Visible-window paths (console locked, IOConsoleLocked=1): frame placement/clamp on real monitors,
  full screen restore, AppKit Cmd+Q / red X / Dock Quit / logout ordering, interactive Settings
  font/theme live apply beyond the selftest.

Probes (scratch, not in repo): <scratchpad>/head/crates/inkterm-app/src/{layout/probe_ss.rs,probe_glue.rs,probe_cli.rs},
<scratchpad>/head/crates/inkterm-config/src/{probe_edit.rs,probe_watch.rs}; harness <scratchpad>/run_probe.sh (needs a
probe-only PROBE_SESSION env patch in app.rs session_enabled).
