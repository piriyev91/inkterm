# Program status in the sidebar ("who waits for me")

Decisions D359..D366. The owner approved the mockup on 2026-12-23. With many Claude sessions open,
the sidebar says which one waits for an answer, and Cmd+J goes there.

The source is the program's own report (OSC 7501, `docs/specs/ai-motion.md` section 1). Nothing is
guessed from process names or screen text. There is no list of agents and no new row kind: section
1.2 of `sidebar.md` and T-SB-NOAGENTS still hold. Only the mark of an existing row changes.

---

## 1. State

### FR-SP-1 The program state of a pane (D359)

- `Event::Program { state: Option<ProgramState>, replayed: bool }` in `inkterm-workspace`.
  `ProgramState`: `Idle`, `Working`, `Waiting(Option<WaitReason>)`, `Done`, `Error`.
  `WaitReason`: `Permission`, `Question`, `SignIn` (OSC 7501 `blocked` and its `kind`).
- `PaneStatus` keeps the state, when it began, whether it is unseen and whether it was looked at.
  The same state reported again changes nothing: the time and the seen flags stay.
- `None`, the end of the command, and the child's exit clear it. The start of a command does not:
  its event may arrive after the program's first report (two connections of a server pane).
- **Replay** (a mirror attached): the start is unknown, so no time is shown. `Done` and `Error`
  count as seen. A record other than `Working` / `Waiting` in a pane where no command runs is a
  leftover of a program that ended, and is ignored.
- A pane whose child is gone never shows `Working` or `Waiting`.

### FR-SP-2 One mark per row (D360)

- While a pane has a program state, that state replaces its bell, running, result and unseen-output
  marks. Panes without one are unchanged (FR-SB-7).
- Priority in aggregates: waiting > bell > program error > program done > working > running >
  failed > ok. Done and error count in aggregates only while unseen.
- A tab with one pane shows the pane's own mark.
- `Done` stays until the owner has looked at the session and gone to another one: seen when its tab
  is shown in a key, visible window, dismissed when that tab is no longer shown.

| State | Mark | Right end |
|---|---|---|
| Working | blue ring of dots that turns | time |
| Waiting | amber badge with `!`, pulsing; amber label | reason and time |
| Done | green check mark | - |
| Error | red rounded square | - |
| Idle | hollow ring (no mark) | - |

### FR-SP-3 Panes not opened yet (D361, amends D-SS-12)

- The session server does not send program states, and it is **not** changed: the owner wants no
  restart and no lost session. The GUI gets the state from the pane's mirror instead.
- A mirror of a pane that was never shown is subscribed in the background when the server says a
  command runs in it (the imported snapshot after a relaunch, or `CommandRunning { running: true }`).
  One pane per turn of the event loop, so a relaunch with many tabs does not stall; not tied to
  frames, so a covered, minimised or hidden window takes part. Idle shells stay lazy: their
  scrollback is still held once. The cost: a hidden tab with any running command holds its
  scrollback twice and its output is parsed by the app too.

## 2. Going there

### FR-SP-4 Cmd+J (D362)

- Action `next_waiting`, default Cmd+J, View menu "Go to Waiting Session".
- Order, over all windows except the hotkey window: waiting sessions, longest first (unknown start
  first); then unseen errors; then unseen done. From a session in the list it goes to the next one,
  so repeated presses visit all of them. An error or done one that was looked at keeps the user's
  place in the order and is not visited again. None other: the notice "No other session is waiting for you."
- The window comes forward, its tab is shown and the pane gets the focus.

### FR-SP-5 The header pill (D363)

- `N waiting` in the sidebar header, counted as Cmd+J counts (all windows); muted `0 waiting`.
  A click does what Cmd+J does. When the header is too narrow for the words, only a nonzero
  number shows.

## 3. Drawing

### FR-SP-6 Motion (D364, amends D278)

- The ring turns and the badge pulses in 8 steps a second. Only these marks move; nothing else in
  the sidebar animates.
- A timer runs only while the sidebar is expanded, the window is visible, a working or waiting row
  is in view, `sidebar.status_motion` is on and Reduce Motion is off. Otherwise the marks stand
  still and stay distinct by shape.
- Cost: about 1.2% of one core while a mark moves, 0 otherwise. This is above the idle budget of
  FR-SB-15 (0.3%), which stays the budget of a sidebar without a moving mark; the owner can turn
  the motion off.

### FR-SP-7 Reason and time (D365)

- `permission 3m`, `question 42s`, `sign in 5s`, `waiting 5s`; `35s` while working. Standard detail
  and `sidebar.status_detail` only. When the label would keep fewer than 8 columns, the time alone.

### FR-SP-8 Settings (D366)

- `sidebar.status_motion = true` ("Animate session status") and `sidebar.status_detail = true`
  ("Show waiting reason and time") in General > Sidebar.

## 4. Tests

| Test | What |
|---|---|
| `t_sb_program` (`inkterm-workspace`) | states, replay, clearing, priority, seen and dismissed, texts, deadlines, jump order, pill |
| `chrome_sidebar::tests` | one shape per state, steps move only the two marks, contrast of the amber label |
| `session_e2e` `a_program_waiting_in_a_never_shown_tab_*` | a waiting program in a never-shown tab reaches the sidebar after a relaunch and Cmd+J goes there; `INKTERM_E2E_MUX` runs it with the server of an older release |
| `window_e2e` `hidden_every_program_state_*` | every state through a real window and PTY, with the reports of a real Claude turn; the order of Cmd+J |
| `window_e2e` `hidden_cmd_j_and_the_pill_*` | two windows: the pill counts both, Cmd+J goes from one to the other |
| by hand, 2026-12-23 | cost of the 8 steps a second: 0.36 s of CPU in 30 s (1.2% of one core), 0.01 s with `status_motion = false` |

## 5. Decisions

| ID | Where | Decision | Why | Source |
|---|---|---|---|---|
| D359 | FR-SP-1 | The sidebar keeps the program's own state per pane. | Never guessed. | Owner (2026-12-23) |
| D360 | FR-SP-2 | The program state replaces the shell marks of its pane. | An idle Claude is not "running". | Owner mockup |
| D361 | FR-SP-3 | Mirrors of panes with a running command are subscribed in the background; the server is unchanged. | No restart, no lost session. | Owner (2026-12-23) |
| D362 | FR-SP-4 | Cmd+J searches all windows. | The waiting session may be in another window. | Owner (2026-12-23) |
| D363 | FR-SP-5 | The pill counts what Cmd+J visits. | One meaning. | Builder default |
| D364 | FR-SP-6 | Two marks move, 8 steps a second. | Owner mockup; about 1.2% of one core while a mark moves, over the 0.3% of FR-SB-15. | Owner mockup |
| D365 | FR-SP-7 | The reason gives way to the label in a narrow sidebar. | The label says which session. | Builder default |
| D366 | FR-SP-8 | Two switches, both on. | Owner mockup. | Owner mockup |
