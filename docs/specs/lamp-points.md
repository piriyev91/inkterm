# The lamp points to the session that waits

Decisions D367..D370. The owner approved the mockup on 2026-12-23 ("Lampa eyilir"). When a Claude
session has waited for an answer for a while, the lamp shakes twice, leans to its row in the
sidebar, stays for about three seconds and goes back.

---

## FR-LP-1 Whom it points to (D367)

- The session of this window that waits the longest, the same one Cmd+J goes to first
  (`Sidebar::longest_waiting`). The focused pane is left out: the user is already there.
- The light turns to the pane's own row, else its tab's, else its workspace's: the first one in view.
- The state is the program's own report (`sidebar-program-status.md` FR-SP-1). Nothing is guessed.

## FR-LP-2 When (D368)

- After the session has waited 30 s, then at most once every 60 s in a window.
- Not within 3 s after typing. Typing during a lean sends the lamp back at once, and so does an
  answer to the session.
- Not when the lamp cannot point: lamp off or lifted (reading mode), fan model, daylight, plain
  mode, Reduce Motion, sidebar not expanded, lamp carried, lamp game. No row in view: again in 5 s.
- `sidebar.lamp_points = true` ("Lamp points to waiting session") in General > Sidebar.

## FR-LP-3 Motion (D369)

- `crates/inkterm-app/src/point.rs`, no window: two shakes of 7 degrees in 0.9 s, then a damped
  spring (7 1/s, ratio 0.42) to the row; the cone narrows to 30 degrees; back after 4.2 s.
- The fixture turns with the light by 0.55 of its angle. The row's pill gets a warm light.
- Frames run only while the lamp moves. At rest there is one timer, for the next start.

## FR-LP-4 The text stays readable (D370)

- The beam changes pass B only, as the lamp game's does: the light floor stays, so text outside
  the leaning cone is as dark as text in the shadow of a resting lamp, never darker.
- The amber label keeps 4.5:1 on the lit pill in every scheme.

## Tests

| Test | What |
|---|---|
| `point::tests` | start time, shake, lean, return, stop, a long gap, the angle |
| `lamp::tests::a_pointing_beam_turns_without_narrowing_and_never_widens` | the beam |
| `chrome_sidebar::tests::the_waiting_label_keeps_its_contrast` | the label on the lit pill |
| `t_sb_program::the_longest_waiting_session_is_the_first_of_cmd_j` | whom |
| by hand | hidden captures over time in both schemes (`INKTERM_POINT_AFTER_MS`, `e2e-hooks` builds) |

## Decisions

| ID | Where | Decision | Why | Source |
|---|---|---|---|---|
| D367 | FR-LP-1 | The longest waiting session, without the focused pane. | The lamp and Cmd+J mean the same one. | Owner mockup |
| D368 | FR-LP-2 | 30 s, once a minute, never while typing; one switch, on. | It darkens the text side for three seconds. | Owner mockup; the minute is a builder default |
| D369 | FR-LP-3 | A spring in its own module, through the lamp game's beam. | No new GPU pass. | Builder default |
| D370 | FR-LP-4 | The light floor stays. | Readability. | Builder default |
