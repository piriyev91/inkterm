# Wanderer in the dark corner (Father Frost) - specification

Status: **the white line-art man of 2026-11-19 (D183..D195) is replaced by Father Frost (D316..D319,
2026-12-14).** The scheduler, suppression, lifecycle and layering rules of the first version stay;
the figure, its timeline, colours, box and season are new. Separate annex, merged into `SPEC.md`
later (merge map at the end).

Owner decisions (relayed by the coordinator on 2026-12-14):

| Topic | Owner's choice | Meaning |
|---|---|---|
| Design | the prototype `santa-prototype.html` (SVG + JS, sha256 `256bde5b...c1742`) | Father Frost falls in from above the sheet, lands on his back with a bounce and a snow puff, lies a moment (blinks, looks around), sits up, gets up, dusts himself off (snow flakes from the hand), straightens his askew hat and walks out to the right. The prototype's camera shake and the snow puff before the fall are not ported. |
| Look | full colour, no glow | Red coat and hat, white fur, beard and pompom, skin face, black boots and belt, gold buckle. |
| Season | December, January, February (local date) | Outside these months he never appears; there is no other figure. |
| Frequency and rules | as the first version | Gap 45..60 s, dark theme only, off in plain mode / Reduce Motion / daylight / hotkey window / invisible window, focused pane only, unlit right area, not within 3 s of typing or streaming, never cut by typing, 150 ms fade on pane switch or resize, `effects.wanderer`. |
| Size | about 120 pt | Sole to hat top of the standing figure. |
| Place | lands near `R - 160` | On the floor line 24 pt above the sheet bottom; falls from above the sheet top (clipped by the pane); walks out past the right edge. Fall time fixed about 1.2 s whatever the pane height. |

## 1. Source of truth: the prototype

- The motion is ported **faithfully** from the prototype's script: `fallPose` (the pose while
  falling), the ground keyframe list of `build` and its Hermite `sample` (incl. the `|| dt` guard,
  the floor clamp `y >= -8.6`, the eye clamp and the squash wobble), the two-bone leg IK `ik` /
  `legs`, the planted-foot walk `foot` / `walkPose`, the dusting `hand`, the hat-tail spring and
  the snow particles. Drawing follows its SVG figure (boots, legs, coat with fur trim, belt and
  buckle, hem fur arcs, arms with mittens, head with hair, face, beard, moustache, nose, eye, hat
  with brim, tail and pompom, the floor shadow).
- Not ported: the camera shake and the snow puff before the fall (owner).
- Units: one prototype unit = one point (`SCALE = 1.0`). Prototype floor `y = 0` is the floor line
  `B - 24`; prototype landing x `XL = 200` is `R - 160`.
- `scripts/santa-vectors.mjs` cuts the pure motion functions out of the prototype (sha256 checked),
  runs them in `node:vm` (no require, process, DOM; `Math.random` throws) and records the poses
  to `crates/inkterm-render/tests/data/santa_poses.json`; `wan_pose_port` compares the port to them
  within 1e-6.

## 2. Functional requirements

### FR-WAN-1 Timeline of one appearance (D316)

Times in seconds from the appearance start `T = 0`; positions in points relative to the pane's
sheet edges: right `R`, bottom `B`, top `Top`.

| Phase | T | Behaviour |
|---|---|---|
| Fall | 0 .. 1.2 (`FALL`) | `fallPose`: tumbling, arms up, hat tail streaming up. The hip starts at `Top - 70` (but at least 60 pt above the landing) and lands at x = `R - 160`, y = floor - 9 at exactly `FALL`: gravity is chosen per appearance (`g = 2 (y_land - y0) / FALL^2`), so the fall time does not depend on the pane height. The part above the sheet is clipped. |
| Ground | 1.2 .. 9.4 (`GROUND` = 8.2 s of prototype keys) | Landing on his back with bounce and squash and a 26-flake snow puff (0..0.56); lying, blinks, looks around (to 2.8); sits up (3.3, legs by IK on planted feet from here); gets up (3.85 .. 5.1); dusts his coat with quick hand strokes, flakes falling from the hand (5.45 .. 7.05); hat askew at -28 degrees until he straightens it (7.35 .. 7.55, settled by 7.75). |
| Walk out | 9.4 .. 13.1 | Planted-foot walk to the right, easing into 50 pt/s; hat tail hangs back. The last frame has the whole figure past `R`. |
| End | 13.1 (`DURATION`) | Over; nothing is drawn. |

