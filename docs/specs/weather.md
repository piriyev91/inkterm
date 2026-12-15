# Weather

Rain or snow on the sheet, chosen with a round button on the right edge of the window.
Replaces the faint snow effect (`effects.snow`).

## Setting

- `effects.weather` = `clear` | `rain` | `snow`, default `clear`. Settings > Appearance > Motion
  shows it as three segments.
- The old `snow = true` still reads as `weather = "snow"` when the same `[effects]` table has no
  `weather` key.
- The weather is off (drawn as clear, the sky emptied) while macOS Reduce Motion or plain mode is on.

## Button and action

- A 26 pt circle, 12 pt in from the right edge of the content area (below the title strip),
  centred vertically. A translucent dark disc with a light ring, so it reads on any sheet; the
  icon shows the current weather (sun, drop, flake). Hover raises its opacity.
- A click runs `cycle_weather` (also View > Change Weather; no default chord): clear -> rain ->
  snow -> clear. The new value goes to every window at once, the focused one shows a short notice,
  and `effects.weather` is written to the config file on a worker thread.

### Clear button (D326)

- A second button directly below the weather button: the same 26 pt circle, the same 12 pt from
  the right edge, 8 pt below it; the same disc and ring, the same hover (higher opacity) and
  press handling. Its icon is a plow blade seen from the side (an arm and an arc of dots) with
  two dots of snow before it, in the white of the flake icon.
- Shown and clickable only while the weather in effect is snow: not with clear or rain, and not
  while Reduce Motion or plain mode turns the weather off. An area too low for it (the button
  would end below the bottom edge) has none.
- A press sends the snow plow in that window and the focused pane shows the notice
  `clear the snow`; a press while a plow is driving does nothing. It works without snow on the
  ground too. There is no menu item, command or chord for it.

## Where it falls

- Particles are chrome rects in "shade" mode (`misc.y = 2` in `shaders/chrome.wgsl`): alpha is
  multiplied by `1 - smoothstep(0.08, 0.35, lamp share)`, so nothing shows inside the lamp's light.
- In daylight (no lamp) and with the lamp off the share is 0: the weather shows everywhere.

## Rain

- 110 drops per second per 892 pt of width, 527..697 pt/s, streaks 5..9 pt long and 0.8 pt wide,
  slanted by a wind of 0.13.
- At the bottom a drop splashes: 2..4 droplets (vx +-35, vy -100..-50 pt/s, gravity 900 pt/s^2,
  life 0.28..0.45 s) and a thin ripple for 0.3 s. Rain leaves no pile.

## Snow

- 40 flakes per second per 892 pt, 45..80 pt/s, radius 1.1..2.5 pt, sway 6..16 pt.
- The bottom keeps a layer in 2 pt columns: packed snow (at most 43 pt, D335) under fresh snow,
  the surface never above 45.5 pt; neighbouring columns settle when they differ by more than
  1.6 pt. Each column has its own limits: these caps less the layer's relief (D336).
- The ground is the bottom edge of the weather area. Everything below is physics on that
  layer: nothing appears from nowhere and nothing passes through a body.

### Accumulation: flakes stay, then compact (D328, replaces D325)

- A flake that lands stays visible where it landed, as a **grain** drawn like a flake (disc and
  rim), sunk 0.6 of its radius into the surface. It adds its **full** volume, `PI * r^2`
  (3.8..19.6 pt^2), to the fresh snow of the columns around it with the weights `exp(-k^2/4)`
  for `k` = -3..3, normalised over the columns that exist (the added heights times the 2 pt
  column width add up to the volume, also at the edges of the area).
- Per column the fresh snow decays into packed snow with the time constant `TAU` = 4 s, and
  only 10 % (`KEEP`) of what decays stays as packed height. The surface is packed + fresh. A
  grain sinks with the surface, shrinks as `r * exp(-age / 2 TAU)` and is removed after
  `3 TAU` = 12 s; at most 600 grains lie at once (the oldest merge early).
