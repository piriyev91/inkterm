# Break

The third choice of the carried lamp: the window breaks like a pane of glass, its pieces fall into the
dark room behind it, and Esc puts them together again. Agreed with the owner on 2026-12-28 from an
interactive 3D mock-up. Only the picture breaks; the terminal goes on behind it.

## Requirements

- **FR-BG-1 Start.** While the bottom lamp is carried (Option+click) a third pill, "Break", stands
  beside "Start game" and "Letter blast": the same size and gap, the three centred together; one
  under the other in an area too narrow for them. A click on it ends the carry and breaks the window
  at the point of the click.
- **FR-BG-2 Cracks.** They run from the hit through the whole window, title strip, tab bar and sidebar
  included, in about 0.4 s: rays, crossed by shorter cracks, small pieces near the hit and long ones
  outside. Every break is different. The view shakes for a moment.
- **FR-BG-3 Fall.** The pieces near the hit go first, those at the frame last, after they have sagged.
  They have a thickness, turn in space, hit the wall and the floor, and large ones break again there.
  A piece on the floor hops, tips over onto its face, slides out and stops: it does not tremble.
  Nothing stays in the frame. All is still after about 4 s.
- **FR-BG-4 The page on the pieces.** A piece shows its part of the window as it is now: output,
  weather and the lamp's light go on, on the pieces.
- **FR-BG-5 Look.** Window glass, not ice. A piece in the air is clear: the room and other pieces show
  through its paper, while its ink stays. Both of its sides mirror sharply (the lamp, a window, a row of
  panes), so each piece has its own tone. The plate is thin; its edges are smooth and dark green with
  streaks along them. Cracks are long, gently curved and hair-thin, bright or dark by their direction.
  Shadows are light, as those of glass are; splinters glitter.
- **FR-BG-6 The room.** Behind the window is a dark room with a wooden floor. Its colour is the
  paper's under the lamp's light, made dark; the lamp's light on the wall and in the glass has the
  theme's colour, both of them where a theme has two. A new theme needs nothing for it.
- **FR-BG-7 Repair.** Esc gives the keys back at once. The pieces rise and fit together, from the
  frame to the hit, and the cracks close, within 3 s. The window is then drawn as ever.
- **FR-BG-8 Input.** While the window is broken, keys and mouse belong to the game: Esc repairs, other
  keys, committed text and clicks are dropped, Cmd shortcuts work; a paste, a drop and the shortcuts
  that end a carry repair first. From 2.2 s on a pill says "Esc: repair".
- **FR-BG-9 At once.** A new window size or scale, plain mode and another lamp model bring the whole
  window back without a flight.
- **FR-BG-10 Any size.** The room, the pieces and their speed grow with the window, so a break looks the
  same in every window and has about 300 pieces. Crack lines keep their width in points.
- **FR-BG-11 Cost.** 60 frames a second while something moves, none of its own when everything lies
  still. The textures exist only while the window is broken. The visitors of the dark corner stay
  away until it is whole. Measured (80 x 24 cells at 2x, release): 0.04 ms of motion on the CPU and
  2.2 ms more on the GPU a frame.

## Code

- `crates/inkterm-app/src/glass.rs`: the cracks and the motion of the pieces, window-free, with unit
  tests.
- `crates/inkterm-app/src/win/glass.rs`: start, input, frames, the pill.
- `crates/inkterm-render/src/glass.rs`, `shaders/glass.wgsl`: the window drawn into a texture, the
  shadow map, the room, the pieces and the splinters (4x MSAA). `ChromeItem::Over` puts the pill above.
- `just e2e-window`, scenario `break-glass`: a hidden window with real AppKit events.

## Decisions

| ID | Decision | Source |
|---|---|---|
| D410 | A third choice, "Break": the whole window breaks like glass where it was clicked, in 3D; every piece falls and none trembles; Esc repairs it | Owner; the repair is the builder's, in the approved mock-up |
| D411 | The pieces show the live window, not a picture of the moment it broke | Builder default |
| D412 | The room takes its colour from the theme's paper and light | Owner, from the builder's proposal |
| D413 | The room scales with the window, so a break costs and looks the same at every size | Builder default |
| D414 | Clear glass: the pieces are drawn from far to near and blended over the room; the paper is a film that lets light through, the ink stays | Owner (the first version looked like ice); the way is the builder's, from photographs of broken panes |
