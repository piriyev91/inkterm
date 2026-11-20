# Lottie corner actors (M10) - specification draft

Status: **draft, Opus-reviewed three times (2026-11-20), findings applied.** Separate annex, merged into
`SPEC.md` as M10 after review. Decisions D216..D233 (and D242..D244, D249, D265; D246 in the result-mark annex). Spec only: no code until
the coordinator confirms.

**Amendment (2026-11-20, owner):** the result marks of M9 are now Lottie clips, so the **Lottie
layer** (FR-LOT-1, FR-LOT-2, FR-LOT-9 and the tone/own-colour modes) is built in **M9 as WP1d**,
right after the GPU fill layer (WP1c), and the result mark (M9 WP1e) is its first consumer. M10
keeps the three corner actors (FR-LOT-3..8 as they apply to them). When a command of at least
30 s succeeds, the love cat replaces the OK clip ("like button"); one actor at a time.

Owner decisions (relayed by the coordinator on 2026-11-20, verbatim): "2. sonra tz-ye yaz
lottie 3. teklif etdiyin lottie animasiyalari ele dediyin yerlere de qoy". The placements the
coordinator proposed and the owner accepted:

| Actor | Asset (owner's file in `assets/lottie-src/`) | When |
|---|---|---|
| **Loader cat** | `Loader cat.json` (25 fps, 32 frames = 1.28 s loop, 280 x 200, 11 shape layers) | A command runs longer than 3 s (OSC 133 `C` seen, no `D` yet): loops small in the unlit corner of the focused pane; leaves when `D` arrives. |
| **Love cat** | `Cat feeling love emotionsexpression. Emojisticker animation.json` (30 fps, 180 frames = 6 s, 500 x 500, 4 precomp + 14 shape + 1 null layers) | A 2 s celebration when a command that ran at least 30 s ends with exit 0; that command shows it **instead of** the OK mark (shorter commands keep the OK mark). |
| **AI buddy (chatbot)** | `Live chatbot.json` (30 fps, 86 frames = 2.87 s loop, 952 x 784, 18 shape layers) | While an AI CLI is the pane's foreground process (configurable list: `claude`, `codex`, `aider`, `gemini`): small in the corner, looping while it stays in the foreground. |

**Feature inventory** (measured 2026-11-20 by reading the JSON as data, review-corrected): shape
layers, precomps and one null layer, parenting, groups, paths (`sh`, animated in all three),
ellipses, rectangles (chatbot), solid fills (all non-zero), 10 strokes (caps: 6 round, 4 butt;
joins: all miter), 16 linear gradient fills (chatbot), transforms, eased keyframes, and **one 3D
layer**: `Loader cat.json` layer 10 "Queue Ombre" (`ddd = 1`, `rx = 58`, `ry`, `rz`, `or`). No
images, expressions, masks, mattes, trims, repeaters or text in these three files. (The two M9
mark clips are inventoried in the result-mark annex FR-MARK-4: the fail clip has trims and 8
expressions, baked away by D246.) Sizes 27.9 KB, 151.7 KB, 49.6 KB.

---

## 1. Functional requirements

### FR-LOT-1 Renderer (D216)

- **Choice: velato for parsing and animation evaluation, our GPU stroke layer for drawing.**
  `velato = { version = "=0.12.0", default-features = false }` (Apache-2.0 OR MIT). velato's
  `Renderer::append(&Composition, frame, Affine, alpha, &mut impl RenderSink)` is available
  without its `vello` feature; Inkterm implements `velato::RenderSink` as a **flattening sink**
  that turns each `kurbo` shape into M9 stroke-layer geometry (result-mark annex FR-MARK-5,
  FR-WGPU-2/3): strokes as capsule instances drawn with the **source-over** capsule pipeline
  (never the wanderer's max-blend runs, so a dark stroke over a light fill stays dark, D230),
  fills as stencil fans, drawn into the same figure
  atlas in the same wgpu 30.0.2 device and encoder. No CPU raster and no second renderer.
- **Rejected:**
  - *vello as the drawing back end.* velato's `vello` feature pulls vello 0.10 without its
    default features (no wgpu by itself), but drawing with vello 0.10 needs its `wgpu` feature,
    which requires wgpu ^29 next to our pinned 30.0.2. vello 0.12 (wgpu ^30) driven through our
    own `RenderSink` adapter would keep one wgpu, but adds a complete second GPU renderer
    (compute pipelines, `vello_shaders`, `skrifa`, `png`, startup pipeline compiles, its own
    memory) for three small monochrome animations, without the shared look, tones or atlas. It
    stays the documented fallback if the flattening sink cannot meet FR-LOT-8.
  - *Our own Lottie parser:* velato already parses and evaluates the model (easing, parenting,
    precomps, groups) and is maintained by the Linebender project.
- **Missing rotation and parser panics (D265).** velato 0.12.0 panics with
  `todo!("split rotation")` (`src/import/converters.rs:235`, verified in the registry source) on
  every layer whose transform `ks` has no `r`; `like button.json` (`mark-ok.json`) has 7 such
  layers. At load, in memory, the loader inserts `"r":{"a":0,"k":0}` into every layer `ks` that
  lacks `r`, on a `serde_json::Value`, before `Composition::from_json`; the r-insertion is skipped for 3D
  layers (`rx`, `ry` or `rz` present); such a layer fails to load with `LottieError::Parse` or
  `LottieError::Unsupported` (a caught velato panic is possible); its rotation is never silently
  dropped (verified: `crates/inkterm-render/src/lottie.rs:173-176`). This applies to every clip; the
  shipped files stay byte-identical (D234, D249). Only parsing (`Composition::from_json`) runs
  inside `catch_unwind` (`lottie.rs:88`): a panic there returns `LottieError::Unsupported`
  and never reaches the app. `serde_json` becomes a
  normal dependency of `inkterm-render` (already locked; today a dev-dependency).
- **Sink rules** (velato 0.12.0 behaviour, read from its source on docs.rs, 2026-11-20):
  - `draw(stroke, transform, brush, shape)`: velato has already multiplied layer and shape
    opacity into the brush. With `stroke: Some` -> capsules with the stroke width scaled by the
    transform (the mean of the two axis scales; the loader's "Queue" layer is scaled 86 % x
    81 %); caps and joins are always drawn round (the files use butt caps and miter joins in
    places; round is accepted within the tolerance of the artboard check). With `stroke: None`
    -> a fill fan, **always non-zero** (velato does not pass the fill rule; all 137 fills in the
    files are non-zero). A stroke subpath whose points are all equal (a round-capped dot) emits
    one zero-length capsule (verified: doc comment at `crates/inkterm-render/src/lottie.rs:577`,
    code at `:594` and `:613`).
  - `push_clip_layer`: `Renderer::append` always pushes the composition rectangle as a clip
    first; the sink **ignores that top-level clip** (the actor box scissor replaces it) and
    asserts that nothing else ever pushes a clip (none in the shipped files).
  - `push_layer(blend, alpha, transform, shape)`: velato uses it only for masks, mattes and
    repeaters, which the shipped files do not use; the sink asserts it is never called
    (`lottie_features`), so no offscreen group is needed.
  - `draw_image`: never called (no image assets; asserted at load).
  - **Strokes are opaque (D248):** stroke paint opacity 1 and layer and group opacity 1 while a
    stroke is drawn, because one source-over instanced draw per stroke shape would double-blend
    a translucent stroke at its round joins; asserted by `lottie_features` for every shipped
    file (all five current sources comply). Fades are applied in pass B (`FigBox.colour.a`).
  - Trim paths are applied by velato before `draw` (`apply_trim`), so the sink receives the
    trimmed path (the fail mark's X). velato does **not** evaluate expressions (`x`); no shipped
    file may carry one (`lottie_features`; the fail mark is baked, D246).
  - Flattening: `kurbo` `flatten` with tolerance 0.15 device px at the actor's size
    (deterministic for a given frame and scale).
- **Brush to colour, two modes (D242):** *own-colour* for the M9 result-mark clips (the clip's
  sRGB colours converted to linear, premultiplied, D235) and *tones* for the M10 corner actors
  (FR-LOT-3). Gradients use the mean of their stops in both modes.
- **Buffers and caps** (amends M9, D230, D238): the per-window buffers (6144 instances, 8192 fan
  vertices) are split into fixed ranges: **region 0** (the wanderer or one corner actor, never
  both in one frame, FR-LOT-5) uses instances 0..4095 and fan vertices **0..4095**; the **mark
  clips** use instances 4096..6143 and fan vertices 4096..8191 in seven fixed per-slot
  sub-ranges (292 instances and 585 fan vertices per mark slot; the OK clip needs about 19
  fills and 8 strokes, result-mark annex FR-MARK-5). A corner actor may use per frame at most
  4096 instances, 4096 fan vertices and **384 draw calls** (each fill is two draws); estimated
  at scale 2: love cat about 114 fills / 3.2k fan vertices / about 230 draws (the tightest:
  1.25 x 3.2k = 4.0k of 4096), AI buddy 29 fills / 830 vertices, loader 10 fills / 300
  vertices, strokes at most 60 instances. A frame that would exceed a cap draws nothing new
  (the region keeps its last recorded frame; it is hidden only when stale or never recorded,
  result-mark FR-MARK-5) and logs once; the buffers, including the fixed 224 KiB parameter
  buffer (D247), are never reallocated; `lottie_counts` keeps the measured maxima 1.25x below; a miss goes to the
  coordinator (no change by the builder).
- Assets are embedded (`include_bytes!`) and parsed once on first use per process; nothing is
  loaded from disk or the network at run time; no user-supplied Lottie in M10.
- New crates (D228; they arrive with **M9 WP1d**, D229): `velato 0.12.0` (no default features), `kurbo 0.13.1`,
  `peniko 0.6.1` (no default features), `color 0.3.3`, `linebender_resource_handle 0.1.1`,
  `serde_repr 0.1.21`, with the transitive `polycool 0.4.0` (kurbo root finding) and `euclid 0.22.14`
  (in `Cargo.lock` only, not in the build graph) (all Apache-2.0 OR MIT, verified versions in
  `Cargo.lock`; `serde`, `serde_json`, `smallvec`, `arrayvec` already locked; `serde_json`
  becomes a normal dependency of `inkterm-render`, D265), exact pins, `cargo deny` and the
  net-guard clean, STACK.md and NOTICE rows. **The `cargo fetch` of velato, kurbo, peniko and their
  dependencies is approved by the owner (2026-11-20)**, with the exact versions pinned in
  `Cargo.lock` and `cargo deny` kept clean.

### FR-LOT-2 Assets, normalisation and licence (D217)

- Shipped copies live in `assets/lottie/` under ASCII names: `loader-cat.json`, `love-cat.json`,
  `ai-buddy.json`, and the M9 mark clips `mark-ok.json` (`like button.json`) and
  `mark-fail.json` (`Bouncy Fail.json`). `love-cat.json`, `ai-buddy.json` and `mark-ok.json` are
  byte-identical to the originals. **`love-cat.json` must stay byte-identical:** its author's
  page asks that the clip not be modified and re-published, so it is never baked, normalised
  or altered in any way (a velato incompatibility found later is reported to the coordinator,
  never fixed by editing the file); `lottie_normalise` asserts its sha256 equals the source's.
  Whether the clip may be shipped at all is **closed (D249, owner 2026-11-20):** it is kept and
  shipped unmodified; the page note addresses animators re-publishing it in their portfolios,
  the Lottie Simple License permits in-app use, and the credit names the author. Two files are derived, each by its own recorded,
  reproducible step, with before/after sha256 and the regeneration command in
  `assets/ASSETS.md`:
  - **`mark-fail.json` is baked** (D246, result-mark annex FR-MARK-4) by the dependency-free
    Node script `scripts/lottie-bake-fail.mjs <source> <output>`: its one active expression (the
    inertial bounce on the scale of both circles) becomes one linear keyframe per frame 0..59,
    every `x` and both `ef` arrays are removed, the rest is unchanged;
  - **`loader-cat.json` keeps its own path:** a small checked-in Rust test helper
    (`lottie_normalise`, run by hand, output committed), described below. It is deliberately not
    merged with the bake script: it is a different, purely structural edit (3D to 2D transform)
    that needs no expression evaluation, and both paths are pinned by byte-equality tests.
- **`loader-cat.json` is normalised once** (the `lottie_normalise` implementation is deferred to
  M10, when `loader-cat.json` ships) because velato 0.12 does not implement split 3D
  rotation (its converter has a `todo!()` for that transform form and ignores `ddd`): in layer 10
  "Queue Ombre", `ddd` becomes 0, `rz` becomes the 2D rotation `r`, `rx = 58` is baked into the
  layer's y-scale (multiplied by `cos 58 deg = 0.530`, the flattened tail shadow it produces),
  `ry`/`or` are removed (both 0 in effect), and the composition's own top-level `ddd` is set
  to 0. The before/after sha256 and the exact diff are recorded in `assets/ASSETS.md`.
  `lottie_features` asserts that no shipped file has `ddd = 1` or `rx`/`ry`/`rz`/`or`, and that
  no shipped file has an `x` (expression) key or an `ef` (effects) array.
- `assets/lottie-src/` is the owner's download folder: added to `.gitignore`, never committed.
- **Licence:** Lottie Simple License (https://lottiefiles.com/page/license); each of the five
  public pages says "Free to use under the Lottie Simple License". `assets/ASSETS.md` ("Lottie
  sources") lists per file: original name, shipped name, author, the public
  `lottiefiles.com/free-animation` page (primary link), the `app.lottiefiles.com` download ID
  (secondary provenance), licence, what was modified, and the sha256 of the original (the
  shipped copy's sha256 when it is added); NOTICE section 5 carries the same five credits. No
  author e-mail or other contact data is stored.
- **Credits (complete, 2026-11-20):** read by the coordinator from the five public pages (no
  sign-in needed): "like button" by Amanuel G; "Bouncy Fail" by Crimson Motion (shipped as a
  keyframe-baked derivative, D246); "Loader cat" by Diane Picchiottino (normalised, D217); "Cat
  feeling love ..." and "Live chatbot" by Abdul Latif. No `TODO(owner)` remains in ASSETS.md or
  NOTICE, so `just check-release` no longer blocks on the Lottie credits. The recipe (D232:
  runs `just check`, then fails on any `TODO(owner)` in ASSETS.md or NOTICE, on a missing
  NOTICE credit line `(shipped as assets/lottie/<name>)` for a shipped asset, and on
  `assets/lottie-src/` being tracked; it fails closed when ROOT is not a git work tree or git is
  missing, `scripts/release-guard.sh:30-42`) stays the
  pre-release gate; `just check` only warns.

### FR-LOT-3 Tones on the paper theme (D218)

- The animations are drawn **monochrome in opaque grey tones**, like white line art on the dark
  corner: each original colour (gradients: the mean of their stops, taken in linear light) maps by relative luminance
  `Y` to a tone:
  - `Y >= 0.60` -> tone 0.94 (highlights);
  - `0.25 <= Y < 0.60` -> tone 0.62 (body);
  - `Y < 0.25` -> tone 0.30 (outlines, pupils, shadows).
- Tones are **sRGB-encoded** values converted to linear before drawing (0.94 / 0.62 / 0.30 sRGB
  = 0.869 / 0.343 / 0.073 linear), so the tiers stay visibly apart on screen (D243).
- Within the actor, each draw (fills and strokes alike, strokes through the source-over capsule
  pipeline) is **opaque** at its tone (premultiplied grey `(v, v, v, 1)` times the brush
  opacity) with source-over in draw order, so later shapes **cover** earlier ones and
  dark details stay visible over light areas. The figure is composited onto the paper with the
  M9 composite `paper * (1 - t.a * c.a) + c.rgb * t.rgb * c.a` (D230) with `c = (1, 1, 1, 0.90)`.
  The dark tier 0.30 is still lighter than the unlit paper, so outlines read as darker lines
  inside a lighter figure.
- **No glow** on actors (M9's glow blurs the whole figure; a glow on filled shapes blurs them).
- Never colour. In ink mode (a lit corner, daylight, Increase Contrast) the actor is not shown
  (FR-LOT-6).
- **Artboard check:** the coordinator adds an artboard "Corner actors" with this look; until it
  is approved the tones are provisional, and offscreen captures of each actor (three frames each)
  go to the coordinator before goldens are accepted.

### FR-LOT-4 Size and placement (D219)

- **Content box:** each actor is framed by the **union bounds of its visible content over all
  frames** (measured once per composition by a test helper with velato and recorded in
  `crates/inkterm-render/tests/data/lottie_bounds.json`, plus a 4 % margin), not by the
  composition's artboard size (the loader cat fills about 94 x 109 of its 280 x 200, the chatbot
  body about 242 x 245 of 952 x 784).
- **Sizes** (content height, aspect kept): loader cat 40 pt, love cat 56 pt, AI buddy 44 pt.
- **Corner:** the focused pane, bottom right, standing on the floor line `B - 24` pt; the
  content box's bottom-right corner is at `(R - 40, B - 24)` pt (R, B: the sheet's right and
  bottom content edges); drawn into figure atlas region 0 (the corner region, M9).
- **Unlit check:** `unlit_ok` (FR-WAN-3) gains a box parameter (D231; the wanderer passes its
  M8 box `[R-215, R-140] x [B-165, B-20]` unchanged); an actor passes its own content box plus
  8 pt. Checked when the actor would start and at every lamp move while it is visible; a failure
  fades it out over 150 ms, and it may return when the corner is dark again.
- Panes narrower than 300 pt or shorter than 160 pt never show an actor.
- **Layer:** above the paper, below the ink, unlit, scissored to the pane's sheet (`FigBox` 0).
  Clear-fall glyphs are drawn after the content composite (FR-FX-4), so falling letters pass
  over an actor; nothing else changes.

### FR-LOT-5 Triggers, frequency and the one-actor rule (D220)

- **Loader cat:** starts when the focused pane's command has run for `effects.loader_after_s`
  (default 3 s) since its `C` with no `D`, **unless** the pane is on the alternate screen or the
  foreground process is in `effects.loader_exclude` (default `["ssh", "mosh", "tmux", "screen",
  "tail", "less", "more", "man", "vi", "vim", "nvim", "top", "htop", "watch"]`, FR-LOT-7). It
  loops; after `effects.loader_max_s` (default 600 s) it fades out and stays away for that
  command. It fades out (150 ms) on `D`, on entering the alternate screen, when focus leaves the
  pane (focus coming back to a still-running command starts it again without a new wait).
- **Love cat:** on a qualifying `D` (M9 FR-MARK-1) with exit 0 whose command ran at least
  `effects.love_after_s` (default 30 s, `C` to `D`) and was not an AI CLI or an excluded
  program, the pane shows the love cat **instead of** the OK clip (D226): composition frames
  0..60 (its first 2 s, a full heart cycle), the last 0.25 s fading out. If the love cat cannot
  be shown (not the focused pane, corner lit, suppressed, disabled, within 60 s of the previous
  love cat app-wide) the OK mark is shown as usual, so a result is never lost.
- **AI buddy:** while the pane's foreground process group matches `effects.ai_processes`
  (FR-LOT-7), it loops; it fades out (150 ms) when the match ends. An AI CLI is a running
  command, so for that pane the AI buddy **replaces** the loader cat.
- **One corner actor at a time per window**, by priority:
  1. love cat (2 s);
  2. AI buddy;
  3. loader cat;
  4. the wanderer (M8): its scheduler gains the hard condition `Skip::CornerBusy` (D225) while a
     corner actor is visible or wanted in the window.
  A higher actor that wants to start while a lower one is visible fades the lower one out over
  150 ms and **starts when that fade has ended** (region 0 is shared); a lower one that wants to
  start while a higher one is visible waits (loader, AI buddy) or skips (wanderer).
- The result mark (top-right band) is not a corner actor and coexists with all of them, except
  that the love cat replaces the OK mark of its own command.

### FR-LOT-6 Suppression and configuration (D221)

- Off (nothing starts; a running actor fades out over 150 ms) under: plain mode; macOS Reduce
  Motion (the love cat's command shows the OK mark); the daylight theme and Increase Contrast
  (FR-LOT-3); the hotkey window; a window that is not visible (minimised, occluded, hidden:
  frames stop at once); the corner failing the unlit check; the pane too small;
  `effects.corner_actors = false`.
- Typing never ends or delays an actor.
- Config (global, live reload, not in profiles):

```toml
[effects]
corner_actors = true             # master switch for the loader cat, love cat and AI buddy
loader_cat = true                # loops in the dark corner while a command runs > loader_after_s
loader_after_s = 3.0             # s, 1..60
loader_max_s = 600.0             # s, 10..86400; the loader leaves a long command after this
loader_exclude = ["ssh", "mosh", "tmux", "screen", "tail", "less", "more", "man", "vi", "vim", "nvim", "top", "htop", "watch"]
love_cat = true                  # 2 s celebration instead of the OK mark after a long success
love_after_s = 30.0              # s, 5..3600
ai_buddy = true                  # loops while an AI CLI is the foreground process
ai_processes = ["claude", "codex", "aider", "gemini"]
# lists: 0..64 entries, each 1..64 bytes of [A-Za-z0-9._-], exact case-sensitive match
```

- Settings: Appearance > Motion, after "A visitor in the dark corner": a toggle "Little
  animations in the dark corner" (`effects.corner_actors`) with three indented toggles "While a
  command runs" (`loader_cat`), "After a long command succeeds" (`love_cat`), "While an AI
  assistant runs" (`ai_buddy`); the time and list keys are file-only rows ("Config file"
  group). Covered by `set_every_key_is_placed`.
- Accessibility: purely decorative; no accessibility element, no announcement (Q7).

### FR-LOT-7 Foreground process detection (D222)

- The pane's foreground process group is `tcgetpgrp` on its PTY master (as alacritty does on
  macOS). Its members are listed with `proc_listpids(PROC_PGRP_ONLY, pgid)`.
- A member **matches** a list when any of these names (basename, extension removed) is in it:
  its `proc_name`; the basename of its `argv[0]` from `KERN_PROCARGS2` (the native Claude Code
  install is a symlink `~/.local/bin/claude -> .../versions/<ver>`, so `proc_name` is the
  version but `argv[0]` is `claude`); and, for a known interpreter (`node`, `bun`, `deno`,
  `python`, `python3`, `python3.*`, `Python`), the first argument after `argv[0]` that does not
  start with `-` (npm-installed `claude`, `codex`, `gemini` and pip-installed `aider`).
- `KERN_PROCARGS2` is read into a buffer sized by `KERN_ARGMAX`; the buffer (which the kernel
  fills with the arguments and the environment) is parsed only up to the names above and then
  dropped; only the basenames are kept, in memory, never logged above debug level, never stored.
  Processes of other users are never inspected (the call fails with EPERM; such members are
  skipped).
- Checks happen only while a command runs in that pane (`C` seen, no `D`) and the pane is
  visible: 0.5 s after `C`, then every 5 s, and at once on a title change (OSC 0/2) of that pane;
  they stop at `D` (no check, no timer while idle). With shell integration off there is no `C`,
  so neither the loader exclusion nor the AI buddy can work (documented).

### FR-LOT-8 Frames and cost (D223)

| Item | Budget |
|---|---|
| Idle (no actor wanted) | 0 frames, no timer, no process check; SPEC 9 idle rows unchanged |
| Running command without an actor yet | one one-shot at `C + loader_after_s`, the process checks of FR-LOT-7 |
| Frame rate while playing | **12 fps** for the looping actors (loader cat, AI buddy), sampled at fractional composition frames `t x fr`; 24 fps for the 2 s love cat |
| CPU while playing | the whole window's cost included (pass A/B and present, not only the actor): median of 5 rounds alone, release, hidden, minus a no-actor baseline, over 10 s of looping; the gate value is set after the M9 per-frame baseline is measured (WP2 step 0), target **<= 1.5 %** of one core per looping actor |
| CPU per frame of the actor's own code (evaluate + flatten + write + encode) | <= 0.30 ms at 2x, tight loop, release |
| GPU per frame | <= 0.30 ms at 2x (timestamp queries) |
| Memory | parsed compositions kept for the process life (under 2 MB measured); the M9 buffers and atlas |

- The AI buddy can loop for hours; if the measured median misses the gate, the builder reports
  the profile to the coordinator and changes nothing.

### FR-LOT-9 Determinism (D224)

- A frame is a pure function of (composition, frame time, scale, box): velato evaluation plus
  the flattening sink with fixed tolerance. `lottie_frames` records, per actor, the instance and
  fan counts and a hash of the flattened geometry for 4 frames at scale 2 (loader 0, 8, 16, 24;
  love 0, 20, 40, 59; AI buddy 0, 7 (the first bubble frame), 43, 85); any change needs a
  snapshot update in review.

## 2. Tests (suite T-LOT)

| Test | What |
|---|---|
| `lottie_features` | Each shipped file (the three actors and the two M9 mark clips) parses with velato after the in-memory `r` insertion of D265, without a panic; the inventories above and in FR-MARK-4 hold, the shipped `mark-fail.json` with **0 expressions** (its 8 expressions belong to the uncommitted source only); **every stroke opaque** (paint, layer and group opacity 1, D248); no `ddd = 1` (layers or composition)/split rotation, images, masks, mattes, repeaters or non-Normal blends; **no `x` (expression) key and no `ef` (effects) array anywhere in any shipped file** (D246); the sink sees exactly one (top-level) clip and no `push_layer` while rendering every frame. |
| `lottie_normalise` | Once `assets/lottie/love-cat.json` ships (M10): the committed file is byte-identical to its source, i.e. its sha256 equals the source sha256 recorded in ASSETS.md (`cbbe3475...`; it is never normalised); before M10 the file is absent and this check is skipped (reported as skipped), so the test is implementable today. When `assets/lottie-src/Loader cat.json` is present (it is never committed): the original's sha256 matches ASSETS.md and the normalised loader cat equals the committed file. Skipped, not failed, when the source is absent (reported as skipped). The fail mark's bake has the matching test `mark_fail_bake` (T-MARK, D246). |
| `lottie_counts` | Max instances, fan vertices and draws over every frame of each actor at scale 2 stay 1.25x below the FR-LOT-1 caps. |
| `lottie_bounds` | Recorded content bounds equal a fresh measurement. |
| `lottie_frames` | FR-LOT-9 snapshots; two runs identical. |
| `lottie_tones` | Tone mapping of FR-LOT-3 on sample colours and gradients; a dark shape drawn over a light one stays dark (occlusion). |
| `lottie_triggers` (fake clock) | Loader at `C + 3 s` and not before; not on the alternate screen or for an excluded process; stops at `loader_max_s`; ends on `D`; focus away/back; love cat after a 30 s exit-0 command and the OK mark otherwise (29 s, exit 1, 130, AI CLI, suppressed, unfocused, lit corner, second within 60 s); AI buddy start/stop on process changes; AI buddy replaces the loader. |
| `lottie_priority` | All pairs of the one-actor rule including the wanderer: the higher actor waits for the lower one's 150 ms fade, then starts; `Skip::CornerBusy`. |
| `lottie_suppression` | Every FR-LOT-6 switch; Reduce Motion gives the OK mark instead of the love cat. |
| `lottie_process` | Real PTY: `sleep 3` is not an AI CLI; a `/bin/sleep` copy named `claude` in a temp dir matches by `proc_name`; a symlink `claude -> <dir>/9.9.9` (a `/bin/sleep` copy named `9.9.9`) matches by `argv[0]`; `node` running a temp script named `claude.js` matches by the script basename (skipped when `node` is not installed); `less` is excluded for the loader; checks stop at `D`; no check while idle (counted). |
| T-GOLD `lot_loader`, `lot_love`, `lot_ai` | Each actor at 3 frames in the dark corner of a single pane, scale 2, after the artboard check; cropped to the actor box, each <= 300 KiB. |
| T-GOLD `lot_ink_over` | Text over the AI buddy: glyph pixels equal the no-actor render (ink stays above). |
| `lottie_idle` | Hidden real-path e2e (`just e2e-lottie`, `--features e2e-hooks`): the shell sends `C`, sleeps 5 s, sends `D;0`: the loader plays from 3 s to the `D`, then 0 frames and no timer for 5 s; with `love_after_s` lowered by the hook to 4 s the love cat plays 2 s instead of the OK mark. |
| T-BENCH `lot_cpu`, `lot_cost`, `lot_gpu` | FR-LOT-8 rows. |
| `deps_audit` | `cargo deny check` clean with the new crates; net-guard clean. |
| `assets_notice` | ASSETS.md and NOTICE list the five clips; for each shipped file present under `assets/lottie/`, its sha256 matches the embedded bytes; the five source sha256 values match ASSETS.md when `assets/lottie-src/` is present (skipped otherwise); `check-release` fails on a `TODO(owner)` placeholder and on a tracked `assets/lottie-src/`. |
| Settings | `set_every_key_is_placed` covers the new keys. |

## 3. Decisions (rows for `docs/DEVIATIONS.md`)

| # | Section | Decision | Reason | Status |
|---|---|---|---|---|
| D216 | FR-LOT-1 | velato 0.12 (no default features) parses and evaluates; a flattening `RenderSink` draws into the M9 GPU stroke layer (capsules, non-zero stencil fans, the top-level clip ignored, no layers); vello rejected (vello 0.10's wgpu feature needs wgpu 29; vello 0.12 is a second renderer), kept as the fallback. | One wgpu, no CPU raster, the shared look. | Proposed: builder (2026-11-20) |
| D217 | FR-LOT-2 | Shipped copies in `assets/lottie/`; love cat, AI buddy and the OK mark byte-identical, the love cat never altered (its author asks that it not be modified and re-published; sha256 test); the loader cat normalised once by the Rust helper `lottie_normalise` (3D layer 10 flattened: `rz` -> `r`, `rx` 58 deg -> y-scale x 0.530); the fail mark baked by `scripts/lottie-bake-fail.mjs` (D246), the two paths kept separate; diffs, sha256 and regeneration commands in `assets/ASSETS.md`; `assets/lottie-src/` git-ignored and never committed (source-dependent tests skip without it); Lottie Simple License per file in ASSETS.md and NOTICE with author, public page and download ID (credits complete 2026-11-20). | velato 0.12 has no split 3D rotation and no expressions; licence hygiene. | Coordinator + builder (2026-11-20) |
| D218 | FR-LOT-3 | Opaque grey tones 0.94 / 0.62 / 0.30 by luminance with source-over inside the figure (occlusion kept), composited at alpha 0.90, no glow, never colour, not shown in ink mode; provisional until the coordinator's artboard. | Review: alpha tiers lost dark details. | Proposed: builder (2026-11-20) |
| D219 | FR-LOT-4 | Content-bounds framing (recorded), heights 40 / 56 / 44 pt, bottom-right at `(R - 40, B - 24)`, the unlit check on the actor's own box, atlas region 0, above paper and below ink. | Review: artboard sizes made the figures tiny. | Coordinator + builder (2026-11-20) |
| D220 | FR-LOT-5 | Loader after 3 s of a running command until `D`, not on the alternate screen or for excluded programs, at most 600 s; love cat (frames 0..60) instead of the OK mark after an exit-0 command of at least 30 s that was not an AI CLI or excluded, at most once a minute, OK mark as fallback; AI buddy while an AI CLI is in the foreground, replacing the loader; one corner actor per window by priority love > AI > loader > wanderer, a higher one starting after the lower one's fade. | Owner placements; no result lost; no loader under TUIs or for hours. | Owner + coordinator (2026-11-20) |
| D221 | FR-LOT-6 | Off in plain mode, Reduce Motion, daylight, Increase Contrast, hotkey window, invisible windows, a lit corner, small panes, or `corner_actors = false`; typing never affects them; keys `corner_actors`, `loader_cat`, `loader_after_s`, `loader_max_s`, `loader_exclude`, `love_cat`, `love_after_s`, `ai_buddy`, `ai_processes`; Settings rows in Appearance > Motion. | Mainstream suppression as the wanderer. | Coordinator default (2026-11-20) |
| D222 | FR-LOT-7 | Foreground group by `tcgetpgrp`, members by `proc_listpids(PROC_PGRP_ONLY)`, match by `proc_name` or, for known interpreters, the first script argument's basename (`KERN_PROCARGS2`, memory only, never logged); checked only while a command runs (0.5 s after `C`, every 5 s, on title change). | Review: AI CLIs usually run as node or python. | Proposed: builder (2026-11-20) |
| D223 | FR-LOT-8 | 0 idle frames and timers; looping actors at 12 fps (fractional frames), the love cat at 24 fps; CPU gate measured with the whole window frame, value set after the M9 baseline (target <= 1.5 % per looping actor); actor code <= 0.30 ms CPU and <= 0.30 ms GPU per frame at 2x; a miss goes to the coordinator. | Review: 24 fps could not meet the gate for hours of looping. | Proposed: builder (2026-11-20) |
| D224 | FR-LOT-9 | Deterministic frames (fixed flattening tolerance), snapshot of counts and geometry hash at fixed frames. | Golden stability. | Proposed: builder (2026-11-20) |
| D225 | FR-WAN-4 | The wanderer's scheduler gains the hard condition `Skip::CornerBusy`; M8 behaviour is otherwise unchanged. | One corner actor at a time. | Coordinator (2026-11-20) |
| D226 | FR-MARK-6 | The love cat replaces the OK mark of its own command; any reason it cannot show falls back to the OK mark. | Owner placement; a result is never lost. | Owner + coordinator (2026-11-20) |
| D227 | T-LOT | `e2e-hooks` gains the Lottie hooks (lowered thresholds, forced unlit corner as for the wanderer); `just e2e-lottie`, `just bench-lottie`; `hook_guard` covers them. | Same real-path pattern. | Proposed: builder (2026-11-20) |
| D228 | 5.1 | New dependencies velato 0.12.0 (no default features), kurbo 0.13.1, peniko 0.6.1 (no default features), color 0.3.3, linebender_resource_handle 0.1.1, serde_repr 0.1.21, with the transitive polycool 0.4.0 (kurbo root finding) and euclid 0.22.14 (in `Cargo.lock` only, not in the build graph); all Apache-2.0 OR MIT; exact pins in `Cargo.lock`, `cargo deny` clean, STACK.md and NOTICE rows; arrive with M9 WP1d (D229). `serde_json` (already locked) becomes a normal dependency of `inkterm-render` (D265). | Needed by D216. | Proposed: builder (2026-11-20); the `cargo fetch` approved by the owner (2026-11-20); actual pins recorded by the coordinator (2026-11-20) |
| D229 | 11 | The Lottie layer (FR-LOT-1, -2, -9, both colour modes) is built in M9 as WP1d after the fill layer WP1c; M10 (the corner actors) starts after M9 WP1e. | The result marks are its first consumer. | Owner + coordinator (2026-11-20) |
| D230 | M9 FR-MARK-5, FR-WGPU-2 | M9 amendment: the FigBox composite uses the atlas colour (`c.rgb * t.rgb * c.a`, identical for white figures and the M8 upload); the fan buffer is 8192 vertices; Lottie figures (mark clips and corner actors) use a source-over capsule pipeline without glow (max-blend runs stay for the wanderer only); corner actors use region 0's ranges and may use up to 384 draws per frame; the range split is D238. | Grey tones and own colours need occlusion; the love cat's fill count. | Coordinator (2026-11-20) |
| D231 | FR-WAN-3 | `unlit_ok` takes the box to test; the wanderer passes its M8 box unchanged. | Actors stand at a different place in the corner. | Coordinator (2026-11-20) |
| D232 | FR-LOT-2 | New recipe `just check-release`: `just check`, then fail on `TODO(owner)` in ASSETS.md or NOTICE, a shipped asset without its NOTICE credit line `(shipped as assets/lottie/<name>)`, or a tracked `assets/lottie-src/`; the guard (`scripts/release-guard.sh`) fails closed when ROOT is not a git work tree or git is missing. | Release blocker made mechanical. | Proposed: builder (2026-11-20); credit-line match and fail-closed git check as built (2026-11-20) |
| D233 | FR-LOT-5 | No love cat for an AI CLI or an excluded program; the loader leaves the alternate screen and stops after `loader_max_s`. | Review: celebrations and loops where they make no sense. | Coordinator default (2026-11-20) |
| D242 | FR-LOT-1 | Two colour modes in the Lottie sink: own colours for the M9 mark clips, tones for the M10 actors; strokes always through the source-over capsule pipeline. | Owner's mark clips keep their colours. | Owner + coordinator (2026-11-20) |
| D243 | FR-LOT-3 | Tones are sRGB values converted to linear before drawing (0.94 / 0.62 / 0.30 sRGB = 0.869 / 0.343 / 0.073 linear). The "mean of stops" of a gradient is taken in linear light. | Review: linear tones bunch together on screen. | Coordinator (2026-11-20); exact linear values and the linear-light mean (2026-11-20) |
| D244 | FR-LOT-7 | Process matching also by the basename of `argv[0]` for every member, `Python` and flags-skipping for interpreters, the `KERN_PROCARGS2` buffer sized by `KERN_ARGMAX` and parsed only up to the names. | Review: the native Claude Code install shows its version as `proc_name`. | Coordinator (2026-11-20) |
| D249 | FR-LOT-2 | The love-cat clip is kept and shipped unmodified (byte-identical to its source, D217); the question whether its author's page note ("not modified and re-published") forbids shipping it is closed. Owner's answer, verbatim: "Saxla, problem yoxdur (Recommended)". | The page note is addressed to animators re-publishing the clip in their portfolios; the Lottie Simple License permits in-app use; the credit names the author (ASSETS.md, NOTICE section 5); the byte-identical rule (D217) stays. | Owner (2026-11-20) |
| D265 | FR-LOT-1, FR-MARK-4 | velato 0.12.0 panics with `todo!("split rotation")` (`velato` `src/import/converters.rs:235`) on every layer whose transform `ks` has no `r`; `like button.json` (`mark-ok.json`) has 7 such layers. At load, in memory, the loader inserts `"r":{"a":0,"k":0}` into every layer `ks` that lacks `r`, on a `serde_json::Value`, before `Composition::from_json`; the r-insertion is skipped for 3D layers (`rx`, `ry` or `rz` present); such a layer fails to load with `LottieError::Parse` or `LottieError::Unsupported` (a caught velato panic is possible); its rotation is never silently dropped; this applies to every clip, and the shipped files stay byte-identical (D234, D249). Only parsing is wrapped in `catch_unwind`, so a parser panic returns `LottieError::Unsupported` and never reaches the app. `serde_json` becomes a normal dependency of `inkterm-render` (already locked). The FR-MARK-4 statement "no other construct is unsupported" is corrected. | velato 0.12.0 has no default for a missing 2D rotation; an edit in memory keeps the owner's files unmodified, and a parser panic must never take the app down. | Coordinator (2026-11-20); layer count, 3D skip and the parse-only guard as built (2026-11-20) |

## 4. Merge map

- 3.11: Reduce Motion and plain mode turn the corner actors off; the love cat falls back to the OK mark.
- 4.12 Effects: a sub-part "Corner actors" with FR-LOT-1..9 (pointer to this annex); FR-WAN-3 gains the box parameter (D231); FR-WAN-4 gains `Skip::CornerBusy` (D225); FR-MARK-6 gains the love-cat replacement (D226); FR-MARK-5 / FR-WGPU-2 amendments (D230).
- 5.1 / STACK.md / NOTICE: the D228 crates (merged with M9 WP1d, D229); `assets/ASSETS.md` for the animations; `.gitignore` gains `assets/lottie-src/`.
- 7: the `[effects]` keys of FR-LOT-6.
- 9: the FR-LOT-8 rows.
- 10: suite T-LOT.
- 11: a new "M10 - Corner actors" heading, after M9.
- `docs/specs/settings-window.md`: the Motion rows and the file-only rows.
- `docs/specs/wanderer.md`: FR-WAN-3 (`unlit_ok` box, D231) and FR-WAN-4 (`Skip::CornerBusy`, D225).
- `docs/DEVIATIONS.md`: D216..D233, D242..D244, D249, D265 (D230 and D238 as amended for the buffer split; D246..D248 from the result-mark annex).
