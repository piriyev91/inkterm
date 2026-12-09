# Bug hunt: split panes + keyboard (HEAD bcd62f7, base 82634d8)

Probe harness: git archive copy + patched INKTERM_KEY_E2E scenarios (zoom, zoomclick, hold, esc, consume),
--bench-hidden, isolated HOME/TMPDIR. Scratch: <scratchpad>/sk

## SK-1 Held (exited) pane: any key press quits the whole app  [crash/data-loss, CONFIRMED, regression: no]
Steps: split (or several tabs/windows); in one pane run `sh -c 'exit 1'` (or `false` then Ctrl-D; default on_exit=auto)
-> "[process exited with status 1]"; press any key in that pane.
Expected (SPEC FR-PTY-4): that pane closes / the hold ends. Note: the check runs before shortcut routing, so even
Cmd+W (the natural way to close the dead pane) quits the app. Actual: Win::key returns true -> App::quit_all -> every
window and pane closes; no dialog when only idle shells run (close::decide). Same via IME commit (ime_commit).
Evidence: win/input.rs:349-351 (`hold.is_some() && !modifier_only => return true`), win/ime.rs ime_commit, app.rs:2274-2276,
app.rs:1090 quit_all, close.rs:124. Probe `hold`: "SKPROBE quit_all called". Base 82634d8 input.rs:313 same.

## SK-2 Esc during a sidebar handle/row drag quits the whole app  [crash/data-loss, CONFIRMED, regression: no]
Steps: start dragging the sidebar width handle or a sidebar row; press Esc.
Expected (D-SB-u): drag cancelled, nothing else. Actual: win/input.rs:337-347 returns `true` (= quit) after
sidebar_escape() -> App::quit_all -> app quits (no dialog with idle shells).
Evidence: probe `esc` (ghost set, Esc keyDown): "SKPROBE quit_all called". Base input.rs:305-311 same.

## SK-3 Zoomed tab: keyboard focus change / sidebar pane-row click leaves the zoomed layout on screen, keys go to a hidden pane  [major, CONFIRMED, regression: no]
Steps: split (Cmd+D), zoom (zoom_pane), then next_pane / previous_pane (Cmd+[) / focus_pane_* or click another
pane's row in the sidebar.
Expected: zoom ends and the split layout is drawn with the new pane focused (Tab::focus doc: "a focus change ends zoom").
Actual: model un-zooms and focuses the other pane, but change_focus/focus_pane -> settle_focus never relayouts;
Model::computed stays the zoomed layout, so only the old pane is drawn (dimmed as unfocused) and typing goes to the
invisible pane (marked hidden by note_background_output). Stays until something relayouts (resize, tab switch).
Evidence: panes.rs change_focus/focus_pane (no relayout_panes), layout/tab.rs:287-293, frame.rs visible_panes.
Probe `zoom`: "after focus change: first=1 second=4 focused=1 active=1 tab_zoomed=false visible=[4]"; `zoomclick` same.

## SK-4 Consumed-key set is per pane: a shortcut that moves focus leaves a stale entry and leaks its release  [minor, CONFIRMED, regression: no]
Steps: split; in pane A press Cmd+[ (previous_pane) or any binding that changes the focused pane (focus_*, close_pane,
new_tab, split), release Cmd before the letter.
Expected: the release of a consumed press is swallowed (keys.rs:211 "application never sees a release without a press").
Actual: press recorded in A.consumed, focus moves to B, release looked up in B -> delivered to B's PTY path (kitty
flag 2 apps get a release without press); A keeps the stale entry and later swallows the release of a real '['
typed in A (flag-2 app sees press without release). Also on window switch (Cmd+N, Cmd+`).
Evidence: win/input.rs:325-332 / 403-408 (`panes.active_mut().pane.consumed`). Probe `consume`: focused 1 -> 4,
"stale_consumed_in_first=Some(true)".

## SK-5 Pointer capture stays set after a context menu; next click/wheel goes to the old pane  [major, SUSPECTED, regression: no]
Steps: split; right-click (or Ctrl-click) pane A, dismiss menu (Esc / pick item); move to pane B; wheel or click.
Expected: B gets the wheel; the click focuses B and starts the selection there.
Actual (reading): press sets `capture = Some(A)` (input.rs:1061-1063); show_context_menu runs the modal NSMenu, whose
tracking eats the button-up (act/app.rs comment + `mouse.held = None`), so `capture = None` (input.rs:1073-1075) never
runs. Until the next button release: moves/wheel go to A, click-to-focus is skipped (`capture.is_none()`), the
next press selects in A with B's coordinates, sidebar hover and divider drags are blocked.
Needs a real window + human right-click to confirm.

## SK-6 Cmd-hover / pointer icon on modifier change uses the focused pane, not the hovered one  [minor, SUSPECTED, regression: no]
Steps: split; pointer over a URL in unfocused pane B (not moving); press Cmd; click.
Expected: link underlined in B, Cmd+click opens it. Actual: ModifiersChanged runs update_pointer_icon/update_link_hover
for the active pane at its stale pointer position (app.rs:2261-2264): B gets no underline, a stale one may show in A,
the cursor shape follows A's mouse mode, and Cmd+click in B finds hover_link None -> starts a selection instead
(input.rs:686) unless the mouse moved after Cmd went down.

## SK-7 new tab spawn failure leaves the keys on a pane of a hidden tab  [minor, SUSPECTED, regression: no]
panes.rs new_tab_at Err arm: model.close_pane(id) shows the sidebar's neighbour tab, but settle_focus is not called
(new_workspace's Err arm does call it), so panes.active can differ from model.focused when the old tab was not the
last one. Only on PTY spawn failure.

## Tests
- cargo test -p inkterm-app -p inkterm-input --lib (copy): 609 passed, 10 failed - all IPC/instance socket tests,
  PathTooLong from the long scratch TMPDIR (environmental, not a product bug). inkterm-input: all pass.
- Probe `split` (original key-mark scenario): focused_marks=2 other_marks=0 -> plain key routing to the focused pane is correct.

## Not tested (needs a real window / human input)
- Real IME / dead-key composition across a pane switch (reducer unit tests pass; flush path read only).
- Context menu tracking (SK-5), Cmd-hover links (SK-6), divider drag with a real mouse, drag-autoscroll timing,
  trackpad pixel-delta scrolling, Option-as-Meta with real layouts.
- Console was locked (IOConsoleLocked=Yes), so no visible-window run was made; all probes used --bench-hidden.
