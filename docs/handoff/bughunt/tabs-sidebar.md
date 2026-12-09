# Bug hunt: tabs and sidebar (HEAD bcd62f7, branch session-server)

Baseline for "regression": 82634d8.

## TS-1 Double-click on a tab zooms the window instead of (only) renaming
- Severity: major
- Steps: 2+ tabs (tab bar visible, default `window.tab_bar = auto`), double-click a tab label.
- Expected: inline rename editor over the tab; window frame unchanged (iTerm2/Ghostty never zoom on a tab; only empty title-bar space follows AppleActionOnDoubleClick).
- Actual: window zooms (owner report, release build).
- Evidence: window has transparent title bar + full-size content (crates/inkterm-app/src/win/mod.rs:857-858), so the tab bar lies in the title-bar band. winit 0.30.13 `WinitView` (platform_impl/macos/view.rs) overrides isFlipped/mouseDown:/acceptsFirstMouse: but not `mouseDownCanMoveWindow` nor `isOpaque`; NSView default answers YES for a non-opaque view, so AppKit treats presses there as title-bar presses (drag = move window, double-click = zoom). App also gets both presses: win/input.rs:1095-1107 (press_chrome) calls begin_tab_rename on the 2nd press and ignores its bool; the editor is never repositioned on resize.
- Status: CONFIRMED (inputs) / zoom itself not observed. Hidden probe (throw-away hook in an archive copy, --bench-hidden): `mouseDownCanMoveWindow=true isOpaque=false`, NSThemeFrame hitTest at the tab-cell centre (188,611) returns `WinitView`, titlebar band 32 pt, `titlebarAppearsTransparent=true`. These are exactly the inputs for which AppKit runs title-bar drag and double-click zoom. A visible check was not allowed (screen locked: IOConsoleLocked=Yes). Note: even without the zoom, the rename that the 2nd click opens cancels itself at once (TS-3).
- Regression since 82634d8: no (same window attrs at 82634d8 win/mod.rs:824-825, same press path).
- Fix sketch: view answers NO for mouseDownCanMoveWindow; on empty bar space call `drag_window()` and handle clickCount==2 via AppleActionOnDoubleClick (performZoom:/miniaturize:) ourselves; tab cells only rename/select/reorder.

## TS-2 Window > Rename Tab... does nothing with one tab (default config)
- Severity: major
- Steps: default config (tab_bar auto, sidebar auto), one window, one tab, one workspace; Window > Rename Tab...
- Expected: an inline editor for the tab title.
- Actual: nothing, no feedback.
- Evidence: menu.rs:731 -> app.rs Dispatch::Window -> act/app.rs:40 menu_action -> act/mod.rs:70 -> act/workspace.rs:32 rename_tab_at (inkterm-core/src/sidebar/keys.rs:213-218) -> Bar (sidebar Hidden: inkterm-workspace/src/config.rs:148-157) -> begin_tab_rename (win/tabbar.rs:182) -> open_tab_editor finds no cell: tab_cells() empty when computed.tab_bar is None (layout/model.rs:602-605), and Auto shows the bar only for >1 tab (layout/window.rs:25-31, model.rs:182-184). Unit test model.rs:800-804 asserts tab_cells() empty with one tab. Return value ignored at workspace.rs:42 and input.rs:1105. Same dead end: shown space has 1 tab, tab_bar = never, expanded sidebar with shown_tab None (Nothing falls to Bar).
- Status: CONFIRMED. Hidden probe, default config: 1 tab -> `tabs=1 bar=false cells=0 tab_rename=false editor=None` (silent no-op). With 2 tabs the editor does open (`tab_rename=true`, field 220x22 at (302,4) in WinitView, first responder = field editor) but closes itself in the same call (TS-3), so the owner sees nothing in both states.
- Regression since 82634d8: no (identical at 82634d8).
- Fix sketch: editor anchored to the title strip when the bar is hidden (or force bar while renaming); callers handle false (beep/log); menu item state.

## TS-3 Every inline rename cancels itself the moment it opens (tab bar, menu, sidebar rows)
- Severity: major (the whole rename feature, D-FIX-15 / FR-SB-9, is dead)
- Steps: 2+ tabs; Window > Rename Tab..., or double-click a tab, or (sidebar mode "always") rename a row.
- Expected: editor stays open until Enter (commit) / Escape / focus loss (cancel).
- Actual: the editor opens and is cancelled at once; commit never possible.
- Evidence: crates/inkterm-app/src/tab_editor.rs:127-134 `TabEditor::open` calls `makeFirstResponder:field` (starts an edit session) and then `field.selectText(None)`. `-[NSTextField selectText:]` ends the current edit and starts a new one, so AppKit sends `controlTextDidEndEditing:` with no text movement inside `open`; the delegate (tab_editor.rs:35-50) reports it as `TabRenameEnd{commit:false}` with the CURRENT generation, and app.rs:2108-2120 runs `cancel_tab_rename`. Hidden probe markers: "before selectText" -> "end-edit" -> "after selectText" -> `TabRenameEnd gen=1 commit=false`; next step: `editor_open=false tab_rename=false`; `commit "build" -> false`, title unchanged. Same for the sidebar route (`sidebar_rename=true` then `TabRenameEnd gen=1 commit=false`).
- Fix verified in the copy: drop the explicit `makeFirstResponder:` and let `selectText:` make the field first responder. Probe then: commit "build" -> true, title `Some("build")`; commit "" and "   " -> automatic title restored (empty-name rule OK). Alternative: keep makeFirstResponder and select via `currentEditor().selectAll(nil)`; or ignore end events that arrive before `open` returns.
- Status: CONFIRMED (hidden mode; the sequence is synchronous inside `open` and does not depend on visibility, but a visible run was not possible).
- Regression since 82634d8: no (selectText added in fbcc573, before 82634d8).