- With the rate and radii above: about 0.48 pt/s of fresh snow in, a fresh top of about 1.9 pt
  in equilibrium (uneven: a 2.5 pt flake makes a bump of about 2.8 pt), packed growth about
  0.048 pt/s, so half way after about 7.5 minutes and full after about 15 (D335).
- The packed snow stops at 43 pt. The surface stands at about 45 pt then and never above
  45.5 pt: fresh snow that would stand higher compacts at once (and a full packed layer takes
  no more). At the cap flakes still land, lie as grains and settle away (D335; was 16 / 18.5 pt).
- A full layer is never a flat line (D336): every layer gets a relief, 0..4 pt per column, the
  sum of three waves 20..60 pt long with lengths and phases from the window's seed and the
  number of the layer. A column's surface limit is 45.5 pt less its relief and its packed limit
  43 pt less the same, so a full layer stands 41.5..45.5 pt and follows the relief. The relief is
  fixed while the layer lives (time and snowfall do not change it); a fresh layer (a resized
  window) gets a fresh one. It is never steeper than 0.63 pt per pt, so the settling leaves it
  as it is. Grains, prints and the plow work on it as on any layer.
- Nothing melts while it snows. When the weather is not snow (rain, clear, or the sky is
  emptied) the layer melts away at `1.2 + 1.4 t` pt/s, the fresh snow first, in the slush
  colours (body `#ECF4FF` 0.9, the rim in the rain colour at 0.7), and disappears with its
  grains and prints (a full 45 pt layer in about 7 s); then the window goes idle. Snow that returns during this thaw stops it.
- A resized window starts a fresh layer.

### Father Frost on the snow: footing and prints (D329, replaces D324)

- His ground is the bottom edge of the area; on snow it is the snow surface under him (the mean
  over his span, the layer without his own prints, only the part of the span inside the area)
  less what he sinks: `min(3.5 pt, 50 % of the depth)` under his boots, `min(5 pt, 50 %)` under
  his lying body, blended as he gets up (`docs/specs/wanderer.md` D330). On a full layer he
  stands 42 pt above the bottom edge; the unlit corner his appearance needs rises with him
  (D335).
- The snow gives way under him at once: every frame, wherever his silhouette (his body without
  the snow he throws up himself, columns of 2 pt) reaches below the surface, the surface is
  pressed down to it, but never below his ground line. So a print is there at touch-down, he
  always rests on the bottom of his own print (no gap, no snow above his underside), boot
  prints are flat at sole level, and a boot that swings through deeper snow drags a shallow
  mark between the prints. Where he gets up in the dent he lay in, the pressed snow under his
  soles is where his soles are.
- Grains under him are pressed away. A print is filled only by the flakes that land in it (what
  a flake adds to a column goes into the print there first). No print is deeper than the snow
  where it is; prints vanish with the layer and under the plow. No print without snow.
- **Puff.** A landing on his back throws up the snow his body presses during the landing (1 s
  from the first touch: the impact, the bounce, the flop): flakes of the weather, 2.4 per pt of
  depth at the first touch and at most 40 (reached at about 16.7 pt), radius 0.7 pt in the
  thinnest snow to 1.0 pt in a full (43 pt) layer, never more volume than was pressed. Half of them burst out at the two ends of the
  pressed place, the rest along it; they rise (70..190 pt/s, harder in deeper snow) under
  420 pt/s^2 and fall on as ordinary flakes once they fall at 50 pt/s, so they land again as
  snow. Without snow there is none. The figure's own 26-flake landing puff and the flakes he
  dusts off are untouched.
- When the layer thaws he goes down with it to the bottom edge.

### Snow plow: a blower and a body (D331, replaces D327; sizes D335)

