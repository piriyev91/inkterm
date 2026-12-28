# Letter blast

A small game with the text itself: a click blasts the letters around it off the page, they jump up
a little and fall to the floor; Esc sends them home. Agreed with the owner on 2026-12-28 from an
interactive mock-up. Only the picture of the letters moves, never the text of the terminal.

## Requirements

- **FR-LB-1 Start.** While the bottom lamp is carried (Option+click) a second pill, "Letter blast",
  stands beside "Start game" (`lamp-game.md`): both 150 x 36 pt, 12 pt apart, centred together
  (with "Break" beside them since D410, `break-glass.md`); one under the other in an area too narrow
  for them. It shows and goes with the first one. A click on it ends the carry, the lamp goes back to
  the cursor, eased, and the game begins.
- **FR-LB-2 Blast.** A left press blasts every letter whose cell has its middle within 7/3 cell
  widths (21 pt at the default size) of the pointer, in the pane under it: about six letters. They
  jump up and outwards, the near ones first and fastest, turn, fall, hop up to three times and come
  to rest on the floor of their pane, on the snow where some is to be seen (not in the light of the
  lamp), and on each other: a heap that is too steep slides. A letter that lies there can be blasted again; the ones above it drop.
- **FR-LB-3 Hold.** With the button held for 2 s a blast follows every 0.4 s where the pointer is,
  until the button is released. The first press fires at once as ever. Out of the area nothing is
  fired; the window losing the keys releases the button.
- **FR-LB-4 Home.** Esc ends the game and gives the keys back at once. The letters leave the floor
  one by one, in random order: each stirs for 0.25 s and flies to its cell in 0.75 s, turning
  upright, as after the letter hunter (FR-VIS-10). They start 0.11 s apart, closer when there are
  many, so that everybody is home within 2.8 s.
- **FR-LB-5 Which letters.** Every visible character of the page, with its colour; its cell keeps
  its background. Not: the cell under the cursor, a hidden or selected cell, a row under an image,
  a page in reverse video (DECSCNM). At most 4000 are away at a time.
- **FR-LB-6 The text wins.** After an output a letter stays away as long as its line still has its
  character in its column, wherever the line has scrolled to. Otherwise it is gone from the floor
  and the page shows the text as it is. A new size, a hidden pane, an open search or notice and a
  rebuilt glyph atlas bring the letters of the pane home without a flight.
- **FR-LB-7 Input.** While playing, keys and mouse belong to the game as in the lamp game: Esc
  ends it, other keys and committed text are dropped, Cmd shortcuts work, and a paste, a drop and
  the shortcuts that end a carry end it first. The wheel scrolls. The tab bar and the sidebar keep
  their input. Another focused pane, plain mode and another lamp model end it.
- **FR-LB-8 Look.** Around the pointer a dotted ring of the blast's radius; it fills while the
  button is held and is red while it fires by itself. A blast is a flash, a ring, sparks and a
  little smoke, all over in 1.2 s. The title strip (or the top of the area) has the line "Letter
  blast", the number of letters away and, where there is room, the help. No sound.
- **FR-LB-9 Around it.** The visitors of the dark corner stay away until every letter is home. The
  weather and the AI figures go on.
- **FR-LB-10 Cost.** 60 frames a second on the weather's grid while something moves or the button is
  held; none when everything lies still.

## Code

- `crates/inkterm-app/src/blast.rs`: the letters and the blasts, window-free, with unit tests.
- `crates/inkterm-app/src/win/blast.rs`: which letters a click hits, blank cells, input, frames and
  drawing. The letters fly in the falling-glyph layer (`fall_gpu.rs`), as the hunter's do.
- `crates/inkterm-app/src/game.rs`, `win/game.rs`: the offer with both pills.
- `just e2e-window`, scenario `letter-blast`: a hidden window with real AppKit events.

## Decisions

| ID | Decision | Source |
|---|---|---|
| D404 | A second choice beside "Start game", named "Letter blast"; every click blasts, Esc brings the letters home as after the hunter | Owner; the English name is the builder's, in the approved mock-up |
| D405 | Radius 7/3 cell widths, half of the first mock-up, and it grows with the font | Owner; the unit is the builder's |
| D406 | Held for 2 s, then a blast every 0.4 s at the pointer; the ring shows the wait | Owner; the ring is the builder's, in the approved mock-up |
| D407 | A letter follows its line when the page scrolls and gives way to a changed text | Builder default, after D402 |
| D408 | The letters lie on the snow, and the weather goes on | Builder default, after D397 |
