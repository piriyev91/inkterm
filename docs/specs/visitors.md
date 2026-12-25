# Visitors in the dark corner

Status: approved by the owner on 2026-12-24 (mock-up of eight figures; "add these, check the CPU and GPU load and do it
on the GPU if possible"). Builds on `docs/specs/wanderer.md` (FR-WAN-*): what is not named here stays as it is there.
Father Frost's figure and motion do not change.

Second round, 2026-12-24, after the owner tried a demo: the courier drone leaves, the letter hunter comes (FR-VIS-10,
mock-up approved), and the new figures keep nearer to the middle, beside the AI status actor (FR-VIS-9).
Amendment, 2026-12-25: `visitors.interval_s` replaces the random gap (D399); the letter hunter
comes with fewer targets and searches the whole sheet when his corner has too few (D400), fires
twelve shots in a 19.0 s appearance (D401), stays through output changes (D402) and keeps his
whole body in the frame with a compact pellet wherever the letters are (D403).

## 1. Requirements

### FR-VIS-1 Configuration

```toml
[visitors]
interval_s = 45         # seconds between visitors, 5..600 (D399)
father_frost = "auto"   # auto (December to February) | on (all year) | off (never)
astronaut = true
robot = true
ninja = true
duck = true
snail = true
raccoon = true
imp = true
hunter = true
```

- Global, not in profiles, live reload. Independent of `effects.enabled`.
- `interval_s` (5..600, default 45, D399) is the pause after each appearance or skipped cycle
  and the app-wide minimum between two starts; a change moves a waiting start.
- `effects.wanderer` leaves the schema and the default file. The parser still reads it without a warning (as it does
  `effects.snow`):
  - `true` means nothing: every visitor has its default. A file made by "Open config file" lists every key, so an explicit
    `true` must not become "all year".
  - `false` turns off every visitor whose own key is not in the file: a person who switched the corner off does not get
    new figures with an update.

### FR-VIS-2 Settings

General, sub-heading **Visitors** at the end of the page: "Time between visitors" (slider 5..600 s,
step 1, default 45), "Father Frost" (Auto / On / Off), then one toggle per visitor.
The row "Father Frost in the dark corner" leaves Appearance > Motion.

### FR-VIS-3 Who comes

- The pool: every visitor that is on; Father Frost when `on`, or when `auto` and the local month is 12, 1 or 2.
- When a start is due one of the pool is drawn at random, never the one that came last in the application unless it is
  the only one. The one drawn stays while the start is deferred; a skipped cycle draws again.
- An empty pool skips the cycle (`Skip::Nobody`). With every visitor off the scheduler is disarmed: no wake-ups.
- Gap (`visitors.interval_s`), the app-wide interval, the 3 s of quiet and every suppression are
  those of FR-WAN-4 and apply to all.

### FR-VIS-4 Switching off

- Switching off the visitor who is on screen fades it out in 150 ms; switching off another one changes nothing on screen.
- Father Frost on `auto`: a month change during an appearance lets it finish.

### FR-VIS-5 The figures

| Visitor | Length | What happens |
|---|---|---|
| `astronaut` | 14.3 s | Sinks in, bounces twice, plants a flag with a prompt on it, salutes, packs it, leaves on the jetpack |
| `robot` | 14.6 s | "error" falls down; the robot scans it, swallows it, shakes, prints an "ok" slip, rolls off |
| `ninja` | 13.4 s | A bug walks in; the ninja comes down a rope, the third star gets it, a bow, smoke, and a log that says "log" |
| `duck` | 13.7 s | Hops in, puts on glasses, reads the screen, a dead look, a sign "2/10" that becomes "3/10", laughs, hops off |
| `snail` | 13.2 s | Carries a progress bar; at 99% it falls asleep, wakes, the bar drops to 1%, it shows its tongue and shoots off |
| `raccoon` | 14.6 s | Taps the glass with a hammer, it cracks, a shock, then it peels the crack off: a sticker |
| `imp` | 14.2 s | A crate "rm -rf", a wire, a plunger, a spark; instead of a blast a sign "jk :)" springs out |
| `hunter` | 19.0 s | Walks in with a blunderbuss, shoots twelve times at the text, letters drop, he leaves, they fly home (FR-VIS-10) |

- The teasing never touches the terminal's text, output, cursor or files, and resolves in the same appearance. All but
  the hunter draw only inside their own space; he moves the picture of some letters (FR-VIS-10).
- Own drawings. Flat fills and round strokes, no gradients, blur or light on the paper.
- 24 fps; a frame is a pure function of its number and of the sheet's height.
- Drawn above the paper and below the ink. Clipped to the sheet.
- What comes from or leaves through the top does so within 320 to 700 pt of the floor. On a taller sheet it fades in or out
  there instead of popping (0.4 s); the ninja's rope fades towards its upper end.
- Unlit region per figure (FR-WAN-3): `[R - reach, R - 125] x [B - 126, B]`, least pane width `reach + 50` pt, where
  `reach` is how far the figure gets from the right edge, its inset (FR-VIS-9) included (274 pt the duck, 358 pt the
  raccoon). The hunter's `reach` is that of his gun; the letters he shoots at may lie in the light.

### FR-VIS-6 Weather

- Every visitor is a `Body` for the weather: it stands on the snow, flakes rest on it, the plow waits. `lying` is Father
  Frost's only.
- `way` and the span of its ground are the figure's whole stage `[R - reach, R - 68]` for the whole appearance.
- The outline is computed from the shapes, without a bitmap, and leaves out loose things (shadow, dust, letters, sparks,
  confetti, rope).

### FR-VIS-7 Drawing on the GPU

- The eight figures are drawn by the stroke layer (`stroke.rs`, FR-MARK-5) into region 0 of the figure atlas: a fill is a
  stencil fan with a cover, an opaque stroke under a similarity is a run of capsules, any other stroke (translucent, or
  under a squeezed transform) is the outline of its capsules in one non-zero fill, so an overlap never blends twice.
- Region 0 has the size the figure needs while a visitor is alive (`Visitor::region_px`) and Father Frost's 218 x 168 pt
  otherwise. Only the rectangle a frame uses is drawn and composited.
- The multisampled targets are transient attachments: they take no memory on Apple Silicon; on an Intel Mac they are
  ordinary textures, released with the figure.
- The fades change the composite's alpha, never the geometry.
- Father Frost keeps his CPU raster: his pixels must not change.

### FR-VIS-9 Beside the AI status actor

- The new figures are drawn 70 pt nearer to the middle than Father Frost's place: their own right edge is `R - 70`. The
  actor (docs/specs/ai-motion.md) has `[R - 58, R - 10]`, so they never overlap.
- They come and go through a soft edge: fully visible left of `R - 92`, gone at `R - 68`. It is there with and without an
  actor, so one that starts or ends in the middle of an appearance changes nothing of the figure.
- A new figure may come while an actor stands in the focused pane, and stays when one starts there. Father Frost keeps his
  place and his rules: he does not come while an actor is there and ends when one starts. When a start is due beside an
  actor the pool is drawn without him; with nobody but him switched on the start waits, as before.

### FR-VIS-10 The letter hunter

- An own figure: a small round woodsman, ginger beard, wine-red slouch hat with a mint feather, teal checked coat, brass
  blunderbuss.
- Up to twelve shots, three letters each (D401). A target is three letters or digits within five cells of one row. They are drawn at random
  from the zone left of him: 280 to 520 pt from the right edge of the sheet and 50 to 340 pt above its floor. When that zone
  holds fewer than 15 letters, the whole sheet is searched instead, the cursor's own cell alone left out (D400). Different
  rows are preferred.
- Not chosen: the cursor's row, wide cells, cells with a background, reverse video, an underline or a strike, selected
  cells, cells under an image. None while the pane's search or a notice is open, and none with a look whose ink glows in
  the dark (`ink.glow_in_shadow` with a side lamp): a flying letter has no glow of its own.
- He is in the pool when there is at least one such target (three letters), and fires as many shots as there are, twelve at
  most (D400, D401; was five targets, 15 letters, six shots).
- The atlas region covers his body at the right edge and every target for the whole appearance, so his body is never cut
  out while he aims at letters anywhere on the sheet; a shot is a compact brass pellet with a short glow trail, not a line
  from the muzzle to the target (D403).
- A letter that is hit leaves its cell in the picture and is drawn by the falling-glyph layer (FR-FX-4) with its own glyph,
  colour and light: it drops, bounces and lies on the floor. After he has left, the letters fly home one by one; the last
  one is home before the appearance ends.
- The text itself never changes: the terminal's grid, the selection, copy, search and VoiceOver read what they always read.
- Output that changes while he shoots (D402): a letter whose cell still holds its character stays away and its cell is
  blanked again after the row is redrawn; only a letter whose cell changed goes home at once, and the hunter is not called
  off by output. Selection, colours or size change, a key sent, the search opening and every end of the appearance send
  every letter home at once. If he has not fired all his shots he calls it off: he lowers the gun and walks out.
- Snow (FR-VIS-6): he stands on it, his shots go where the letters are, and a letter comes to rest on the snow's surface at
  the place where it lands.
- No sound. The letters move with the figure's 24 fps, not with the display.

### FR-VIS-8 Cost

| Item | Budget |
|---|---|
| Idle | 0 frames |
| One frame on the CPU (pose, flattening) | <= 0.3 ms at 2x, release (`visitor_cost`) |
| One appearance | <= 1.5% of one core over 60 s (`bench-wanderer` with the visitor's name) |
| Stroke passes on the GPU | reported per figure (timestamp queries) |

Measured values: section 4.

## 2. Tests

- Config: defaults, every value, `effects.wanderer` true / false / with own keys beside it, no warning for it, Settings rows.
- Pool: every month with `auto`, `on`, `off`; no repeat; one left; none left; switched off while on screen and another one.
- Figures: every shape's colour, alpha, width, bounds and length against `tests/data/visitors.json`, recorded from the
  approved mock-up; every frame fits the region and the stroke layer's caps at 1x and 2x; the last frame is empty.
- A translucent stroke that crosses itself is one non-zero fill whose pieces turn the same way, so it has one alpha.
- GPU: goldens per figure; a visitor comes and goes beside a living mark and a living actor without a changed pixel of
  theirs (`stroke_visitor_comes_and_goes_beside_a_mark_and_an_actor`).
- Father Frost's goldens and `golden_images` do not change.
- Soft edge: nothing of a new figure is drawn right of `R - 68`; a box without a soft edge gives the same pixels as before.
- Hunter: his frames fit the region for targets in every corner of the zone; the region for targets across the sheet holds
  every frame (D403); the choice of letters (each exclusion, too few, same seed same letters); a letter at home drawn by the falling-glyph layer is the letter of the page; calling it off at any
  time. In the real window (`the_hunters_letters_come_home`): letters are away; an output that leaves the page as it was
  does not call him off (D402); after the end the page is the page without him, pixel for pixel. The other reasons to go
  home (a key, the selection, the search, a rebuilt atlas) take the same function and have no test of their own.

## 3. Decisions

| ID | Decision | Source |
|---|---|---|
| D383 | Father Frost has three values, `auto` by default; `on` ignores the season (changes D319) | Owner |
| D384 | The setting moves to General > Visitors (changes D191) | Owner |
| D385 | Eight new visitors share his place, rules and scheduler | Owner |
| D386 | All year, one at random among those on, no immediate repeat | Owner; no repeat: builder |
| D387 | The new visitors are on by default | Builder, told to the owner |
| D388 | New section `[visitors]`; an old `effects.wanderer = false` turns all off, `true` means the defaults | Builder, told to the owner |
| D389 | The new figures are drawn on the GPU; Father Frost stays on the CPU raster | Owner; Father Frost: his pixels must not change |
| D390 | Region 0 grows to the figure's own size while it is alive, with transient multisampled targets | Builder |
| D391 | The courier drone is taken out again: seven visitors | Owner, after trying the demo |
| D392 | A letter hunter comes in its place: an own figure, 18 letters drop and go home | Owner; own figure: builder, told to the owner |
| D393 | The new figures keep 70 pt nearer to the middle, Father Frost does not | Owner (never over the AI actor) |
| D394 | They come and go through a soft edge, may come beside an actor and stay when one starts | Builder, seen in the mock-up |
| D395 | Only the picture of the letters moves; any change of the text sends them home and the hunter walks out (amended by D402: only changed cells go home, output does not call him off) | Builder, told to the owner |
| D396 | The hunter stays away with fewer than 15 letters in his zone | Builder (the owner asked for 15 to 20) |
| D397 | All new visitors are on by default, he too; on snow the letters rest on the snow | Owner |
| D398 | The hunter stays away while the search or a notice is open and with a side lamp whose ink glows in the dark | Builder, told to the owner |
| D399 | `visitors.interval_s` replaces the random gap; General > Visitors slider | Owner |
| D400 | The hunter comes with one target (three letters) and searches the whole sheet when his corner has too few | Owner report; fallback builder |
| D401 | Twelve shots in a 19.0 s appearance; letters start home at 15.7 s | Owner; timings builder |
| D402 | Output changes keep unchanged letters away and do not call him off | Owner report; mechanism builder |
| D403 | The atlas region holds his body and every target; a pellet is a compact brass pellet with a short glow trail | Owner report; region and pellet builder |

## 4. Measurements

2026-12-24, one Apple Silicon Mac, release, 2x (before D401: the hunter's 15.4 s). The whole application, hidden window: user and system CPU time of a run
with the visitor less the median of the runs without one, mean of two runs. "Pose" is the pose, flattening and hand-over of
one frame alone (mean); GPU is the stroke passes of one frame (mean, timestamp queries). The CPU of the first
eight rows is from before the soft edge of FR-VIS-9, on a page with one line; the last two rows are `just bench-wanderer NAME`,
median of five rounds on a page full of text, the hunter with his letters.

| Visitor | CPU of an appearance | Over it | Over 60 s | Pose, ms | GPU, ms |
|---|---|---|---|---|---|
| `father_frost` (CPU raster) | 1.033 s | 7.88% | 1.72% | 0.305 (`wan_cost`) | none |
| `astronaut` | 0.773 s | 5.40% | 1.29% | 0.014 | 0.047 |
| `robot` | 0.794 s | 5.44% | 1.32% | 0.013 | 0.037 |
| `ninja` | 0.693 s | 5.17% | 1.16% | 0.012 | 0.037 |
| `duck` | 0.765 s | 5.59% | 1.28% | 0.007 | 0.037 |
| `snail` | 0.744 s | 5.63% | 1.24% | 0.015 | 0.044 |
| `raccoon` | 0.816 s | 5.59% | 1.36% | 0.018 | 0.043 |
| `imp` | 0.796 s | 5.60% | 1.33% | 0.015 | 0.043 |
| `hunter` | 0.731 s | 4.75% | 1.22% | 0.013 | 0.044 |
| `raccoon` | 0.739 s | 5.06% | 1.23% | | |

Single rounds went from 0.68% to 1.39% (hunter) and from 1.16% to 1.77% (raccoon) on a machine in use; the medians pass.
What is left of a visitor's CPU is the window's own frame, 24 times a second. Father Frost is over the 1.5% of D195, as he
was before this change (1.66% on `main`, five rounds of `bench-wanderer`, a page with one line).

## 5. Out of scope

A frequency setting, sounds, clicks on a visitor, own seasons for the new figures.
