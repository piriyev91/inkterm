# Command-result mark and the GPU stroke layer (M9) - specification draft

Status: **approved 2026-11-20 after the 4th review; WP1 in build** (Amendment 2; the 4th
review's findings and the owner's D236 answer applied). Separate annex, merged
into `SPEC.md` as M9 (merge maps in sections 5 and 8). Part A, the result mark and the shared
GPU stroke layer (WP1), decisions D197..D208, D215, D230, D234..D241 and D246..D248. Part B, the
wanderer moved onto that layer (WP2), decisions D209..D214; it resolves D196. **Amendment 2
(2026-11-20, owner):** the marks are the owner's own Lottie clips ("like button" on success,
"Bouncy Fail" on failure) drawn by the shared GPU Lottie layer (`docs/specs/lottie.md`
FR-LOT-1, -2, -9); the white line-art artboard geometry, its glow and its 1.78 s timing are
dropped (D234..D241; D200, D202..D204, D207 and D215 superseded). Work order: WP1a (done) ->
WP1b stroke layer core -> WP1c fill layer -> WP1d Lottie layer -> WP1e result mark clips -> WP2
wanderer port.

Owner decisions (relayed by the coordinator; verbatim labels where quoted):

| Topic | Owner's choice | Meaning |
|---|---|---|
| Style (2026-11-19) | "Ag xetli el cizimi (Recommended)" | **Superseded by Amendment 2:** white line-art drawn as GPU geometry. What stays: GPU geometry in the render pipeline, no CPU raster, no emoji font, one GPU layer shared with the wanderer (D196). |
| Marks (Amendment 2, 2026-11-20) | the owner's Lottie clips "like button" (OK) and "Bouncy Fail" (failure) | Drawn in their own colours by the M9 Lottie layer (FR-MARK-4, D234, D235). |
| Duration (2026-11-19) | "~1.2 san, yumshaq gelib solur (Recommended)" | **Superseded by Amendment 2:** each clip plays once at its own length (2.0 s), the last 0.3 s fading when the clip ends on a pose (FR-MARK-6, D239); never blocks typing (kept). |
| Ctrl+C | "Hec ne gorunmesin (Recommended)" | Exit 130 (SIGINT) shows nothing. |
| Which commands | "Bos Enter-de yox, qalan hamisinda he (Recommended)" | A mark after every finished command except an empty Enter. |
| Size (2026-11-20) | the band rule as the minimum, a maximum so it covers little text | FR-MARK-3, D237. |
| Wanderer (Part B) | move the wanderer to the GPU (relayed 2026-11-19) | Port drawMan onto the stroke layer, remove the tiny-skia CPU raster, drop tiny-skia if unused. |

Feature in one line: after a command finishes in a pane, a small Lottie clip plays once at the
top-right of that pane's sheet - a yellow thumbs-up **"like"** on success, a red disc with a white
**X** on failure - for about 2 s, in its own colours, and fades at its end.

---

# Part A - Result mark and stroke layer (WP1)

## 1. Existing pieces this builds on

- OSC 133 parsing (FR-SH-1, M5): `crates/inkterm-term/src/engine.rs` `prompt_mark`
  (`PromptMarkKind::{PromptStart, CommandStart, OutputStart, CommandEnd(Option<i32>)}`). Today
  `TermEvent::CommandFinished { status, duration }` is emitted on `D` whenever a command start
  (`B` **or** `C`) is pending since the last `A`, also with `shell_integration.prompt_marks =
  false`. The app consumes it in `crates/inkterm-app/src/win/events.rs` (`command_finished`,
  the FR-SH-2 notification policy).
- Shipped integration scripts (`assets/shell-integration/inkterm.{zsh,bash,fish}`): `A` and `B`
  per prompt, `C` just before a command executes, `D;<status>` before the next prompt only when a
  command ran. Verified in a real PTY (review, 2026-11-19): zsh and `/bin/bash` 3.2 (DEBUG-trap
  path) send only `A`/`B` on an empty Enter; `true` gives `D;0`, `false` `D;1`,
  `sh -c 'kill -INT $$'` `D;130`. fish and the bash >= 4.4 `PS0` path are not yet verified (T-MARK
  `mark_pty_real` covers them when installed). Third-party integrations may send `D` on every
  prompt, empty or not.
- Pass B composite seam of the wanderer (FR-WAN-6, D189): `shaders/pass_b.wgsl` `fs_main`, after
  `var paper = albedo * lit;`, before the ink load; `@binding(6) wanderer_tex`, `Post.wan` and
  `Post.wan_pane`. `Post` is shared with `fs_fixture`.
- Lamp CPU model (`crates/inkterm-render/src/model/lamp.rs`), used by the wanderer's `unlit_ok`.
- No scrollbar is implemented yet; this spec fixes its track geometry (FR-MARK-3) so both agree.

## 2. Functional requirements

### FR-MARK-1 Source of truth: OSC 133 only (D197)

- A mark comes **only** from a completed OSC 133 command cycle in the pane: a `C` (output start)
  received after the pane's latest `A` (prompt start), followed by a `D` that carries a parsable
  exit status. Call this a **qualifying `D`**.
- Not qualifying, so no mark: `D` with no status or an unparsable one; `D` with no `C` since the
  latest `A` (an empty Enter under any integration, including third-party scripts that send `B`
  then `D`); a second `D` for the same `C`; `A`/`B`/`C` alone.
- Engine change: the cycle state records whether a `C` arrived since the latest `A`
  (`output_started`, cleared by `A` and by the `D` that consumes it). `TermEvent::
  CommandFinished` gains `ran: bool` (true exactly when `output_started` was set at the `D`).
  The FR-SH-2 notification keeps its current behaviour (it ignores `ran`); only the mark
  requires it.
- Shell integration off, not installed or unknown: no OSC 133, no mark. The mark is **never**
  inferred from text, prompts, the child process exiting, the cursor position or timing.
- **Nested shells and ssh into an integrated shell:** each qualifying inner `D` gives a mark.
  The inner shell's prompts (`A`) clear the outer pending `C`. Leaving the inner shell with the
  command `exit` makes the inner shell send `C` for that line, so the outer shell's following `D`
  (the exit status of the inner shell or of `ssh`) **qualifies and shows a mark**; leaving with
  Ctrl+D sends no `C`, so the outer `D` shows nothing. Both are accepted as-is (the mark reports
  what the stream says).
- **ssh to a shell without integration, tmux, screen, herdr and any program that does not forward
  OSC 133:** nothing arrives from inside, so no mark appears inside; when the program exits, the
  local shell's `D` qualifies (its `C` is still pending) and shows the program's exit status. A
  remote shell or multiplexer that forwards OSC 133 gives marks like a local one.
- **Alternate screen:** the alternate screen never produces a mark by itself; a qualifying `D`
  that arrives while it is active (a program inside a multiplexer forwarding OSC 133) is shown
  like any other, since the mark lies outside the grid (FR-MARK-3).
- The pre-parser and engine order of FR-SH-1 is unchanged.

### FR-MARK-2 Which result (D198)

| Exit status of the qualifying `D` | Mark |
|---|---|
| `0` | OK clip (`mark-ok.json`, the thumbs-up "like") |
| `130` (128 + SIGINT, Ctrl+C) | **none** (owner) |
| `146` (128 + SIGTSTP on macOS) and `148` (128 + SIGTSTP on Linux): a job suspended by Ctrl+Z | **none** (the command did not finish) |
| any other value | fail clip (`mark-fail.json`, the red disc with the X) |

- A genuine `exit 146` or `exit 148` is deliberately also treated as "none" (indistinguishable in
  the stream). `kill -STOP` (145 macOS, 147 Linux) is rare and shows the fail clip.
- 131 (SIGQUIT, Ctrl+\\), 137, 139, 141, 143, 126, 127, negative and above-255 values are
  failures. A program that catches Ctrl+C and exits with its own code shows what that code says.
- The status is what the shell reports in `D` (the last command of a pipeline unless the user
  set `pipefail`).

### FR-MARK-3 Placement and layer (D199)

- **Which pane:** the pane that received the qualifying `D`, when that pane is in the shown tab of
  a window that is visible (not minimised, not occluded, not a hidden hotkey window). Every
  visible pane shows its own mark (splits: one per pane, independently); focus is not required.
  A `D` for a pane that is not visible gives no mark and nothing is queued.
- **Band:** the paper above the pane's first grid row, right part only:
  - normally the top padding (height `window.padding`, 14 pt by default) between the grid and
    whatever is above the pane (tab bar, divider, window edge);
  - for a pane whose sheet reaches the title-bar strip (no tab bar, `desk_margin` 0, the pane at
    the top), the band is the strip **plus** the top padding (about 42 pt), because the right part
    of the strip is empty paper (traffic lights at the left, the title centred). If the drawn
    window title would reach into the mark's box, the band falls back to the top padding only.
    AppKit draws the title and it cannot be measured, so the title is an **estimate**
    (coordinator, WP1e): a box `chars x 7.5 pt + 16 pt` wide, centred on the window, `y` 4..24
    pt; the traffic lights are the box `x` 0..78 pt over the same height. Both obstacles apply
    only in this strip case (`win/mark.rs` `Win::mark_layout`).
  - The tab bar and the traffic lights are never part of a band.