- Sent by the clear button, one at a time; look and colours as before: a flat vehicle on
  the weather's chrome layer (shade rectangles, hidden where the lamp lights the sheet), clipped
  to the weather area, 116 pt long and 84 pt high with the beacon (D335: every part twice the
  size of the first 58 x 42 pt plow, so its 48 pt blade is taller than a full layer), wheels on
  the bottom edge, blade at the front (the right end), an amber beacon blinking twice a second.
  A **chute** behind the cabin (a pipe in the cabin colour, a hood in the body colour with a
  dark mouth 72 pt up) and two hub-coloured marks on each tyre.
- **Motion.** It sets off from rest beyond the left edge (the front face of the blade on the
  edge), gains 400 pt/s^2 up to its cruise speed (the width of the area in 7 s, limited to
  100..300 pt/s) and is gone when its rear end has passed the right edge. Its wheels (13 pt
  radius) turn by the distance driven; the marks show it.
- **Snow.** Every column the front face of the blade passes is cleared to the bare edge, prints
  included; the removed volume is real. It is carried as a heap before the blade: a triangle
  1.5 times as long as it is high, standing on the snow ahead and never higher than the blade
  (48 pt; at most 72 pt long and 1728 pt^2 on bare ground, little more than 2.5 pt high on a
  full layer, where nearly all of it leaves through the chute). What the heap cannot hold goes through the blower and out of the chute: an arc of
  particles (each at least 12 pt^2 worth, at most 4 new ones per step and 240 alive, bigger when
  more must go) that fly up and back (235..300 pt/s up under 250 pt/s^2), fade within 0.9 s and
  never land. The books close at every step: removed + caught = heap + in the blower + thrown +
  the cap on the vehicle; the heap and the cap leave with the plow. No snow settles through the
  blade. Flakes keep falling and start a new layer behind it.
- **Father Frost blocks it.** The plow, its heap and a 12 pt gap never overlap his span (his
  landing place while he is in the air, his body afterwards): it brakes at 400 pt/s^2 and stops
  with the toe of its heap 12 pt before him (the heap shrinks to the room that is left), waits
  with the beacon blinking, follows him as he walks out and drives on, gaining speed again, when
  he has gone. A plow whose rear end has passed him is free. It is not blocked by a figure whose
  ground is as high above the bottom edge as the plow is tall, 84 pt or more (an upper pane;
  D335: on a full layer he stands 42 pt up and still blocks it).
- **His appearance waits for it.** While the plow, its full heap, the gap and its braking
  distance reach into his landing place and its rear end has not passed it, an appearance that
  is due is put off (`Conditions.plow_until`, the scheduler's 60 s deferral limit; past it the
  cycle is skipped with `Skip::Plow`).
- It finishes its drive when the weather leaves snow meanwhile (the layer thaws around it). A
  resize that starts a fresh layer ends the drive, and so do Reduce Motion and plain mode.

### Collisions (D332)

- **Flakes and Father Frost.** A flake does not pass through him. His silhouette is the top and
  bottom outline per pixel column of the frame's own bitmap (alpha >= 128, his body without his
  own particles and shadow). A flake that falls onto it comes to rest there and rides the part
  it lies on while that part drops less than 3 pt in one step; when he moves away from under it
  it falls on. A flake he moves into is pushed out the shortest way: beside him (within 12 pt),
  below him, or onto him. At most 80 flakes rest on him; beyond that the oldest slides off.
  When he has gone, what lay on him falls on.
- **Flakes and the plow.** Flakes land on its upward faces (roof, body, blade top) as a cap of
  at most 3 pt less a fixed relief of up to 1 pt per column (two waves 26 and 41 pt long, so a
  full load is not a straight line either, D336) that is drawn on it and leaves with it; what the cap cannot hold, and what falls
  into the chute, goes through the blower. A flake the plow runs into is taken up the same way.
  A flake that lands on the heap joins the carried snow.
- **Rain.** Unchanged from before this rework: a drop splashes on the snow or the bottom edge;
  rain collisions with him and the plow were taken out again (owner, 2026-12-15).

### Demo hook

