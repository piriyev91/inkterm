# Lamp game

A small 2D game on the window: carrying the bottom lamp shows a "Start game" button; in the game
the lamp's beam narrows into a gun that fires by itself at colourful balloons falling from the
top. Agreed with the owner on 2026-12-21 from four interactive mockups.

## Start

- Only with the bottom lamp model, the lamp on, plain mode off and the carry enabled
  (`lamp.carry`, modifier not `none`).
- While the lamp is carried (Option+click, SPEC 3.3 Carry), a "Start game" pill shows at the top
  of the content area, centred: 150 x 36 pt, 12 pt below the title strip, a dark panel with an
  amber ring (thicker on hover). It goes when the carry ends. Option+drag stays the rectangular
  selection.
- Since D404 a second pill, "Letter blast" (`letter-blast.md`), and since D410 a third, "Break"
  (`break-glass.md`), stand beside it; the three are centred together, one under the other in an area
  too narrow for them.
- A click on it ends the carry where it is (the lamp does not go back to the cursor), the lamp
  settles on its resting line under the pointer, and the game begins.

## Playing

- The whole content area of the window is the field, across split panes.
- The beam narrows to a 9 degree half angle (3 degree edge) over about half a second and turns
  to the aim; the gun appears on it near the fixture. The lamp body stays horizontal.
- The pointer aims (at most 81 degrees off up either side). A plain drag that starts on the lamp
  (within 40 pt of the fixture) moves it: no Option needed in the game; a press elsewhere does
  nothing. The fixture stays in the area, at least 80 pt below its top and no lower than the
  resting line of the area's bottom edge (with split panes too).
- The gun fires by itself every 0.12 s once the beam is sharp, without end (540 pt/s). The
  bullets fly along the beam as it is at each moment: when the aim or the lamp moves they move
  with it and never leave the beam.
- The bullets' colour adapts to the sheet behind them like the rain (D338): amber, moved lighter
  in the dark and darker in the beam until it reaches 4.5:1 against the lit paper at each pixel
  (`chrome::disc_contrast`, an unlit rectangle with a ratio).
- Balloons in 8 colours (radius 12-18 pt, height 1.18 times the width, a string) come in at
  random x from the top and sway as they fall. A hit pops the balloon into confetti of its
  colour and scores 10.
- A balloon that reaches 30 pt above the bottom edge costs a life; the game has 3. With none
  left: "Game over" with the score, level and best, a "Play again" button and
  "Esc: back to the terminal"; the area dims.
- Difficulty: a level every 200 points ("Level N" for 1.5 s). Level 1 falls at 18-33 pt/s with a
  balloon every 1.33 s on average (0.7-1.3 times). Each level adds 8% to the speed (at most
  1.8 times) and takes 1/15 s off the gap (at least 0.6 s).
- The score line (score and best, level, lives as three dots) sits in the title strip, right of
  the window buttons, so it never covers the terminal's first rows; a window without the strip
  (tab bar shown, full screen) has it at the top of the area. New balloons fade in over their
  first 15 pt.
- The best score is kept in memory only, for the life of the app.

## Input while playing

- Keys belong to the game: Esc goes back to the terminal; other keys and committed IME text are
  dropped. Cmd shortcuts work as ever; a paste, a file drop and the shortcuts that end a carry
  (SPEC 3.3.1 e) end the game first, so their text reaches the terminal.
- Mouse buttons over the area belong to the game; the tab bar and the sidebar keep theirs.

## Ends and pauses

- Esc, the lamp turned off, plain mode, another lamp model, or the focused pane changing end the
  game; the lamp returns to the cursor, eased.
- The window losing the keys or being hidden pauses it ("Paused"); a step is at most 0.05 s so
  nothing jumps on return.

## Around it

- The weather, its buttons and Father Frost are not drawn while the game has the lamp; the snow
  and the scheduler keep their state, Father Frost may come again after it.
- Only pass B sees the narrowed beam (`Renderer::set_beam`, `LampField::with_beam`); the look,
  the config file and the ink-state map are untouched, so text keeps the ink it had.
- No sound.
- Frames: 60 a second on the weather's tick grid while playing or while the beam turns; none
  when the game is off and settled.

## Code

- `crates/inkterm-app/src/game.rs`: the simulation, window-free, with unit tests.
- `crates/inkterm-app/src/win/game.rs`: the window glue and the chrome drawing; demo hook
  `INKTERM_GAME_E2E=<aim radians>` (`e2e-hooks` builds only) starts a game at once.
- `crates/inkterm-render/src/model/lamp.rs`: `Beam`, `LampField::with_beam`.

## Decisions

| ID | Decision | Reason | Source |
|---|---|---|---|
| D339 | The lamp game as above: Option+click carry offers the Start button; whole window; bottom model only; keys to the game (paste, drop and carry-ending shortcuts end it); a drag only from the lamp; best score in memory; weather and Father Frost hidden in play; no sound; the beam override in pass B only; bullets on the beam with an adaptive colour (owner, 2026-12-21, after the first demo); the gun drawn as a chain of discs and the lamp body not turned (the chrome has no turned rectangles). | Owner asked for a lamp shooter game. | Owner (2026-12-21) on mockups v1-v4 and the grilling; the beam angles, the disc gun, the pause rules and the hook proposed by the builder |
