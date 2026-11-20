# Wanderer in the dark corner - specification draft

Status: **confirmed by the coordinator (2026-11-19): no boil, height about 120 pt; tiny-skia approved (NOTICE and deny.toml as needed).** Opus-reviewed. Separate annex, merged into `SPEC.md`
later (merge map at the end). Decisions D183..D193.

Owner decisions (relayed by the coordinator on 2026-11-19):

| Topic | Owner's choice | Meaning |
|---|---|---|
| Design | "he ela" on the canvas artboard "Ifrit in the dark corner" (`project/Ifrit.dc.html`, read 2026-11-19, sha256 `dfeef56a...bce16`) | A realistic white line-art man in side profile (square head, short hair, no glasses, checked shirt, belt, trousers with knee folds, shoes) walks in from the right edge, stops in the unlit area, thinks (hand on chin, head tilted, "..." dots), blinks once, turns and walks out to the right. |
| Arms | elbow bends forward | The prototype's `drawMan` arm; the older backward-folding variant is rejected. |
| Frequency | about once a minute | Random gap 45..60 s between appearances. |
| Size | half the prototype's original | Prototype scale `S = 0.625` in prototype units; figure about 120 pt tall (sole to hair). |

Coordinator decisions (mainstream defaults, 2026-11-19): config `effects.wanderer = true`, a Settings
toggle; off in plain mode, under Reduce Motion, in the daylight theme, in the hotkey window, and
while the window is not visible; focused pane only, only if its unlit right area is wide enough;
not started within 3 s of typing or while output streams; an appearance in progress is never cut
by typing; fast fade only on pane switch or resize; drawn above the paper and below the ink, not
lit by the lamp; zero frames while idle, 24 fps only while visible; CPU budget and idle test;
seeded deterministic frames, goldens, scheduler tests, a hidden real-path e2e.

---

## 1. Source of truth: the prototype

- The geometry is ported **faithfully** from `drawMan()` and its helpers `head()`, `cap()`,
  `shoe()`, `hand()`, `pt()`, `ease()` of the prototype, including every stroke, curve control
  point, alpha (`thin` = line width 0.8 and alpha x0.6, the 0.55 crease strokes), the shirt check
  pattern, belt and buckle, knee folds, the walk cycle (`ph`, `bob`, leg and arm swing), the think
  pose interpolation, head tilt, blink and thought dots. `drawStick()` is dead code (never called)
  and is **not** ported. A copy of the prototype file is kept as a test fixture reference only in
  the scratchpad; the port lives in Rust.
- Units: one prototype unit = one point at scale 1 before `S`; the prototype canvas is 920 x 600
  CSS px = points. `S = 0.625` (D183).
- Stroke style: white `rgba(255,255,255,0.94)`, round caps and joins. `lineWidth` values (1.5
  body, 0.8 thin) are in **figure units** and are stroked under the same transform as the path
  (`scale(S*sx, S)`), so body lines are about 0.94 pt and thin lines 0.5 pt, and they squash with
  `sx` during the turn (tiny-skia `stroke_path` with the full, non-uniform `Transform`).
- Glow: canvas `shadowBlur 4` = Gaussian sigma 2 pt in canvas units, unaffected by the transform,
  white at alpha 0.4 under the strokes (section FR-WAN-6).