- **Bounds (D237):** two rectangles per clip, measured once with velato over every frame in
  composition units and recorded (`crates/inkterm-render/tests/data/lottie_bounds.json`, as
  FR-LOT-4):
  - **effective opacity** of a layer: its own `ks.o` times the opacities of its shape groups
    and paints (`o` of the `tr` of each enclosing `gr`, and of the `fl`/`st`), **not** multiplied
    by any parent layer's opacity (parenting passes transforms only, as in After Effects; the
    like button's three null layers have `ks.o = 0` and still parent visible layers);
  - **visible bounds:** the union over all frames of the layers whose effective opacity at the
    **final pose** (frame `op - 1`, FR-MARK-6) is >= 0.5. This leaves out layers that fade away,
    such as the fail clip's pulse ring "Circle 1" (50 % opacity, fading to 0 between frames
    41.25 and 55; read from the source keyframes), and null layers;
  - **drawing box:** the union over all frames of every drawn layer (the pulse ring included).
    `k` = drawing box height / visible bounds height, measured on the shipped (baked) files:
    fail about **1.18** (the baked disc "Circle 2" overshoots to 149.6 % at frame 22, the ring
    peaks at 175.8 % at frame 57, both of radius 139.8 units; figures from the 4th review's
    measurement), OK about 1.0; `mark_clips` asserts `k <= 1.4`.
