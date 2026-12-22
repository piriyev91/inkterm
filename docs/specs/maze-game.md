# Emerald maze game

A 3D first-person maze in its own Games window, ray traced in a shader: polished emerald marble
walls with thin gold veins and a gold shine, a dark reflective floor with a faint emerald grid,
a black night sky with faint stars, and a gold exit light with soft shadows. 15 levels. Agreed
with the owner on 2026-12-21 from five interactive mockups (the last one, "polished marble", is
the reference) and two grilling rounds.

## Opening

- A "Games" pill sits at the right end of every terminal window's title strip: 46 pt from the
  right edge (the command result mark plays in that corner and stays visible), vertically centred in the strip (28 pt), 72 x 20 pt, a dark panel (#1E1815) with
  an amber ring (#E8B45A, 1 pt; 2 pt on hover) and cream text (#E6DAC6). With the tab bar shown
  it sits 12 pt from the right end of the tab bar (30 pt band) and the tabs end 8 pt before it (the
  tab layout keeps that room whenever the pill can show). Not in the hotkey window, in full screen, or in a window
  narrower than 400 pt. A press on it is the pill's, not the title bar's (no window drag).
- A click opens the Games window, or brings it to the front when it is open. There is one Games
  window per app.
- The Games window is an ordinary macOS window with a standard title bar titled "Games", 960 x
  640 pt at first, at least 640 x 420 pt, centred on the screen of the terminal window that asked.
  Closing it (red button, Cmd+W, File > Close) ends the game; the progress is already saved.
- While it is the key window the menu bar treats it like the Settings window: Close and Close
  Window close it, every terminal action is off (no terminal acts behind it).
- It never keeps the application running: a run that ends with its last terminal window (`-e`,
  automation) ends with the Games window open; Quit closes it without asking. It is not in the
  Dock's window list.
- Opening it builds its GPU device, pipelines and fonts on the main thread once (about 0.1-0.3
  s); later openings build them again (the window is dropped on close).

## Screens

- **Levels** (on opening): the current level's maze turns slowly behind (0.15 rad/s) under a 70%
  black veil; the title "Emerald maze" (gold, 22 pt) and a 5 x 3 grid of level tiles (96 x 64 pt,
  12 pt apart, centred): open tiles show the number (gold) and the best time ("--:--" when not
  finished) in cream on a dark panel with an emerald ring; locked tiles are dimmed with no ring.
  Hover thickens the ring. A click on an open tile starts it; Enter starts the highest open
  level; Esc closes the window.
- **Play**: the scene fills the window. Top left: "level N   mm:ss" (13 pt, cream at 85%). Top
  right: the mini map (levels 1-10 only), 120 x 120 pt, 12 pt from the edges: walls emerald
  (#0D4A33), passages black at 85%, the exit gold, the player a cream dot. Seen from above with
  +x to the right and +z up (the start bottom left), the same way round as the view: facing up
  on the map, the view's right is the map's right (D343). Bottom centre: "W A S
  D or arrows to move, drag to look, M map, Esc levels" (11 pt, 55%) for the first 6 s of a
  level. M hides or shows the map. Esc goes back to Levels (the attempt is dropped).
- **Done** (exit reached): the scene stays under a 60% black veil; "Level N done" (gold, 22 pt),
  "mm:ss" and "new best" when it is; buttons "Next level" (not on level 15) and "Levels". Enter =
  Next level (Levels on 15), Esc = Levels.
- **Paused**: when the window loses focus or is hidden during Play, the timer stops, held keys
  and a drag are dropped, and frames stop; "Paused" shows on return until a key or click, which
  only resumes (it does nothing else).

## Game rules

- Level n: maze of `s = 9 + 2(n-1)` cells per side (9 .. 37), a fixed seed per level, perfect
  maze carved depth-first from (1, 1); the exit is the cell (s-2, s-2).
- Exit light strength: 1.0 on levels 1-5, 0.6 on 6-10, 0.4 on 11-15. Map on levels 1-10 only.
- Walking 1.68 cells/s, turning 2.2 rad/s (A/D, left/right arrows), W/S and up/down walk.
  A drag turns 0.006 rad and pitches 0.004 rad per point; pitch within +-0.6 rad. The player is a
  circle of radius 0.22 against the walls, moving along x and z separately (sliding). Steps
  longer than 0.05 s are cut.
- Reaching within 0.45 cells of the exit's centre finishes the level; the time is the time spent
  playing (pauses excluded), in ms.
- Progress: `~/Library/Application Support/Inkterm/games.json`
  (`{"version":1,"unlocked":N,"best_ms":[15 x ms|null]}`), written atomically on every finish
  (temp + fsync + rename, 0600). A missing, unreadable or other-version file starts fresh;
  numbers out of range (any integer) are pulled in. A finish opens the next level and keeps the
  better time. Automation runs (`--shot-after`, `--exit-after`, the demo hook) never write it.

## Rendering

- `shaders/maze.wgsl`: per pixel a DDA walk through the maze texture (R8, one texel per cell)
  finds the wall; the floor is the plane y = 0; walls are 1 high; sky above. Walls: marble from
  low-frequency value noise with gold veins, Blinn-Phong gold highlight (power 40, 90 on veins),
  Fresnel reflection (0.05 .. 0.5). Floor: as the mockup, reflective (0.2 .. 0.8 Fresnel) with
  a faint emerald grid. Lights: the exit (area light, 4 shadow rays, radius 0.12) and a soft
  lantern at the eye. Corner darkening (AO) from the neighbouring cells. One reflection bounce.
  Exponential black fog (0.08 per cell). Filmic curve `1 - exp(-1.4 c)`, gamma 0.85, vignette.
  No hardware ray tracing: runs on any Metal GPU (M1 included).
- The scene is drawn into a target at a quality scale of the window's pixels (1.0, 0.75 or 0.5)
  and scaled up with a linear filter onto the window; the veils are a darkening factor in that
  pass; the overlay (text, panels, buttons) is drawn on the CPU at full resolution, repainted
  only when its content changes (screen, hover, the timer's second, size, scale) and before the
  frame that shows it; the mini map is drawn in the blit pass from the maze texture.
- Frames aim at 60 a second, also on 120 Hz screens (display link ticks that come sooner than
  about 14.7 ms after the last frame are skipped).
- Quality from the interval between frames while they run: 20 frames in a row later than 25 ms
  (1.5 x 16.7) drop one step; 180 on-time frames in a row try one step up; a drop within 60
  frames of a climb doubles the run the next climb needs (at most 1800). Effects never change.
- Frames come from the window's display link (as the terminal windows) while the window is
  visible and focused on Levels (the backdrop turns) or in Play (not paused); none otherwise.
  Done, Paused and a hidden or unfocused window draw only when something changes.
- A resize or backing scale change reconfigures the surface and repaints the overlay at the new
  pixel size. A lost or outdated surface is reconfigured and drawn again; a device error is
  logged. A font that cannot load logs and the window does not open.
- `--shot-after` also draws one Games frame offscreen on demand (hidden windows too).

## Code

- `crates/inkterm-app/src/maze.rs`: levels, maze generation, movement, timer, exit, progress
  file; window-free with unit tests.
- `crates/inkterm-app/src/games_win.rs`: the Games window (winit window, its own `Gpu`, surface,
  display link), screens, input, overlay layout, saving; `App` routes its events, frame ticks
  and close.
- `crates/inkterm-render/src/maze.rs`: `MazeGpu` (scene and blit pipelines, maze texture,
  overlay texture), `Quality`, `MazeFrame`.
- `crates/inkterm-render/src/maze_overlay.rs`: the CPU painter (premultiplied RGBA: rounded
  rectangles and text through `TextSystem`).
- `crates/inkterm-app/src/win/games_button.rs`: the title strip pill (draw, hover, press, before
  the tab bar and title strip presses); `layout/model.rs` `tab_cells` keeps its room;
  `menu.rs` `KeyWindow::Games` and `responder::key_window`; `App` routes the window's events,
  display link ticks, the open request (`UserEvent::OpenGames`), close, quit and the shot.
- Demo hook (`e2e-hooks` builds only): `INKTERM_MAZE_E2E=<level>[:<yaw>]` opens the Games window
  at start in that level (0 = Levels); with `--shot-after MS PATH` the Games window is also
  written to `PATH` with `-games` before the extension.

## Decisions

| ID | Decision | Reason | Source |
|---|---|---|---|
| D340 | The maze game as above: a Games pill at the right of the title strip / tab bar opens one separate Games window; 15 levels from 9 to 37 cells, fixed seeds, dimmer exit light from 6 and 11, no map from 11; progress saved in `games.json`; Levels picker first; drag to look; the lamp game stays apart. | Owner asked for a 15-level realistic ray traced maze in a Games window. | Owner (2026-12-21) on mockups v1-v5 and the grilling |
| D341 | Software ray tracing in a fragment shader (DDA in the maze texture), "realistic, 60 fps" level (soft shadows, AO, one reflection), not path tracing; resolution gives way first (1.0, 0.75, 0.5), judged from frame intervals with a backed-off climb. | M1 has no ray tracing hardware; the grid makes the DDA cheap; owner chose 60 fps over path tracing and resolution over effects; GPU timestamps on Apple GPUs can come back out of order (gpu.rs) and reading them blocks. | Owner (2026-12-21) grilling; thresholds proposed by the builder |
| D342 | The Games window uses a standard title bar, its own `Gpu` and display link, no IME; HUD and menus are a CPU-drawn overlay composited in the blit pass, repainted only on change; veils and the mini map are drawn in the shader; menu treats it like Settings (close only); it never keeps the app running; automation never writes progress. | A transparent band would need the terminal's own window dragging; one device per window is the app's pattern; text needs the font rasteriser and changes rarely, the map moves every frame; Cmd+W must work and no terminal may act behind it. | Builder, from the code map and the spec review |
| D343 | The mini map shows +z up, not down. | Drawn with +z down it was a mirror image of the view: a turn that the map showed to the right was a turn to the left in the maze (owner, 2026-12-21, on v0.1.15). | Owner report; GPU test `the_mini_map_and_the_overlay_are_composited` pins the map, `the_view_turns_the_same_way_as_the_map` the view |