- `INKTERM_SNOW_E2E=<pt>` (builds with the cargo feature `e2e-hooks` only, like
  `INKTERM_WANDERER_E2E`; `hook_guard` checks the string is absent from default builds): the
  snow weather is in effect from the start as a press on the weather button would put it: the
  application's weather (so the first press goes on to clear, then rain) and every window; a
  window starts with a packed layer of that depth (at most 43 pt) while it snows. Only the
  options in memory are changed; no config file is read or written for it (D334). A window
  that goes away prints `snow e2e: frames=<n> ms=<n>` for `tests/it/snow_e2e.rs`.

## Colours

| Scheme | Rain | Snow | Rim |
|---|---|---|---|
| Night (dark sheets) | `#A8D0FF` 0.85 | white 0.95 | black 0.35 |
| Paper and daylight | `#2460C4` 0.85 | white 0.95 | `#323C50` 0.8 |

These are the rain's base colours: drawn, the drops, spray and ripples keep 3:1 against the
lit paper behind them, moving lighter or darker with their hue kept (D338).

The flake rim is 1 pt wider than the flake on each side, so white snow reads on light paper.
The layer uses the snow and rim colours, or the slush colours above while it thaws.

Grains, the puff, the flakes resting on Father Frost and the cap on the plow use the snow and
rim colours; the particles out of the chute are snow coloured and fade.

The plow has the same colours on both schemes (body `#F28A1E`, cabin `#B45610`, window
`#DCEEFF`, hubs `#9AA0A8`, beacon `#FFC83A` lit and `#8A560C` off) except the blade (`#C2C8D0`
at night, `#7E8690` on paper) and the tyres and dark fittings (`#1A1A1E` at night, `#2C2C30` on
paper).

## Limits

- At most 700 drops, 700 flakes, 500 spray droplets, 600 grains, 40 puff flakes, 80 flakes
  resting on Father Frost and 240 particles out of the chute; a step is at most 0.05 s.