## TS-4 A drag that starts on a tab probably moves the window, so drag-to-reorder and tear-off cannot start
- Severity: major (if confirmed)
- Steps: 2+ tabs; press a tab and drag sideways (reorder) or out of the window (tear-off).
- Expected: the tab moves inside the bar, or tears off into a new window (B-009, FR-SB-10).
- Actual (expected from AppKit): the whole window follows the pointer. The pointer then stays at the same spot inside the window, so `tab_reorder_allowed` and `tab_drag_started` (win/input.rs:966-981, app.rs:444-475) never see movement relative to the window.
- Evidence: same AppKit inputs as TS-1 (`mouseDownCanMoveWindow=true`, hitTest -> WinitView inside the 32 pt title band). The existing e2e `sidebar_child_survives_a_tab_move_to_another_window` passes only because it posts `TabDragReleased` directly (win/sidebar_e2e.rs:580), skipping the mouse path.
- Status: SUSPECTED (needs a visible window; the screen was locked).
- Regression since 82634d8: no.
- Fix: same as TS-1 (NO for tab cells, our own drag_window() for empty bar space).

## TS-5 A new tab can keep the label "env — <dir>"
- Severity: cosmetic
- Steps: Cmd+T, then switch away within ~1 s (or create a workspace, which makes its first tab, and switch back).
- Expected: the shell name ("zsh — <dir>").
- Actual: the tab bar and sidebar row show "env — <dir>" until that tab is focused again.
- Evidence: the child starts as /usr/bin/env (inkterm-term/src/sys.rs:233). `refresh_title` at creation reads the foreground process at that moment (win/panes.rs:468-486). Only the focused pane is polled again (title_poll_due, panes.rs:458-463, TITLE_POLL 1 s), and `never_focused_label` returns the stale auto_title (win/tabbar.rs:48-56). Hidden probe: the label stayed "env — work" for 7.5 s, including a background tab after a workspace switch. In hidden mode the window is not focused, so there is no poll at all; with a focused window the window is about 1 s.
- Status: CONFIRMED (mechanism); real-world exposure is only tabs left within ~1 s.
- Regression since 82634d8: unknown (not checked).

## TS-6 The tear-off drop point mixes the scale factors of two screens
- Severity: minor (only with mixed-DPI displays)
- Evidence: point = source `inner_position` + pointer, in the SOURCE window's physical px (app.rs:466-470). `pick_drop_target` divides it by each TARGET's scale (win/tabbar.rs:93-99), and `local_point` does the same. With a 2x source and a 1x target the hit test is off by a factor of 2: the drop lands in the wrong window, or a new window opens. `open_adopted` also gets the source-scale physical point as its position.
- Status: SUSPECTED (code only).
- Regression since 82634d8: unknown.

## TS-7 Tab and row double-click use a fixed 500 ms instead of the system double-click interval
- Severity: minor
- Evidence: inkterm-core/src/sidebar/rename.rs:14 `DOUBLE_CLICK = 500ms`, used by win/tabbar.rs:168. AppKit's own title-bar zoom (TS-1) uses `NSEvent.doubleClickInterval`, so the two disagree for users with a non-default setting. winit gives no click count; NSEvent.clickCount is the native source.
- Status: CONFIRMED (code).
- Regression since 82634d8: no.

## TS-8 Pressing Enter on an untouched rename freezes the automatic title
- Severity: minor
- Evidence: the editor is pre-filled with the automatic label when there is no override (win/tabbar.rs:186-189). Enter commits that text as an override (commit_tab_rename -> rename_value, layout/window.rs:143-146), so later OSC 0/2 and process changes no longer show. Fix: compare with the pre-filled text (sidebar rows already keep `label_key` for this, inkterm-core rename.rs `Open.label`) and treat an unchanged commit as cancel.
- Status: CONFIRMED (code; probe with TS-3 fixed: commit stores the text as Some(..)).
- Regression since 82634d8: no.

## Checked, no defect found
- The existing e2e in the archive copy pass: sidebar_e2e x4 and reopen_e2e (tab move to another window, statuses, two workspaces, idle).
- Hidden probes of NewTab, ClosePane x2 (tab bar auto hides at 1 tab), NewWorkspace, GotoWorkspace1, NextWorkspace, CloseWorkspace (space count 2->1, sidebar auto -> Hidden), ToggleSidebar x2, RenameWorkspace (sidebar shown, editor opens once TS-3 is fixed): consistent.
- Empty and blank rename restores the automatic title. Closing the renamed tab also ends the editor; a late commit is refused (false).
- Bell and activity marks are cleared when a tab is shown (layout/space.rs:245-260).
- OSC titles are sanitised and mark the sidebar view dirty (win/events.rs:85-104).