- The figure is clipped to the pane's sheet (scissor), so he enters through its top edge and
  leaves through its right edge, never through the window frame or a split divider.
- Standing height (sole to hat top): about 118 pt; the test asserts 112..128 pt.
- **On the weather's snow (D320).** While the weather's snow layer (`win/weather.rs`, drawn on
  the chrome layer, which is above the figure) lies under him, his floor is the snow surface: the
  mean pile height over his ground span (`Figure::ground_span`: while falling the place he will
  lie at, afterwards his body's x bounds) gives `wanderer::snow_floor`, the downward shift that
  puts his soles 2 pt below the surface (rim top), so the snow covers the bottom of the boots.
  No snow, or a surface below his own sheet (an upper pane), keeps the floor line; a layer under
  1.5 pt blends from it. The shift is applied to the box origin only (same bitmap, no
  resimulation) and eased with a 0.2 s time constant as the snow grows or melts; the first frame
  of an appearance takes it at once, so the fall lands on the snow.
- The floor shadow (an ellipse under him, fading with height) is drawn only where it falls inside
  the box; during the fall it is clipped away and appears in the last frames before the landing.

### FR-WAN-2 Frame rate and determinism (D317)

- Frames at **24 fps**: `T = n / 24`, `n = 0 .. FRAMES` with `FRAMES = 315` = `ceil(13.1 * 24)`.
  The wall clock only selects the latest due `n`; frames may be skipped under load, never
  interpolated.
- The hat tail spring and the snow particles are simulated at a fixed step of 1/120 s (5 steps per
  frame) from `T = 0` with a splitmix64 generator and a fixed seed, so every frame is fully
  determined by `n` and the anchor. `Santa` caches the simulated state: frame `n + k` continues
  from frame `n`; an earlier frame restarts from 0. The dust probability per step is 0.3 (the
  prototype's 0.6 per 60 Hz frame).
- The anchor (`R`, `B`, `Top`) is read every frame; if it changes (the sheet moved) the
  appearance is rebuilt for the new anchor and continues at the same `n`.

### FR-WAN-3 Where he appears (D318)

- Only in the **focused pane** of the key window's active tab, inside that pane's sheet.
- Only if the pane's **unlit right area** is wide enough: the region
  `x in [R - 250, R - 125]`, `y in [B - 150, B - 24]` (where he lies, stands and dusts himself
  off) must have `L = LampField::light(state, p) * vignette(p) <= 0.25` at every sample of a
  6 x 6 grid (device px, before the bottom-model floor), at the lamp pose of that moment. With the
  lamp off the check fails. A pane narrower than 300 pt never qualifies.
- If the check fails at the due time, the appearance is **skipped** and a new gap is drawn.

### FR-WAN-4 Scheduler and suppression (D187, D195, D319)

- After `effects.wanderer` turns on (launch included) and after every appearance ends or is
  skipped, the next appearance is due after a random gap `U(45, 60)` s.
- Application-wide, two appearance **starts** (any window) are at least 60 s apart (D195); a start
  blocked only by this is deferred to the end of that minute.
- Hard conditions (checked when due; failing any one **skips** the cycle): `effects.wanderer` on;
  **in season** (D319); not plain mode; theme not `daylight`; Reduce Motion off; the window is the
  key window, visible, not minimised, not occluded; not the hotkey window; FR-WAN-3 passes.
- Season (D319): the local month is 12, 1 or 2. `wanderer::in_season(month)` is the pure rule;
  `season_now()` in `crates/inkterm-app/src/wanderer.rs` is the one place that reads the clock
  (`localtime_r`), when a start is due; an unreadable clock is out of season. Off season the cycle
  is skipped as `Skip::OffSeason` (the scheduler still wakes once per gap; no frames). The e2e
  hook forces the season on, so tests never depend on today's date.
- Soft conditions (checked when due; failing **defers** the start): no user input and no PTY output
  to the focused pane in the last 3 s; deferred to `max(last_input, last_output) + 3 s`, at most
  60 s, then skipped.
- No polling: exactly one one-shot deadline through `App::next_deadline`; no frame while idle.
- One `WandererDriver` per window beside the `FallDriver`, with the `MotionPolicy` seam.

### FR-WAN-5 During an appearance (D188)

| Event | Behaviour |
|---|---|
| Typing, output, clear-fall in the same pane | No effect; the appearance continues. Falling letters draw above him (ink order). |
| Pane focus change within the visible tab, pane resize, window resize, split change | Fast fade-out over **150 ms**, then end; the next gap starts. |
| Tab switch, pane close, window close, font zoom, scale change | End at once. |
| Window loses key status, is occluded, minimised or hidden; hotkey window hides | End at once. |
| `effects.wanderer` off, plain mode on, daylight theme, Reduce Motion on | Fade-out over 150 ms, then end; no new gap until conditions return. |
| Lamp moves over him | No effect; he is not lit. |
| Selection, search, Export Text, Print, screenshots | Unaffected: he is not terminal content. |

### FR-WAN-6 Rendering (D189, D316)

- Layer: above the paper and below the ink, in pass B (`shaders/pass_b.wgsl`), from region 0 of
  the figure atlas: `paper * (1 - a) + rgb` (premultiplied linear, unlit). Every glyph stays
  readable over him.
- Colours (sRGB, converted to linear before painting): coat and hat `#c2332d`, darker back limbs,
  white fur / beard / pompom, skin face, near-black boots and belt, gold buckle; the shadow is
  black at alpha `0.32 * clamp(1 - height / 200)`; flakes white at alpha `0.85 * life`. No glow.
- Rasterisation: `tiny-skia` 0.11.4 fills and strokes (round caps and joins) each shape under its
  full transform into a premultiplied linear RGBA8 bitmap of a **fixed box**: 218 x 168 pt
  (210 x 160 content plus a 4 pt margin) at the device scale. The box **follows him in x and y**:
  in figure units (y down, floor 0) the content's left edge is `max(XL - 15, hip_x - 60) - 105`
  and its bottom edge `min(20, hip_y + 60)`, i.e. 20 pt below the floor once he is down; every shape (except the clipped fall shadow) stays inside with a
  margin (`wan_box_contains_every_frame`). Only the shapes' clipped bounds are cleared, painted and
  uploaded (dirty rectangle, union with the previous frame's).
- Scissor: the pane sheet rectangle; the box origin is in whole device px.

### FR-WAN-7 Configuration and Settings (D191)

```toml
[effects]
wanderer = true                  # in December, January and February Father Frost sometimes
                                 # falls into the dark corner; off under Reduce Motion, in plain
                                 # mode and in the daylight theme
```

- Key name unchanged (`effects.wanderer`), independent of `effects.enabled`, global, live reload.
- Settings: Appearance > Motion, directly below "Letters fall when the screen clears": label
  "Father Frost in the dark corner", hint "December to February; off while Reduce Motion is on".
- Purely decorative; no accessibility element.

### FR-WAN-8 Cost (D192, D195, D213)

| Item | Budget |
|---|---|
| Idle | 0 frames; one scheduler one-shot; SPEC 9 idle rows unchanged |
| During an appearance | 24 frames per second for 13.1 s; per-frame simulate + rasterise + upload <= 1.0 ms at 2x (release, `wan_cost`) |
| Any 60 s window | Hard gate 1.5% of one core = 0.9 s CPU per appearance (= 6.9% over the 13.1 s). The appearance is 56% longer than the man's 8.4 s, so `bench-wanderer` (already failing at 1.44-1.64%, D195) is expected to read higher; NOT VERIFIED. |
| After an appearance | 0 frames within one frame of `T = 13.1` |
| Memory | one 218 x 168 pt bitmap and the atlas region per window during an appearance, released at the end |

## 3. Tests (suite T-WAN)

| Test | What it asserts |
|---|---|
| `wan_frame_timing` | `FRAMES = ceil(DURATION * 24)`, `frame_at` bounds, `FALL` in 1.1..1.3. |
| `wan_season_months` | `in_season` is true for exactly 12, 1, 2. |
| `wan_timeline_phases_and_poses` | Starts above the sheet top; lands at frame `ceil(FALL * 24)` at `R - 160` on the floor; lying flat at +1 s; sitting at +3.3 s; standing 112..128 pt tall, soles on the floor at +5 s; dusting strokes; hat askew then straight; walking right; last frame past `R`. |
| `wan_fall_time_is_fixed_whatever_the_pane_height` | Five sheet tops: same landing frame and place. |
| `wan_box_contains_every_frame` (unit and render) | Every shape inside the box with a margin, every frame; the outer 1 pt ring of the bitmap stays empty at 1x and 2x (bottom ring excepted during the fall: the clipped shadow); the box moves down while he falls and right while he walks. |
| `wan_snow_particles`, `wan_hat_tail_swings` | 26 flakes at the landing, none before; dust while dusting; all gone during the walk; the tail streams up while falling and hangs back while walking. |
| `wan_coat_is_red`, `wan_bitmap_is_full_colour` | Red coat shapes; the bitmap has red coat, white fur and black boot pixels, `rgb <= a`, opacity scales it. |
| `wan_frames_deterministic` | `insta` snapshot of pose, tail, flakes, box and bounds at 10 frames; the cached `Santa` equals a fresh one at every frame, in order, skipping and going back. |
| `wan_pose_port` | Fall, ground keys with IK, hand and walk poses equal the prototype's recorded values within 1e-6. |
| `wan_dirty_rect_matches_full_render`, `wan_no_line_after_close` | Incremental rendering equals a fresh render; path builder rule. |
| `wan_goldens` (T-GOLD) | Default scene at T = 0.9 (fall), 3.0 (lying), 7.0 (dusting), 11.0 (walking); released texture leaves no trace. |
| `wan_goldens_below_ink` | Full-block text over his coat keeps its pixels exactly. |
| `wan_split_is_clipped_to_the_sheet` | Falling in through the top and leaving through the right edge of a split pane: nothing changes outside the sheet. |
| `wan_scheduler_*`, `wan_app_gap`, `wan_unlit_*`, `wan_lifecycle_*` | As the first version; suppression includes `Skip::OffSeason`; unlit grid over the new region. |
| `wan_off_season_skips_without_frames`, `wan_season_reads_the_local_month`, `wan_frame_follows_the_anchor` | Driver: off season skips with a new gap and no frames; the clock reader agrees with `in_season`; a moved sheet moves the box. |
| `wan_snow_floor_follows_the_depth`, `wan_ground_span_is_under_him`, `the_wanderer_floor_follows_a_given_pile`, `wan_floor_stands_on_the_snow_and_eases` | Soles 2 pt into the snow surface for any depth, continuous in depth, no shift without snow or below an upper pane; the span is under him; a one-column bump moves him by its share only; the driver shifts the origin (same pixels), takes the snow at once on the first frame and eases after. `wan_snow_captures` writes `snow_*.png` (env `INKTERM_WAN_CAPTURES`). |
| `wan_idle_after_end` | 315 frames, then 0 frames for 5 s; bitmap released. |
| `wan_cost` (T-BENCH) | <= 1.0 ms per frame at 2x (release). |
| `wan_cpu` (T-BENCH, `just bench-wanderer`) | Real release binary, hidden: the D192/D195 gates over the 13.1 s appearance. |
| `wan_e2e` (real path, hidden, `just e2e-wanderer`) | The hook forces start, visibility, unlit corner and season: one appearance of about 13.1 s at about 24 fps (265..315 frames), then no frames for 5 s. |
| `wan_captures` (env `INKTERM_WAN_CAPTURES=<dir>`) | Twelve moments (fall .. leaving) of the default scene, a contact sheet of the pane's right part, a contact sheet of the box alone on dark paper, a split and text over him. Nothing written without the variable. |

## 4. Decisions (rows for `docs/DEVIATIONS.md`)

| D | SPEC ref | Decision | Reason | Status |
|---|---|---|---|---|
| D183 | FR-WAN-1, 1 | The figure is a faithful port of the prototype's `drawMan()` with `head/cap/shoe/hand/pt/ease`; `drawStick()` is not ported; scale `S = 0.625`, about 120 pt tall; 1 prototype unit = 1 pt; line widths in figure units under the full transform; dots in pt, unscaled. | Owner approved this design and size. | Owner (2026-11-19); superseded by D316 (2026-12-14) |
| D184 | FR-WAN-1 | Timeline and positions as the prototype, anchored to the pane sheet's right and bottom edges: enter from `R+70`, stand at `R-180`, leave to `R+90`, floor `B-24`, 8.4 s. | Pane-relative so it works in any window size and split. | Proposed: builder (2026-11-19); superseded by D316 |
| D185 | FR-WAN-2 | 24 fps frames `T = n/24`, n = 0..=201, skipped under load, never interpolated; no line boil (the approved `drawMan` has none). | Faithful to what the owner approved; deterministic tests. | Proposed: builder (2026-11-19); superseded by D317 |
| D186 | FR-WAN-3 | Focused pane only; the box `[R-215, R-140] x [B-165, B-20]` must have `LampField::light * vignette` (pre-floor) <= 0.25 on a 6x6 grid; lamp off fails; panes under 300 pt never qualify; failure skips the cycle. | "Unlit area wide enough", measurable and testable. | Coordinator + builder (2026-11-19); region superseded by D318 |
| D187 | FR-WAN-4 | Gap U(45,60) s; hard conditions skip, input/output within 3 s defer up to 60 s; one deadline via `App::next_deadline`, no polling; app-level `WandererDriver` with the `MotionPolicy` seam; output = content-changing snapshot publish of the focused pane. | Owner frequency; no idle cost. | Owner + coordinator (2026-11-19) |
| D188 | FR-WAN-5 | Appearance continues through typing/output; 150 ms fade on focus change in the visible tab, resize, split change or when switched off; ends at once on tab switch, close, font zoom, scale change or when not visible. | Coordinator rule; never abrupt during typing. | Coordinator (2026-11-19) |
| D189 | FR-WAN-6 | Drawn in pass B `fs_main` after `paper = albedo * lit` and before the ink load, via `@binding(6) wanderer_tex` and a `Post.wan` box; not lit; glow by 3-pass box blur; fixed bitmap box per appearance; pass A never re-rendered. | Text stays readable; no extra full-size target. | Coordinator + builder (2026-11-19) |
| D190 | FR-WAN-6, 5.1 | `tiny-skia = { version = "=0.11.4", default-features = false, features = ["std", "simd"] }` as a direct workspace dependency (locked today only via `sctk-adwaita` on Linux, so newly compiled on macOS; BSD-3-Clause; STACK.md row; cargo deny clean). | Faithful port of canvas paths (quadratic curves, round caps) without a new crate in the lock file. | Proposed: builder (2026-11-19) |
| D191 | FR-WAN-7 | `effects.wanderer = true`, global, independent of `effects.enabled`; Settings Appearance > Motion toggle "A visitor in the dark corner". | Coordinator default. | Coordinator (2026-11-19) |
| D192 | FR-WAN-8 | Budgets: 0 frames idle; <= 12% of one core averaged over an appearance (median of 5 rounds) and <= 1.5% averaged over any 60 s window as the hard gate; <= 1.0 ms per frame at 2x (tight loop); memory released at the end. T-BENCH `wan_cpu` gates both on the median of 5 rounds run alone (D195). | The CPU rasteriser does not meet the first 3% nor the later 9% figure; the owner keeps the approved look with no extra work, and the 60 s average is the energy-relevant number. | Owner + coordinator (2026-11-19): revised from 3% via 9%; CPU rows superseded by D213 once armed (M9 WP2) |
| D195 | FR-WAN-4, FR-WAN-8 | App-wide, appearance starts are at least 60 s apart (replaces D194's one-a-minute rule, `Conditions.recent` = 45 s from the last end); a start blocked only by this is deferred to the minute's end (counts toward the 60 s deferral limit), not skipped. T-BENCH `wan_cpu` runs 5 rounds alone (no parallel builds, tests or agents) and gates on the median share (<= 9%) and the median CPU seconds / 60 s (<= 1.5%). | T-BENCH `wan_cpu` runs 5 rounds alone (no parallel builds, tests or agents) and gates on the median share (<= 12%) and the median CPU seconds / 60 s (<= 1.5%, hard). Measured 2026-11-19, quiet, release 2x: rounds 9.13 / 10.74 / 10.81 / 10.33 / 10.19%, median 10.33% over the appearance and 1.45% over 60 s. Profile: about 0.78 s user + 0.10 s sys per appearance (about 4.5 ms CPU per frame); about 75% of on-CPU main-thread samples in `Raster::render` and tiny-skia (path fill, lowp pipeline, anti-aliased blits), the rest bitmap clear/upload and objc/Metal glue; the same raster costs 0.665 ms per frame in a tight loop (the in-app 4-5x is likely low-clock scheduling of a 24 fps thread; inferred, not verified). QoS is not raised. | Makes the 60 s CPU row of D192 hold by construction; frequency stays about once a minute; the median rejects one disturbed round. | Coordinator (2026-11-19); `just ci` (coordinator, 2026-11-20): `bench-wanderer` measures 1.44-1.64% over 60 s against the 1.5% hard gate and stays an honest FAIL until the M9 WP2 GPU port (D213); there is no known-fail allowlist (`docs/specs/ci.md` 16.4) |
| D193 | FR-WAN-2..4 | Details left open (W1): `unlit_ok` also takes the pane width; `frame_at(8.4)` already counts as ended; the 60 s deferral limit counts from the cycle's first due time (inclusive); a skipped cycle draws its new gap from the skip time; the lamp-off case is an explicit `lamp_on` argument (false fails the check; the vignette alone never makes a dark corner); test-only `serde_json` dev-dependency (already locked) for the recorded vectors; flattening rules shared by the script and the port (quadratics 16 steps, arcs 32 per turn). | Least surprising readings; nothing visible changes. | Accepted: builder decision (2026-11-19) |
| D194 | FR-WAN-4..8 | Details left open (W2): the `WandererDriver` is per window (as the `FallDriver`), its deadline joins `App::next_deadline` as the minimum over windows, and only the key window passes the visibility condition; the box is 112 x 168 pt (100 x 150 content, 6 pt margin, 6 pt below the floor line) at a rounded device-px origin following his x; the glow is `a + 0.4 * blur(a) * (1 - a)` with the window `2r + 1` (r = 2 pt in px) over three passes; the 150 ms fade scales the whole bitmap; focus change, resize and split change fade, a tab switch, pane close, scale change and font zoom end at once (detected per frame from the scene key); `wan_cost` asserts 1.0 ms in release builds only; the e2e hook `INKTERM_WANDERER_E2E` (cargo feature `e2e-hooks`, off by default, checked absent from default builds by `hook_guard`) forces the first start 1 s after launch and treats the hidden window as visible with an unlit corner; `unlit_ok` takes the lamp's on state; one appearance a minute app-wide (`Conditions.recent`; superseded by D195); un-occlusion draws a new gap when the deadline passed meanwhile; the rasteriser clears and blurs only the figure's dirty rectangle and the upload is that rectangle. | Least surprising readings; nothing visible changes. | Accepted: builder decision (2026-11-19) |
| D316 | FR-WAN-1, 6 | Father Frost replaces the man (D183/D184 superseded): faithful port of the prototype's motion and figure, `SCALE = 1`, lands at `R - 160` on the floor line `B - 24`, fall 1.2 s with per-appearance gravity from `Top - 70` (at least 60 pt drop), ground 8.2 s of keys, walk out to 13.1 s; full colour, no glow (D189 glow dropped); box 218 x 168 pt following him in x and y; shapes clipped to the box. | Owner design; fixed fall time in any pane height. | Owner (2026-12-14); placement constants proposed by the builder |
| D317 | FR-WAN-2 | 24 fps, 315 frames; spring and flakes simulated at 1/120 s from T = 0 with a fixed seed (the same every appearance), cached; the anchor is re-read each frame and a change rebuilds at the same frame; dust chance 0.3 per step; the walk's feet are a pure function of time (the prototype's per-frame state gives the same values). | Every frame determined by its index; cheap sequential frames. | Proposed: builder (2026-12-14) |
| D318 | FR-WAN-3 | Unlit region `[R-250, R-125] x [B-150, B-24]` (D186's region superseded). | Where he lies, stands and dusts himself off. | Proposed: builder (2026-12-14) |
| D320 | FR-WAN-1, 6 | He stands on the weather's snow: floor shift = `snow_floor(mean depth over his ground span)`, soles 2 pt into the surface, blend under 1.5 pt, none below an upper pane; applied as a vertical shift of the box origin (bitmap unchanged, no resimulation), eased with a 0.2 s time constant, immediate on the first frame. | Owner: he hovered about 10 pt above the snow; a translation keeps the cached simulation and costs nothing. | Owner (2026-12-14); mechanism proposed by the builder |
| D319 | FR-WAN-4 | Season gate: local month 12, 1, 2 (pure `in_season`, clock read only in `season_now` via `localtime_r` when a start is due); a hard condition, `Skip::OffSeason`; the e2e hook forces it on. | Owner: winter only, no fallback figure. | Owner (2026-12-14) |

## 5. Merge map

- 3.11: Reduce motion and plain mode turn the wanderer off (FR-WAN-4).
- 4.12 Effects: a sub-part "Wanderer" with FR-WAN-1..8 (pointer to this annex).
- 5.6: pass B gains the wanderer composite between the lit paper and the ink; binding 6 in the binding list.
- 5.1 / STACK.md: `tiny-skia` row (D190).
- 7: `effects.wanderer` in `[effects]`; the `[effects]` header comment becomes "letter fall and wanderer".
- 9: the FR-WAN-8 rows.
- 10: suite T-WAN.
- 11: a new "M8 - Wanderer" heading with one work package.
- docs/MAP.md: rows for the modules, `scripts/santa-vectors.mjs` and `tests/data/santa_poses.json`.
- `docs/specs/settings-window.md`: the Appearance row.
- `docs/DEVIATIONS.md`: D183..D195, D316..D320 (D183..D186 superseded).