- **No line boil.** The prototype's `j()` jitter is used only by the unported `drawStick()`; the
  approved `drawMan()` draws without jitter (the canvas's "boil" property has no effect on it).
  Every frame is fully determined by `T` (D185).

## 2. Functional requirements

### FR-WAN-1 Timeline of one appearance (D184)

Times in seconds from the appearance start `T = 0`; positions in points, relative to the pane's
sheet **right edge** `R` and **bottom edge** `B` (the prototype's 920-wide canvas mapped so its
right edge is `R` and its bottom 600 is `B`):

| Phase | T | Behaviour (prototype values) |
|---|---|---|
| Walk in | 0 .. 2.6 | x from `R + 70` to `R - 180` with ease-out `1-(1-u)^2`, facing left, walking fades out over 2.2..2.6, phase `ph = 7.2 T` |
| Stand and think | 2.6 .. 5.8 | x = `R - 180`; `think = ease((T-2.6)/0.55) * (1 - ease((T-5.3)/0.45))`; head tilt `0.16 think + 0.025 think sin(1.9 T) - 0.03 walking sin(2 ph)` (the last term also applies while walking); hand to chin, elbow forward |
| Thought dots | while `think > 0.7` | `min(3, floor((T-3.0)/0.45)+1)` dots, d = 0.., drawn in **pt, not scaled by S and not moved by the walk bob**: centre `(x-16-8d, B-24-122-6d)`, radius `1.4+0.8d` pt, white alpha 0.85, same glow |
| Blink | 3.9 .. 4.0 | eyes closed once |
| Turn | 5.8 .. 6.0 | facing flips through `sx = max(0.12, abs(facing))` |
| Walk out | 6.0 .. 8.3 | x from `R - 180` to `R + 90` with ease-in `w^2`, facing right, walking eases in over 0.3 s |
| End | 8.4 | the appearance is over; nothing is drawn |

- Floor: the figure origin (prototype `576` of `600`) is at `B - 24` pt; the shoe soles land
  near `B - 21.5`. The figure is clipped to the
  pane's sheet (scissor), so it enters and leaves through the right edge, never through the
  window frame or a split divider.
- The total height is about 120 pt (head top -188.6 units to sole +4 units at S = 0.625); the
  test asserts 112..128 pt.

### FR-WAN-2 Frame rate (D185)

- Frames are produced at **24 fps**: `T = n / 24`, `n = 0 ..= 201` counted from the start tick
  (the prototype steps by exactly 1/24; the last drawn frame is T = 8.375). The wall clock only
  selects the latest due `n`; frames may be skipped under load, never interpolated. The blink is
  visible on exactly frames n = 94 and 95.
- No line boil (section 1); the same `n` always gives the same stroke list.

### FR-WAN-3 Where he appears (D186)

- Only in the **focused pane** of the key window's active tab, inside that pane's sheet.
- Only if the pane's **unlit right area** is wide enough: the region
  `x in [R - 215, R - 140]`, `y in [B - 165, B - 20]` (the standing figure plus its thought dots)
  must have `L = LampField::light(state, p) * vignette(p) <= 0.25` at every sample of a 6 x 6
  grid (`crates/inkterm-render/src/model/lamp.rs`, `LampField::light`; `p` = point x device
  scale, in window device px; unflickered and **before** the bottom-model floor), at the lamp
  pose of that moment. With the lamp off the sheet is evenly lit and the check fails (there is no
  dark corner). The bottom-model floor gates do not disable him. A pane narrower than 300 pt never qualifies.
- If the check fails at the due time (lamp carried to the right, narrow split, wide cone), the
  appearance is **skipped** and a new gap is drawn.

### FR-WAN-4 Scheduler and suppression (D187)

- After `effects.wanderer` turns on (launch included) and after every appearance ends or is
  skipped, the next appearance is due after a random gap `U(45, 60)` s (seeded RNG in tests).
- Application-wide, two appearance **starts** (any window) are at least 60 s apart (D195). A
  start that comes due earlier only for this reason is **deferred** to the end of that minute
  (one deadline; it counts toward the 60 s deferral limit), not skipped.
- Hard conditions (checked when due; failing any one **skips** the cycle): `effects.wanderer`
  on; not plain mode; theme not `daylight`; macOS Reduce Motion off (the `MotionPolicy` seam of
  FR-FX-7); the window is the key window, visible, not minimised, not occluded; not the hotkey
  window; FR-WAN-3 passes.
- Soft conditions (checked when due; failing **defers** the start): no user input to the focused
  pane in the last 3 s, and no PTY output to the focused pane in the last 3 s ("streaming"). The
  start is deferred to `max(last_input, last_output) + 3 s`, re-checked then, for at most 60 s;
  after that the cycle is skipped.
- No polling: the scheduler arms exactly one one-shot deadline (the due time or the deferred
  time) through the existing `App::next_deadline` / `ControlFlow::WaitUntil`
  (`crates/inkterm-app/src/app.rs`); input and output only record timestamps. While idle no
  frame is rendered (SPEC 9).
- Owner of the state: one app-level `WandererDriver` beside `FallDriver`
  (`crates/inkterm-app/src/fall.rs`), reusing its `MotionPolicy` seam. Sources: key status from
  winit `Focused`, occlusion from `WindowEvent::Occluded`, minimise and hotkey-window state as the
  app already tracks them; "user input" = `Terminal::write_input` to the focused pane (the same
  stamp as FR-FX-1 arming); "output" = the UI thread receiving a snapshot publish of the focused
  pane whose content changed (PTY replies and title-only updates do not count).

### FR-WAN-5 During an appearance (D188)

| Event | Behaviour |
|---|---|
| Typing, output, clear-fall in the same pane | No effect; the appearance continues. Falling letters draw above him (ink order). |
| Pane focus change within the visible tab, pane resize, window resize, split change | Fast fade-out over **150 ms**, then end; the next gap starts. |
| Tab switch, pane close, window close, font zoom, scale change (as clear-fall D152) | End at once. |
| Window loses key status, is occluded, minimised or hidden; hotkey window hides | End at once (no frames while not visible). |
| `effects.wanderer` off, plain mode on, daylight theme, Reduce Motion on | Fade-out over 150 ms, then end; no new gap until conditions return (the scheduler re-arms on the change back). |
| Lamp moves over him (carry, follow) | No effect; he is not lit and keeps walking. |
| Selection, search, Export Text, Print, screenshots of the terminal content | Unaffected: he is not terminal content. |

### FR-WAN-6 Rendering (D189)

- Layer: **above the paper and below the ink.** In `shaders/pass_b.wgsl` `fs_main`, right after
  `var paper = albedo * lit;` and before the `ink_tex` load:
  `paper = paper * (1 - w.a) + w.rgb` (premultiplied, linear, unlit), where `w` is
  `textureLoad` of a new `@binding(6) wanderer_tex` (a 1x1 transparent stand-in while no
  appearance runs; no sampler). A new `Post` field `wan: vec4` carries the box origin and size in
  device px, plus `wan_pane` (the pane slot index); the texture is read only when the pixel's pane
  is `wan_pane` and the pixel is inside the box. Every glyph stays readable over him. Pass A is
  never re-rendered for the wanderer.
- Not lit: his colour is the prototype's white at alpha 0.94 independent of `lamp_light`, the
  vignette and the paper texture (white line art in the shadow); the final tone/dither step
  applies as for every pixel.
- Rasterisation: the figure is stroked on the CPU on each 24 fps frame into a premultiplied RGBA
  bitmap of a **fixed box per appearance**: at least 80 x 150 pt plus a 6 pt glow margin, at the
  device scale, following his x position (the box moves; its size does not change during an
  appearance). Stroking uses **`tiny-skia` 0.11.4** (D190), then the bitmap is uploaded to the
  one texture. The glow is approximated by a separable box blur, radius 2 pt, **three** passes
  (about sigma 2 pt), of the stroke coverage at alpha 0.4 under the strokes; tolerance against a
  true Gaussian is not tested.
- Scissor: the pane sheet rectangle; the bitmap position is in device pixels and recomputed on a
  scale change.

### FR-WAN-7 Configuration and Settings (D191)

```toml
[effects]
wanderer = true                  # a figure sometimes walks into the dark corner; off under
                                 # Reduce Motion, in plain mode and in the daylight theme
```

- Independent of `effects.enabled` (that key is the letter-fall switch, not a master).
- Global (not in profiles), live reload applies at once (turning it off fades an appearance in
  progress, FR-WAN-5).
- Settings: Appearance section, "Motion" group, a toggle directly below "Letters fall when the
  screen clears": label "A visitor in the dark corner", key `effects.wanderer`, hint "Off while
  Reduce Motion is on". Covered by `set_every_key_is_placed`.
- Accessibility: purely decorative; no accessibility element, no announcement.

### FR-WAN-8 Cost (D192)

| Item | Budget |
|---|---|
| Idle (no appearance) | 0 frames, no timer except the one scheduler one-shot; SPEC 9 idle rows unchanged |
| During an appearance | 24 frames per second; CPU <= 12% of one core averaged over the 8.4 s (median of 5 T-BENCH rounds); per-frame CPU rasterise + upload <= 1.0 ms at 2x |
| Any 60 s window | **Hard gate:** CPU <= 1.5% of one core averaged over the window (the energy-relevant number). With the 60 s start-to-start minimum of FR-WAN-4 (D195) at most 8.4 s of appearance fall in any 60 s, so the gate is the appearance's CPU seconds <= 0.9 s, i.e. <= 10.7% over the 8.4 s; it binds before the 12% row (assumes the per-frame cost is roughly even over the appearance) |
| After an appearance | back to 0 frames within one frame of `T = 8.4` |
| Memory | one bitmap and one texture of the figure box per window, released when the appearance ends |

## 3. Tests (suite T-WAN)

| Test | What it asserts |
|---|---|
| `wan_timeline_positions` | x, facing, walking, think, blink and dot count at T = 0, 1.3, 2.6, 3.5, 3.95, 4.5, 5.9, 7.0, 8.3 match the prototype formulas. |
| `wan_frames_deterministic` | The stroke list at frames n = 24, 108, 168 matches an `insta` snapshot; the same n always gives an identical list; blink only on n = 94, 95. |
| `wan_geometry_port` | The stroke list (flattened, canvas coordinates) at T = 1.0 (walk), 4.5 (think) and 7.0 (leave) matches a recorded vector generated from the prototype itself within 1e-3 pt: `scripts/wanderer-vectors.mjs` (Node, already installed) extracts the `x-dc` script, evaluates only `drawMan/head/cap/shoe/hand/pt/ease` in `node:vm` with an empty context (no require/process), records through a 2D-context mock that tracks the transform stack, lineWidth, globalAlpha and clip, flattens moveTo/lineTo/quadraticCurveTo/arc/ellipse/rect, stubs `Math.random` to throw, and writes JSON with the prototype sha256 to `crates/inkterm-render/tests/data/`. Height 112..128 pt. The thinking arm's elbow is ahead of the shoulder in the facing direction. |
| `wan_goldens` (T-GOLD, offscreen) | Default scene, fixed seed: goldens at T = 1.0 (walk), 4.5 (think, dots visible) and 7.0 (leave); text over him keeps the same pixels as without him wherever the ink coverage is >= 0.999 (below-ink check); figure clipped to the pane sheet in a split. |
| `wan_scheduler_gap` | Fake clock: gaps are within 45..60 s over 100 cycles; distribution covers the range. |
| `wan_scheduler_suppression` | Each hard condition skips and re-draws a gap; typing or output within 3 s defers to `last + 3 s`; deferral beyond 60 s skips; exactly one timer armed at any time; no frames while idle. |
| `wan_unlit_area` | The FR-WAN-3 check passes for the default lamp in an 80x24 pane, fails with the lamp carried to the right edge, fails for a 280 pt wide pane. |
| `wan_lifecycle` | Each FR-WAN-5 row: fade 150 ms or end at once as specified; typing during an appearance does not stop it. |
| `wan_idle_after_end` | 0 frames over 5 s after T = 8.4; the bitmap and texture are released. |
| `wan_cost` (T-BENCH) | Per-frame rasterise + upload at 2x <= 1.0 ms (release). |
| `wan_cpu` (T-BENCH) | Real release binary, hidden, run alone: median over 5 rounds <= 12% of one core over the 8.4 s, and median CPU seconds / 60 s <= 1.5% (hard gate) (D192). |
| `wan_app_gap` | Fake clock, two windows: starts are never closer than 60 s; a start due earlier only for that reason is deferred to the minute's end, not skipped. |
| `wan_e2e` (real path, hidden, `#[ignore]`, `just e2e-wanderer`) | Real binary, hidden window, temp HOME, a debug-only hook forcing the next appearance due now: one appearance runs, frames are produced at about 24 fps for 8.4 s, then no frames for 5 s. |
| Settings | `set_every_key_is_placed` includes `effects.wanderer`; the row toggles and writes. |

Captures for the coordinator: offscreen frames at T = 0.5, 1.5, 2.6, 3.5, 4.0, 4.5, 5.5, 5.9, 6.5,
7.5 s, plus a split pane and a frame with text over him, in the scratchpad.

## 4. Decisions (rows for `docs/DEVIATIONS.md`)

| D | SPEC ref | Decision | Reason | Status |
|---|---|---|---|---|
| D183 | FR-WAN-1, 1 | The figure is a faithful port of the prototype's `drawMan()` with `head/cap/shoe/hand/pt/ease`; `drawStick()` is not ported; scale `S = 0.625`, about 120 pt tall; 1 prototype unit = 1 pt; line widths in figure units under the full transform; dots in pt, unscaled. | Owner approved this design and size. | Owner (2026-11-19) |
| D184 | FR-WAN-1 | Timeline and positions as the prototype, anchored to the pane sheet's right and bottom edges: enter from `R+70`, stand at `R-180`, leave to `R+90`, floor `B-24`, 8.4 s. | Pane-relative so it works in any window size and split. | Proposed: builder (2026-11-19) |
| D185 | FR-WAN-2 | 24 fps frames `T = n/24`, n = 0..=201, skipped under load, never interpolated; no line boil (the approved `drawMan` has none). | Faithful to what the owner approved; deterministic tests. | Proposed: builder (2026-11-19) |
| D186 | FR-WAN-3 | Focused pane only; the box `[R-215, R-140] x [B-165, B-20]` must have `LampField::light * vignette` (pre-floor) <= 0.25 on a 6x6 grid; lamp off fails; panes under 300 pt never qualify; failure skips the cycle. | "Unlit area wide enough", measurable and testable. | Coordinator + builder (2026-11-19) |
| D187 | FR-WAN-4 | Gap U(45,60) s; hard conditions skip, input/output within 3 s defer up to 60 s; one deadline via `App::next_deadline`, no polling; app-level `WandererDriver` with the `MotionPolicy` seam; output = content-changing snapshot publish of the focused pane. | Owner frequency; no idle cost. | Owner + coordinator (2026-11-19) |
| D188 | FR-WAN-5 | Appearance continues through typing/output; 150 ms fade on focus change in the visible tab, resize, split change or when switched off; ends at once on tab switch, close, font zoom, scale change or when not visible. | Coordinator rule; never abrupt during typing. | Coordinator (2026-11-19) |
| D189 | FR-WAN-6 | Drawn in pass B `fs_main` after `paper = albedo * lit` and before the ink load, via `@binding(6) wanderer_tex` and a `Post.wan` box; not lit; glow by 3-pass box blur; fixed bitmap box per appearance; pass A never re-rendered. | Text stays readable; no extra full-size target. | Coordinator + builder (2026-11-19) |
| D190 | FR-WAN-6, 5.1 | `tiny-skia = { version = "=0.11.4", default-features = false, features = ["std", "simd"] }` as a direct workspace dependency (locked today only via `sctk-adwaita` on Linux, so newly compiled on macOS; BSD-3-Clause; STACK.md row; cargo deny clean). | Faithful port of canvas paths (quadratic curves, round caps) without a new crate in the lock file. | Proposed: builder (2026-11-19) |
| D191 | FR-WAN-7 | `effects.wanderer = true`, global, independent of `effects.enabled`; Settings Appearance > Motion toggle "A visitor in the dark corner". | Coordinator default. | Coordinator (2026-11-19) |
| D192 | FR-WAN-8 | Budgets: 0 frames idle; <= 12% of one core averaged over an appearance (median of 5 rounds) and <= 1.5% averaged over any 60 s window as the hard gate; <= 1.0 ms per frame at 2x (tight loop); memory released at the end. T-BENCH `wan_cpu` gates both on the median of 5 rounds run alone (D195). | The CPU rasteriser does not meet the first 3% nor the later 9% figure; the owner keeps the approved look with no extra work, and the 60 s average is the energy-relevant number. | Owner + coordinator (2026-11-19): revised from 3% via 9%; CPU rows superseded by D213 once armed (M9 WP2) |
| D195 | FR-WAN-4, FR-WAN-8 | App-wide, appearance starts are at least 60 s apart (replaces D194's one-a-minute rule, `Conditions.recent` = 45 s from the last end); a start blocked only by this is deferred to the minute's end (counts toward the 60 s deferral limit), not skipped. T-BENCH `wan_cpu` runs 5 rounds alone (no parallel builds, tests or agents) and gates on the median share (<= 9%) and the median CPU seconds / 60 s (<= 1.5%). | T-BENCH `wan_cpu` runs 5 rounds alone (no parallel builds, tests or agents) and gates on the median share (<= 12%) and the median CPU seconds / 60 s (<= 1.5%, hard). Measured 2026-11-19, quiet, release 2x: rounds 9.13 / 10.74 / 10.81 / 10.33 / 10.19%, median 10.33% over the appearance and 1.45% over 60 s. Profile: about 0.78 s user + 0.10 s sys per appearance (about 4.5 ms CPU per frame); about 75% of on-CPU main-thread samples in `Raster::render` and tiny-skia (path fill, lowp pipeline, anti-aliased blits), the rest bitmap clear/upload and objc/Metal glue; the same raster costs 0.665 ms per frame in a tight loop (the in-app 4-5x is likely low-clock scheduling of a 24 fps thread; inferred, not verified). QoS is not raised. | Makes the 60 s CPU row of D192 hold by construction; frequency stays about once a minute; the median rejects one disturbed round. | Coordinator (2026-11-19); `just ci` (coordinator, 2026-11-20): `bench-wanderer` measures 1.44-1.64% over 60 s against the 1.5% hard gate and stays an honest FAIL until the M9 WP2 GPU port (D213); there is no known-fail allowlist (`docs/specs/ci.md` 16.4) |
| D193 | FR-WAN-2..4 | Details left open (W1): `unlit_ok` also takes the pane width; `frame_at(8.4)` already counts as ended; the 60 s deferral limit counts from the cycle's first due time (inclusive); a skipped cycle draws its new gap from the skip time; the lamp-off case is an explicit `lamp_on` argument (false fails the check; the vignette alone never makes a dark corner); test-only `serde_json` dev-dependency (already locked) for the recorded vectors; flattening rules shared by the script and the port (quadratics 16 steps, arcs 32 per turn). | Least surprising readings; nothing visible changes. | Accepted: builder decision (2026-11-19) |
| D194 | FR-WAN-4..8 | Details left open (W2): the `WandererDriver` is per window (as the `FallDriver`), its deadline joins `App::next_deadline` as the minimum over windows, and only the key window passes the visibility condition; the box is 112 x 168 pt (100 x 150 content, 6 pt margin, 6 pt below the floor line) at a rounded device-px origin following his x; the glow is `a + 0.4 * blur(a) * (1 - a)` with the window `2r + 1` (r = 2 pt in px) over three passes; the 150 ms fade scales the whole bitmap; focus change, resize and split change fade, a tab switch, pane close, scale change and font zoom end at once (detected per frame from the scene key); `wan_cost` asserts 1.0 ms in release builds only; the e2e hook `INKTERM_WANDERER_E2E` (cargo feature `e2e-hooks`, off by default, checked absent from default builds by `hook_guard`) forces the first start 1 s after launch and treats the hidden window as visible with an unlit corner; `unlit_ok` takes the lamp's on state; one appearance a minute app-wide (`Conditions.recent`; superseded by D195); un-occlusion draws a new gap when the deadline passed meanwhile; the rasteriser clears and blurs only the figure's dirty rectangle and the upload is that rectangle. | Least surprising readings; nothing visible changes. | Accepted: builder decision (2026-11-19) |

## 5. Merge map

- 3.11: Reduce motion and plain mode turn the wanderer off (FR-WAN-4).
- 4.12 Effects: a sub-part "Wanderer" with FR-WAN-1..8 (pointer to this annex).
- 5.6: pass B gains the wanderer composite between the lit paper and the ink; binding 6 in the binding list.
- 5.1 / STACK.md: `tiny-skia` row (D190).
- 7: `effects.wanderer` in `[effects]`; the `[effects]` header comment becomes "letter fall and wanderer".
- 9: the FR-WAN-8 rows.
- 10: suite T-WAN.
- 11: a new "M8 - Wanderer" heading with one work package.
- docs/MAP.md: rows for the new modules, `scripts/wanderer-vectors.mjs` and the test data.
- `docs/specs/settings-window.md`: the Appearance row.
- `docs/DEVIATIONS.md`: D183..D193.