- **Size (D237):** the visible bounds are drawn at height `H`, width by their aspect:
  - **band >= 18 pt** (the top pane under the title strip, about 42 pt; or a padding of 18 pt
    or more): the drawing box stays **inside the band**: `H = min(24 pt, (band - 4 pt) / k,
    32 pt / k)`, vertically centred in the band. `H` never falls below the band rule `D_min =
    max(10 pt, min(18 pt, (band - 4 pt) / k))` (the D199 rule with the clip's `k` in place of the
    artboard's 1.07 pop); at 18 pt and `k <= 1.4`, `H >= 10 pt` always fits.
  - **12 pt <= band < 18 pt** (under a tab bar or a divider with the default 14 pt padding):
    `H = min(24 pt, 32 pt / k)`; the drawing box's top lies 2 pt below the band's top and it
    extends down over the right end of the first grid rows, **below the ink** (it never covers
    the tab bar, title, traffic lights or a divider). Only in this case does a mark lie under
    text. **Accepted low contrast (owner, D236, 2026-11-20):** text over the clip keeps its
    normal ink state (3.5, unchanged by the mark); where that is emissive ink (Y about 0.50) it
    reads at only about 1.05..2.1:1 over the clip's fills, outline, white strokes and red disc,
    and the clip itself keeps the contrast of the FR-MARK-4 table. No plate and no ink override.
  - **band < 12 pt:** no mark.
  - **Narrow sheet:** when the drawing box does not fit inside the sheet sideways (its floored
    origin would lie left of the sheet's left edge), no mark (coordinator, WP1e).
  The 32 pt maximum applies to the whole drawing box, so it always fits its 36 pt atlas slot
  (D238). The same rule frames the OK clip by its whole visible bounds (the button included), so
  its final thumb is about 18 pt tall against the fail disc's 24 pt; the owner kept this size
  (2026-11-20, "Oldugu kimi qalsin").
- **Position (D237):** the drawing box's right edge lies **7 pt** left of the sheet's right edge;
  the visible bounds sit inside it as recorded. The box origin is computed in device px and
  **floored** to whole pixels (it can only move left or up), recomputed every frame from the
  pane rectangle, so resize, split change and scale change move it with the pane.
- **Scrollbar track** (fixes the geometry 3.9 leaves open): 4 pt wide, 2 pt inside the sheet's
  right edge (`R - 6 .. R - 2` pt), spanning the grid's height only (not the band). With the
  7 pt edge and the floored origin the drawing box keeps at least 1 pt to the track at every
  scale, so the two never meet, also when the box extends below the ink.
- **Never under other chrome:** the box never intersects the tab bar, the traffic lights, the
  window title, the scrollbar track or a divider (grid cells only as allowed above, below the
  ink). The search pill sits at the top-right of the focused sheet (3.9): while
  search is open in that pane, no mark is shown there and a running one ends at once.
- **Layer:** in pass B, **above the paper and the wanderer, below the ink**, overlays (banners,
  search pill, scrollbar, quick bar) above it. **Not lit by the lamp:** no `lamp_light`,
  vignette, flicker or paper texture; the final tone/dither step applies as to every pixel.

### FR-MARK-4 The clips (D234; replaces the artboard geometry of D200/D215)

| Result | Shipped asset | Original (owner, `assets/lottie-src/`) | Clip |
|---|---|---|---|
| OK | `assets/lottie/mark-ok.json` | `like button.json` (Bodymovin 5.5.2, 60 fps, 120 frames = 2.0 s, 480 x 608; 6 shape + 3 null layers, 19 fills, 8 strokes, parenting) | a thumbs-up "like" in yellow/orange with white strokes |
| X | `assets/lottie/mark-fail.json` (**baked**, D246) | `Bouncy Fail.json` (Bodymovin 5.7.11, 30 fps, 60 frames = 2.0 s, 512 x 512; 4 shape layers, 4 fills, 2 strokes, 2 trim paths; **8 After Effects expressions** on `o`/`r`/`p`/`s` of "Circle 1" and "Circle 2", driven by the "Bounce & Drop" pseudo-effect `ef` on those layers) | a red disc that bounces in with a fading pulse ring behind it, a white X drawn on by trim paths |

- Drawn by the Lottie layer (WP1d, `docs/specs/lottie.md` FR-LOT-1) in **own-colour mode**:
  the clips keep their own colours (sRGB converted to linear, premultiplied), source-over in
  draw order, no glow, no recolouring (the exception to FR-LOT-3, D235).
- **velato support** (read from the velato 0.12.0 source on docs.rs, 2026-11-20, by the third
  review): trim paths are applied (`apply_trim`), null-layer parenting is evaluated, and every
  stroke of both clips has round caps and round joins (`lc = 2`, `lj = 2`, verified in the source
  JSON), which the capsule pipeline draws exactly. velato **does not evaluate expressions**
  (`x`), so without baking the fail clip's bounce would be lost. Correction (D265): velato 0.12.0
  also panics (`todo!("split rotation")`) on a layer whose `ks` has no `r`, which 7 layers of
  `like button.json` lack; the loader inserts `"r":{"a":0,"k":0}` in memory before parsing
  (the shipped file stays byte-identical; 3D layers get no `r` and fail to load with
  `LottieError::Parse` or `LottieError::Unsupported`, never losing their rotation silently) and wraps only
  parsing in `catch_unwind` (`LottieError::Unsupported`); no other unsupported construct is known in either clip.
- **`mark-ok.json`** is shipped byte-identical to `like button.json` (no expressions, no `ef`;
  verified: 0 `x`, 0 `ef` in the source).
- **`mark-fail.json` is baked offline (D246).** Of the 8 expressions only the scale one is
  active (its "Enable Inertial Bounce" switch is 1: amplitude 0.8, frequency 4, decay 8); the
  `o`/`r`/`p` expressions return their plain value because their enable switches and the global
  switches are 0 (verified in the source `ef` values). The dependency-free Node script
  `scripts/lottie-bake-fail.mjs <source> <output>` (no npm packages, no network, no file access
  beyond its two arguments) evaluates the inertial bounce at every composition frame 0..59 and
  writes the scale of both circles as one linear keyframe per frame, removes **every `x`** and
  **both `ef` arrays**, and leaves the rest of the JSON unchanged. It refuses to run if the source
  sha256 differs or the bounce-back branch is enabled, and self-checks the result against the
  original expression text. The owner's source in `assets/lottie-src/` stays untouched and is
  never committed (git-ignored, FR-LOT-2). `assets/ASSETS.md` ("Lottie (derived)") records the
  source sha256 `cbd7a6b0...943e`, the output sha256 and the exact regeneration command. The
  output must parse with velato (`mark_clips`), which also means velato never sees the `ef`
  entries of type 6 with a bare `"v": 0`.
- **End poses** (read from the source keyframes): the OK clip shows the thumb from frame 0, its
  last keyframe inside the clip is frame 86 (1.43 s), and it is still from there to frame 119.
  The fail clip's disc reaches 140 % at frame 20 (the baked bounce settles within 1 s of that
  key), the X is drawn by its trim paths from frame 26 to 40, and the pulse ring has faded out by
  frame 55. Both clips therefore end on a pose, so FR-MARK-6's 0.3 s end fade applies to both.
- Licence: Lottie Simple License (https://lottiefiles.com/page/license), handled as FR-LOT-2.
  Credits in `assets/ASSETS.md` ("Lottie sources") and NOTICE section 5: "like button" by
  Amanuel G (https://lottiefiles.com/free-animation/like-button-xR8uq6JUKq) and "Bouncy Fail" by
  Crimson Motion (https://lottiefiles.com/free-animation/bouncy-fail-pYm8M0IhXD), the latter
  shipped as a keyframe-baked derivative (D246). The credits are complete; no `TODO(owner)`
  blocks `just check-release` (D232).
- **Contrast (accepted by the owner, D236).** WCAG 2.x contrast ratios, computed from the clips'
  own colours (`c.k` of every fill and stroke in the source JSON) against the peak lit paper of
  SPEC 3.1/3.3 (`#E6C3B5`), the daylight paper of SPEC 3.10 (`#EFE6D6`) and the dark-corner value
  used since the first draft (`#3A2E28`; SPEC 3.1's far corners, about `#332622`, are darker and
  only raise that column); relative luminance `Y` from linearised sRGB:

  | Shape | Colour | Y | Peak lit paper `#E6C3B5` (Y 0.592) | Daylight paper `#EFE6D6` (Y 0.798) | Dark corner `#3A2E28` (Y 0.030) |
  |---|---|---|---|---|---|
  | OK fill | `#FFB139` | 0.530 | 1.11 | 1.46 | 7.24 |
  | OK fill | `#FFD140` | 0.672 | 1.13 | 1.17 | 9.02 |
  | OK fill | `#FFDF79` | 0.754 | 1.25 | 1.05 | 10.04 |
  | OK outline stroke | `#F77E41` | 0.351 | 1.60 | 2.12 | 5.01 |
  | OK strokes, fail X | `#FFFFFF` | 1.000 | 1.64 | 1.24 | 13.11 |
  | Fail disc and ring | `#FF0000` | 0.213 | 2.44 | 3.23 | 3.28 |

  The fail X lies on the disc (white on red 4.00:1), not on the paper. On the dark corner every
  shape reads (>= 3.28:1); on lit paper and in daylight the OK clip fails everywhere (1.05..2.12)
  and the fail disc fails on lit paper (2.44) and barely passes in daylight (3.23).
- **Owner decision (D236, 2026-11-20): no backing plate** ("Altliq olmasin (Recommended)").
  The clips are always drawn in their own colours on the paper, with nothing behind them; the
  low contrast on lit paper and in daylight in the table above is the recorded, accepted
  trade-off. The mark never changes the ink state of any cell (3.5, Q17 and T-CONTRAST are
  unchanged).

### FR-MARK-5 The GPU stroke layer (D201, D230, D238)

A reusable primitive in `inkterm-render` (`stroke.rs`, WGSL in `shaders/stroke.wgsl` and the
pass B composite), shared by the marks (WP1), the wanderer (WP2, Part B) and the M10 corner
actors. Since Amendment 2 the marks are Lottie figures: the Lottie layer (WP1d, `lottie.md`
FR-LOT-1) turns each clip frame into this layer's geometry.

- **Input per figure:** CPU-flattened geometry in device px of the figure's box: stroke segments
  `{a: vec2<f32>, b: vec2<f32>, hw: f32, alpha: f32}` (24 B, colour per draw), fill fans
  (8 B per vertex, WP1c) and, for the wanderer only, one clip (FR-WGPU-2). A mark has fills
  and strokes (OK clip 19 fills and 8 strokes; fail clip 4 fills and 2 trimmed strokes).
- **Buffers (per window, persistent, D230, D238):** one instance buffer of **6144** segments
  (144 KiB) and one fan buffer of **8192** vertices (64 KiB), split into fixed ranges:

  | Range | Instances | Fan vertices |
  |---|---|---|
  | Region 0: the wanderer or one corner actor (never both in one frame, FR-LOT-5) | 0..4095 (4096) | 0..4095 (4096) |
  | Marks: 7 fixed per-slot sub-ranges, slot `k = 1..7` | `4096 + (k - 1) x 292`, 292 each | `4096 + (k - 1) x 585`, 585 each |

  Estimates at the largest drawing box (32 pt, scale 2, flattening tolerance 0.15 px): OK clip
  about 19 fills x 18..22 vertices (about 360..420 vertices) and at most about
  200 stroke segments; fail clip about 4 fills (about 100 vertices) and 2 short strokes. The
  love cat's estimate (3.2k vertices, FR-LOT-1) fits region 0. `mark_clips` asserts the measured
  maximum over every frame stays at least 1.25x below the per-slot caps of 292 instances, 585
  fan vertices and 64 draws, i.e. at most 233 instances, 468 fan vertices and 51 draws per mark
  (the OK clip has 46 draws: 19 fills x 2 + 8 strokes); a miss is reported to the coordinator and nothing is changed
  (options: a coarser tolerance for marks, or a larger fan buffer, by a new decision).
  Created on the first figure and kept for the window's life, never reallocated; each frame
  does one `queue.write_buffer` per buffer spanning the used slots, gaps zero-filled and not
  read that frame (D238). A figure that would exceed its cap draws nothing new, logs once and
  fails a debug assertion; its box is then hidden only when its slot is stale or has no
  recorded frame, otherwise the slot's last recorded frame stays shown.
- **Parameter buffer (D247):** the per-pass/per-draw uniform `Params` (7 x `vec4<f32>`) live in
  one buffer with dynamic offsets (stride 256 B), allocated once at creation for the fixed
  worst case and never reallocated or grown at run time: `PARAM_SLOTS = (REGION0_DRAWS 384 +
  8) + 7 x (MARK_SLOT_DRAWS 64 + 8) = 896` slots (8 = coverage, six blur and combine passes per
  region), `896 x 256 B = 224 KiB` per window (`crates/inkterm-render/src/stroke.rs`
  `PARAM_SLOTS`, `PARAM_BUFFER_BYTES`, with a compile-time assertion).
- **Opaque Lottie strokes (D248):** the source-over capsule draw (D230) is one instanced draw
  per stroke shape, so a translucent stroke would double-blend where its capsules overlap at
  round joins. Lottie strokes must therefore be opaque: stroke paint opacity 1 and layer and
  group opacity 1 while the stroke is drawn (`lottie_features` asserts it for every shipped
  file; all five current sources comply, verified by the WP1c review). The mark's fade is
  unaffected: it is applied in pass B through `FigBox.colour.a` (`c.a`).
- **Coverage pass:** each stroke segment is an instanced quad (4 vertices, grown by `hw + 1 px`);
  the fragment evaluates the capsule distance `d` (px) to the segment minus `hw`, coverage
  `cov = clamp(0.5 - d, 0, 1) * alpha` (1 px analytic AA, all in device px), into a premultiplied
  `Rgba8Unorm` scratch target, 4x MSAA with a `Depth24PlusStencil8` attachment (stencil for fill
  fans and the wanderer's clip), resolved to a single-sample scratch. Two capsule pipelines:
  - **max-blend runs (wanderer only, FR-WGPU-3):** a run of strokes of one alpha is drawn with
    `BlendOperation::Max` on all four channels; premultiplied white is `(a, a, a, a)`, so max
    never double-blends at joins;
  - **source-over (Lottie figures: marks and corner actors, D230):** each stroke shape is one
    instanced draw in draw order, so a stroke over a fill covers it.
- **Glow (wanderer only):** `out = a + g * blur(a) * (1 - a)` with a separable box blur of
  radius `r`, three passes (6 separable passes ping-ponging between two single-sample `R16Float`
  scratch textures), then a combine pass writing the figure into its atlas region; the M8
  constants (`g = 0.4`, `r = 2 pt`). Marks and corner actors have **no glow** (D235, FR-LOT-3):
  coverage, then one combine pass into the region.
- **Figure atlas (D238):** one `Rgba8Unorm` texture per window, bound at `@binding(6)` (renamed
  `figure_tex`), holding up to **8 figure regions**. Layout: region 0 (the wanderer's box,
  FR-WAN-6, `W0 x H0` px, also used by a corner actor) at (0, 0); regions 1..7 are square mark
  slots of side `S = ceil((32 pt + 2 x 2 pt) x scale)` px in one row below it at
  `((k - 1) S, H0)`; atlas size `max(W0, 7 S) x (H0 + S)` (at scale 2: `W0 = 224`, `H0 = 336`,
  `S = 72`, so 504 x 408 px, about 820 KB). Created when the first figure of the window starts
  and released when the last active figure ends (as M8 releases its bitmap); the 1x1
  transparent stand-in is bound meanwhile. Until WP2 lands, region 0 is still filled by the M8
  CPU upload (`write_texture` into the region); the M8 bitmap already contains the fade, so
  `FigBox` 0 `colour.a` stays 1 while the CPU upload is used (then `paper * (1 - t.a) + t.rgb`
  equals M8's composite exactly).
- **Composite (pass B):** `Post` replaces `wan`/`wan_pane` with `fig: array<FigBox, 8>` and
  `fig_count: vec4<u32>` (count, unused x3), where
  `struct FigBox { dst: vec4<f32>, src: vec4<f32>, colour: vec4<f32>, params: vec4<f32> }`
  (64 B; `dst` = box origin and size in window device px; `src` = atlas region origin and size in
  px; `colour` = linear RGB and the alpha factor; `params` = pane slot, unused x3). For a pixel
  inside a `dst` of its own pane slot, `t = textureLoad(figure_tex, src.xy + (p - dst.xy))`
  (no sampler; `dst` and `src` have equal size), `paper = paper * (1 - t.a * c.a) +
  c.rgb * t.rgb * c.a` (`t` premultiplied). What the atlas holds (D230): the mark clips their
  own premultiplied linear colours with `c = (1, 1, 1, alpha factor)`; the
  wanderer's white runs and the M8 upload `t.rgb = t.a`; the M10 corner actors grey tones with
  `c = (1, 1, 1, 0.90)`. Boxes are applied in index order (region 0 first, then marks).
  `fs_fixture` gets the same `Post` layout. Zero boxes cost one branch per pixel.
- **Encoding:** the coverage (and, for the wanderer, glow) and combine passes go into the
  frame's existing command encoder before pass B; no extra submit, no CPU wait. A mark's region
  is rendered on every drawn clip frame (30 per second, FR-MARK-6) and when its box or the scale
  changes; the end fade changes only `FigBox.colour.a`.
- **Look:** FR-MARK-4 (own-colour Lottie clips, no glow, D235). The white-or-ink contrast rule
  D202 no longer applies to marks; contrast is the D236 flag.

### FR-MARK-6 Lifecycle (D239; replaces the timeline of D203/D215)

Per pane, at most one mark. `t = 0` is when the qualifying `TermEvent` is handled.

- **Play once at the clip's own length** (2.0 s for both), **drawn at 30 frames per second for
  both clips** (D241; never above the display rate): each drawn frame samples the composition at
  the fractional frame `min(t x fr, op - 1)`, so the last drawn frame is clamped to frame
  `op - 1` (119 OK, 59 fail), the **final pose**; the OK clip's keyframes are at 60 fps, the
  fail clip's at 30 fps, so the OK clip keeps its timing with half its source frames (its motion is slow and still from
  frame 86). At most 61 drawn frames per mark.
- **End:** a clip that does not end clean (its last frame still shows content - both shipped
  clips end on their final pose, FR-MARK-4) fades its last **0.3 s** (alpha factor 1 -> 0, smoothstep); a
  clip whose last frame is empty simply ends. The box is removed with the last frame; then idle.
- **Latest wins:** a new qualifying `D` in a pane with a running mark replaces it and starts the
  new clip at its frame 0. At most one restart per 0.25 s per pane: further `D`s in that window
  coalesce and the latest is shown when it ends, also when it is of the same kind as the running
  mark (the clip restarts at frame 0 at the window end; coordinator, WP1e). A `D` that shows
  nothing leaves a running mark alone.
- **Never blocks typing:** the mark takes no input, focus or time from the input path; typing
  and output do not end it.
- **Ends at once (no fade):** the pane closes, its tab is no longer shown, the window is
  minimised, occluded or hidden (hotkey window hide included), search opens in that pane, the
  band becomes too small, plain mode turns on, `effects.result_mark` turns off by live reload; a mark beyond the 7 figure slots (MARK_SLOTS) ends at once; one warning is logged per window (admit_mark (crates/inkterm-app/src/win/mark.rs)).
- **Moves with the pane:** resize, split change, font zoom and scale change recompute the box;
  the clip time is unchanged.
- **Reduce Motion (D240):** a single static frame, the clip's **final pose** (frame `op - 1`),
  shown for 1.0 s: full opacity for 0.7 s, then a 0.3 s fade (an opacity change only). Changes
  apply to the next mark.
- **Love cat (M10, D226):** after an exit-0 command of at least 30 s the love cat replaces the
  OK clip (one corner actor at a time; fallback to the OK clip when it cannot show).

### FR-MARK-7 Configuration, switches and Settings (D205)

```toml
[effects]
result_mark = true               # a small mark at the top-right of a pane when a command
                                 # finishes (OSC 133 shell integration); off in plain mode
```

- Global (not in profiles), live reload. Independent of `effects.enabled`, `effects.wanderer`
  and `shell_integration.prompt_marks`.
- Off in plain mode (one running ends at once). Reduce Motion: the final pose for 1 s. Daylight:
  kept, own colours, no plate (D236, accepted low contrast). **Hotkey window:** shown like in any window; ends at once when it hides.
- Settings: the group "Shell integration" (Advanced section), a toggle directly below
  "Notify when a command takes longer than": label "Show a mark when a command finishes", key
  `effects.result_mark`, hint "Needs shell integration". Covered by `set_every_key_is_placed`.

### FR-MARK-8 Accessibility (D206)

- No VoiceOver announcement and no accessibility element in this milestone: VoiceOver is out of
  v1 (Q7), the status is readable in the terminal, and FR-SH-2 reports long commands. Revisit
  with Q7; the hook point is the qualifying-`D` handler.
- Increase Contrast: own colours at full opacity, no plate (owner, D236); the mark does not
  change the ink state.

### FR-MARK-9 Cost (D241; replaces D207)

| Item | Budget |
|---|---|
| Idle (no mark, no wanderer) | 0 frames, no timer, no buffer or atlas write; SPEC 9 idle rows unchanged |
| Frames per mark | 30 drawn frames per second for both clips (FR-MARK-6): at most 61 per mark (2.0 s), never above the display rate, plus one window frame without the figure that removes the box (WP1e: 61 + 1 measured); Reduce Motion: 1 frame plus the fade frames (at most 10 at 30 fps) |
| GPU | <= 0.15 ms per mark frame at 2x (fill + stroke passes + composite), 0 ms on frames without a figure; gated by the GPU-time bench (per-process AGX counter, D262); timestamp queries stay a separate signal |
| CPU | the mark's own code (velato evaluate + flatten + buffer writes + encode) <= 0.30 ms per frame in a tight loop at 2x; the whole-window cost per mark (median of 5 rounds alone, release, hidden, minus a no-mark baseline; pass A/B and present included) target **<= 150 ms per OK mark**, about 2.5 ms per drawn frame over 61 frames (the own code at the in-app factor of 4-5 seen for the wanderer, D195, is about 1.2-1.5 ms of it). The gate value is set from the WP1d measurement and re-measured after WP1d; the target is raised only by a new decision, never by the builder. WP1e (2026-11-20): `just bench-mark` (`mark_cost`) gates the median of 5 rounds at 150 ms, measured median 141 ms; the own flatten measured about 0.023 ms per frame (OK) and 0.0017 ms (fail) |
| Memory | the M9 buffers per window, kept: instances and fans 208 KiB plus the fixed parameter buffer 224 KiB (D247), 432 KiB in all, never reallocated; the atlas and scratch targets per window, created at the first figure, released when the last figure ends; parsed clips kept for the process life |

## 3. Tests (suite T-MARK)

| Test | What |
|---|---|
| `mark_cycle` (engine) | `A B C D;0` -> `ran = true`; `A B D;0` -> `ran = false`; `D` without status -> no mark; a second `D` for the same `C` -> nothing; nested, explicit: outer `C`, inner `A B C D;0` (mark), inner `A B`, then the `exit` variant `C` + outer `D;0` (mark) and the Ctrl+D variant outer `D;0` without `C` (none); works with `prompt_marks = false`. |
| `mark_classify` | 0 OK; 130, 146, 148 none; 1, 2, 126, 127, 131, 137, 139, 141, 143, 145, 147, 255, -1, 256 X. |
| `mark_pty_real` | Real PTY through the real engine and the app's mark driver (fake clock, no window), with zsh (a temp `ZDOTDIR` whose `.zshenv` sets `no_global_rcs` and whose `.zshrc` only sources the shipped script), `/bin/bash` 3.2 (`--noprofile --rcfile <rc sourcing only the script> -i`) and, when installed, Homebrew bash >= 4.4 (PS0 path) and fish (skipped when absent, reported as skipped): `true` -> OK; `false` -> X; `sh -c 'kill -INT $$'` -> none; empty Enter -> none; `exit 3` in a nested `sh` -> X. No job-control (Ctrl+Z) case in the PTY test; 146/148 are covered by `mark_classify`. |
| `mark_debounce` | Fake clock: qualifying `D`s 0.1 s apart -> one restart, the latest clip shown when the 0.25 s window ends; 0.4 s apart -> two clips; a 130 in between leaves the running mark. |
| `mark_lifecycle` | FR-MARK-6: plays 2.0 s, 30 drawn frames per second for both clips at fractional composition frames `t x fr` (at most 61 frames per mark), the last 0.3 s fade, every end-at-once event, Reduce Motion (final pose, 0.7 s + 0.3 s fade), live reload off, plain mode, the love-cat replacement and its fallback. **Deferred (WP1e):** the window-level rows are not run through a window: live reload off and plain mode are covered at driver level only (the `Gate` rows of `mark_lifecycle` in `crates/inkterm-app/src/mark.rs`, `MarkDriver::set_gate`); the love-cat replacement and its fallback wait for M10. |
| `mark_layout` (property) | `window.padding` 0..100, font sizes 8..36, scale 1/2, splits, tab bar on/off, title strip with short and long titles, search open, both clips (their `k`): band >= 18 pt -> the drawing box inside the band, centred, `H = min(24, (band - 4) / k, 32 / k)` pt and `H >= D_min`; 12 <= band < 18 pt -> `H = min(24, 32 / k)` pt, top 2 pt below the band top, extending below the ink; the drawing box never above 32 pt; right edge 7 pt in with a floored origin, at least 1 pt clear of the scrollbar track at scale 1 and 2; never intersecting the tab bar, the traffic lights, the title, the scrollbar track or a divider; no mark when the band is below 12 pt. |
| `mark_clips` | Both shipped clips parse with velato (the baked `mark-fail.json` included); their features match FR-MARK-4 (round caps and joins, trims, parenting); **no `x` key and no `ef` array anywhere** in either shipped file (also part of `lottie_features`); recorded visible bounds and drawing boxes equal a fresh measurement and `k <= 1.4`; the measured instance, fan-vertex and draw maxima over every frame at the 32 pt drawing box, scale 2, stay 1.25x below the per-slot caps (FR-MARK-5); sha256 match `assets/ASSETS.md`; deterministic geometry hash at composition frames 0, 30, 60, 119 (OK) and 0, 15, 30, 59 (fail). |
| `mark_fail_bake` | When `assets/lottie-src/Bouncy Fail.json` is present (it is never committed): its sha256 matches ASSETS.md, and running `scripts/lottie-bake-fail.mjs` on it into a temp file gives bytes equal to the committed `assets/lottie/mark-fail.json`. Skipped, not failed, when the source or `node` is absent (reported as skipped). |
| `mark_contrast` (unit) | The FR-MARK-4 contrast table recomputed from the clips' colours (2 decimals), kept as the record of the accepted trade-off (D236); the mark never changes a cell's ink state (ink-state map identical with and without a mark). This half holds by construction (coordinator, WP1e): the mark is a pass B layer with no access to a cell's ink state, so there is no runtime comparison. |
| `stroke_layer` (unit, headless) | Capsule AA: a horizontal segment's coverage profile; max blending (wanderer runs): two overlapping segments of one figure give coverage 1, not 1.88; source-over capsules (Lottie): a dark stroke over a light fill stays dark; glow extent within `3r`; atlas region placement; `FigBox` layout matches WGSL (size 64, offsets). |
| T-GOLD `mark_ok_mid`, `mark_fail_mid`, `mark_ok_end` | Single top pane, lamp theme, dark top-right: the OK clip at 1.0 s, the fail clip at 1.0 s, the OK clip's final pose (Reduce Motion frame). In `crates/inkterm-render/tests/t_stroke.rs`. |
| T-GOLD `mark_lit`, `mark_split_tabbar` | The fail clip on lit paper (the accepted D236 case, no plate); two panes with the tab bar shown, a mark in each (24 pt extending below the ink). `mark_lit` in `t_stroke.rs`, `mark_split_tabbar` in `t_multipane.rs`. |
| `mark_idle` | Hidden real-path e2e (`crates/inkterm-app/tests/mark_e2e.rs`, `just e2e-mark`, `--features e2e-hooks`, hook `INKTERM_MARK_E2E`): the shell prints `C` then `D;0`, three seconds later `C` then `D;1`; stderr reports each mark's start and end; each lasts about 2.0 s (1.9..2.6 s) with 40..61 drawn frames (frames may be skipped under load, never invented); after the last end at most one window frame (the removal frame) over more than 5 s of quiet. No deadline armed when idle: `MarkDriver::deadline` is `None` (unit test `deadline_follows_the_frame_slots`). |
| T-BENCH `mark_gpu`, `mark_cost`, `mark_cpu` | FR-MARK-9 rows: `mark_cost` in `crates/inkterm-app/tests/mark_cpu.rs` (`just bench-mark`: hidden release binary, 5 rounds, median against 150 ms); `mark_gpu` and `mark_cpu` in `t_stroke.rs` (`just bench-stroke-gpu`). |
| `hook_guard` | The default release build contains no mark e2e hook. |
| Settings | `set_every_key_is_placed` covers `effects.result_mark`. |

Captures: offscreen captures of both clips (mid, final pose, lit paper, split) go to the
coordinator before the owner sees them.

## 4. Decisions (Part A rows for `docs/DEVIATIONS.md`)

| # | Section | Decision | Reason | Status |
|---|---|---|---|---|
| D197 | FR-MARK-1 | The mark comes only from a qualifying OSC 133 `D` (a `C` since the latest `A`, a parsable status); `CommandFinished` gains `ran`; never inferred; nested shells and ssh: inner `D`s qualify, the outer `D` qualifies after `exit` (it sent `C`) and not after Ctrl+D; tmux, herdr, alt-screen programs give marks only when OSC 133 reaches the pane. | Owner: no guessing; empty Enter excluded for every integration. | Owner + coordinator (2026-11-19) |
| D198 | FR-MARK-2 | 0 OK; 130 (Ctrl+C) and 146/148 (Ctrl+Z on macOS/Linux, also a genuine exit 146/148) none; every other status X. | Owner rule for Ctrl+C; a suspended job did not finish; mainstream: non-zero is failure. | Coordinator default (2026-11-19) |
| D199 | FR-MARK-3 | Each visible pane, its own mark in the band above its grid (top padding; strip + padding for the top pane under the title bar), `D = min(18, (band - 4) / 1.07)` pt raised to 10, none below a 12 pt band; right edge 6 pt in; scrollbar track 4 pt, 2 pt in, grid height only; above paper and wanderer, below ink and overlays; unlit; ends while search is open there. | Owner: top-right inside the padding, per pane, never over scrollbar or tab bar; readable size where room allows. | Coordinator (2026-11-19); size, position and edge amended by D237 (2026-11-20) |
| D200 | FR-MARK-4 | Geometry from the coordinator's artboard (48-unit viewBox, OK hand = circle + 5 paths, circle-X = circle r17 + 2 diagonals, stroke 2.4 units), fixed flattening (12 per cubic, 48 per circle), a 1x/2x preview gate before goldens (D215). | Review: the first hand merged into a blob at 12 pt. | Coordinator (2026-11-19); superseded by Amendment 2 (D234..D241) |
| D201 | FR-MARK-5, 5.6 | Shared GPU stroke layer: CPU flattening into persistent per-window buffers (6144 segments with a mark range, 4096 fan vertices; fan buffer superseded by D230), instanced capsule SDF with 1 px AA and max blending into a 4x MSAA scratch with stencil, GPU 3-pass box-blur glow, a per-window figure atlas of 8 regions at `@binding(6)` (`figure_tex`), `Post.fig: array<FigBox, 8>` (64 B each) replacing `wan`/`wan_pane`, shared with `fs_fixture`; same encoder before pass B. | Owner: GPU geometry; one primitive for marks and the wanderer (D196). | Owner + coordinator (2026-11-19); Lottie figures source-over without glow (D230, D235), buffer split D238 |
| D202 | FR-MARK-5 | Contrast rule: white or ink by the higher WCAG ratio against the on-screen (floored) paper luminance at the box centre; daylight and Increase Contrast always ink; fixed per mark. | Review: a fixed threshold on pre-floor light misjudges lit paper. | Coordinator (2026-11-19); superseded by Amendment 2 (D234..D241) |
| D203 | FR-MARK-6 | Artboard keyframes (1.78 s: pop to 1.062 by 0.178 s, settle by 0.285 s, hold to 1.193 s with no frames, fade to 1.78 s, CSS cubic-bezier(0.2, 0.8, 0.2, 1) per segment; D215); latest wins with a kind swap (one extra frame) within 0.25 s; end at once on close, hide, search, plain mode, switch off. | Owner: about 1.2 s, soft in and out, never blocks typing. | Owner + coordinator (2026-11-19); superseded by Amendment 2 (D234..D241) |
| D204 | FR-MARK-6 | Reduce Motion: no pop, static show, the same fade. | Owner request. | Owner + coordinator (2026-11-19); superseded by Amendment 2 (D234..D241) |
| D205 | FR-MARK-7 | `effects.result_mark = true`, global; off in plain mode; on in the hotkey window and in daylight (own colours since Amendment 2, the D236 flag; the former "ink" variant went with D202); Settings row under Advanced > Shell integration, below "Notify when a command takes longer than". | Owner default on; next to the other OSC 133 options. | Coordinator default (2026-11-19); daylight wording updated by Amendment 2 (2026-11-20) |
| D206 | FR-MARK-8 | No VoiceOver announcement and no accessibility element (Q7); revisit with Q7. | Out of v1; the status is already readable. | Coordinator default (2026-11-19) |
| D207 | FR-MARK-9 | Budgets: 0 idle frames and timers; 0 frames in hold (1 for a swap); at most 38 frames per mark; GPU <= 0.10 ms per mark frame at 2x; CPU <= 50 ms per mark (median of 5); own CPU <= 0.05 ms per frame. | No idle cost; GPU path. | Proposed: builder (2026-11-19); superseded by Amendment 2 (D234..D241) |
| D208 | FR-MARK-9, T-MARK | `e2e-hooks` gains a mark hook (none in default builds, `hook_guard`); `just e2e-mark`, `just bench-mark`. | Same real-path pattern as the wanderer. | Proposed: builder (2026-11-19); built in WP1e (2026-11-20): `INKTERM_MARK_E2E` behind `e2e-hooks`, `just e2e-mark` and `just bench-mark` as `full` stages (D251) |
| D215 | FR-MARK-4, FR-MARK-6, FR-MARK-9 | Amendment from the coordinator's artboard (2026-11-20): final geometry in its 48-unit viewBox with cubic paths (150 / 50 segments), stroke 2.4 units; its timing (1.78 s keyframes, CSS cubic-bezier(0.2, 0.8, 0.2, 1)) replaces the 1.6 s timeline; at most 38 frames per mark; mark buffer range 2048 segments (instance buffer 6144); the 18/10 pt size rule approved by the owner. | The artboard is the approved design; the owner approved the size rule. | Owner + coordinator (2026-11-20); superseded by Amendment 2 (D234..D241) |
| D230 | M9 FR-MARK-5, FR-WGPU-2 | M9 amendment: the FigBox composite uses the atlas colour (`c.rgb * t.rgb * c.a`, identical for white figures and the M8 upload); the fan buffer is 8192 vertices; Lottie figures (mark clips and corner actors) use a source-over capsule pipeline without glow (max-blend runs stay for the wanderer only); corner actors use region 0's ranges and may use up to 384 draws per frame; the range split is D238. | Grey tones and own colours need occlusion; the love cat's fill count. | Coordinator (2026-11-20) |
| D234 | FR-MARK-4 | The marks are the owner's Lottie clips `like button.json` (OK, shipped byte-identical as `assets/lottie/mark-ok.json`) and `Bouncy Fail.json` (X, shipped as the baked `assets/lottie/mark-fail.json`, D246), drawn by the M9 Lottie layer; the artboard stroke geometry, its glow and timing are dropped. | Owner change (2026-11-20). | Owner (2026-11-20) |
| D235 | FR-MARK-4 | The mark clips keep their own colours (sRGB to linear, premultiplied, source-over, no glow), the exception to FR-LOT-3. | Owner choice. | Owner (2026-11-20) |
| D236 | FR-MARK-4, FR-MARK-3, FR-MARK-8 | **No backing plate**: the clips are always drawn in their own colours on the paper, nothing behind them, and the mark never changes the ink state of any cell (3.5, Q17 and T-CONTRAST unchanged). The recomputed WCAG table is the recorded, accepted trade-off (peak lit `#E6C3B5`: OK clip 1.11..1.64, fail disc 2.44; daylight `#EFE6D6`: OK 1.05..2.12, disc 3.23; dark corner `#3A2E28`: all >= 3.28; text in emissive ink over the clip in the 12..18 pt band case about 1.05..2.1:1). The proposals considered and rejected: a 35 % ink plate (1.02..2.40:1, wrong), an ink plate of >= 0.948 / 0.961 alpha, an opaque `#3A2E28` plate with emissive ink forced under it. | Owner's choice: the clips stay as he made them; a plate would have overridden Q17. | **Owner (2026-11-20): "Altliq olmasin (Recommended)"** |
| D237 | FR-MARK-3 | Framing by recorded **visible bounds** (layers whose effective opacity - own `ks.o` times shape-group and paint opacities, not inherited from parents - is >= 0.5 at the final pose `op - 1`, over all frames; the fail clip's fading pulse ring excluded) inside a recorded **drawing box** (all drawn layers; `k` = their height ratio, about 1.18 for the baked fail clip, asserted <= 1.4); band >= 18 pt: the box inside the band, centred, `H = min(24, (band - 4) / k, 32 / k)` pt, never below `D_min = max(10, min(18, (band - 4) / k))` pt; 12..18 pt band: `H = min(24, 32 / k)` pt, top 2 pt below the band top, extending below the ink with the accepted low contrast (D236); the whole drawing box <= 32 pt; right edge 7 pt in, origin floored to whole px (>= 1 pt clear of the scrollbar track `R-6..R-2`). | Owner: band rule as minimum, a maximum so it does not cover much text; review: the fading ring shrank the disc, px rounding could touch the track, a box under text. | Owner + coordinator (2026-11-20); bounds, band >= 18 pt rule and 7 pt edge: coordinator after the third and fourth reviews (2026-11-20); WP1e (2026-11-20): the title is an estimate (`chars x 7.5 pt + 16 pt` centred, `y` 4..24 pt, traffic lights 0..78 pt, strip case only) and a sheet too narrow for the box gives no mark (coordinator); the OK clip's final thumb about 18 pt against the fail disc's 24 pt kept by the owner ("Oldugu kimi qalsin") |
| D238 | FR-MARK-5 | Mark atlas slots 7 x `ceil(36 pt x scale)` px (atlas 504 x 408 px at scale 2); buffer split: region 0 (wanderer or one corner actor) instances 0..4095 and fan vertices 0..4095, marks instances 4096..6143 and fan vertices 4096..8191 in 7 fixed per-slot sub-ranges (292 instances, 585 vertices each); per mark at most 64 draws; one `write_buffer` per buffer spanning the used slots, gaps zero-filled and not read that frame; measured maxima 1.25x below (<= 233 instances, 468 vertices, 51 draws; the OK clip has 46 draws), a miss goes to the coordinator. | Fits the 32 pt maximum plus margin; seven OK clips (about 19 fills each) and a corner actor fit the 8192 vertices. | Proposed: builder (2026-11-20); buffer split added after the third review; write rule after the WP1c review (2026-11-20) |
| D239 | FR-MARK-6 | Each clip plays once at its own length (2.0 s), drawn at 30 frames per second for both clips at fractional composition frames clamped to `op - 1` (the final pose) (D241), the last 0.3 s fades when it ends on a pose (both shipped clips do); latest wins with at most one restart per 0.25 s per pane; end at once as before. | Owner timing; 30 fps keeps the per-mark CPU within its target. | Owner (2026-11-20); 30 fps sampling of the OK clip: coordinator (2026-11-20); WP1e: a coalesced `D` of the same kind also restarts the clip at the window end (coordinator, 2026-11-20) |
| D240 | FR-MARK-6 | Reduce Motion: the clip's final pose for 1.0 s (0.7 s full, 0.3 s fade). | Owner request. | Owner (2026-11-20) |
| D241 | FR-MARK-9 | Budgets: at most 61 drawn frames per mark (30 fps for both clips); GPU <= 0.15 ms per mark frame at 2x; own CPU <= 0.30 ms per frame; whole-window CPU target <= 150 ms per OK mark (about 2.5 ms per drawn frame), gate value set from and re-measured after WP1d; the target is raised only by a new decision. | Lottie clips animate for their whole length; the 60 fps OK clip (121 frames, about 1.35 ms own code per frame in-app) did not fit 150 ms. | Proposed: builder (2026-11-20); 30 fps and the re-measure rule: coordinator after the third review (2026-11-20); WP1e: `just bench-mark` gates the median of 5 rounds at 150 ms, measured 141 ms (2026-11-20) |
| D246 | FR-MARK-4, FR-LOT-2 | `mark-fail.json` is derived from `Bouncy Fail.json` offline by the dependency-free `scripts/lottie-bake-fail.mjs <source> <output>`: the one active expression (inertial bounce on the scale of both circles) is baked into one linear keyframe per frame 0..59, every `x` and both `ef` arrays are removed, the rest is unchanged; the source stays untouched and uncommitted; source and output sha256 and the regeneration command are in `assets/ASSETS.md`; tests: no `x`/`ef` in any shipped file, velato parses the output, and the committed file equals a fresh bake when the source is present (skipped otherwise). The loader cat keeps its own Rust normaliser (D217). | velato 0.12 ignores expressions, so the bounce would be lost; a baked file is deterministic and needs no expression engine. | Coordinator (2026-11-20) |
| D247 | FR-MARK-5, FR-MARK-9, FR-WGPU-2 | The stroke layer's parameter buffer is fixed: allocated once at creation for `PARAM_SLOTS = (384 + 8) + 7 x (64 + 8) = 896` slots of 256 B (dynamic-offset stride) = 224 KiB per window, never reallocated; the FR-MARK-9 memory row counts it (208 KiB + 224 KiB). | The WP1c review found the buffer growing at run time. | Coordinator (2026-11-20, WP1c review) |
| D248 | FR-MARK-5, FR-LOT-1 | Lottie strokes must be opaque (stroke paint opacity 1, layer and group opacity 1 while stroking); `lottie_features` asserts it for every shipped file; the mark fade stays in pass B (`c.a`). | The source-over capsule draw (D230) is one instanced draw, so a translucent stroke double-blends at round joins; all five current sources comply. | Coordinator (2026-11-20, WP1c review) |

## 5. Merge map (Part A)

- 1.1 change log: the M9 entry names the Lottie clips (Amendment 2).
- 3.9 Chrome: a pointer to the result mark band and the scrollbar track geometry (FR-MARK-3).
- 3.11: Reduce Motion shows the clip's final pose for 1.0 s (0.7 s, then a 0.3 s fade, D240);
  plain mode turns the mark off.
- 4.7 Shell integration: FR-SH-1 note that `CommandFinished` carries `ran` (D197).
- 4.12 Effects: a sub-part "Result mark" with FR-MARK-1..9 as amended (pointer to this annex).
- 5.1 / STACK.md / NOTICE: the D228 crates (velato 0.12.0 and its dependencies) arrive with
  **M9 WP1d** (the Lottie layer), no longer with M10; `assets/ASSETS.md` "Lottie (derived)" for
  `mark-fail.json` (D246); `.gitignore` gains `assets/lottie-src/`.
- 5.6: the stroke layer passes before pass B; binding 6 becomes `figure_tex` (the figure atlas);
  `Post.fig` replaces `wan`/`wan_pane`; marks are source-over Lottie figures without glow.
- 7: `effects.result_mark` in `[effects]`; header comment "letter fall, wanderer and result mark".
- 9: the FR-MARK-9 rows (D241).
- 10: suite T-MARK.
- 11: the "M9 - Result mark and GPU stroke layer" heading with WP1a..WP1e (WP1a engine and
  driver, done; WP1b stroke layer core; WP1c fill layer; WP1d Lottie layer, `lottie.md` FR-LOT-1,
  -2, -9; WP1e result mark clips) and WP2.
- `docs/specs/settings-window.md`: the Shell integration row.
- `docs/DEVIATIONS.md`: D197..D208 (D200, D202..D204, D207 superseded), D215 (superseded), D230,
  D234..D241, D246..D248.

---

# Part B - Wanderer on the GPU (WP2 of M9)

Owner decision (relayed by the coordinator on 2026-11-19): move the wanderer to the GPU stroke
pipeline of FR-MARK-5, remove the tiny-skia CPU raster, and drop the tiny-skia dependency if
nothing else uses it. This un-defers D196 (resolved by D209..D214). Runs **after** WP1 (the
result mark and the stroke layer).

## 6. Functional requirements

### FR-WGPU-1 Scope and what stays (D209)

- Unchanged from M8: FR-WAN-1..5 and FR-WAN-7 (timeline, 24 fps, where he appears, the
  scheduler including D195's 60 s start-to-start minimum, lifecycle, config), the geometry port
  (`wanderer.rs` `Figure`: ops of strokes and fills in figure units with transforms, dots, the
  one clip), the e2e hook and the hidden real-path tests. Only how a `Figure` becomes pixels
  changes.
- Layer and composite unchanged (FR-WAN-6, D189): above the paper, below the ink, unlit, the
  pane's sheet as scissor, splits and clipping as in M8. The figure reaches pass B through
  region 0 of the figure atlas (`@binding(6)`, `FigBox` 0, FR-MARK-5), now written by the GPU
  (FR-WGPU-3) instead of the M8 CPU upload.
- Removed at the end of the WP: `crates/inkterm-render/src/wanderer/raster.rs` (tiny-skia
  stroke/fill, CPU box blur, bitmap upload) and the direct `tiny-skia` dependency
  (`Cargo.toml` workspace row, `inkterm-render` row, STACK.md row, NOTICE/deny entries that
  exist only for it). The lock-file entry may stay because `sctk-adwaita` (Linux only) still
  pulls it (D190); `cargo tree -i tiny-skia` on macOS targets must then be empty.

### FR-WGPU-2 Tessellation on the CPU, drawing on the GPU (D210)

- Each 24 fps frame the CPU flattens the `Figure` and writes, into **persistent per-window
  buffers** (the wanderer range of FR-MARK-5): quadratics in 16 steps (as the recorded vectors,
  D193; M8's tiny-skia stroked them exactly), arcs in **64 steps per turn** (as M8's raster,
  `raster.rs` `ARC_STEPS_PER_TURN`; the vectors use 32). Measured from the vectors: 1691 stroke
  segments per frame at 16-step flattening.
  - **Stroke instances:** one instance per flattened segment `{a: vec2, b: vec2, hw: f32,
    alpha: f32}` in box device px (24 B); drawn as an instanced capsule quad (4 vertices, the
    quad grown by `hw + 1 px`); the fragment evaluates the capsule SDF, giving round caps and
    round joins (consecutive segments overlap in their round ends) with 1 px analytic AA.
  - **Dots** (the thought dots, unclipped fills in M8): zero-length capsules (`a = b`,
    `hw` = the dot radius) in the instance buffer, so their edges are analytic, not MSAA.
  - **Fill fans:** per fill op, a triangle fan from its first point over its flattened outline
    (8 B per vertex), drawn twice. Stencil states (bits 0..6 = winding, bit 7 = clip):
    - fill stencil pass: no colour write; front faces `IncrementWrap`, back faces
      `DecrementWrap`, `write_mask 0x7F`, compare `Always`;
    - fill cover pass (bounding-box quad): compare `NotEqual 0` with `read_mask 0x7F`, pass op
      `Zero` with `write_mask 0x7F` (clears the winding for the next fill), colour written.
    No fill is clipped today (0 in the vectors); a clipped fill would also need bit 7 and is out
    of scope (debug assertion).
    Stencil masks are `0x7F`; bit 7 is reserved for the WP2 clip, so a winding that is a
    multiple of 128 reads as outside (unreachable with the shipped assets).
  - **Clip:** before the clipped ops, the clip outline's fan is drawn with `Invert` on
    `write_mask 0x80` (even-odd into bit 7; the clip is one simple outline), no colour write;
    clipped stroke runs test `Equal 0x80` with `read_mask 0x80`; after them bit 7 is cleared by
    the same fan. The clip edge is therefore MSAA-resolved (4 levels), where M8 used an
    anti-aliased mask; the tolerance of FR-WGPU-4 accounts for it.
- Budget per frame (wanderer): at most **4096 stroke instances** and **4096 fan vertices**, at
  most **128 draw calls** in at most **8 render passes** (one coverage pass, six blur passes, one
  combine). Expected from the vectors: about 1700-2300 instances (64-step arcs), 42-48 coverage
  draws plus clip draws plus 7 glow draws (about 50-56). The measured maximum over all 202
  frames must stay at least 1.25x below the instance, fan-vertex and draw caps; the pass count is
  exactly 8 (T-WAN `wgpu_counts`).
- Lottie figures drawn into region 0 (the M10 corner actors, D230) have their own budget: at
  most 4096 instances, 4096 fan vertices (region 0's range, D238) and 384 draws, one coverage pass plus one combine pass
  (no glow passes), strokes through the source-over capsule pipeline.
- Buffers: the FR-MARK-5 buffers (region 0's range: instances 0..4095, fan vertices 0..4095, D238);
  each frame does one `queue.write_buffer` per buffer spanning the used slots (gaps zero-filled
  and not read that frame); the instance, fan and parameter buffers (D247) are allocated once
  and never reallocated. A frame that would exceed a cap draws nothing new (the region keeps its
  last recorded frame), logs once per appearance and fails a debug assertion.
- Vertex-shader tessellation was considered and rejected: the CPU flattening is already the
  verified geometry (vectors within 1e-3 pt) and costs well under 0.1 ms; moving it into WGSL
  would duplicate the drawMan port.

### FR-WGPU-3 Coverage, glow and composite (D211)

- **Coverage target:** the stroke layer's 4x MSAA premultiplied scratch with stencil (FR-MARK-5),
  sized to the M8 box (FR-WAN-6: 112 x 168 pt at the device scale), resolved, glowed and
  combined into atlas region 0. Blending reproduces tiny-skia's
  semantics: each op draws premultiplied white at its alpha (0.94 or the op's own) with
  draw order kept. Ops are grouped, in draw order, into **runs** of consecutive stroke ops with
  the same alpha: a run is one instanced draw with `BlendOperation::Max` on all four channels
  (premultiplied white is `(a, a, a, a)`, so max equals tiny-skia's single-coverage stroke and
  joins never double-blend); runs and fills meet each other with source-over, as tiny-skia
  composes ops. Inside a run, crossings of different ops lose tiny-skia's second blend (at most
  about 14/255 brighter in M8); the tolerance of FR-WGPU-4 covers it. Each fill op is two draws
  (stencil fan, cover).
- **Glow:** the M8 glow `a + 0.4 * blur(a) * (1 - a)` with the same 3-pass box blur of radius
  2 pt, done by the stroke layer's glow passes (FR-MARK-5). Same constants (`GLOW_ALPHA` 0.4, `GLOW_RADIUS_PT` 2.0, `GLOW_PASSES` 3).
- **Dirty rectangle:** only the figure's union rectangle (this and the previous frame, as in
  M8's raster) is cleared, drawn and blurred (scissor + viewport), so cost scales with the
  figure, not the box.
- **Encoding:** all passes go into the frame's existing command encoder before pass B; no extra
  submit and no CPU wait. The 150 ms fade still scales the whole result (`FigBox` 0 `colour.a`).

### FR-WGPU-4 Look tolerance and migration (D212)

- **Reference:** the M8 output is the reference: the CPU raster of the same `Figure` at the
  same scale, and the M8 goldens `wan_t1.0`, `wan_t4.5`, `wan_t7.0`, `wan_split_enter`.
- **Per-frame equivalence (while both paths exist):** for every frame `n = 0..=201` at scale 2
  (and frames 0, 60, 108, 168 at scale 1), the GPU figure region against the CPU bitmap, both
  premultiplied 8-bit, computed **only over the frame's dirty rectangle**:
  - per-channel delta <= **6/255 on at least 99.5%** of those pixels;
  - **max delta <= 48/255**, allowed only on edge pixels of the clip (MSAA, 4 levels) and of
    fills; elsewhere max <= 24/255;
  - **SSIM >= 0.97** on the alpha channel over 8 x 8 windows that contain any figure pixel
    (empty windows excluded, so the empty box cannot inflate the score).
  - Calibration: in WP2 step 1 the builder measures these metrics on frames 0, 60, 108 and 168
    and reports them; the coordinator confirms or adjusts the numbers by spec amendment before
    step 2. The glow blur intermediates are `R16Float` (M8 blurs in u16).
- **Goldens:** the four M8 goldens rendered through the GPU path meet the T-GOLD tolerance
  widened to the same 6/255 on 99.5% (only inside the figure box; outside it the existing
  per-channel <= 2 on 99.9% holds unchanged). The GPU renders then become the new goldens
  (re-cropped to the pane region to keep each under 300 KiB, which also closes the open
  "shrink the goldens" follow-up).
- **Prototype vectors:** `wanderer_vectors.json` checks are unchanged (the geometry does not
  change).
- **Coordinator capture check:** fresh offscreen captures of t = 1.5, 4.5, 7.0 and a split go to
  the coordinator before the CPU path is removed.
- **Feature switch:** a cargo feature `wanderer-cpu` (in `inkterm-render`, forwarded by
  `inkterm-app`) compiles the M8 raster next to the GPU path; which path draws is the build's
  default and, in builds with `e2e-hooks`, `INKTERM_WANDERER_PATH=cpu|gpu`:
  - step 0 (spike): the GPU path draws one hidden appearance; `wan_cpu` is measured (report
    only, no gate) and sent to the coordinator with the per-frame profile before step 1 goes on;
  - step 1: the GPU path is complete; `wanderer-cpu` is a default feature and the CPU path is the
    default; CI runs `--features wanderer-cpu,e2e-hooks` so `wgpu_equivalence` renders both;
  - step 2: equivalence and goldens pass; the GPU path becomes the default, `wanderer-cpu` is no
    longer a default feature, CI still builds it for `wgpu_equivalence`;
  - step 3: after the coordinator's capture check, the CPU path, the feature, the env switch and
    the `tiny-skia` dependency are removed **in a separate commit**.
- **Rollback:** before step 3, building with `--features wanderer-cpu` restores M8 exactly;
  after step 3, `git revert` of the removal commit restores it (the M8 commit `bf2786d` is the
  reference), and a copy of the installed M8 app is put into `target/backup` at the start of WP2 (it holds
  no M8 bundle today) and kept until M9 is accepted.

### FR-WGPU-5 Cost (D213; replaces the CPU rows of D192, D195)

| Item | Budget |
|---|---|
| Idle | 0 frames, no timer except the scheduler one-shot (unchanged) |
| Appearance CPU | **median <= 3% of one core** over the 8.4 s (5 rounds alone, release, hidden, minus baseline) |
| Any 60 s window | **<= 0.5%** of one core (hard gate; the appearance's CPU seconds / 60 s, valid by D195's 60 s start-to-start minimum) |
| CPU per frame (own code: flatten, instance write, encode) | <= 0.15 ms at 2x, tight loop, release (`wan_cost` updated) |
| GPU per frame | <= **0.30 ms** at 2x for coverage + glow, headless Metal; gated by the GPU-time bench (per-process AGX counter, D262, built in step 0 with the spike); wgpu timestamp queries stay a separate signal |
| Memory | the stroke layer's scratch targets (4x MSAA + stencil + resolve + two `R16Float` blur textures of the box) and the atlas, created at the first figure and released when the last figure ends, as in M8 (the buffers of FR-MARK-5 stay) |

- D192's CPU rows (12% / 1.5%) and D195's measured figures are superseded by D213; D195's
  scheduler rule stays.
- Risk (review, 2026-11-19): from the M8 profile, removing the raster leaves about 0.22 s per
  appearance (about 2.6%), and the new per-frame encode work may add 0.1-0.2 s in the app, so
  the 3% / 0.5% gates may not be met. The gates are therefore armed in `wan_cpu` only after the
  step 0 spike: if the spike's median exceeds 3% or its 60 s figure exceeds 0.5%, the builder
  reports the profile to the coordinator and changes nothing; until the coordinator decides,
  `wan_cpu` keeps D192's 12% / 1.5% gates.

### FR-WGPU-6 Tests (additions to T-WAN, D214)

| Test | What |
|---|---|
| `wgpu_equivalence` | FR-WGPU-4 per-frame equivalence, every frame, while `wanderer-cpu` exists (removed with it in step 3; its last run's report is kept in the WP log). |
| T-GOLD `wan_gpu_walk`, `wan_gpu_think`, `wan_gpu_leave`, `wan_gpu_split_enter` | GPU renders at t = 1.0, 4.5, 7.0 and the split enter, against the M8 goldens with the FR-WGPU-4 tolerance, then the new goldens. |
| T-GOLD `wan_gpu_ink_over` | Text in the default ink over the figure at t = 4.5: every ink pixel of the glyphs equals the no-wanderer render within the T-GOLD tolerance (the ink stays above). |
| `wgpu_counts` | Max instances, fan vertices, draws and passes over all 202 frames at scale 2 stay at least 1.25x below the FR-WGPU-2 instance, fan-vertex and draw caps, passes exactly 8; marks plus wanderer never overflow their buffer ranges. |
| `wan_lifecycle`, `wan_idle_after_end`, `e2e-wanderer` | Unchanged M8 tests, run against the GPU path. |
| T-BENCH `wan_cost` | CPU per frame of the GPU path <= 0.15 ms. |
| T-BENCH `wan_gpu` | GPU time per frame <= 0.30 ms, from the per-process AGX counter (D262); timestamp queries as a separate signal. |
| T-BENCH `wan_cpu` | Median of 5 rounds <= 3%, and median CPU seconds / 60 <= 0.5% (hard), armed after the step 0 spike (FR-WGPU-5); until then D192's gates. |
| `deps_tiny_skia_gone` | After step 3: `cargo tree -i tiny-skia --target aarch64-apple-darwin` and `x86_64-apple-darwin` print nothing (part of `just check`'s dependency audit). |

## 7. Decisions (Part B rows)

| # | Section | Decision | Reason | Status |
|---|---|---|---|---|
| D209 | FR-WGPU-1 | The wanderer moves to the GPU stroke layer; behaviour, scheduler, geometry, layer and composite seam unchanged; the CPU raster and the direct tiny-skia dependency are removed at the end. Resolves D196. | Owner: move the wanderer to the GPU. | Owner + coordinator (2026-11-19) |
| D210 | FR-WGPU-2 | CPU flattening per frame (quadratics 16 steps, arcs 64 per turn) into the FR-MARK-5 buffers (wanderer range 4096 instances, 4096 fan vertices); capsule-SDF instances for strokes and dots, stencil fans for fills and an even-odd clip bit (states as specified); at most 128 draws in 8 passes, measured max 1.25x below the instance, vertex and draw caps, exactly 8 passes; no vertex-shader tessellation. | Reuses the verified geometry; flattening is cheap. | Proposed: builder (2026-11-19) |
| D211 | FR-WGPU-3 | 4x MSAA premultiplied figure target with stencil, max blending within a stroke group and source-over between groups, the M8 3-pass box-blur glow on the GPU, dirty rectangle, same encoder before pass B, bound at binding 6. | Matches M8's look and composite. | Proposed: builder (2026-11-19) |
| D212 | FR-WGPU-4 | Tolerance over the dirty rectangle: 6/255 on 99.5%, max 24/255 (48/255 on clip and fill edges), SSIM >= 0.97 over content windows, calibrated in step 1 and confirmed by the coordinator; coordinator capture check; `wanderer-cpu` feature switch plus an e2e env switch in steps 0..3 (spike first); rollback by feature, then by reverting the separate removal commit. | Measurable match with a safe migration. | Coordinator (2026-11-19) |
| D213 | FR-WGPU-5 | Appearance median <= 3% of one core; any 60 s <= 0.5% (hard); CPU per frame <= 0.15 ms; GPU <= 0.30 ms per frame at 2x; replaces the CPU rows of D192/D195 once armed after the step 0 spike (until then D192's gates; a miss goes to the coordinator). | Owner: the original FR-WAN-8 target. | Owner + coordinator (2026-11-19) |
| D214 | FR-WGPU-6 | T-WAN additions: equivalence, four GPU goldens and the ink-over check, counts, `wan_gpu` bench, the updated `wan_cost`/`wan_cpu` gates, the tiny-skia audit; new goldens re-cropped under 300 KiB. | Covers every requirement; closes the golden-size follow-up. | Proposed: builder (2026-11-19) |

D196 becomes "Resolved by D209..D214 (M9 WP2)".

## 8. Merge map (Part B)

- 4.12 Wanderer: FR-WAN-6 rasterisation text replaced by a pointer to FR-WGPU-2/3; FR-WAN-8
  budget rows replaced by FR-WGPU-5.
- 5.1 / STACK.md: the `tiny-skia` row removed in step 3.
- 9: the wanderer rows from FR-WGPU-5.
- 10: T-WAN additions.
- 11: M9 gains "WP2 Wanderer on the GPU" after WP1.
- `docs/DEVIATIONS.md`: D209..D214; D196 status; D192/D195 marked superseded for the CPU rows.