- 60 fps while the weather runs or anything still falls, flies, drives, lies or melts; idle
  otherwise. The weather's deadline is the first tick of a 1/60 s grid (from the sky's epoch)
  after its last step, so the event loop, which draws a deadline once it has passed, draws the
  weather by itself (D333; before, the next tick was computed from the time of asking, was
  always ahead of the clock and was never drawn, so the weather moved only with other
  animations' frames: rain that was switched on with nothing else animating never fell).
- A window whose last acquire found no drawable, and that macOS has not reported occluded,
  still asks for the weather's frames, no sooner than 250 ms after that attempt; the first one
  that gets a drawable resumes 60 fps (D337). Before, such a window asked for no frame until an
  occlusion, focus, resize or output event, and an acquire can fail with no occlusion event
  before or after it (a window made in the background or while the screen is locked), so the
  rain stood still. Occluded windows still ask for nothing; with nothing animating there is no
  retry either.

## Tests

| Test | What it asserts |
|---|---|
| `a_landed_flake_adds_its_whole_volume_to_the_fresh_snow` | A deposit adds exactly its volume over +-3 columns (a bell), also at the edges; a real landing of a 2 pt flake adds `PI * 4`; a print is filled first; nothing passes 45.5 pt, a full packed layer takes no more. |
| `a_landed_flake_lies_as_a_grain_and_compacts_to_a_tenth` | The grain is drawn (disc and rim) right after the landing, sinks and shrinks, and is gone after 12 s; of the fresh volume a tenth is left as packed height. |
| `snow_grows_to_the_cap_in_about_fifteen_minutes_whatever_the_window` | 1600 px at 2x and 900 px at 1x: packed growth 0.048 pt/s within 12 %, half way after 390..520 s, full after 780..1050 s, then about 45 pt high. |
| `the_surface_stays_under_45_5_pt_for_half_an_hour_and_the_grains_stay_bounded` | 30 simulated minutes: no column above its limit (45.5 pt less the relief), packed at most 43 pt less the relief, at most 600 grains and 700 flakes; at the cap grains still lie, the surface is within 1.2 pt of the limits on average and spans more than 2 pt (not flat); a 4000 pt window fills the 600 and merges the oldest early. |
| `every_layer_has_a_smooth_relief_of_its_own_and_keeps_it` | The relief is 0..4 pt with more than 2 pt used, steps under 1.3 pt and second differences under 0.8 pt per column; a sown layer stands at its columns' limits; 30 s of snow leave it unchanged; the same seed gives the same relief, another seed and a resized window a fresh one; the plow's cap limits are 2..3 pt, smooth and not flat. |
| `the_layer_melts_away_when_the_snow_stops_and_the_window_goes_idle`, `snow_that_returns_stops_the_thaw`, `a_resized_window_starts_a_fresh_layer_and_the_demo_hook_sows_one` | The thaw, its end state, the stopped thaw; a new width resets everything and ends a plow; `sow` gives a packed layer of the given depth. |
| `without_snow_he_stands_on_the_bottom_edge_in_every_phase` | The real driver on an empty sky, all frames: his ground is the bottom edge; his lowest point is on it at the impact and from the flop on, above it in the bounce, never more than a toe's dip below it while walking; no print and no puff. |
| `on_snow_he_rests_on_the_bottom_of_his_print_in_every_frame` | Depths 2, 6, 12, 16 and 43 pt, all 315 frames: his line is the depth less `min(print, 50 %)`; no snow above his underside; no gap wherever he touches; the print is there at touch-down; walking, his ground never moves back; he leaves his body's dent and flat boot prints with higher snow between them, none below his soles. |
| `a_landing_throws_up_more_snow_the_deeper_it_lies` | 0, 0, 4, 14, 28, 38 puff flakes at 0, 0.3, 2, 6, 12, 16 pt and 40 on a full (43 pt) layer; only during the landing; the ground holds no more snow afterwards than before. |
| `he_goes_down_with_the_snow_that_thaws_under_him` | In a thaw his line only falls, to the bottom edge, with no snow above his underside. |
| `flakes_rest_on_him_and_fall_on_when_he_moves_away`, `he_carries_a_bounded_number_of_flakes`, `a_flake_he_moves_into_is_pushed_out_the_shortest_way` | A flake comes to rest on him, is drawn there, falls on when he gets up and lands; 80 at most, the rest slide off; everything falls on when he has gone; the cases of the push. |
| `the_plow_gains_speed_brakes_never_and_its_wheels_turn_with_the_way` | Cruise 100, 200 and 300 pt/s; 400 pt/s^2 from rest, never a jump; wheel angle = way / 13; the time of a free drive; the tyre marks are drawn where the wheels have turned to. |
| `what_the_blade_removes_is_in_the_heap_or_thrown_out_of_the_chute` | Every step of a drive over a full (42.5 pt) layer with a print: the books close; removed = gone from the ground; bare behind the blade; the heap on the snow ahead never above the blade; the particles carry what was thrown, rise only and never land. |
| `flakes_land_on_the_plow_and_leave_with_it`, `flakes_that_land_on_the_heap_join_the_snow_it_carries` | Roof, body, blade top, chute, a flake it runs into, the cap at its columns' limits (3 pt less the relief) and its overflow, the cap drawn and moving with it, a drop on the roof, nothing of it left on the ground; a flake on the heap. |
| `the_plow_never_drives_into_father_frost` | 31 send times from 9 s before to 13.5 s after he is due, the real driver and scheduler: the plow and its heap never in his span; where it met him it stopped 12 pt before him, followed him out and drove on at more than half its cruise speed a second after he had gone; where it was in his landing place when he was due, his start was put off until it had passed. |
| `the_plow_is_in_his_way_only_while_it_cannot_stop_before_his_landing_place`, `wan_scheduler_plow_in_the_way_defers_the_start` | `plow_blocks` over a whole drive: free, in the way, free; the time it gives; an upper pane is never in its way. The scheduler defers on it and skips with `Skip::Plow` past the limit. |
| `a_second_press_while_the_plow_drives_is_ignored`, `the_plow_finishes_its_drive_when_the_snow_stops_and_new_snow_lies_behind_it` | As before. |
| `the_plow_is_drawn_clipped_with_its_heap_its_chute_and_its_beacon` | The clips; the vehicle's parts at twice the first plow's size (116 x 84 pt, the blade 48 pt, taller than a full layer), the chute's three parts and where the jet starts; the beacon; the heap's columns. |
| `on_a_full_layer_he_still_stops_the_plow_and_only_an_upper_pane_does_not` | On a 45.5 pt layer he stands 42 pt up: `plow_blocks` gives the same wait as on the bare edge, a drive from the left clears the layer, keeps its heap under the blade and stops 12 pt before him with the books closed; a figure 84 pt up (an upper pane) neither defers him nor stops it. |
| `the_corner_he_needs_unlit_rises_with_the_snow_under_his_standing_box` | `Sky::stand_lift`: 0 on bare ground and below an upper pane, the full depth less 3.5 pt on a full layer, the mean over the standing box on uneven snow. |
| `the_demo_hook_snows_like_the_button_and_the_presses_go_on_to_rain` | `snow_e2e_start`: no hook changes nothing; the hook turns the application's weather to snow (first window), the next presses go snow -> clear -> rain, a window after the press starts without the layer; on the sowed sky rain then falls, splashes and is drawn. |
| `the_weather_tick_is_drawn_by_the_event_loop_60_times_a_second` (`win/frame.rs`) | The `App::new_events` rule (draw a deadline once it has passed) over the weather alone: 58..61 frames a second and no busy loop; a late frame makes the next tick due at once. |
| `a_window_without_a_drawable_tries_again_and_resumes_the_weather` (`win/frame.rs`) | No drawable and no occlusion event: 8..9 tries in 2 s, each at least 249 ms after the last, no busy loop; the first drawable resumes 58..62 frames a second; occluded or waiting for the display link: no deadline; nothing animating: no retry. |
| `the_weather_alone_renders_its_60_frames_a_second` (`tests/it/snow_e2e.rs`, `just e2e-snow`, ignored) | The real binary hidden with `INKTERM_SNOW_E2E=4` and nothing else animating: at least 20 frames a second in a debug build (about 38 measured; about 1 before D333). |
| `the_button_cycles_clear_rain_snow`, `the_button_sits_at_the_right_edge_mid_height_and_hits_its_circle`, `the_clear_button_sits_below_the_weather_button_while_it_snows` | The buttons, unchanged. |
| `particles_stay_inside_their_limits_for_a_huge_window`, `a_bad_step_changes_nothing`, `every_particle_is_a_shade_rectangle`, `rain_falls_and_splashes_without_a_snow_layer` | The limits and the shape count of a frame; non-finite and negative steps; shade mode; rain. |
| `default_build_has_no_snow_hook` (`tests/it/hook_guard.rs`) | `INKTERM_SNOW_E2E` is in the binary only with `e2e-hooks`. |
| `snow_captures` (env `INKTERM_SNOW_CAPTURES=<dir>`, `win/weather/shots.rs`) | Offscreen captures with the real driver on the real sky: the grains, the full (45 pt) layer, his footing without snow, the landing with the puff, his prints, flakes on him, the plow mid-drive and stopped before him (night and daylight), contact sheets of the landing and of the plow meeting him, rain after the snow. Nothing written without the variable. |

## Decisions

| ID | Decision | Reason | Decided by |
|---|---|---|---|
| D321 | While it snows the mean height of the layer is a clock-driven triangle wave (peak 21.6 pt, floor 7.2 pt, 15 s each way) with a zero-mean flake relief. | Owner: the layer should breathe and never vanish while it snows. | Owner (2026-12-14); **superseded by D325** (2026-12-14, never released) |
| D322 | Slush colour only in the last 5 s of each melt, blended over 1 s in and out. | Owner: no hard flash. | Owner (2026-12-14); **superseded by D325** (no melt while it snows; slush only in the thaw, at once) |
| D324 | Prints are per-column dents in the drawn layer: boot 3.5 pt, body 5 pt, raised cosine, at most 50 % of the local height, stamped when a boot lifts or he gets up. | Owner: he should leave traces. | Owner (2026-12-14); **superseded by D329** (the depths, the 50 % limit and the filling by flakes stay; the snow now gives way under his silhouette at touch-down) |
| D325 | Real accumulation: every landed flake adds `PI * r^2 * 0.10` over +-3 columns and vanishes; columns stop at 18 pt. | Owner: snow should simply pile up and stay. | Owner (2026-12-14); **superseded by D328** (the bell, the pace and the thaw stay) |
| D326 | Clear button below the weather button (same circle and inset, 8 pt gap, same hover and press handling), only while the weather in effect is snow; plow-blade icon; a press sends the plow and shows the notice `clear the snow`; no menu item, command or chord. | Owner: a way to clear the pile. | Owner (2026-12-14); the notice in place of a hover hint (the weather button has none), the icon and the too-low rule proposed by the builder |
| D327 | Snow plow: 58 x 42 pt flat vehicle of shade rectangles on the weather layer, from beyond the left edge to beyond the right one at a constant speed; the removed volume travels as a heap of up to 36 pt; drawn over Father Frost. | Owner: the approved mockup. | Owner (2026-12-14); **superseded by D331** (look, colours, direction, cruise speed and one at a time stay) |
| D328 | (The 16 pt packed cap and the 18.5 pt surface cap are superseded by D335.) Flakes stay, then compact: a landed flake lies as a grain and adds its full volume to a fresh top layer; fresh decays into packed with `TAU` = 4 s keeping 10 %; packed stops at 16 pt, the surface never passes 18.5 pt; grains shrink and go after 12 s, at most 600. | Owner: flakes passed through and the ground snow appeared from nowhere. | Owner (2026-12-15); the excess above 18.5 pt compacting at once, the grain drawn 0.6 r sunk and shrinking as `exp(-age / 2 TAU)` proposed by the builder |
| D329 | Footing on snow and prints by contact: the snow is pressed down to his silhouette every frame, never below his ground line (surface less `min(3.5 or 5 pt, 50 %)`); prints flat at sole level; the print bottom follows his soles where he gets up in his own dent; a puff of weather flakes out of the snow pressed during the landing (2.4 per pt of depth, at most 40, radius 0.7..1.0 pt), none without snow. | Owner: every motion needs matching physics; he rests on the bottom of his print with no gap; the print is there at touch-down. | Owner (2026-12-15); one smoothed line for both boots, whole 2 pt columns at alpha >= 128, the puff's volume limit (no more than was pressed), its sizes and its 1 s window proposed by the builder |
| D331 | (Sizes and the 42 pt upper-pane threshold superseded by D335.) The plow is a snow blower and a body: inertia 400 pt/s^2, turning wheels, a heap of real volume no higher than the blade on the snow ahead, the rest thrown out of a chute as an arc of particles that fade and never land, books that close; it never overlaps Father Frost's span, stops 12 pt before him, waits, follows him out and drives on; his appearance is put off while it is in his landing place (`Skip::Plow`). | Owner: the plow drove over Father Frost; real volume. | Owner (2026-12-15); deferral on any overlap of plow, heap or gap with his landing span as a new skip reason accepted by the owner; the chute's place and parts, the particle sizes and limits, the heap shrinking to the room before him, and no blocking by a figure 42 pt or more above the bottom edge proposed by the builder |
| D332 | Collisions: flakes rest on Father Frost (outline per pixel column of the frame's alpha, without his own particles), ride him, fall on when he moves away, at most 80; flakes cap the plow (at most 3 pt) and leave with it, join the heap or go through the blower. Rain collisions taken out again (owner, 2026-12-15). | Owner: flakes passed through him. | Owner (2026-12-15); the outline from the frame's alpha accepted by the owner; the ride and push limits (3 pt, 12 pt) and the bound proposed by the builder |
| D333 | The weather's frame deadline is the first tick of its 1/60 s grid after its last step (`weather_tick`), not the next tick after the time of asking, so the event loop draws it by itself at 60 fps; tested through the event-loop rule and the real binary (`snow_e2e`, `just e2e-snow`). | Owner: rain did not fall after switching the weather (the deadline was always ahead of the clock and never drawn; the weather moved only with other animations' frames). | Owner bug report (2026-12-15); the fix and its tests proposed by the builder |
| D334 | The demo hook `INKTERM_SNOW_E2E` sets the weather as the weather button would: the application's weather (first window) and every window, so the first press goes snow -> clear; no config file is read or written; a window that goes away reports its frames. | Owner: the hook and the button disagreed (the first press did not leave snow). | Owner (2026-12-15); the frame report proposed by the builder |
| D335 | The snow layer is up to 45 pt: packed cap 43 pt, surface never above 45.5 pt, growth unchanged (full after about 15 minutes). The plow is scaled 2x in every part with the same look and colours: 116 x 84 pt with the beacon, blade 48 pt (taller than a full layer), wheels 13 pt, chute mouth 72 pt up, heap at most the blade's height (72 pt long, 1728 pt^2), the rest through the chute; it is not blocked by a figure 84 pt (its height) or more above the bottom edge, so he blocks it on a full layer. The unlit corner rises with the snow under his standing box. Supersedes the caps of D328, the sizes and the 42 pt threshold of D331. | Owner: a deeper snow limit; the plow must clear a full layer. | Owner (2026-12-15); the exact 2x scale, the threshold tied to the plow's height, the unlit corner rising with the snow, the puff quota and its 40 kept (radius and strength over 0..43 pt) and the unchanged gap, cap and jets proposed by the builder |
| D336 | A full snow layer is uneven: every layer gets a smooth deterministic relief of 0..4 pt per column (three waves 20..60 pt long from the window's seed and the layer's number), fixed while the layer lives and new with a fresh layer; each column's surface limit is 45.5 pt and its packed limit 43 pt, both less its relief; grains, prints and the plow are unchanged. The plow's 3 pt cap gets a fixed relief of up to 1 pt the same way. Refines the caps of D335 and the 3 pt cap of D332. | Owner: snow cannot pile up perfectly flat at its highest point. | Owner (2026-12-15); the three waves and their weights (1, 0.6, 0.35), the per-layer seed, the slope bound under the settling threshold and the plow cap relief (two waves, up to 1 pt) proposed by the builder |
| D337 | A window without a drawable (its last acquire failed) that macOS has not reported occluded keeps asking for the frames it wants, no sooner than 250 ms after the failed attempt, until one gets a drawable; occluded windows still ask for none. | Owner: the demo started in the background showed rain that did not fall in the front window. | Owner direction via the orchestrator (2026-12-15: retry while not occluded, about 250 ms); the shared gate function and the retry applying to every skin deadline (weather, blink, notices, chips) proposed by the builder |
| D338 | The rain keeps 3:1 against the lit paper behind it: at each pixel its blue moves lighter on dark paper and darker on light paper, hue kept (`chrome::contrast_shift`, mirrored in `shaders/pass_b.wgsl`). The selection uses the same rule at 1.5:1 against the plain paper, both with the `colors.selection` highlighter and with the default reverse video. | Owner: the deep blue rain did not show on the dark paper outside the cone of the default look; the selection must always show too. | Owner (2026-12-15: an inverse-like rule that keeps the rain blue; 3:1; rain still hidden under the lamp; selection keeps its colour and changes its strength) |
