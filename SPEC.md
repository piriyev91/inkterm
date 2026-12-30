# Inkterm - Technical Specification

Version 1.1 of the spec, 2026-11-16 (amended 2026-11-16: lamp carry; look proposals; lamp decisions; Q12-Q14 decisions; bottom lamp; mock-match defaults; Q17 decision). Status:
awaiting owner approval.

Changelog:
- 1.1 (2026-11-16), owner requests: (a) "carry the lamp" (3.3 Carry and 3.3.1, with
  cross-references in 3.11, FR-IN-5, FR-SEL-1, sections 6, 7, 10, 11 and Q9); (b) narrower fan:
  **proposed** `lamp.half_angle` 76 -> 45 (3.3, Q10); (c) more readable text outside the light:
  **proposed** higher outside-the-fan contrast gates (3.11, 3.5, Q11); (d) heavier type:
  **proposed** `font.weight` / `font.embolden` (3.7, 7, Q8). Items (b) to (d) are proposals; the
  1.0 values stay normative until the owner confirms new ones at his design review. (Later
  resolved for (d): both are real keys in section 7, `font.embolden` default 0.0, Q8 decided.)
- 1.1 update (2026-11-16): owner decided 3.3.1 (a) Option+click under 4 pt carries, Option+drag
  stays rectangular, (b) Shift+Option+click in mouse-mode apps, (e) Cmd shortcuts keep the lamp
  except the listed ones, Esc returns it and is consumed; (c), (d) recorded as assumptions;
  M2 offers two fan candidates (45 + band 3.0, or 52..60).
- 1.1 update: cursor blink on by default (owner) - 3.8 blink rules, DECSCUSR / mode 12,
  `cursor.blink_interval_ms` and `cursor.blink_timeout_s` (7), idle budget row (9), T-BLINK
  (10), builder rule 12 (13).
- 1.1 update: owner chose soft lamp, half_angle 56, edge 18, band_height 2.0, follow_ms 60
  (after the M2 demo; owner's words "Soft + cand. b + 60 ms"; `docs/DEVIATIONS.md` D55, D52
  candidate b, D40). 3.3 formula, parameter table and fan paragraphs, 3.5 note, 7 `[lamp]`,
  M2 demo, Q10 decided; Q11 still open; Q12..Q14 added (trade-offs from `docs/PARITY.md`).
- 1.1 update: owner decided copy-on-select on, Option+click lamp only, Cmd+Up/Down prompt jump
  (Q12: `selection.copy_on_select = true`, FR-SEL-2, 7; Q13: 3.3.1 (c) decided; Q14: Cmd+Up/Down
  jump to previous / next prompt with one-line fallback, Cmd+Shift+Up/Down scroll one line,
  section 6, FR-SH-2, FR-MENU-1).
- 1.1 update: owner chose the **bottom lamp** from a design mock (`docs/reference/design-mock-9.webp`,
  source artboard `Sheet.dc.html` of the "Inkterm Lamp Look" canvas): a fixture at the bottom
  edge of the focused sheet under the cursor column, light rising over the whole sheet, a soft
  paper light floor, plain I-beam cursor. New `lamp.model = "bottom" | "fan"` (default
  `bottom`), 3.3.2 (light field), 3.3.3 (fixture), 3.3 Carry per model, 3.5, 3.7, 3.8, 3.11
  (bottom-lamp gates G1 >= 7:1, G2 >= 4.5:1 everywhere), 7, 10, M2, Q8, Q11, Q15 (carry of the
  fixture, decided (a)). The decided fan (soft, 56 / 18 / 2.0) stays as `lamp.model = "fan"`.
  Also (owner request): no dark frame around the terminal by default: new
  `window.desk_margin` (default 0, earlier look 8), paper edge to edge with the title-bar strip
  in the lit paper tone, split dividers stay thin desk gaps (3.2, 3.9, 7); paper-tone tab bar
  as an assumption derived from that request (3.9, Q16).
- 1.1 update: mock-match defaults (owner approved the design mock's look and asked for bolder
  type; implemented and measured, `docs/STACK.md` "Mock match", `docs/DEVIATIONS.md` D59):
  light floor soft maximum exponent 4 -> 8 and computed floor 0.6002 (3.3.2, 3.5, 3.11); new
  `[lamp.bottom] colour = "#F9E3DD"` for the bottom model, `warmth` stays for the fan (3.3.2,
  7); ink palette 1 / 2 / 3 from the mock and foreground chroma x 0.90 (3.6); default
  `ink.style = "fresh"` (3.5, 7); `font.weight = "medium"` (3.7, 7, Q8 decided). Corner
  darkness (strict / midway / mock-exact) stays open for the owner (Q17).
- 1.1 update: owner chose mock-exact corners (Q17, his choice "Maketin eyni"): new
  `lamp.bottom.gates = "mock" | "midway" | "strict"` (default `"strict"` since the readability
  pass of 2026-12-09; `"mock"` remains the exact-mock option); with `"mock"` the
  bottom model's light floor is off, every cell is dark ink (emissive ink disabled in the
  bottom model) and the paper is not lightened, so the darkest text in the top corners is
  faint by design; the bottom gate becomes a measured regression floor recorded in
  `docs/STACK.md` by the M2 implementation. `"strict"` (G1 7:1 / G2 4.5:1, computed floor)
  and `"midway"` (G1 4.5:1 / G2 3.0:1) stay selectable (3.3, 3.3.2, 3.5, 3.11, 7, 10, Q11, Q17).
- 1.1 update (2026-11-17, M4 docs sync): bottom lamp replaced by a physical cone (point source
  at height `h = 0.5 * rx`, angular penumbra, beam profile; `lamp.bottom.half_angle` 56 in
  20..90, `edge` 8; `reach` and `band_height` removed; 3.3, 3.3.2, 7; `docs/DEVIATIONS.md`
  D71, supersedes D70); section 6 gains Clear scrollback (Cmd+Option+K) and Help (Cmd+Shift+/),
  D72, and Shift+PageUp / Shift+PageDown scrolling; M4 assumptions recorded as Q18.
- 1.1 update (2026-11-17, M4 docs sync, batch 2): bottom source height `h = 1.15 * rx`
  (owner request, carry the light higher; 3.3, 3.3.2, D71); `lamp.unfocused_dim` multiplies
  the lamp term of unfocused sheets only (3.3, D77, pending); new deviations D78 (IME gaps of
  winit 0.30), D79 (16 panes per window), D80 (quit Apple Event), D81 (print font); section 10
  gains the M4 multi-pane suites; Q18 (d) updated.
- 1.1 update (2026-11-17, M5 docs sync): accepted M5 deviations folded into the normative text:
  D84 (kitty `t=s` and delete `d=f` answer `ENOTSUP`, FR-IMG-1), D85 (sixel colour registers
  2..1024, FR-IMG-3, 7), D86 (hotkey slide 200 ms, Reduce Motion cross-fade, FR-HK-1, 3.11),
  D87 (bottom cone widened on sheets wider than 2:1, owner decision (a), 3.3.2), D88 (image
  layers and kitty `z`, FR-IMG-4, 5.6), D89 (hotkey panel activates Inkterm, coordinator
  decision (a), FR-HK-3), D90 (cursor after an image, FR-IMG-1..3), D91 (DA1 with sixel,
  FR-VT-5, 5.4), D92 (placement erase rules, FR-IMG-4, 5.4), D93 (asynchronous decode with a
  bounded queue, 5.4, SEC-5, SEC-6), D94 (command-finished notification policy, FR-SH-2,
  FR-SH-4); builder rule 13 (13).
- 1.1 update (2026-11-17, M5 closeout): M6 gains "M6 release readiness" (owner decisions:
  `MIT OR Apache-2.0`, ad-hoc signed DMG without notarization, Homebrew cask in an own tap, no
  auto-update or in-app network, release scope list).
- 1.1 update (2026-11-17, M5 closeout): D95 (fonts and sounds compiled into the binary, the
  bundle ships only the shell-integration scripts as files, 5.8); D96 (image memory excluded
  from the memory budgets, bounded by `images.memory_limit_mb` and the 256 MiB texture cache, 9).
- 1.1 update (2026-11-17, M5 WP9): D97 (an explicit image span in cells is re-measured with
  the current cell size; natural-size images keep their pixel size, FR-IMG-4); D98 (known
  limitation: the row of an image above the viewport can be slightly off after IL / DL inside
  history, FR-IMG-4); section 7 `[images]` notes that `enabled` covers all three protocols and
  that the limits are config-file only.
- 1.1 update (2026-11-17, M5 WP9/WP10): D97 amended (iTerm2 `preserveAspectRatio=1` images
  are aspect-fitted inside their cell span, top-left; `=0` and kitty `c` / `r` fill it, 4.8);
  D99 (`cargo deny` ignores RUSTSEC-2026-0192, `ttf-parser` unmaintained via cosmic-text, until
  an upgrade allows; re-checked in the M6 audit, M6 release readiness).
- 1.1 update (2026-11-17, M5 WP9 review): D98 amended (an anchor not in the viewport with a
  distance inside `0..rows` is not drawn that frame; a negative distance stays the negative
  row; anchors in the viewport are exact, 4.8).
- 1.1 update (2026-11-18, M6 WP0): M6 decisions D100..D118 recorded before implementation
  and linked from "M6 - Hardening": owner decisions D100 (history rewrite on a mirror, parked
  until publish), D101 (public identity, placeholders until publish), D102 (installs: `rustup`
  and `cargo-fuzz` only); coordinator decisions D103..D108 (nightly for fuzz only, universal
  build via `rustup` target and `lipo`, owner-typed key latency, GitHub private vulnerability
  reporting, version 0.1.0, read-only web research for WP3); builder defaults D109..D118.
- 1.1 update (2026-11-18, M6 fix): D119 (hotkey window abort on quit or close: the panel
  class swap must be undone before winit drops the window; regression `just e2e-hotkey`) and
  D120 (panic hook writes message, location and backtrace to `inkterm.log`, 5.1).
- 1.1 update (2026-11-18, M6 WP0): WP0 open points resolved: D100, D107, D111, D113, D115.
- 1.1 update (2026-11-18, M6 fix): D121 (owner: an IPC `NewWindow` with a `command` asks
  first, FR-CFG-6), D122 (zero-width marks capped at 16 per cell, FR-VT-2, SEC-6) recorded for
  WP2; D123 (minimum grid 2 columns x 1 row, as Alacritty; fixes a wide-character panic in a
  1-column grid).
- 1.1 update (2026-11-18, M6 WP1..WP12): D124..D126 (`just dist`: path remap, ad-hoc
  signature with hardened runtime, DMG layout; WP8), D127..D129 (vttest gaps: ISO 2022 sets,
  DA3 / DECREQTPARM, VT52 / DECDWL / LEDs / DECARM; WP4), D130 (`fuzz-check` in `just check`;
  WP1), D131 (key-latency probe in release builds; WP5), D132 (cursor-only frames repaint the
  overlay box; WP5), D133 (`--bench-hidden`; WP5), D134 (T-SOAK gate on phys_footprint, partly
  supersedes D114; WP6), D135 (CI details, pixel goldens skipped on hosted runners, README
  without the `xattr` alternative; WP10), D136 (memory budget at the default 100x30 grid; WP5),
  D137 (MSRV 1.91, supersedes the 1.90 of D5; WP10).
- 1.1 update (2026-11-18, M6 WP13): D138 (SEC-7 regression guard: `just net-guard`, part of
  `just check`, fails on a network or TLS crate in the macOS dependency graph; builder decision).
- 1.1 update (2026-11-18, M6 WP13): DEVIATIONS closeout (statuses, WP links, superseded
  entries) and the owner sign-off pack `docs/m6/SIGNOFF.md`; no normative text changed.
- 1.1 update (2026-11-19): D139 reading mode no longer turns on for a hidden terminal cursor
  (3.3 triggers, M2 demo line, Q5; alt screen per owner choice, primary screen builder decision);
  D140 hide-while-typing uses `NSCursor setHiddenUntilMouseMoves` (KEY-5; builder decision);
  D141 `MouseCursorDirty` refreshes the pointer icon (builder decision).
- 1.1 update (2026-11-19, next milestone, awaiting owner approval): clear-screen letter fall
  (4.12, FR-FX-1..9, `[effects]`, T-FALL; D142..D153, `docs/specs/clear-fall.md`); native
  Settings window editing the same TOML file (4.13, FR-SET-1..7, FR-CFG-3 reworded,
  `open_config_file`, T-SET, Q1; D154..D163, `docs/specs/settings-window.md`); mechanical
  keyboard sound pack (FR-SND-5..10, `sound.pack`, T-SND, Q3; D164..D171,
  `docs/specs/sound-pack.md`). The three drafts are the detailed annexes.
- 1.1 update (2026-11-19, M8, confirmed by the coordinator): the wanderer, a line-art figure
  that about once a minute walks into the unlit corner of the focused pane (4.12 Wanderer,
  FR-WAN-1..8; 3.11; 5.1 `tiny-skia`; 5.6 pass B composite and binding 6; `effects.wanderer` in
  7; section 9 rows; T-WAN; M8; D183..D193, `docs/specs/wanderer.md`, the detailed annex).
- 1.1 update (2026-11-19, M9, spec only): command-result mark (originally an OK hand or a circled X at the
  top-right of a pane after an OSC 133 command finishes; 4.12 Result mark, FR-MARK-1..9; 3.9;
  3.11; FR-SH-1; 5.6 the GPU stroke layer and figure atlas at binding 6; `effects.result_mark`
  in 7; section 9 rows; T-MARK; D197..D208, D215) and the wanderer moved onto that GPU stroke layer
  (FR-WGPU-1..6, tiny-skia removed; D209..D214, resolving D196); `docs/specs/result-mark.md`,
  the detailed annex. **Amendment 2 (2026-11-20, owner):** the marks are the owner's Lottie clips
  ("like button" on success, "Bouncy Fail" on failure) in their own colours, drawn by a GPU Lottie
  layer built in M9 (velato for evaluation, `docs/specs/lottie.md` FR-LOT-1, -2, -9); the
  artboard geometry, glow and timing are dropped (D234..D241, D246; D200, D202..D204, D207, D215
  superseded).
- 1.1 update (2026-11-20, owner bug): the lamp always slides on Enter. The 40% distance rule
  no longer decides between slide and crossfade for cursor moves; a crossfade is kept only for
  far jumps (ED 2 / RIS, alternate-screen switch, cursor up by more than 2 rows, pane or tab
  switch, carry grab) (3.3 "Follow", 3.3.2, 3.3.3, T-LAMP; D245).
- 1.1 update (2026-11-20, owner request): tests run fully automated. `just ci` (profiles `full`
  and `fast`), isolated stages, `target/ci/last.txt` summary, git hooks, the IPC test without
  timers, test temp-dir hygiene, an inert GitHub workflow, the agent test rule and suite T-CI
  (10; D250..D260, `docs/specs/ci.md`, the detailed annex).
- 1.1 update (2026-11-20, ci Amendment 1): the max frame gap row is gated against the 1-minute
  load average sampled around the throughput loop (FAIL below half the logical cores,
  PROVISIONAL above, never silent; D261); the
  GPU budgets are gated from the per-process AGX GPU counter, SKIP `no-agx` without it (M9 WP2
  step 0; D262); the idle frame gate counts only drawn panes (fixed bug, D263); a libtest stage
  that runs no test fails; `bench-wanderer` stays an honest FAIL until the M9 WP2 GPU port
  (`docs/specs/ci.md` section 16). The SPEC 9 memory rows are measured as phys_footprint
  (`footprint -p`, settled steady state, median of 5, peak <= 300 MB) instead of RSS (D264).
- 1.0 (2026-11-16): first version.

Inkterm is a native macOS terminal emulator with the functional scope of Terminal.app / iTerm2
core, rendered as typewriter text on a sheet of paper lit by a warm lamp that follows the cursor.

This document is the single source of truth for the build. It is self-contained: the builder
needs nothing else except the eight reference screenshots listed in section 3.1.

Conventions: **MUST** = required for v1, **SHOULD** = required unless the builder documents a
blocking reason in `docs/DEVIATIONS.md`, **MAY** = optional. "unverified - builder must check"
marks a claim that was not confirmed against a primary source when this spec was written.

---

## 1. Goal and non-goals

### 1.1 Goal

A daily-driver terminal for macOS that:

1. Is functionally complete and correct: login shell over a PTY, full xterm/VT emulation,
   truecolor, scrollback, tabs, splits, search, selection, profiles, IME, mouse reporting, modern
   protocols (kitty keyboard, OSC 8, OSC 52, OSC 133/7, image protocols).
2. Looks like a typewriter page under a lamp: heavy slab typewriter type with imperfect ink, on
   textured paper, in a dark scene where the only light is a warm cone centred on the cursor.
3. Stays legible and fast: the skin never costs correctness, and one switch ("plain mode")
   removes every legibility-affecting effect.

### 1.2 Decisions already made (do not reopen)

| Topic | Decision |
|---|---|
| Name | Inkterm (binary `inkterm`, bundle `Inkterm.app`, bundle id `dev.inkterm.Inkterm`) |
| Platform | macOS only, Apple Silicon and Intel, minimum macOS 14 (see open question Q4) |
| Language / stack | Rust, built from scratch on `alacritty_terminal` + `winit` + `wgpu` (section 5) |
| Lamp behaviour | Follows the terminal cursor of the focused pane (1.1 update: by default along the bottom edge of the sheet, cursor column only; 3.3.2) |
| ANSI colours | Muted ink palette by default; exact colours available by setting |
| Themes | `lamp` (dark, default) and `daylight`; light effect can be turned off; plain mode |
| Extras in v1 | Shell integration, image protocols (Kitty, iTerm2 inline, Sixel), global hotkey drop-down window, typewriter sounds (default off) |
| Distribution | Local `.app` bundle built with cargo + `just`; no signing, notarisation, DMG or updater |

### 1.3 Non-goals for v1

- Linux or Windows support; a `TERM` database entry of our own (we use `xterm-256color`).
- tmux control mode (`tmux -CC`), triggers, scripting API, broadcast input, session recording.
- Automatic shell-integration injection (scripts are shipped; the user sources them).
- Kitty graphics animation and Unicode-placeholder placements; ReGIS; Tektronix.
- Restoring scrollback content or running processes across restarts (layout and cwd only).
- Full VoiceOver screen-reader support (see open question Q7).
- Any network feature of its own: no telemetry, crash upload or font download (updates come through Sparkle,
  connections to hosts through the system's `ssh`, SEC-7).
- Copying anything from the reference app (section 3.1): no name, icons, artwork, fonts shipped
  by it, or sounds. The reference defines a mood, not assets.

---

## 2. Glossary

- **Pane**: one terminal (PTY + grid). **Tab**: a tree of panes split horizontally/vertically.
  **Window**: a native window holding tabs.
- **Sheet**: the paper rectangle a pane is drawn on. **Desk**: the dark area around sheets.
- **Lamp**: the light source model of section 3.3. **Ink**: the glyph rendering model of 3.5.
- **Skin**: everything in section 3. **Plain mode**: skin reduced to flat paper + clean glyphs.

---

## 3. Visual design specification

### 3.1 Reference

Eight reference screenshots of an iOS typewriter notes app (reference only) are supplied by the
owner at hand-off. **Builder rule:** at the very start copy them to
`docs/reference/ref-1.webp ... ref-8.webp` in the repo (git-ignored: they are third-party
screenshots and MUST NOT be committed or shipped). If they were not supplied, ask the owner.

What the reference shows (all colours are eyeballed estimates; M0 tunes them side by side):

- A dark, warm scene. Unlit areas are near-black brown, about `#120D0B` to `#1C1512`.
- A sheet of paper with no visible own colour in the dark. Its only illumination is a warm,
  pinkish-beige light that originates at the typing point near the bottom centre of the sheet
  and spreads upward and outward. Peak lit paper is about `#E6C3B5`; mid falloff about
  `#9A7468`; the far corners fall to about `#332622` and then into the scene black.
- The light is a wide fan opening upward with a soft but visible side edge; it is far brighter
  above the typing point than
  below it, with a strong vignette toward the top corners of the sheet.
- At the typing point: a small dark type-guide shaped like a serifed "I", and under it a small
  dark lamp housing with two amber dots (about `#F2A33A`).
- Text: heavy slab-serif typewriter face, ink colour about `#1A1210`, with uneven density from
  glyph to glyph, slightly soft edges, small baseline and rotation irregularities. Text is
  crisp and dark near the light and sinks into shadow far from it.
- Chrome: a thin dark pill-shaped bar (about `#1E1815` on `#15100E`) with small cream icons
  (about `#E9DFC8`) and a small cream counter in the top-right corner of the sheet.

Verified facts about the reference app's feature set, used as inspiration for settings only:
textured paper; imperfect ink with styles Fresh / Seasoned / Worn / Clean and adjustable
darkness; mechanical sounds grouped by action; bell strength options; a night lamp with
adjustable warmth, brightness and coverage; glow that fades into glowing ink in the dark.

### 3.2 Scene and layout

- The window content is one GPU surface. Background is the **desk**: `#0F0B0A` (lamp theme).
- Each pane is a **sheet**: paper rectangle with 14 pt inner padding on all sides, corner radius
  3 pt, and a 1 px darker edge (albedo x 0.85) to read as a paper edge.
- **No desk frame by default (1.1 update, owner request with the bottom lamp).** The sheets are
  inset from the window content edges by `window.desk_margin` (pt, default **0**, range 0..40;
  the earlier look is 8). With 0 a single pane's paper fills the window content area edge to
  edge, including the strip under the transparent title bar (3.9): there is no dark frame
  around the terminal, and the vignette and falloff of the lamp (3.3, 3.3.2) happen on the
  paper itself. The inner padding (`window.padding`) and the bottom padding that holds the
  fixture (3.3.3) stay and are paper. Where a sheet edge lies on the window edge it has no
  corner radius and no darker 1 px edge (the window's own corner mask applies); the radius and
  edge are drawn only on edges facing desk (a divider, or `desk_margin` > 0). The desk spill
  and contact shadow of 3.3.2 exist only where desk is visible.
- Split dividers are 6 pt of desk between sheets; the draggable hit area is 10 pt. This holds
  with `desk_margin` 0 as well: splits (M4) stay separated by thin desk-coloured gaps, while
  their outer edges reach the window edges.
- All sheets in a window are lit by the same lamp, so light spills across dividers.
- Colour math is done in linear light; output is sRGB. The final pass MUST apply ordered or
  blue-noise dithering of +-0.5 LSB so dark gradients show no banding.

### 3.3 Lamp model

The lamp is a 2D light field evaluated per pixel in the post-process pass.

**Two models (1.1 update).** `lamp.model` selects the light field: `"bottom"` (**default**,
owner decision from the design mock, 3.3.2 and 3.3.3) or `"fan"` (the cursor-anchored soft fan
decided after the M2 demo, specified in the rest of this section). Both share `coverage`,
`brightness`, `ambient`, `spill`, `flicker`, `follow_ms`, `unfocused_dim`, the vignette and the
behaviour rules below (follow, flicker, reading mode, focus, dimming, light off, carry), except
where 3.3.2 restates a rule for the bottom model. The radial falloff, `warmth`, `core_radius`,
`below_ratio`, `tail`, `drop`, `half_angle`, `edge` and `band_height` in `[lamp]` belong to the
fan model; the bottom model is a physical cone (3.3.2, D71) with its own values in
`[lamp.bottom]`, where `coverage` sets the source height. Switching the model at
runtime (config reload) crossfades the light over 150 ms and ends a carry.

**Fan model** (`lamp.model = "fan"`). The shape matches the reference: the lamp sits just below the typing line, throws almost
nothing downward, and opens upward as a fan with a soft but visible side edge.

Definitions (all lengths in points, window coordinates, y down):

```
origin o    = bottom-centre of the cursor cell of the focused pane + (0, drop * cell_height)
w           = p - o
theta       = angle between w and "up" (0,-1), 0..180 degrees
cone        = 1 - smoothstep(half_angle - edge, half_angle + edge, theta)   # fan opening upward
core        = exp(-(length(w) / (core_radius * cell_height))^2)             # round glow around the lamp
band        = exp(-((p.y - cursor_row_centre_y) / (band_height * cell_height))^2)   # the row being edited
shape       = 1 - (1 - cone) * (1 - core) * (1 - band)                    # smooth union, >= max(...)
s           = smoothstep(-2 * cell_height, +2 * cell_height, w.y)          # reach blend around the lamp row
ry_eff      = mix(ry, ry * below_ratio, s)                                  # = ry + (ry*below_ratio - ry) * s
u           = ( w.x / rx,  w.y / ry_eff )                                   # very short reach below
d           = length(u)
radial      = mix( exp(-2.0 * d*d), 1.0 / (1.0 + 4.0 * d*d), tail )
f           = radial * (spill + (1.0 - spill) * shape)
light       = ambient + brightness * flicker(t) * f
v           = 1.0 - vignette * smoothstep(0.55, 1.15, r)    # r: shared definition below (fan: unscaled)
lit(p)      = lamp_colour * light * v                       # lamp_colour = (1,1,1) when the lamp is off or in plain mode
pixel       = surface_colour(p) * lit(p)                    # paper and dark ink; emissive ink: see 3.5
```

`p` is the pixel (or, for the ink-state map and T-CONTRAST, the cell centre) in window
coordinates. **Normalised radius, shared by both models:** `r = length( (p.x - c.x) / (W / 2),
(p.y - c.y) / (H / 2) )`, with `c`, `W`, `H` the centre, width and height of the window content
area (the GPU surface, title-bar strip included); `r` = 1 at the middle of each window edge,
about 1.41 at the corners. The fan model uses `r` as is; the bottom model scales it by 0.77
(bottom-only; 0.85 before aligned colour sampling against the mock, all sampled points within
Delta E76 2.8, `docs/STACK.md`; 3.3.2). `smoothstep(e0, e1, x)` is the GLSL function: `t = clamp((x - e0) / (e1 - e0), 0, 1)`,
`t * t * (3 - 2 * t)`. **Soft lamp (normative since the 1.1 update, owner decision after the M2
demo; `docs/DEVIATIONS.md` D55).** Two terms differ from 1.0, which used
`shape = max(cone, core, band)` and switched the vertical reach from `ry` to
`ry * below_ratio` exactly at `w.y = 0`: (1) the reach is blended by the smoothstep `s` over
+-2 cell heights around the lamp's row (the half-width 2.0 cells is a fixed constant, not a
config key; `SOFT_REACH_CELLS` in `crates/inkterm-render/src/model/look.rs:115`), so there is
no horizontal "horizon" across the sheet at the lamp's row and no dark V under the lamp;
(2) the three terms combine by the smooth union `1 - (1-cone)(1-core)(1-band)`, which is never
below `max(cone, core, band)` and has no crease where two terms cross. Reading mode is
unaffected (`shape = 1`, `below_ratio = 1`, so `ry_eff = ry`). Reference implementation:
`crates/inkterm-render/src/model/lamp.rs:344-362` (`combine`, `reach`) and
`shaders/pass_b.wgsl:139-150`; model and shader must stay identical (model-vs-render
tolerance 2%), and `lamp::soft_lamp_has_no_kink_at_the_lamp_row` checks that the largest slope
jump is below 1/4 of the 1.0 formula's. The 1.0 hard variant is no longer a product setting;
the builder may keep it only as a debug switch.

Parameters, defaults and ranges (config keys in section 7; `drop`, `half_angle`, `edge` and
`band_height` are fan-model keys, the bottom model's own values are in 3.3.2):

| Parameter | Default | Range | Meaning |
|---|---|---|---|
| `model` | `bottom` | `bottom` \| `fan` | light field model: 3.3.2 (bottom) or this section (fan) |
| `coverage` | 0.50 | 0..1 | maps linearly to `rx` = 260..900 pt; `ry = 0.8 * rx`; the bottom model uses only the source height `h = 1.15 * rx` (3.3.2) |
| `brightness` | 1.00 | 0.3..1.6 | peak intensity |
| `warmth` | 0.55 | 0..1 | lamp colour from `#FFE9D6` (0) to `#FFB98A` (1), interpolated in linear RGB |
| `ambient` | 0.16 | 0.05..0.6 | light floor everywhere |
| `drop` | 3.5 | 0..6 | how far below the cursor cell the lamp sits, in cell heights |
| `half_angle` | 56 | 40..90 | half opening angle of the fan, degrees from vertical (1.0: 76) |
| `edge` | 18 | 2..30 | softness of the fan's side edge, degrees (1.0: 12) |
| `core_radius` | 4.0 | 0..8 | radius of the round glow around the lamp, in cell heights (reaches the cursor row) |
| `band_height` | 2.0 | 0..3 | half-height of the lit band along the cursor row, in cell heights; 0 disables the band (1.0: 0.9) |
| `spill` | 0.06 | 0..0.3 | fraction of light leaking outside the fan |
| `below_ratio` | 0.12 | 0.05..0.15 | vertical reach below the lamp relative to above |
| `tail` | 0.35 | 0..1 | weight of the long soft tail |
| `flicker` | 0.015 | 0..0.05 | amplitude of brightness noise; 0 disables |
| `follow_ms` | 60 | 0..400 | time constant `tau = 1/omega` of the critically damped ease toward the cursor (1.0: 120; D10, D40) |
| `unfocused_dim` | 0.85 | 0.5..1 | multiplies the lamp term (`brightness * f`) of the unfocused sheets only; ambient light, the desk and the focused sheet are not dimmed (D77) |
| `reading_mode` | true | bool | see "Reading mode" below |
| `carry` | true | bool | pick the lamp up with the mouse, see "Carry" below |
| `carry_modifier` | `option` | `option` \| `none` | modifier of the carry gesture; `none` disables it |

`vignette` is a theme property, not a lamp property (`appearance.vignette`, default 0.55 in the
`lamp` theme and 0.15 in `daylight`, range 0..1).

Why the band and the deep `drop`: the ink of a cell is either dark or emissive (3.5), so the
row being edited must not straddle the fan edge. The band lights the cursor row along its
whole width (dimming only with horizontal distance); with `band_height` 2.0 it still gives
`exp(-0.25)` = 0.78 one row above or below the cursor and `exp(-1)` = 0.37 two rows away, which
covers the rows just above the cursor where the narrower fan's edge crosses them. The 3 rows
directly below the cursor sit inside the round glow (`drop` 3.5, `core_radius` 4.0); rows
further below the lamp are in shadow and use emissive ink. With the decided values (soft lamp,
`half_angle` 56, `edge` 18, `band_height` 2.0, other 1.0 defaults) T-CONTRAST reports 0 ink
flips within +-20 columns of the cursor while a whole line is typed (`docs/DEVIATIONS.md`
D52, D55; tests `t_contrast::lamp_candidates_a_and_b`, `diagnostic_rows_above_while_typing`).
For comparison, 56 needs `band_height` >= 1.5 for 0 flips with a snapped lamp and 2.0 with the
eased lamp; 45 with the 1.0 `band_height` 0.9 flipped 227 cells (D52). The exact columns where
the fan edge crosses each row above the cursor are recomputed in `docs/STACK.md` for these
values (the 1.0 figure "about 32 columns" applied to 76 only).

**Fan width (decided, 1.1 update).** The owner found the 1.0 fan (`half_angle` 76, `edge` 12)
too wide. The M2 demo offered two switchable candidates on top of the soft lamp, (a)
`half_angle` 45, `edge` 20, `band_height` 3.0 and (b) `half_angle` 56, `edge` 18,
`band_height` 2.0 (`crates/inkterm-render/src/model/look.rs:480-482`, D52); the owner chose
(b). The edge was widened from 12 to 18 degrees so the straighter fan sides stay soft (D55).
`drop` 3.5 and `core_radius` 4.0 stay at their 1.0 values (raising them instead of the band
worked less well: `drop` 5 / `core_radius` 6 gave 25 flips, 6 / 8 gave 6; D52). T-CONTRAST
with these values passes every gate of 3.11 for every style and theme with the same minima as
1.0 (lamp theme, Seasoned: G1 fan 7.96 / elsewhere 3.29, after sweep 3.13; G2 fan 4.69 /
elsewhere 2.68, after sweep 2.59; D52, D55), because the minima sit at the dark/emissive
switch and inside `d <= 0.5`, which the half angle does not move. G1/G2 are never lowered to
fit a fan shape; any later change of these values re-runs T-CONTRAST.

Behaviour rules (both models; the bottom model's variants of follow, reading mode, focus,
flicker, light off, reduced motion and carry are in 3.3.2 "Behaviour rules for the bottom
model", which take precedence there):

- **Follow:** the lamp centre eases toward its target with a critically damped spring of time
  constant `follow_ms`, read as `tau = 1/omega`; no overshoot. With the default 60 ms a
  one-cell step reaches 95% after about 0.29 s and settles (0.3 px) after about 0.39 s (D40;
  1.0 had 120 ms: 0.575 s / 0.73 s).
- **Slide or crossfade (D245, owner 2026-11-20: the lamp always slides on Enter).** Once per
  frame, for each visible pane, the cursor position `(c1, r1)` is compared with the cell the
  lamp last targeted in that pane, `(c0, r0)`. Rows are absolute lines, not viewport rows
  (viewport row minus `display_offset`, or the grid line), so scrolling the viewport is not a
  cursor move. Only these two end points count: a burst of output between two frames is one
  move, and retargeting keeps the spring's velocity (the existing coalescing; no per-byte
  history). The move **crossfades** (150 ms) only when it is a far jump:
  (a) an ED 2 (erase the whole display: `clear`, Ctrl+L, the `^L` of Cmd+K) or a RIS was
  parsed in that pane since the lamp last targeted a cell in that pane, on either screen;
  (b) the pane entered or left the alternate screen since the lamp last targeted a cell in
  that pane;
  (c) the cursor moved up by more than `N = 2` rows on the same screen (`r1 < r0 - 2`).
  A change of `display_offset` alone is never a far jump; (a) and (b) still apply in that
  frame. Two further far jumps are not
  cursor moves and keep their own rules: a pane or tab focus change (the pane-focus
  crossfade, 3.3.2 "Follow", unchanged) and the carry grab (3.3 Carry; the grab is the only
  place where the 40%-of-window-diagonal rule remains). When a pane becomes visible again
  (tab switch, unzoom), takes the focus, or its layout changes (`apply_relayout` with a
  change: resize, split, zoom), it is marked for a reset; the first lamp update after that
  which reads a fresh snapshot of the pane consumes the reset, **whether or not the cursor is
  visible**:
  - **cursor visible:** the lamp is placed at the current cursor at once (no slide, no sweep,
    no crossfade of its own; after a reflow it lands on the new cursor cell) and the stored
    cell, screen and erase count are reset to the current values without classifying, so
    output that arrived while the pane was hidden never sweeps across the sheet;
  - **cursor hidden** (DECTCEM off) with its row known: only the stored values are set from
    that row (and the current screen and erase count); the skin is untouched (D139);
  - **cursor out of view** (scrolled away): only the stored cell is cleared, so the next
    visible cell is a fresh placement.
  **Without a pending reset**, a frame whose cursor is hidden or out of view changes nothing:
  the stored values stay, and the next visible cell is classified against them by the rule
  above (for example, scrolling the cursor out of view and back slides, since a
  `display_offset` change suppresses (c); a hidden ED 2 followed by a reveal crossfades, since
  the erase count changed). **Carry:** the stored values stay; the eased carry return updates
  them and clears any pending reset, and the return is always eased (never an instant
  placement).
  Every other cursor move **slides** with the follow above, whatever its distance. This covers
  every carriage-return-style move: the cursor to an earlier column of the same row (CR), or
  down by any number of rows on the same screen (Enter after a short or a long line, the soft
  wrap of a long line to `row + 1`, column 0, a prompt that prints a blank line first, command
  output followed by the next prompt; also on the alternate screen, where tmux and screen run
  the shell). Same-row moves to a later column (typing) and moves up by 1 or 2 rows (line
  editing across a wrapped command line, a two-line prompt redraw) slide too. When the cursor
  stays on the bottom row while the content scrolls, `r1 = r0` and the move slides. A
  multi-line progress redraw on the primary screen (cursor up N rows and rewrite, e.g.
  indicatif, docker compose) slides when a frame sees its end points and may crossfade when a
  frame lands mid-redraw with the cursor more than 2 rows up; this follows the owner's rule
  and is accepted (a hidden cursor or synchronized output, mode 2026, avoids it). A far jump
  starts no crossfade when the lamp origin and the reading state are unchanged (the bottom
  model's pose also carries the cursor row centre, which changes with every row, so pose
  equality is not the test); a vertical-only jump in the bottom model is such a case. The
  slide has no distance-dependent parameter: the same spring with `tau = follow_ms` covers 95%
  of any distance in about 0.29 s at 60 ms; only the time to settle within 0.3 px grows with
  the distance (about 0.62 s for 1000 px). Reduced motion (3.11) keeps the 100 ms crossfade
  for every move, and a layout change (resize, split, zoom) still places the lamp at once.
- **Flicker:** `flicker(t) = 1 + amp * n(t)`, where `n` is smooth noise in -1..1 with energy
  between 2 and 9 Hz (two incommensurate sines plus value noise). Flicker frames are capped at
  30 fps and stop entirely when the window is not visible or the app is inactive.
- **Reading mode** (`lamp.reading_mode`, default on; an addition not requested by the owner,
  see open question Q5): when no meaningful cursor exists, the lamp becomes a wide round light
  so the whole sheet is readable: origin = centre of the focused sheet, `shape = 1`,
  `below_ratio = 1`, `rx`/`ry` x 2.5 (bottom model: origin = the fixture eased to the sheet's
  horizontal centre in the bottom padding, floor applies; 3.3.2). Triggers:
  (a) the viewport is scrolled back so the cursor is off-screen; (b) the search overlay is
  open. A hidden terminal cursor (DECTCEM reset) is not a trigger, on any screen (D139: TUIs
  such as herdr mirror `?25l` continuously). Leaving reading mode eases back over 200 ms.
- **Focus:** when the window loses key status the scene dims to 70% over 200 ms.
- **Dimming is a final multiplier, not part of the light.** Window-blur dim and the
  visual-bell pulse are applied as one scalar at the very end of pass B, equally to paper,
  dark ink and emissive ink (and washes and images). They are not part of `light`. The
  ink-state map (3.5) and T-CONTRAST are computed from the undimmed, unpulsed, unflickered
  light, so losing focus or a bell never changes any cell's ink state or the ratio between
  ink and paper.
- **Unfocused panes (D77, pending owner):** `lamp.unfocused_dim` multiplies the lamp term
  (`brightness * f`) of the unfocused sheets only; ambient light, the desk and the focused
  sheet are not dimmed. The pane's ink-state map follows the dimmed lamp term, and the dim
  eases with the pane-focus crossfade.
- **Light off:** `lamp.enabled = false` renders `light = 1.0` everywhere (no fan, no flicker,
  no emissive ink) with **neutral white light**: `lamp_colour` is replaced by `(1, 1, 1)`, so
  the paper shows its own albedo untinted. The same holds in plain mode. `warmth` only has an
  effect while the lamp is on. The theme's paper, ink and vignette still apply; only plain mode (3.10)
  also removes the vignette.
- **Carry** (owner request, 1.1; `lamp.carry`, default on): the user picks the lamp up with the
  mouse and lights wherever the pointer goes. Plain clicks and text selection are unchanged.
  Conflicts with existing bindings and their resolutions are listed in 3.3.1.
  - **Lit area:** the cells of the **focused** pane whose current ink-state (3.5) is **dark**,
    i.e. where the paper is lit well enough that dark ink beats emissive ink. In reading mode
    and wherever emissive ink never triggers (daylight with the lamp on, increase contrast) this
    is the whole focused sheet; with the bottom model emissive ink is disabled (3.5, Q17
    update), so the lit area is the whole focused sheet. Reason: it is exactly
    what the user sees as "lit" (dark type on bright paper), it is already computed, it is
    stable under hysteresis, and it needs no new threshold; Option+click in shadow stays free
    (3.3.1 c). "Anywhere on the sheet" was rejected as a rule of its own because the owner
    asked for a grab on the light and it would claim Option+click everywhere; with the bottom
    model it follows from this rule (the whole sheet is lit), which 3.3.1 (c) already accepts
    since Option+click has no other meaning.
  - **Grab:** mouse-down on a cell of the lit area with the carry modifier (`lamp.carry_modifier`,
    default `option`, either Option key, independent of `option_as_meta`), never with Cmd or
    Ctrl held, followed by mouse-up with the pointer moved no more than the drag threshold
    (4 pt). Allowed modifier sets: **without a mouse mode**, Option or Shift+Option (both carry
    identically); **with a mouse mode active**, Shift+Option only, since plain Option+click goes
    to the application (3.3.1 b). The grab commits on that mouse-up. Movement beyond the
    threshold makes the gesture a rectangular selection (FR-SEL-1), never a carry. The held
    state persists after the click; no button needs to stay down.
  - **While held:** for the **bottom model** the fixture detaches from the bottom edge and
    follows the pointer freely in 2D, with the light rising from it (3.3.2 "Carry", owner
    decision Q15 (a)); everything else in this bullet and the next ones applies to both models
    unless marked fan. **Fan model:** the lamp target is the pointer position `m`, treated as the bottom-centre
    of a virtual cursor cell: `o = m + (0, drop * cell_height)`, `cursor_row_centre_y = m.y -
    0.5 * cell_height`, continuous (not snapped to cells). The lamp eases toward it with the
    same critically damped follow (`follow_ms`); the 40% crossfade rule applies only to the
    grab, not to pointer motion. The **cursor-row band follows the lamp**, not the text cursor:
    any key releases the lamp before it reaches the PTY, so no typing happens while carried and
    a band left on the cursor row would be a detached stripe. The pointer may cross dividers
    onto other sheets (light spills as usual, focus does not change on hover); when it leaves
    the window the target stays at its last in-window position. Pointer cursor SHOULD be an
    open hand over the lit area while the carry modifier is held and a closed hand while carried.
  - **Mouse while held:** no mouse event (motion, button, wheel) is forwarded to the
    application, whatever mouse mode is active. Local gestures keep working as if no mouse mode
    were active (no Shift needed): selection of all kinds (FR-SEL-1, the lamp keeps following
    during a drag), right-click / Ctrl-click context menu (FR-MENU-3; the target freezes while
    the menu is open), Cmd-hover and Cmd-click links (FR-LNK-1). The wheel scrolls scrollback
    only; alternate-screen arrow emulation (FR-IN-5) is suppressed. A repeated grab gesture is a
    no-op.
  - **Release:** (a) any key-down that Inkterm would deliver to the PTY or the IME (printable
    keys, Return, Backspace, Tab, arrows, Ctrl and Option-as-Meta combinations, start of IME
    marked text): the lamp is released and the key is delivered normally, never swallowed;
    (b) paste into the PTY (Cmd+V, Paste Escaped, drag-and-drop); (c) **Esc: releases and is
    consumed**, not sent to the application (3.3.1 e). Modifier-only key events never release,
    even when the kitty protocol reports them to the application, so lifting Option after the
    grab does not drop the lamp. Inkterm shortcuts do not release, except those listed under
    "Ends immediately" and Cmd+F.
  - **Return:** on release the target goes back to the text cursor of the focused pane (bottom
    model: the bottom-edge anchor under the cursor column, 3.3.2; or to
    the reading light if a reading-mode trigger holds) and the lamp eases there with the
    critically damped follow; the return is always a sweep, never a jump, and the 40% crossfade
    rule does not apply to it.
  - **Ends immediately (no carry state left):** the window loses key status, the focused pane
    changes (click in another pane, pane/tab navigation, split, close, zoom), Cmd+F (search
    opens reading mode), Cmd+L (lamp off), Cmd+Shift+L (theme switch; the lamp is off in
    daylight by default) and Cmd+Shift+P (plain mode), the window is hidden, minimised or occluded, the hotkey window hides,
    `lamp.enabled` becomes false, plain mode turns on, or a config reload sets `lamp.carry =
    false` or `carry_modifier = "none"`. The lamp then returns to its normal target by the
    rules that already apply (eased, or no lamp at all when it is off).
  - **Reading mode:** grabbing is allowed in reading mode. While held, reading-mode triggers are
    suspended (the user is placing the light, e.g. to read scrollback); the lamp is the normal
    fan at the pointer. On release reading mode resumes if a trigger still holds.
  - **Ink-state map:** recomputed as the lamp moves, exactly as for cursor follow; hysteresis
    (`ink.glow_hysteresis`) applies unchanged, so sweeping the lamp never flickers ink.
    T-CONTRAST gates apply with the lamp at any carried position.
  - **Reduced motion:** grab and return become the 100 ms crossfade of 3.11 instead of a sweep;
    while held the lamp sits at the pointer without easing (motion is user-driven).
  - **Disabled:** plain mode, `lamp.enabled = false` (including daylight with the lamp off),
    `lamp.carry = false` or `lamp.carry_modifier = "none"`. The gesture then behaves as without
    this feature. The carry state is per window and is never persisted (FR-WIN-2).

#### 3.3.1 Carry: conflicts with existing bindings

Each item states the conflict and its resolution. (a), (b), (c) and (e) were decided by the
owner on 2026-11-16 ((c) via Q13); (d) is an assumption the builder implements unless the owner
decides otherwise before M3 (Q9).

- **(a) FR-SEL-1 Option-drag = rectangular selection.** Both start with Option+mouse-down.
  DECIDED by owner: decide on mouse-up: no movement beyond 4 pt -> carry (if on the lit area);
  more -> rectangular selection exactly as today. Consequence: a rectangular selection started
  on the lit area is unchanged, and Option+click has no other meaning today. Option+double-click
  is not defined in v1 (the carry commits on the first mouse-up, no double-click delay).
- **(b) Mouse reporting (FR-IN-5).** With a mouse mode active, Option+click goes to the
  application with the Meta bit, which vim, tmux and others may use. DECIDED by owner: with a
  mouse mode active Option+click keeps going to the application, and the carry gesture is
  **Shift+Option+click** (Shift already means "local" in FR-IN-5; Shift+Option+drag is a local
  rectangular selection). Without a mouse mode, plain Option+click carries.
- **(c) `option_as_meta` and macOS Option+click cursor positioning.** `option_as_meta` affects
  keys only; the carry accepts either Option key. Terminal.app and iTerm2 move the text cursor
  on Option+click by sending arrow keys (unverified - builder must check); this spec does not
  include that behaviour, and carry now claims the gesture on the lit area. DECIDED by owner
  (Q13): Option+click is lamp carry only; it never moves the shell cursor, and cursor
  positioning stays out of v1. If wanted later, it takes Option+click **outside** the lit area
  or another modifier (e.g. Cmd+Option+click), never the carry gesture.
- **(d) Context menu / Ctrl-click (FR-MENU-3) and Cmd-click links (FR-LNK-1).** ASSUMPTION,
  pending owner confirmation: Ctrl and Cmd take precedence: Ctrl+Option+click opens the context
  menu, Cmd+Option+click follows FR-LNK-1; neither carries. While carried, right-click /
  Ctrl-click opens the context menu without Shift and the lamp stays held; a menu item that
  changes focus ends the carry.
- **(e) Keys while carried.** DECIDED by owner: Cmd shortcuts do not return the lamp (e.g.
  Cmd+C copies with the lamp held), except those that change focus, open search (Cmd+F) or
  switch the lamp off (Cmd+L, Cmd+Shift+L to daylight, Cmd+Shift+P), which end the carry; Cmd+V
  releases as it writes to the PTY. Esc returns the lamp and is **consumed**: it is not sent to
  the application.

#### 3.3.2 Bottom lamp model (default, `lamp.model = "bottom"`)

Owner decision (1.1 update) from the design mock `docs/reference/design-mock-9.webp`, whose
source is the artboard `Sheet.dc.html` of the "Inkterm Lamp Look" design canvas (default props:
`halfAngle` 76, `edge` 12, `ambient` 0.16, `shadowContrast` 0, `weight` 400, `mouseLamp` off).
What it shows and what this model MUST reproduce: the lamp is a separate small object, a dark
oval **fixture** with two amber dots (3.3.3), resting in the bottom padding of the focused sheet
directly under the cursor column; the text cursor is an ordinary I-beam (3.8); light rises from
the fixture and washes the whole sheet, brightest in a wide pool around the fixture, falling off
gently toward the top corners, with no hard horizon line; the dark desk shows only outside the
paper; every cell keeps dark ink on lit paper (no emissive shadow zone in practice).

Values taken from the artboard source (`Sheet.dc.html`, drawn at 15 px font, 20 px line, so
1 cell height = 20 px there): radial reach `rx` 580 px, `ry` 464 px (= `coverage` 0.50 of 3.3,
`ry = 0.8 * rx`), `below_ratio` 0.12, `tail` 0.35, `spill` 0.06, core radius 4 cell heights,
cursor-row band 0.9 cell heights, fan `half_angle` 76 / `edge` 12 opening upward from the
fixture, `ambient` 0.16, vignette 0.55 over `smoothstep(0.55, 1.15, 0.77 * r)`; shape combined
there by `max`, vertical reach switched hard at the fixture row; light floor by a soft maximum
`(l^4 + floor^4)^(1/4)` (`shadowContrast`, 0 = off in the chosen frame; this model uses
exponent 8, see "Light floor" below); dim-paper warm tint
`R x (1 + 0.10 m)`, `B x (1 - 0.20 m)`, `m = 1 - light`; desk spill `0.045 * light` of the lit
paper colour and a contact shadow `1 - 0.55 * exp(-dist / 7 px)` around the sheet. The mock has
no floor; replicating its formula gives about 2.5:1 for the darkest body-text cell (top-left
"Last login" line), computed from the artboard source with its own colours, not a T-CONTRAST
value. **Owner decision (Q17, 1.1 update): the default reproduces the mock's dark corners**
(`lamp.bottom.gates = "mock"`): no light floor, dark ink on every cell, paper not lightened,
accepting that the darkest text in the top corners is faint. The light floor below is used
only by the selectable `"midway"` and `"strict"` levels, which brighten the mock's upper area.

Definitions (points, window coordinates, y down; `p` = the pixel, or the cell centre for the
ink-state map and T-CONTRAST; `ch` = cell height, `fs` = font size in pt; `pad` =
`window.padding`; `pad_b` = bottom padding of 3.3.3; `r` = the shared normalised radius of 3.3;
`rx` from `coverage` exactly as in 3.3, i.e. the default 0.50 gives `rx` = 580 pt, the mock's
reach). **Physical cone (M4, owner request 2026-11-17, `docs/DEVIATIONS.md` D71; replaces the
reach / band / core / ellipse field of D70):** a point source at height `h` over the sheet,
behind a shade with a circular opening:

```
# anchor: the fixture centre (3.3.3); y fixed, x follows the cursor column
x_t      = clamp(centre x of the cursor cell of the focused pane,
                 sheet.left + pad + fixture_w / 2, sheet.right - pad - fixture_w / 2)
a_x      = critically damped ease of x_t, tau = follow_ms              # x only
o        = (a_x, sheet.bottom - pad_b / 2)                             # pad_b: bottom padding, 3.3.3
w        = p - o
r2       = |w|^2
axis     = (sin b_tilt, -cos b_tilt)                                   # "up" turned by the tilt, positive = right
cos_p    = clamp(dot(w, axis) / |w|, -1, 1)                            # 1 at the fixture itself (w = 0)
phi      = acos(cos_p)                                                 # angle from the beam axis
cone     = 1 - smoothstep(b_half_angle - b_edge, b_half_angle + b_edge, phi)   # b_edge: angular penumbra
h        = 1.15 * rx                                                   # source height; coverage drives it (D71)
E        = (1 + r2 / h^2)^(-3/2)                                       # illuminance of a point source at height h
P        = cos^2(phi / 2) = (1 + cos_p) / 2                            # mild beam profile
f        = E * (spill + (1 - spill) * cone * P)
light    = ambient + brightness * flicker(t) * f
v        = 1 - vignette * smoothstep(0.55, 1.15, 0.77 * r)            # 0.77: bottom model only (was 0.85)
L        = light * v                                                   # rendered light
L_map    = (ambient + brightness * f) * v                              # same with flicker = 1: floor, ink map, gates
on a sheet:  L_s = (L^8 + floor^8)^(1/8)                               # soft light floor, >= max(L, floor)
             L_s_map = (L_map^8 + floor^8)^(1/8)                       # used by the ink-state map and T-CONTRAST
             lit(p) = lamp_colour * L_s * tint,  tint = (1 + 0.10 m, 1, 1 - 0.20 m) on paper only,
             m = clamp(1 - L_s, 0, 1); ink is lit by lamp_colour * L_s without the tint
on the desk: pixel = (desk + 0.045 * L * paper_albedo * lamp_colour) * (1 - 0.55 * exp(-dist / 7 pt))
             dist = distance to the nearest sheet edge; the tab bar is not shadowed
```

The cone's edges are straight lines through `o`; because `b_edge` is a fixed angle, the penumbra
widens linearly with the distance from the fixture, so the shadow beside the cone reaches the top
of the sheet. There is no cursor-row band, no round core and no elliptical `rx` / `ry` reach in
the bottom model (`below_ratio`, `tail`, `core_radius` and `band_height` do not apply to it).
Source height: `h = 1.15 * rx` (580 pt -> 667 pt at the default `coverage` 0.50), chosen so
the on-axis light at the window's top edge is about 0.39 of that at the bottom cursor row of a
100x30 window (owner request 2026-11-17, carry the light higher); constant
`BOTTOM_HEIGHT_FRAC` in `crates/inkterm-render/src/model/look.rs`. Reading mode stays `2.5 * h`.

**Wide sheets (M5, D87, owner decision (a)).** On a sheet whose aspect `a = width / height`
exceeds 2 (the hotkey sheet is 3.5:1), the cone half angle used in the formula MUST be
`min(b_half_angle + atan(0.7 * a) - atan(1.4), 85)` degrees, so the lit part still reaches the
top edge across a large share of the width; sheets up to 2:1 use `b_half_angle` unchanged. The
fixture keeps following the cursor column (it is never centred for this). Reference:
`wide_sheet_half_angle` in `crates/inkterm-render/src/model/lamp.rs`.

Reading mode: `f = E` with the height `2.5 * h` (no cone). Reference implementation:
`crates/inkterm-render/src/model/lamp.rs` (`bottom_f`) and `shaders/pass_b.wgsl`
(`lamp_f_bottom`); model and shader must stay identical (model-vs-render tolerance 2%).

**Light floor.** The floor is selected by `lamp.bottom.gates` (Q17 update) and derived from it;
there is no separate default for it:

| `lamp.bottom.gates` | Derived floor | Gate targets `T1` / `T2` (3.11) |
|---|---|---|
| `"mock"` (**default**, owner decision Q17) | **off** (0): the mock's formula, paper not lightened | none; measured regression floor (3.11) |
| `"midway"` | computed as below | 4.5 / 3.0 |
| `"strict"` | computed as below | 7 / 4.5 |

`lamp.bottom.floor` is an optional advanced override: when set to a number 0..1 (0 = no floor,
as in the mock) it replaces the derived value for every level; when absent the floor follows
`gates`. For `"midway"` and `"strict"`
the floor is computed from the colours in use so that dark ink meets that level's gates on
every cell of every sheet:
`floor = 1.03 * max(L_G1, L_G2)`, where `L_G1` solves `(Yp1 L + 0.05) / (Yi1 L + 0.05) = T1` and
`L_G2` solves `(Yp1 L + 0.05) / ((0.10 Yp1 + 0.90 Yi1) L + 0.05) = T2` (Seasoned minimum
density 0.90, used for every style so the look does not change with the ink style); `Yp1`,
`Yi1` = relative luminance of the paper albedo and of the default foreground ink under
`lamp_colour` at `L = 1` (no texture, no tint). `floor` is in the same units as `L` (light x
vignette, 1 = unlit albedo under `lamp_colour`). The soft maximum never goes below `floor`
and reaches it only asymptotically as `L` falls to 0; at `L = floor` it gives
`2^(1/8) * floor`, about 1.09 x `floor` (1.1 update, mock match: exponent 8 instead of 4,
which lifted it 1.19 x and flattened the falloff above the floor), so the floor is a guaranteed
lower bound, not a level that is hit exactly. The factor 1.03 is the margin from the mock's own floor formula; it covers
the 2% model-vs-render tolerance and the terms the derivation ignores: the paper texture (down
to about -2.5% luminance, 3.4) and the dim-paper tint (a small luminance change at `m` about
0.3). T-CONTRAST, which includes both, is the authority. In the bottom model `lamp_colour` is
`lamp.bottom.colour` (default `#F9E3DD`, 1.1 update), so the derived floor of `"midway"` /
`"strict"` is recomputed whenever that colour, the paper or the default foreground changes. Computed floor with the final
colours for `"strict"` (1.1 update, mock match, measured; `docs/STACK.md` "Mock match"):
**0.6002**; the `"midway"` value is computed and recorded in `docs/STACK.md` by the M2
implementation. It
replaces the 1.0 estimate of about 0.70 (3.5 constants `Yp1` 0.504, `Yi1` 0.0049 at a
`lamp_colour` luminance of 0.70 from `warmth` 0.55: `L_G1` = 0.64, `L_G2` = 0.68). The floor and the gates are evaluated on `L_map` / `L_s_map` (unflickered,
undimmed, unpulsed), like the ink-state map. Window-blur dim (0.70) and the visual-bell pulse
are the final multiplier of 3.3, outside the gate definition, so they lower the rendered
contrast below the gates; `unfocused_dim` (0.85) scales only the lamp term of unfocused sheets
(D77), which holds the relaxed floors (2.03 / Worn 1.90). Derived worst cases at the 1.0 estimate of the
floor, 0.70 (same constants, not measured; not recomputed for the 0.6002 floor): window not key (x 0.70) about 5.7:1 G1 / 3.9:1
Seasoned; an unfocused pane of a window that is not key (x 0.85 x 0.70) about 5.0:1 / 3.6:1.
The bell pulse only brightens. It lifts only the dim parts
of the sheet (soft maximum), so the pool around the fixture and the falloff toward the top
corners keep their shape down to the floor; it never applies to the desk.

Parameters (config `[lamp.bottom]`, section 7; all other parameters are shared with 3.3):

| Parameter | Default | Range | Meaning |
|---|---|---|---|
| `half_angle` (`b_half_angle`) | 56 | 20..90 | half opening of the upward cone from the fixture, degrees from the beam axis (owner choice 2026-11-17, D71; mock 76) |
| `edge` (`b_edge`) | 8 | 2..30 | angular half-width of the cone's penumbra, degrees; the linear width grows with the distance (D71) |
| `gates` | `"mock"` | `"mock"` \| `"midway"` \| `"strict"` | contrast level of the bottom model (Q17, owner decision: `"mock"`); selects the floor and the 3.11 gates, see above |
| `floor` | absent | 0..1 (optional) | advanced override of the soft light floor on sheets; when absent the floor is derived from `gates` (off for `"mock"`, computed for `"midway"` / `"strict"`), see above |
| `colour` | `"#F9E3DD"` | colour | the bottom model's `lamp_colour` (1.1 update, mock match); replaces the `warmth` interpolation for this model; `warmth` 0.55 stays for the fan model |
| `tilt` (`b_tilt`) | 0 | -30..30 | tilt of the beam axis from vertical, degrees, positive = right; cone and profile only, `E` is unchanged (D70, D71) |

`tilt` exists only in the bottom model (the fan model is unchanged). The half angle and the
tilt can also be adjusted live (section 6): Narrow / Widen light change `half_angle` by -/+ 2
degrees within 20..90, Tilt light left / right change `tilt` by -/+ 2 degrees within -30..30; a
notice shows the new value (D70, D71). `lamp.bottom.reach` and `lamp.bottom.band_height` were
removed with the physical cone (D71).

Shared defaults taken from the mock: `coverage` 0.50, `brightness` 1.00, `ambient` 0.16,
`spill` 0.06, `appearance.vignette` 0.55, `follow_ms` 60. `drop`, `core_radius`, `below_ratio`
and `tail` are not used (D71). The mock's lit paper `#E6C3B5`
equals the reference peak (3.1); here it results from the paper albedo (3.4) times
`lamp_colour`. **1.1 update (mock match):** with `warmth` 0.55 that product came out more
orange than the mock (pool `#F6BC98`); `lamp.bottom.colour` `#F9E3DD` gives the mock's pool
`#F1CDBE` (measured app pool `#E9C7B8`, dE 2.4, before the physical cone of D71;
`docs/STACK.md` "Mock match"; re-measure at the M4 demo).

Behaviour rules for the bottom model (the 3.3 rules apply with these specifics):

- **Follow:** only `x` eases (critically damped, `follow_ms` 60, no overshoot); `o.y` is fixed at
  the focused sheet's bottom padding, so typing down the page never moves the lamp vertically.
  Slide or crossfade follows the 3.3 rule (D245): a slide eases `x`, also from the end of a
  long line back to the prompt column after Enter; a far jump crossfades the fixture and light
  (150 ms); a vertical-only far jump (same column, same origin) starts no crossfade.
  The distance `|dx|` no longer decides. When the
  focused pane changes, the fixture and light crossfade (150 ms) to the new sheet; they never
  sweep across the desk.
- **Cursor at a wide character or in the last column:** `x_t` is the centre of the cursor cell
  (both cells of a wide character), clamped as in the formula so the fixture stays inside the
  padding.
- **Reading mode:** the fixture eases to the horizontal centre of the focused sheet (still in
  the bottom padding); light uses `f = E` with the source height `2.5 * h` (no cone, D71);
  the floor applies. Triggers and the 200 ms ease are those of 3.3.
- **Focus dim, visual bell:** unchanged final multiplier (3.3), applied to the
  fixture too. Only the focused sheet shows the fixture; other sheets are lit by the same field
  (spill) and get the floor. `unfocused_dim` scales the lamp term of unfocused sheets only
  (3.3, D77).
- **Flicker:** as 3.3; the fixture's dot glow follows `flicker(t)`.
- **Lamp off (`lamp.enabled = false`, daylight default) and plain mode:** `light = 1`, neutral
  white light, no tint, no floor needed, **no fixture drawn**. Daylight with the lamp on keeps
  its `ambient` 0.80 / `brightness` 0.25 override and draws the fixture.
- **Increase contrast:** as 3.11 (Clean, vignette 0, light >= 0.40), for every `gates` level
  (with `"mock"` there is no floor, so this raises the corners to full legibility).
- **Reduced motion:** the x follow becomes the 100 ms crossfade of 3.11; flicker off.
- **Carry** (3.3 Carry, owner decision Q15 (a)): on grab the fixture detaches and follows the
  pointer freely in 2D: `o = m + (0, 1.5 * ch)` (fixture centre 1.5 cell heights below the
  pointer, as in the mock's carried frame), clamped to the window, eased with `follow_ms`; the
  light keeps the bottom-model field (cone, floor) from that `o`, so the cone follows the
  pointer (the bottom model has no cursor-row band, D71). The
  fixture is drawn at `o` while held and MAY overlap glyphs then (user-placed, temporary; it is
  drawn over the paper and under the selection highlight). On release (any key delivered to the
  PTY or IME, paste, Esc consumed; the 3.3 release and "ends immediately" rules unchanged) the
  fixture and light ease back in 2D to the bottom-edge anchor under the cursor column; the
  return is a sweep, never a jump. The mock's dashed return path and the 40% ghost fixture at
  the home position are explanatory and are not drawn. The lit area for the grab is the whole
  focused sheet (see "Lit area").
- **Ink-state map and T-CONTRAST** are computed from `L_s_map` (with floor and tint, flicker 1,
  no final multiplier); in the bottom model every cell is dark ink at every `gates` level (3.5).

#### 3.3.3 Fixture (bottom model)

Drawn procedurally in pass B, after lighting and before the final dimming multiplier, only on
the focused sheet, only while the lamp is on and the bottom model is active. Sizes scale with
the font size `fs` (values in parentheses at `fs` = 15 pt, from the mock at 15 px):

- **Body:** a rounded rectangle with fully round ends (a pill), width `2.0 * fs` (30 pt), height
  `0.667 * fs` (10 pt), corner radius = half the height, flat colour `#1B1411` (not lit by the
  lamp; it is the dark object the light comes from), anti-aliased signed-distance edge.
- **Dots:** two discs of radius `0.113 * fs` (1.7 pt) at `x = o.x +- 0.333 * fs` (+-5 pt),
  `y = o.y`, colour `#F2A33A`, emissive (not multiplied by `lit`), each with a glow of blur
  radius `0.4 * fs` (6 pt) in `#F2A33A` at 90% opacity, the glow clipped to the bottom padding
  rectangle while the fixture rests there.
- **Placement:** centre `o` of 3.3.2, i.e. vertically centred in the bottom padding. The fixture
  never covers text while resting: it lies entirely inside the bottom padding.
- **Motion:** the fixture moves with `o.x` of 3.3.2. It slides on Enter and on every other
  cursor move, whatever the distance, and crossfades only on the far jumps of 3.3 "Slide or
  crossfade" and on a pane or tab focus change (D245).
- **Minimum bottom padding:** `pad_b = max(window.padding, 0.667 * fs + 2 * 0.133 * fs)`, i.e.
  fixture height plus 2 pt clearance above and below at 15 pt (14 pt total, which the default
  `window.padding` 14 meets exactly). If `window.padding` is smaller, only the bottom padding
  is raised to this minimum (the grid gets fewer rows if needed); other sides keep
  `window.padding`. The rule applies only while the bottom model and the lamp are on, so a lamp
  or model toggle may change the row count by at most one (reported to the PTY as a normal
  resize).
- **Fan model:** there is no oval; its "fixture" is the 1.1 pair of amber dots (1.5 pt,
  `#F2A33A`) drawn in the descender area of the cursor cell, so the fan look of the 1.1 update
  is unchanged (3.8).

### 3.4 Paper

- Albedo, `lamp` theme: `#EADBD0`. `daylight` theme: `#EFE6D6`.
- Texture is procedural (no bitmap asset needed): fibre noise = 4-octave fBm stretched 3:1
  horizontally, amplitude +-2.5% luminance, plus fine grain +-1%. `paper.texture` scales the
  amplitude 0..2 (default 1). The texture is anchored to the sheet (it does not scroll).
- Cell background colours are **ink washes**: a non-default background colour is tone-mapped
  (3.6) and multiplied into the paper at 55% strength, so it reads as a highlighter tint. The
  default background is the bare paper.
- Reverse video and block cursors use a solid ink block with paper-coloured glyphs.

### 3.5 Ink model (glyph pass)

Every glyph instance carries a 32-bit seed and is drawn with these perturbations:

| Effect | Fresh (default since the 1.1 mock-match update) | Seasoned (1.0 default) | Worn | Clean |
|---|---|---|---|---|
| Density (alpha multiplier range) | 0.94..1.00 | 0.90..1.00 | 0.78..0.96 | 1.00 |
| Offset x / y (device px) | +-0.15 / +-0.20 | +-0.30 / +-0.45 | +-0.45 / +-0.70 | 0 |
| Rotation (degrees) | +-0.2 | +-0.5 | +-0.9 | 0 |
| Edge bleed (blur radius, device px) | 0.35 | 0.50 | 0.70 | 0 |
| Ribbon texture (alpha noise inside the glyph) | 4% | 9% | 18% | 0 |

Rules:

- **Stable seed:** `seed = hash(absolute_line_id, column, codepoint, attrs)` where
  `absolute_line_id` is stable while a line lives in scrollback. A cell that does not change
  never changes its look: no shimmer on redraw, scroll, or resize without reflow.
- **Geometry-critical glyphs are exempt** from offset, rotation and bleed, and are drawn
  procedurally so they tile exactly: box drawing `U+2500..257F`, block elements `U+2580..259F`,
  braille `U+2800..28FF`, legacy computing sextants, powerline `U+E0A0..E0B3`. They still take
  the density perturbation at 30% strength.
- `ink.darkness` (0.6..1.2, default 1.2; 1.0 before the 1.1 update) multiplies final ink alpha.
  The 1.2 default is part of the mock-exact legibility decision (Q17): with the `"mock"` level
  (no floor) it darkens the faint corner text as far as the range allows.
- **Ink in shadow (emissive ink):** dark ink is lit like the paper (`ink * lit`), so on dark
  paper it vanishes. With `ink.glow_in_shadow = true` (default) a cell in shadow draws its
  glyphs as **emissive** ink instead: a pale warm cream (`#CDB9A6`, relative luminance about
  0.50, hue-shifted toward the cell's ink colour, luminance never below 0.45) that is **not
  multiplied by `lit`**.
  - The choice is **binary per cell and driven by contrast**, never a blend. For each cell the
    paper luminance `Yp` is evaluated at the cell centre (unflickered, undimmed, unpulsed
    light per 3.3, eased lamp position, no paper texture) and `C_dark = (Yp + 0.05) / (Y_ink_lit + 0.05)` is compared
    with `C_glow = (Y_glow + 0.05) / (Yp + 0.05)`, both for nominal ink at density 1.0. There
    is no intermediate ink tone, so no band exists where ink and paper have equal luminance.
  - **Ink-state map with hysteresis:** the decision is made on the CPU (one evaluation of the
    lamp formula per visible cell, only when the lamp, layout or settings change) and uploaded
    as a one-byte-per-cell texture per pane that pass B samples; pass A is not re-rendered. A
    cell keeps its current state until the other state's contrast exceeds the current one by a
    factor of **1.10** (`ink.glow_hysteresis`, range 1.0..1.25); a new or scrolled-in cell
    starts in the better state. In the fan model, together with
    the cursor-row band of 3.3 this guarantees no ink flicker while typing. In the bottom model
    (3.3.2) emissive ink is disabled, so every cell stays dark ink and no state ever switches.
  - Worked numbers with the defaults (paper albedo Y 0.72, lamp colour Y 0.70, dark ink Y
    0.007, `Y_glow` 0.50, `Yp = 0.504 * light * v`). A glyph pixel at density `a` has
    luminance `(1 - a) * Yp + a * Y_ink`; contrast is the WCAG formula in linear light.
    "Style minimum" is Seasoned at density 0.90:

    | Place | `light * v` | `Yp` | Ink used | Contrast at density 1.0 | At style minimum 0.90 |
    |---|---|---|---|---|---|
    | Lamp origin (brightest point) | 1.16 | 0.585 | dark | 11.4:1 | 5.6:1 |
    | Cursor cell (`d` about 0.14) | 1.11 | 0.559 | dark | 11.0:1 | 5.5:1 |
    | Inside the fan at `d = 0.5` | 0.73 | 0.368 | dark | 7.8:1 | 4.6:1 |
    | Switch point, fresh decision | 0.23 | 0.116 | either | 3.3:1 | 2.65:1 |
    | Worst case with hysteresis (dark kept) | 0.21 | 0.108 | dark | 3.1:1 | 2.6:1 |
    | Worst case with hysteresis (emissive kept) | 0.25 | 0.124 | emissive | 3.2:1 | 2.95:1 |
    | Ambient only, window centre (`d = 2`) | 0.18 | 0.091 | emissive | 3.9:1 | 3.6:1 |
    | Far corner (`v = 0.45`) | 0.07 | 0.035 | emissive | 6.4:1 | 5.9:1 |

    Fresh (minimum 0.94) is better than Seasoned everywhere (5.5:1 at `d = 0.5`, 2.9:1 at the
    switch point). Worn (minimum 0.78) is an explicitly reduced-legibility style: 3.1:1 at
    `d = 0.5`, 2.1:1 in the worst hysteresis case. Daylight (paper Y 0.80, lamp off, vignette
    0.15): 14.9:1 at the centre and 13.0:1 in the corners at density 1.0; 6.2:1 and 5.9:1 at
    Seasoned minimum; 3.6:1 in the corners at Worn minimum. Plain mode in the lamp theme
    (`light = 1`, neutral white light, Clean, paper Y 0.72): 13.5:1 everywhere. The daylight
    numbers likewise assume neutral light (lamp off).
  - The margins at the switch point are thin by construction (the nominal minimum is
    `sqrt((Y_glow + 0.05) / (Y_ink + 0.05) / 1.10)`, about 3.1:1; 2.56:1 at Seasoned minimum,
    which clears the 2.5:1 gate by more than the 2% model-vs-render tolerance). The builder recomputes this table in M0
    with the final colours and records it in `docs/STACK.md`; if a gate of 3.11 is missed the
    fix is a brighter emissive ink or a smaller hysteresis factor, never a lower gate.
  - **1.1:** this table was computed for the 1.0 lamp (hard formula, `half_angle` 76,
    `edge` 12, `band_height` 0.9). For the decided lamp (soft formula, 56 / 18 / 2.0, 3.3) the
    table is recomputed in `docs/STACK.md`; the T-CONTRAST gate minima are unchanged (lamp
    theme, Seasoned: G1 fan 7.96 / elsewhere 3.29, G2 fan 4.69 / elsewhere 2.68; D52, D55),
    because the worst cells sit at the dark/emissive switch and inside `d <= 0.5`. It MUST
    also be recomputed for the higher gates outside the fan if the owner adopts them (3.11,
    Q11) and for a heavier font (3.7), and recorded in `docs/STACK.md`.
  - **Bottom lamp (1.1 update, default model; Q17 update):** emissive ink is **disabled by
    default in the bottom model**: every cell on every sheet draws dark ink (`ink * lit`), at
    every `lamp.bottom.gates` level and whatever `lamp.bottom.floor` is set to; the emissive
    cream `#CDB9A6` is never drawn there. This is the owner's decision (Q17, "Maketin eyni"):
    with the default `"mock"` level (no floor) the dark ink in the dim top corners is faint
    by design rather than switched to cream; plain mode and "Increase contrast" restore full
    legibility (3.11). `ink.glow_in_shadow`, the binary switch and its hysteresis apply to the
    fan model only. With `"strict"` (floor 0.6002) and `"midway"` the floor keeps the paper
    far above the switch point anyway. T-CONTRAST asserts zero emissive cells on every sheet
    in the bottom model. The table above does not apply to the bottom model; its worked numbers
    (paper and ink luminance at the fixture, in the pool, at the top corners of the focused
    sheet, on an unfocused sheet, at the floor, per style) are computed by T-CONTRAST with the
    final colours and recorded in `docs/STACK.md`, for every `gates` level; the `"mock"`
    minima (the measured regression floor) are recorded there and may change after a final
    vignette tune. Measured minima with `"strict"`
    (1.1 update, mock match, floor 0.6002, `docs/STACK.md` "Mock match"): G1 7.59:1, Fresh 0.94 5.44:1,
    Seasoned 0.90 4.57:1, Worn 0.78 3.10:1, Clean 7.59:1, at the corner cell (0,0); the 1.0
    estimates at the floor 0.70 were 7.5 / 5.4 / 4.6 / 3.1:1. The floor formula keeps the
    Seasoned minimum density 0.90 although the default style is now Fresh.
  - Coloured inks follow the same rule with their own luminance; the gates of 3.11 apply to
    the default foreground.
- **Strike animation (SHOULD):** a cell printed within 1 cell of the cursor fades its density
  from 60% to 100% over 60 ms. Only the last 32 printed cells are tracked. Disabled under
  reduced motion and in plain mode.
- Bold = heavier font face plus density +6%; faint (SGR 2) = density x 0.6; italic = italic
  face; underline styles (single, double, curly, dotted, dashed) and strikethrough are ink
  strokes with the same density model. Blinking text (SGR 5/6) is **not rendered as blinking**
  in v1: the core drops the attribute (unverified - M0 audit) and we do not mirror cell
  attributes in a side store; such text is drawn steady.

### 3.6 Colour mapping

`colors.mode`:

- `ink` (default):
  - The 16 ANSI colours map to a fixed ink palette (lamp theme / daylight theme share it):

    | Index | Name | Ink |  | Index | Name | Ink |
    |---|---|---|---|---|---|---|
    | 0 | black | `#1A1210` |  | 8 | bright black | `#5A4B44` |
    | 1 | red | `#8A2216` |  | 9 | bright red | `#B23A2E` |
    | 2 | green | `#2E4A20` |  | 10 | bright green | `#55793B` |
    | 3 | yellow | `#6A4A12` |  | 11 | bright yellow | `#A9862B` |
    | 4 | blue | `#24406E` |  | 12 | bright blue | `#33589A` |
    | 5 | magenta | `#6B2F5E` |  | 13 | bright magenta | `#8B4079` |
    | 6 | cyan | `#245E63` |  | 14 | bright cyan | `#327E85` |
    | 7 | white | `#6E5F56` |  | 15 | bright white | `#3A2E29` |

    Default foreground = index 0 ink. "White" maps to dark neutral inks because the page is
    light; this is intentional. 1.1 update (mock match): indices 1, 2, 3 are taken from the
    chosen mock (were `#8E2B22`, `#3E5B2C`, `#8A6A1E`).
  - 256-colour and truecolor **foregrounds** are tone-mapped in OKLab: hue kept, chroma x 0.90
    (1.1 update, mock match; 1.0: 0.75), lightness remapped so that `L_out = 0.18 + 0.34 * L_in` (always dark enough for paper).
  - **Backgrounds** are tone-mapped with hue kept, chroma x 0.6, `L_out = 0.62 + 0.30 * L_in`
    and applied as a wash (3.4).
  - Contrast guard: if the mapped foreground and the mapped background of one cell differ by
    less than 0.30 in OKLab L, the foreground L is pushed away until they do.
- `exact`: colours are used as sent; default background is the paper albedo and default
  foreground is ink black; the lamp still multiplies everything unless disabled.

Palette entries, default fg/bg, cursor and selection colours are overridable per theme in config.

### 3.7 Typography

- The grid is strictly monospace: one cell width, wide characters take two cells.
- Bundled default font: **Courier Prime** (regular, bold, italic, bold italic), SIL OFL 1.1 -
  unverified licence and metrics, builder must check and record in `assets/ASSETS.md`.
- Other candidates the builder evaluates in M0 for a heavier, more "struck" look (each licence
  and monospace metric is unverified - builder must check): Cutive Mono (OFL), IBM Plex Mono
  (OFL), Monaspace Xenon (OFL), Special Elite (Apache-2.0; believed not strictly monospace, so
  only usable if every advance is forced to the cell width without visual damage).
- Fallback chain: configured family -> bundled font -> Menlo -> CoreText system fallback per
  missing codepoint (CJK, emoji via Apple Color Emoji). Colour emoji are drawn without ink
  perturbation except density.
- Default size 15 pt, line height 1.25, letter spacing 0. Zoom changes size in 1 pt steps.
- Ligatures: off by default; `font.ligatures = true` enables shaping across cells (SHOULD).
- **Heavier type (1.1; default decided by the mock-match update, Q8).** The owner finds the
  type too thin to read comfortably. **Decided default (1.1 update, mock match):**
  `font.weight = "medium"`, `font.embolden` 0. Courier Prime has no Medium face, so medium is
  synthesised from Regular by outline emboldening (`docs/DEVIATIONS.md` D54, D59); SGR bold
  stays the Bold face (700). The decision rests on the owner's "font bolder" request and his
  approval of the mock-match look; it supersedes the "regular" proposal below. History of the
  proposal:
  - `font.weight = "regular" | "medium" | "semibold" | "bold"`, proposed default `"medium"`
    (to be confirmed). **1.1 update (bottom lamp):** the mock the owner chose
    (`design-mock-9.webp`, `Sheet.dc.html` prop `weight` 400) draws body text in Courier Prime
    **regular (400)** and only SGR bold runs (prompt `user@host`, directory names, `.`/`..`,
    executables, `Finished`, `(HEAD -> main)`) in **bold (700)**, with no synthetic
    emboldening. The proposed default is therefore changed to `"regular"`, `font.embolden` 0;
    bold and semibold for prompts and directories come from SGR 1 only. Still pending the
    owner's confirmation (Q8); the hero frame of the same canvas proposed 500 and is not the
    chosen frame. The face of that weight is used when the family has it; otherwise the
    nearest lighter face plus synthetic emboldening makes up the difference. SGR 1 bold uses
    the next heavier step (or +0.5 px emboldening when none exists). Courier Prime is believed
    to ship regular and bold only (unverified - builder must check), so "medium" on it means
    regular + emboldening.
  - `font.embolden` (0..1 device px, default 0.0, a real key in section 7; applied as above):
    synthetic emboldening in the glyph pass as a coverage dilation (or CoreText stroke) of the
    rasterised glyph, before the ink perturbations of 3.5. It never changes the cell advance,
    and geometry-critical procedural glyphs (3.5) are exempt.
  - Candidates compared side by side at the review: Courier Prime regular+embolden and Bold;
    IBM Plex Mono Medium and SemiBold; Monaspace Xenon Medium (licences and metrics as above,
    unverified - builder must check). A heavier face raises ink coverage, so T-CONTRAST and the
    3.5 worked table are re-run with the chosen face.

### 3.8 Cursor

- Shapes requested by the application (DECSCUSR 1..6) are always honoured: block, underline,
  bar, each steady or blinking.
- For the default shape (DECSCUSR 0) and `cursor.skin = "guide"` (default), the cursor is the
  signature type-guide drawn **inside its cell only**: a plain serifed I-beam in the default
  ink colour, lit like dark ink (`ink * lit` at the cell centre), **without amber dots** (1.1
  update: the dots belong to the lamp fixture, 3.3.3). Geometry from the mock, scaled with the
  font size `fs` (values at 15 pt): stem `0.12 * fs` wide (1.8 pt), centred in the cell,
  from 2 pt below the cell top to 2 pt above the cell bottom; two serifs `0.533 * fs` wide
  (8 pt, never wider than the cell) and `0.107 * fs` thick (1.6 pt) at the stem's ends. With
  `lamp.model = "fan"` the 1.1 pair of 1.5 pt amber dots (`#F2A33A`) is still drawn in the
  descender area of the cursor cell exactly as in the 1.1 update, as that model's fixture
  (3.3.3). `cursor.skin = "classic"` draws a plain
  block (unchanged). Application-requested shapes and the blink rules below are unchanged.
- Unfocused pane: steady hollow outline, never blinks.
- **Blink (on by default, like Terminal.app / iTerm2).** `cursor.blink = true` (default). The
  focused cursor alternates visible/hidden with a half-period of `cursor.blink_interval_ms`
  (default 600, i.e. a 1.2 s full cycle as in Ghostty; see D57). Rules, in priority order:
  1. Window occluded, minimised or app inactive, or pane unfocused: no blinking (unfocused =
     steady hollow), no blink timer running.
  2. macOS "Reduce motion": steady cursor (3.11).
  3. DECSCUSR from the application: 1/3/5 = blinking, 2/4/6 = steady, 0 = shape and blink from
     the config. Private mode 12 (`CSI ? 12 h` / `l`, att610 blink) is honoured and toggles
     blinking for the current shape; DECSCUSR and mode 12 are reset by RIS/DECSTR.
  4. Otherwise `cursor.blink`.
  While blinking is active, any key input, PTY output that changes the screen, or cursor move
  shows the cursor solid and restarts the phase; blinking resumes after ~0.5 s with no such
  event. `cursor.blink_timeout_s` (default 0 = never, mimicking Terminal.app; Alacritty uses
  5) stops blinking, cursor solid, after that many seconds without user input; the next input
  restarts it. Blink-only frames redraw the cursor cell only (no pass A, no lamp work).
- The glyph under a block cursor is drawn in paper colour.

### 3.9 Chrome

- Title bar: transparent, unified with content, native traffic lights kept. **1.1 update:** the
  content extends under the title bar and, with `window.desk_margin` 0 (3.2) and no tab bar,
  the title-bar strip is the top of the sheet: paper albedo x the lamp light evaluated there
  (same field, floor and vignette as the paper below it, lamp colour neutral when the lamp is
  off or in plain mode), so it follows the lamp and has no separate colour. No text cell lies
  under the strip; the grid starts below it plus `window.padding`. **2.0 update (owner,
  2026-12-12):** the native title text is never drawn; the window title is still set for the
  Window menu, Mission Control and accessibility. The window appearance follows the sheet
  (dark for the night scheme, otherwise light, the system one with `appearance.follow_system`),
  so the traffic lights stay legible. With `desk_margin` > 0 the strip is desk, as before.
- Tab bar (custom drawn, top, 30 pt; hidden when a window has one tab, `window.tab_bar =
  "auto" | "always" | "never"`; close button on hover; `+` button at the right).
  **ASSUMPTION (1.1 update) derived from the owner's request to remove the black frame, not his
  explicit decision; he confirms it in the M4 demo (Q16):** with `window.desk_margin` 0 the tab
  bar is drawn on the same sheet in the paper tone (paper albedo x the lamp light there, like
  the title-bar strip), with no dark strip: tabs are slightly darker paper (inactive x 0.92,
  active x 0.85 of the local paper tone, as a lifted pill), labels in the default ink colour
  lit like dark ink, inactive at 60% density. With `desk_margin` > 0 the 1.0 styling applies:
  desk colour `#15100E`; inactive tab text cream `#E6DAC6` at 60% opacity; active tab a
  slightly lifted pill `#2A211D` with full-opacity text.
- Quick bar (optional, bottom centre, 34 pt pill, `#1E1815`, toggled by shortcut): original
  icons for lamp (click toggles; scroll or drag adjusts brightness; alt-drag coverage;
  shift-drag warmth), ink style cycle, theme toggle, sound toggle, plain mode toggle, open
  settings (opens the Settings window, FR-SET-6, D160). Icons MUST be drawn by the builder (simple vector shapes), not derived from the
  reference.
- Search overlay: pill at the top-right of the focused sheet, same styling.
- Selection: the selected cells are drawn in **reverse video** (their own foreground and
  background swapped), so the selection is visible on any cell colour and keeps the cell's
  contrast ratio; `colors.selection`, when set, is a translucent wash over the paper instead
  and no cell is reversed (`docs/specs/selection-inverse.md`).
- Search matches: `#E8B45A` at 30%; current match at 60% with a 1 px ink outline.
- Visual bell: whole-scene brightness pulse +25% for 120 ms through the final multiplier of
  3.3 (skipped under reduced motion).
- Scrollbar: 4 pt overlay, cream at 35%, appears while scrolling, fades after 800 ms; track 4 pt
  wide, 2 pt inside the sheet's right edge, spanning the grid's height only (FR-MARK-3, D199).
- Result mark: after a command finishes (OSC 133), a small Lottie clip in the band above the
  pane's grid at its right end, its right edge 7 pt in (4.12 Result mark, FR-MARK-3, D237).

### 3.10 Themes

- `lamp` (default): everything above.
- `daylight`: desk `#CFC6B8`, paper `#EFE6D6`, lamp disabled by default (`light = 1`), theme
  vignette 0.15 (kept with the lamp off, per 3.3), emissive ink never triggers. If the user
  enables the lamp in daylight it acts as a gentle warm highlight: `ambient = 0.80`,
  `brightness = 0.25`.
- `appearance.follow_system = false` by default; when true, macOS Light selects `daylight` and
  Dark selects `lamp`.
- **Plain mode** (`appearance.plain = true`, also a menu item and shortcut) is the one switch
  that removes **every** legibility-reducing effect, in either theme: ink style Clean, paper
  texture 0, lamp darkness off (`light = 1` everywhere with neutral white light, so no fan,
  no warm tint and no emissive ink),
  vignette 0, flicker 0, strike animation off. Theme colours and `colors.mode` are unchanged.
  The underlying settings are not modified; leaving plain mode restores them.

### 3.11 Animation and accessibility

- macOS "Reduce motion": flicker off, lamp follow becomes a 100 ms crossfade (a carried lamp:
  see 3.3 Carry), strike animation and visual-bell pulse off, cursor steady (no blink, 3.8),
  hotkey window slide replaced by a cross-fade of about 150 ms (FR-HK-1).
- Reduce motion: the clear-screen letter fall is off (FR-FX-7); clears are instant, and a fall
  already running freezes and fades out in place over 150 ms (D152).
- Reduce motion and plain mode: the wanderer is off (FR-WAN-4); no appearance starts, and one
  in progress fades out over 150 ms (FR-WAN-5, D188).
- Reduce motion: the result mark shows the clip's final pose for 1.0 s (0.7 s, then a 0.3 s
  fade); plain mode turns it off (FR-MARK-6, FR-MARK-7, D240, D205).
- macOS "Increase contrast": ink style forced to Clean, vignette 0, and `ambient` raised until
  `light >= 0.40` everywhere, which gives dark ink at least 4.5:1 on the whole sheet (emissive
  ink then never triggers).
- **Contrast requirements (suite T-CONTRAST).** Definition: contrast is computed **per cell
  from the model**, not measured from rendered glyph pixels: `Yp` = paper luminance at the
  cell centre from the lamp formula (no texture, flicker frozen at 1.0), ink = the cell's
  chosen ink (dark lit, or emissive) blended over `Yp` at a given density, all in linear
  light, ratio by the WCAG formula `(L_hi + 0.05) / (L_lo + 0.05)`. The CPU model used by the
  test is the same code that builds the ink-state map, and a golden test checks that rendered
  paper at cell centres matches the model within 2%. Scenes per model: **fan** - 100x30
  window, default foreground, cursor at the window centre, plus the same scene after the
  cursor has been swept across the window (to exercise hysteresis); **bottom** - 100x30 window,
  default foreground, the cursor placed at every cell in turn (at minimum: every column of the
  top, middle and bottom rows and every row of the first, middle and last columns), each gate
  checked on every cell of every sheet, plus the extra scenes listed under "Bottom lamp gates"
  below. Bleed, ribbon texture, `ink.darkness` other than
  1.0 and faint (SGR 2) are outside the definition.

  | Gate | Where | Lamp theme, defaults | Daylight, and plain mode in either theme |
  |---|---|---|---|
  | G1: nominal ink, density 1.0 | inside the fan (`theta <= half_angle - edge`) within `d <= 0.5` | >= 7:1 | >= 7:1 everywhere |
  | G1 | everywhere else on every sheet | >= 3.0:1 | |
  | G2: style minimum density (Fresh, Seasoned, Clean) | inside the fan within `d <= 0.5` | >= 4.5:1 | >= 4.5:1 everywhere |
  | G2 | everywhere else | >= 2.5:1 | |
  | G2 for Worn (opt-in, documented as reduced legibility) | fan within `d <= 0.5` / elsewhere | >= 3.0:1 / >= 2.0:1 | >= 3.0:1 everywhere |

  **Bottom lamp gates (1.1 update, default `lamp.model = "bottom"`; level decided by the owner,
  Q17).** The rows above apply to the fan model. With the bottom model the lamp theme uses one
  gate everywhere on every sheet (focused and unfocused, no fan / elsewhere split), chosen by
  `lamp.bottom.gates` (3.3.2):

  | `lamp.bottom.gates` | G1 (density 1.0) | G2 (Fresh, Seasoned, Clean minimum) | Worn (opt-in) |
  |---|---|---|---|
  | `"mock"` (**default**) | measured regression floor | measured regression floor | measured regression floor |
  | `"midway"` | >= 4.5:1 | >= 3.0:1 | measured regression floor (no Worn target set) |
  | `"strict"` | >= 7:1 | >= 4.5:1 | >= 3.0:1 |

  **`"mock"` is the owner's decision (Q17, "Maketin eyni"), made knowing that the darkest text
  gets faint:** the default reproduces the mock's dark top corners (no light floor, dark ink,
  paper not lightened), so legibility in the corners is reduced by design and the 7:1 / 4.5:1
  gates do not hold there. For this level the gate is a **measured regression floor**: the
  minimum G1 and G2 per style and theme, and the cell where each sits, as measured by
  T-CONTRAST and recorded in `docs/STACK.md` (the values are not fixed here: they may change
  after a final vignette tune, and `docs/STACK.md` is the record); T-CONTRAST fails if a
  later change lowers any of them beyond the 2% model-vs-render tolerance. Full legibility
  stays available: plain mode and "Increase contrast" keep their gates (Daylight / plain
  column above; "Increase contrast" as in the first bullets of this section), and a user can
  select `"midway"` or `"strict"`, whose gates are hard. Daylight and plain mode keep their
  column at every level. Scenes as above plus: the cursor in the first and last column and on
  the top and bottom rows; reading mode; a 2x2 split (unfocused sheets); a carried-fixture
  sweep over the whole window. For `"midway"` and `"strict"` the means is the light floor of
  3.3.2 (those gates are never lowered). T-CONTRAST computes and records in `docs/STACK.md`,
  per level: the floor value, the minimum G1 and G2 per style and theme and the cell where
  each minimum sits, and asserts zero emissive cells on every sheet. Measured `"strict"`
  values (1.1 update, mock match: floor 0.6002, minima per style) are in 3.3.2, 3.5 and
  `docs/STACK.md`. The mock's own corners were estimated at L* 33-39, about 2.5:1 (3.3.2);
  the `"mock"` level's measured values replace that estimate.

  The defaults meet every gate (worked table in 3.5). The low floors outside the fan are a
  deliberate trade for the lamp look; users who need more have plain mode and "Increase
  contrast".

  **Proposed higher gates outside the fan (1.1, not approved; final values after the owner's
  design review, Q11).** The owner wants text outside the lamp light to be "somewhat
  readable". Proposal for the lamp theme, "everywhere else" rows: G1 **>= 4.5:1** at density
  1.0 (was 3.0:1); G2 **>= 3.0:1** at style minimum (was 2.5:1); Worn elsewhere >= 2.5:1 (was
  2.0:1). The fan rows, daylight and plain mode are unchanged. The means are higher `ambient`
  and/or brighter emissive ink in shadow; no gate is ever lowered. Physical limit the owner
  needs to see (estimate from the 3.5 model, to be confirmed by T-CONTRAST in M2): with a
  binary dark/emissive switch, the worst cell sits at the switch point, where the best possible
  contrast is `sqrt((Y_glow + 0.05) / (Y_ink + 0.05) / hysteresis)`; even a white emissive ink
  (`Y_glow` 1.0) gives about 4.1:1 there, so **4.5:1 is reachable only if no cell needs
  emissive ink at all**, i.e. `light * v` stays above about 0.40 on every sheet (as "Increase
  contrast" does), which means a much higher `ambient` and a much weaker vignette (the far
  corner at `v` 0.45 would need `light` about 0.9). That keeps the lamp as a warm highlight but
  removes the dark-room shadow. Fallback the owner can choose instead: `Y_glow` about 0.70 with
  `glow_hysteresis` 1.05 reaches about 3.5:1 (G1) and about 2.9:1 (G2, Seasoned) at the switch
  point while keeping the shadow look. Until the owner decides, the 1.0 gates above stay
  normative.
- No animation may run while the window is occluded or minimised.

---

## 4. Functional requirements

Each requirement is testable; the test plan (section 10) references these IDs.

### 4.1 Process and PTY

- **FR-PTY-1** Each pane spawns the user's login shell (from the directory service, fallback
  `$SHELL`, fallback `/bin/zsh`) as a login shell on a new PTY, or the profile's `command`.
- **FR-PTY-2** Environment: `TERM=xterm-256color`, `COLORTERM=truecolor`,
  `TERM_PROGRAM=Inkterm`, `TERM_PROGRAM_VERSION=<version>`, `INKTERM_PANE_ID=<id>`; `LANG` set
  to the user locale in UTF-8 if unset. Profile `env` entries are added last.
- **FR-PTY-3** Window size (rows, cols, pixel size) is reported on spawn and on every resize
  (SIGWINCH).
- **FR-PTY-4** On child exit: pane closes if exit status is 0, otherwise stays open showing
  `[process exited with status N]` until a key press (`on_exit = "close" | "hold" | "auto"`,
  default `auto`).
- **FR-PTY-5** Closing a pane, tab or window whose foreground process is not the shell asks for
  confirmation, naming the process. Quit asks once for all.
- **FR-PTY-6** New tabs and splits start in the working directory of the focused pane (from
  OSC 7, fallback: the foreground process cwd via `proc_pidinfo`).

### 4.2 Terminal emulation

- **FR-VT-1** VT100/VT220/xterm emulation as provided by `alacritty_terminal`, including:
  alternate screen (1049, 47, 1047), scroll regions, origin mode, autowrap, insert/replace,
  tab stops, charsets (DEC special graphics), DECSC/DECRC, SGR complete (bold, faint, italic,
  underline styles and colours, reverse, hidden, strike), 16/256/truecolor. SGR 5/6 (blink)
  is accepted and drawn steady (3.5).
- **FR-VT-2** Unicode: UTF-8, wide (East Asian) characters, combining marks, emoji including ZWJ
  sequences and variation selectors, with width per the Unicode version of the pinned crates.
- **FR-VT-3** Scrollback: default 10 000 lines, configurable 0..1 000 000; not used on the
  alternate screen. Resize reflows wrapped lines.
- **FR-VT-4** Modes: bracketed paste (2004), focus reporting (1004), application cursor/keypad,
  synchronized output (2026), mouse modes 9, 1000, 1002, 1003 with encodings default, UTF-8
  (1005), SGR (1006), SGR-pixel (1016).
- **FR-VT-5** Reports answered: DA1 (`CSI ? 62 ; 4 ; 22 c` while `images.enabled` and sixel
  are on, otherwise the core's `CSI ? 6 c`; D91), DA2, DSR 5/6, DECRQM, XTVERSION (`Inkterm <version>`),
  XTGETTCAP for the common keys (SHOULD), window size reports CSI 14/16/18 t, colour queries
  OSC 4/10/11/12 (reply with the **effective exact-mode colour**, not the tone-mapped one).
  Title reporting (CSI 21 t) and DECRQSS echo of arbitrary strings are **not** answered
  (security, section 8).
- **FR-VT-6** OSC: 0/1/2 title, 4/104 palette, 10/11/12/110/111/112 dynamic colours, 7 cwd,
  8 hyperlinks, 52 clipboard, 133 prompt marks, 1337 `File=` (inline images) and
  `CurrentDir=`; unknown OSC are ignored silently.
- **FR-VT-7** Kitty keyboard protocol: all five progressive enhancement flags, push/pop/query
  stack per screen. `modifyOtherKeys` level 1 and 2 (SHOULD).
- **FR-VT-8** DECSCUSR cursor shapes; DECTCEM show/hide; bell (BEL) triggers the configured
  audio and/or visual bell and a Dock badge when the app is inactive.

### 4.3 Input

- **FR-IN-1** Key encoding is our own module with three encoders: legacy xterm, modifyOtherKeys
  and kitty protocol; the active one follows terminal state.
- **FR-IN-2** `option_as_meta = "none" | "left" | "right" | "both"` (default `left`): the chosen
  Option key sends ESC-prefixed/Alt-modified keys; the other composes macOS characters.
- **FR-IN-3** IME: marked (pre-edit) text is drawn inline at the cursor with an underline,
  the candidate window is positioned at the cursor cell, commit sends UTF-8. Dead keys work.
  Japanese, Chinese (Pinyin), Korean (2-Set) and the US-International dead-key layout MUST pass
  the manual matrix (section 10).
- **FR-IN-4** Paste: Cmd+V; wrapped in bracketed-paste markers when mode 2004 is set; line
  endings converted to CR outside bracketed paste; inside bracketed paste the text is sent
  unchanged; protection rules of section 8.
- **FR-IN-5** Mouse: when a mouse mode is active events go to the application; holding Shift
  always forces local selection. Exception: the lamp carry gesture and everything while the lamp
  is carried (3.3 Carry, 3.3.1). Scroll wheel: scrolls scrollback; on the alternate screen
  without mouse mode sends arrow keys (3 per notch, `scroll.alt_screen_arrows`).
- **FR-IN-6** Drag and drop of files pastes shell-escaped paths separated by spaces; dropped text
  is pasted with the same protection as FR-IN-4.
  Known limitation (D-FIX-DEFER-B015): dropped text is not accepted yet; dropped files paste as paths.
- **FR-IN-7** Secure Keyboard Entry menu toggle (macOS `EnableSecureEventInput`), state shown in
  the menu and persisted.

### 4.4 Selection, clipboard, search, links

- **FR-SEL-1** Drag = character selection; double-click = word (configurable word separators);
  triple-click = line (logical, following wraps); Option-drag = rectangular block (an Option-click
  without drag on the lit area carries the lamp instead, 3.3 Carry); Shift-click
  extends; selection auto-scrolls at the edges and survives scrolling and new output until the
  selected cells change.
- **FR-SEL-2** Cmd+C copies as plain text (wrapped lines joined, trailing spaces trimmed); menu
  item "Copy with styles" puts RTF/HTML with exact colours on the pasteboard (SHOULD).
  `selection.copy_on_select` (default **true**, owner decision Q12): on mouse-up after a
  non-empty selection (drag, double-click, triple-click, rectangular, Shift-click extend) the
  selection is copied as plain text to the system clipboard (iTerm2 / WezTerm style; no separate
  selection pasteboard). Cmd+C keeps working unchanged. A lamp carry (Option+click without drag)
  is not a selection and copies nothing.
- **FR-SEA-1** Cmd+F opens search over screen + scrollback: literal or regex, case toggle,
  all matches highlighted, Enter / Shift-Enter or Cmd+G / Cmd+Shift+G next / previous with
  wrap, match counter, Esc closes and restores the viewport.
- **FR-LNK-1** OSC 8 hyperlinks and auto-detected URLs (regex for the allowed schemes, section 8)
  are underlined on Cmd-hover, show their target in a small overlay, and open on Cmd-click.

### 4.5 Windows, tabs, splits

- **FR-WIN-1** Multiple windows; native fullscreen; window size snaps to nothing (free pixel
  resize, remaining pixels become padding); title from OSC 0/2 with fallback
  `<process> - <cwd basename>`.
- **FR-TAB-1** Tabs: new, close, next/previous, go to 1..9, reorder by drag, move tab to a new
  window by dragging out (SHOULD), rename (double-click), activity dot on background output,
  bell mark.
  Known limitation (D-FIX-DEFER-B009): tabs reorder inside a window only; moving a tab to another
  window by dragging out arrives with the sidebar slot-transfer API (WP-SB6).
- **FR-SPL-1** Splits: split right / down, any depth; focus moves by direction; divider drag and
  keyboard resize; equalise; zoom (maximise) one pane and restore; close pane re-balances.
- **FR-SPL-2** All panes of a window render in one surface; the lamp follows the focused pane.
- **FR-WIN-2** Session restore (`window.restore = true`): on relaunch restore windows (frame,
  fullscreen), tabs, split layout, per-pane profile and cwd. State is written atomically to
  `~/Library/Application Support/Inkterm/session.json` on change (debounced 1 s) and on quit.

### 4.6 Profiles and configuration

- **FR-CFG-1** Configuration is a TOML file (section 7), loaded at start and live-reloaded on
  change (debounced 200 ms). Invalid config never crashes: the last good config stays active and
  an in-window banner shows file, line and message.
- **FR-CFG-2** Profiles: named override sets (font, colours, theme, lamp, ink, command, env,
  cwd, scrollback). "New tab/window with profile" menu; a default profile.
- **FR-CFG-3** Menu Settings... (Cmd+,) opens the Settings window
  (`docs/specs/settings-window.md`, 4.13); Open config file opens the file in the default editor,
  creating a fully commented default file if none exists. `inkterm --print-default-config`
  prints it.
- **FR-CFG-4** Font zoom Cmd+= / Cmd+- / Cmd+0 per window, not persisted.
- **FR-CFG-5** CLI: `inkterm [--config PATH] [--profile NAME] [--working-directory DIR]
  [-e CMD ARGS...]`, `--version`, `--help`.
- **FR-CFG-6** Single instance. Launches through LaunchServices (Finder, Dock, `open`) reach the
  running app as Apple Events (reopen / open-document), which is the native path and needs no
  socket. The `inkterm` CLI run directly from a shell forwards its request to the running
  instance over one **Unix domain socket** at `$TMPDIR/inkterm-<uid>/ipc.sock` (directory mode
  0700, socket mode 0600, peer uid verified with `getpeereid`, stale socket detected and
  replaced), then exits; if no instance is running it becomes the instance. The protocol is a
  single length-prefixed JSON request (max 64 KiB) with one verb, `new_window` (cwd, profile,
  command); anything else is rejected and the connection closed.
- **FR-CFG-7** Opening a folder: `open -a Inkterm <dir>`, dropping a folder on the Dock icon,
  and the Finder services "New Inkterm Window at Folder" / "New Inkterm Tab at Folder"
  (declared under `NSServices` in `Info.plist`) open a pane with that working directory. A
  file path opens its parent directory. Opened files are **never executed**.
- **FR-CFG-8** Hosts, gateways and logins are in `hosts.toml` beside the config file, with the same
  rules for reload and faults and no secret in it (`docs/specs/hosts.md`, FR-HOST-1..11, D415..D458).

### 4.7 Shell integration

- **FR-SH-1** OSC 133 A/B/C/D marks are recorded per line (`TermEvent::CommandFinished` also
  carries `ran`: a `C` arrived since the latest `A`, D197): prompt start, command start, output
  start, command end with exit status. alacritty_terminal support for OSC 133 is unverified -
  builder must check; if absent it is handled in our pre-parser (5.4).
- **FR-SH-2** With marks present: jump to previous / next prompt (Cmd+Up / Cmd+Down, section 6;
  with no marks in the pane these keys fall back to scrolling one line); select last command output;
  copy last command output (a context-menu item; no default chord and no bindable action);
  a 3 pt wide ink bar, 60% of the row tall, centred in the left padding per prompt, ANSI red
  ink when the command failed; a "command finished" signal when a command ran longer than
  `shell_integration.notify_after_s` (default 30) and the pane is not focused. The signal
  (D94) MUST be a system notification (`UNUserNotificationCenter`, permission asked once on
  first use) only when the app is bundled (bundle identifier set), not active, and permitted;
  in every other case (unbundled run, permission denied or pending, app in front with the pane
  unfocused) it is a Dock bounce while the app is in the background plus an in-app banner when
  the pane is in the shown tab. The text is the exit status and duration only (plain text,
  SEC-8).
- **FR-SH-3** OSC 7 (and OSC 1337 CurrentDir) set the pane cwd used by FR-PTY-6 and titles. Only
  `file://` URLs whose host is empty, `localhost` or the local hostname are accepted.
- **FR-SH-4** Integration scripts for zsh, bash and fish ship in the bundle
  (`Contents/Resources/shell-integration/`); `inkterm shell-integration <zsh|bash|fish>` prints
  one single-quoted `source` line to add to the rc file (bundle path, else the repository
  `assets/shell-integration/` of a development build) and exits 2 for an unknown shell (D94).
  With `[shell_integration] inject = true` (the default, D266) a new zsh and a bare interactive
  bash start with the integration and no rc edit: zsh through a `ZDOTDIR` folder that holds only
  the bundled `.zshenv`, which restores the user's `ZDOTDIR` first and loads `inkterm.zsh` before
  the first prompt through a one-shot precmd hook; bash through `--rcfile`. fish stays manual; a
  login bash gets no injection (`login(1)` ignores `--rcfile`). The injection folder is read-only
  and nothing is ever written into it: the user's history, completion dump and other files stay
  in the user's `ZDOTDIR` or `HOME`. `inject = false` turns the injection off. If the user's
  `.zshrc` assigns `precmd_functions=(...)` outright or removes the hook before the first prompt,
  the integration silently never loads (the same limit as Ghostty and kitty).

### 4.8 Image protocols

alacritty_terminal is believed to have no image support (unverified - builder must check), so
images are an own layer (5.4).

- **FR-IMG-1** Kitty graphics: transmit `a=t`, transmit+display `a=T`, put `a=p`, delete `a=d`
  (all, by id, by position, at cursor), query `a=q` with correct replies; formats `f=24`,
  `f=32`, `f=100` (PNG); medium `t=d` (direct, chunked `m=1`), zlib `o=z`; placement keys
  `x,y,w,h,c,r,X,Y,z,C`; ids `i`, `I`, `p`. Media `t=f`, `t=t` are implemented but
  **disabled by default** (`images.kitty_file_transfer = false`, section 8). Medium `t=s`
  (shared memory) MUST be answered `ENOTSUP` even with `images.kitty_file_transfer = true`
  (reading it needs `unsafe` `shm_open`/`mmap`, which `inkterm-term` forbids; D84). Animation,
  the delete key `d=f` (animation frames) and Unicode placeholders are not implemented and are
  answered `ENOTSUP`. Kitty `z`: `z < 0` is drawn below the text, `z >= 0` above it; kitty
  `z < -1073741824` (below cell backgrounds) is not distinguished from `z < 0`, so a cell
  background wash tints the image there (D88).
- **FR-IMG-2** iTerm2 inline images: OSC 1337 `File=` with `inline=1`, `width`, `height`
  (cells, px, %, auto), `preserveAspectRatio`; multipart `MultipartFile` / `FilePart` /
  `FileEnd`. `inline=0` (download) is ignored.
- **FR-IMG-3** Sixel: DCS q with colour registers (256 default, configurable 2..1024, D85),
  raster attributes, repeat, both aspect modes; sixel scrolling mode (DECSDM, mode 80, DECRQM
  answered) honoured. Pixels never painted with `P2 = 0` stay transparent.
- **Cursor after an image (FR-IMG-1..3, D90).** Kitty (`C=0`) and iTerm2 (without
  `doNotMoveCursor`) feed `rows - 1` line feeds and put the cursor on the column after the
  image, clamped to the last column; sixel with DECSDM reset ends on the line below the image
  with the column unchanged (xterm); with DECSDM set the image is drawn at the screen origin,
  clipped to the screen, and the cursor does not move.
- **FR-IMG-4** Images are anchored to grid cells, scroll with the text into scrollback, are
  clipped by the sheet, and are lit by the lamp (multiplied by `lit(p)`), without ink
  perturbation. `z < 0` images replace the paper albedo before the wash multiply and the lamp
  (washes such as selection show on them); `z >= 0` images are composited over the ink as
  `paper * (1 - a) + image * lit(p) * tint` (D88). Formats decoded: PNG, JPEG, GIF (first
  frame), WebP, BMP. **Erase rules (D92):** a placement is removed when any cell it covers is
  erased or overwritten (ED, EL, ECH, DCH, ICH, written characters including wraps and insert
  mode, IL, DL, DECALN, DECCOLM, RIS), so text next to an image keeps it; operations that move
  content without moving row ids (scroll regions not at the top, SD, RI at the top margin)
  remove the placements in the moved rows; ED 2 removes the visible placements instead of
  scrolling them into history; ED 3, history eviction, a width change and an evicted anchor
  row drop the affected placements; the alternate screen starts and ends without placements.
  An image that itself scrolls the alternate screen or a region not at the top re-anchors its
  own placement at the shifted row (dropped if it scrolled off the top). iTerm2 and sixel
  images are freed with their last placement; kitty images stay until deleted. Unknown span
  means drop.
- **Explicit spans follow the cell size (D97).** An image placed with an explicit span in cells
  (kitty `c` / `r`; iTerm2 `width` / `height` given in cells or `%`) keeps that span when the
  cell pixel size changes (scale factor, font size, live reload): its destination is
  re-measured within `span_cols * cell_w` by `span_rows * cell_h` with the current cell size,
  as in kitty and iTerm2. With iTerm2 `preserveAspectRatio=1` (the default) the image is
  aspect-fitted inside that box: as large as fits, never stretched, anchored top-left as in
  iTerm2; with `preserveAspectRatio=0`, and for kitty `c` / `r`, it fills the box exactly. A
  placement at natural size keeps its pixel destination (image pixels map to device pixels).
  `ImagePlacement` carries the optional explicit span in cells and a preserve-aspect flag; the
  app's `convert::images_into` computes the destination from the live cell size when a span is
  present.
- **Anchors outside the viewport (D98).** A placement whose anchor line is in the viewport is
  drawn at its exact row. For an anchor line not in the viewport the row is derived from the
  line-id distance to the first viewport row, which assumes contiguous primary-screen line ids
  (the same assumption as `Placement::overlaps_ids`): a negative distance is used as the
  negative row (the image scrolled above; after IL / DL inside history it can be slightly
  off); a distance that would land inside `0..rows` (possible for a line inserted by IL that
  later scrolled into history) means the placement is not drawn in that frame, since it would
  appear at a wrong visible position.

### 4.9 Hotkey window

- **FR-HK-1** The hotkey window is **disabled by default** (`hotkey_window.enabled = false`,
  because the default key `ctrl+grave` is also the terminal toggle of popular editors). When
  enabled, a system-wide hotkey (`hotkey_window.key`) toggles a
  dedicated borderless window that slides down from the top of the screen under the mouse
  (200 ms ease-out on show, mirrored ease-in on hide, driven by a display link at the display
  refresh; under Reduce Motion a cross-fade of about 150 ms instead; D86), `height = 45%`,
  full width, floating above other windows, present on all Spaces, own profile
  (`hotkey_window.profile`). The window is created ahead while `hotkey_window.enabled` is on
  and pre-renders its first frame while ordered out. The hotkey is registered by physical key:
  `ctrl+grave` registers both the ANSI grave key (0x32) and the ISO key left of `1` (0x0A).
- **FR-HK-2** It keeps its session between shows, hides on the hotkey, and optionally on focus
  loss (`hide_on_blur = true`). The hotkey works when Inkterm is in the background but running.
  Registration MUST NOT require the Accessibility permission: `global-hotkey` registers through
  Carbon `RegisterEventHotKey`, which needs no permission (verified, `docs/STACK.md` D6). A
  registration failure is shown as a banner.
- **FR-HK-3** The hotkey window MUST appear over another application's fullscreen Space
  without switching Spaces. AppKit through `objc2` (winit does not offer this): the hotkey
  window is an `NSPanel`-style window with the non-activating panel style mask, collection
  behaviour `canJoinAllSpaces | fullScreenAuxiliary | stationary`, a floating/status window
  level, `hidesOnDeactivate = false`; the style mask, collection behaviour and level are what
  let it appear over a fullscreen Space without a Space switch. While it is shown the panel
  MUST take key focus, and when it does Inkterm becomes the active application
  (`NSApp.isActive`; the menu bar shows Inkterm's menus), as the hotkey window of iTerm2 and the
  quick terminal of Ghostty (D89, coordinator decision (a)); the app's activation policy stays
  `regular`. The M5 spike confirmed that winit's `NSWindow` can be turned into such a panel by
  a class swap to a non-activating `NSPanel` subclass, keeping winit's input, IME and surface
  (`docs/STACK.md` "Hotkey window"); the fallback of a window created directly with AppKit and
  a `CAMetalLayer`-backed view was not needed.

### 4.10 Sounds

- **FR-SND-1** Off by default (`sound.enabled = false`). When on, **user key input** (not
  program output) plays; the active pack (FR-SND-5) decides the sound: with `typewriter`,
  `key` for printable keys, `space`, `return` (carriage), `backspace`; with `mechanical`, the
  key classes of FR-SND-6. BEL plays `bell` when `bell.audio = true` regardless of
  `sound.enabled`. Clear-fall landing ticks: FR-FX-6.
- **FR-SND-2** Each action has at least 4 variants chosen at random without immediate repeat
  (the mechanical pack: at least 3, FR-SND-8, D167),
  with +-4% pitch and +-2 dB gain variation; polyphony limit 8 voices, with voice classes
  (FR-SND-9, D168): when all are busy a Down or Bell sound steals the oldest Up or `Land` voice,
  else the oldest voice; an Up or `Land` request never steals and is dropped (the mixer gains a
  start-without-stealing method; FR-FX-6, D151); key-to-sound latency
  at most 20 ms; `sound.volume` 0..1 (default 0.5); bell strength `soft | medium | strong`.
  Key repeat plays at most 12 sounds per second; the limiter counts only auto-repeat downs,
  in both packs (first-press downs, ups and `Land` are not rate-limited; FR-SND-9, D168).
- **FR-SND-3** Sounds are muted while Secure Keyboard Entry is on only if
  `sound.mute_on_secure_input = true` (default true: typing rhythm of secrets is not audible).
- **FR-SND-4** Assets are original: synthesised by a build-time tool in the repo (the
  `typewriter` pack, Q3), or CC0 / public-domain recordings (the `mechanical` pack, D171), with
  provenance in `assets/ASSETS.md`. The audio device is
  opened lazily on first use and closed after 30 s of silence; while typing sounds are enabled the output stream is pre-warmed and kept running (D181).

Mechanical keyboard sound pack (D164..D171). Full detail: `docs/specs/sound-pack.md`.

- **FR-SND-5** Packs (D164): `sound.pack = "mechanical" | "typewriter"`, default `"mechanical"` (owner approved the listening test 2026-11-19, D178)
  (sounds stay off by default, FR-SND-1). `typewriter` is today's synthesised bank and call site,
  unchanged except the FR-SND-9 rate-limit fix; it has no key-up and no modifier sounds. The bell
  is not part of a pack. A pack change applies to the next sound (live reload, no device reopen).
- **FR-SND-6** Key classes of the mechanical pack (D165): `alpha` (every key `kind_for_key` maps to
  `Key`, plus Tab, Escape, forward Delete, arrows, Home, End, Page Up / Down, F1-F20, dead keys),
  `space`, `enter` (incl. keypad Enter), `backspace`, `modifier` (Shift, Control, Option, Command;
  Caps Lock plays one down per event and never an up). One call at the top of `Win::key`, before
  every filter, `KeyboardInput` events only, so shortcuts, find-bar keys, IME keys and swallowed
  releases sound; keys in the Settings window and dialogs are silent.
- **FR-SND-7** Key-down and key-up (D166): the audio worker owns the pressed table (one per app,
  at most 32 entries) and plays an up only for a code whose down it actually started; repeats add
  no up; ups at a fixed -6 dB; `clear_pressed()` on key-window loss, Secure Input start and
  `sound.enabled` off.
- **FR-SND-8** Variants and jitter (D167): 3 to 5 down and 3 to 5 up variants per class, chosen
  without immediate repeat, with the FR-SND-2 pitch and gain jitter.
- **FR-SND-9** Engine limits (D168): latency <= 20 ms, every committed sample starts within 2 ms of
  its first audible sample; repeat-only rate limit and voice classes as in FR-SND-2; Secure Input
  mute (FR-SND-3) covers downs, ups and `Land`; stale drop (50 ms) and the 30 s idle close
  unchanged.
- **FR-SND-10** Clear-fall landing ticks (D169, amends FR-FX-6 / D151): `Land` uses the active
  pack: `typewriter` the synthesised paper tick, `mechanical` the `alpha` up set (3-5 variants),
  at the FR-FX-6 level; all other FR-FX-6 gates unchanged.
- Assets (D171): CC0 1.0 or public domain per file only, from owner-approved source URLs
  (the owner downloads them into the git-ignored `assets/sounds-src/`; nothing is downloaded
  before that approval); scripted reproducible import; committed as uncompressed mono 16-bit
  48 kHz WAV (D95, compiled in); all `mech_*.wav` together <= 768 KiB; provenance (source,
  licence, SHA-256) in `assets/ASSETS.md` and `NOTICE`, size and provenance test-enforced. If no
  source passes the owner's listening test, the pack is not shipped and the default stays
  `typewriter` (passed 2026-11-19: D178).

### 4.11 Menus and standard behaviour

- **FR-MENU-1** Native menu bar: Inkterm (About, Settings... (opens the Settings window, 4.13),
  Secure Keyboard Entry, Hide, Quit),
  Shell (New Window, New Tab, New ... with Profile, Split Right, Split Down, Export Text As...,
  Print..., Close), Edit (Copy,
  Paste, Paste Escaped, Select All, Find..., Clear Buffer, Clear Scrollback), View (theme,
  plain mode, lamp on/off, narrow / widen light, tilt light left / right, quick bar, zoom,
  fullscreen, jump to previous / next prompt
  (Cmd+Up / Cmd+Down), scroll one line up / down (Cmd+Shift+Up / Cmd+Shift+Down)), Window
  (minimise, zoom, tab navigation, pane navigation, bring all to front), Help.
- **FR-MENU-2** Every keybinding in section 6 is rebindable in config; menu items show the
  effective shortcut.
- **FR-MENU-3** Context menu on right-click or Ctrl-click (Shift+right-click while the
  application has a mouse mode active; otherwise the click goes to the application): Copy,
  Paste, Select All, Open Link / Copy Link (on a link), Reveal in Finder (on a detected path,
  SHOULD), Select Command Output (with shell integration), Split Right, Split Down, Clear
  Buffer, Export Text..., Close Pane.
- **FR-MENU-4** Export Text (Shell > Export Text As..., Cmd+S): saves the focused pane's
  scrollback + screen, or the selection if one exists, as UTF-8 plain text through a standard
  save panel (wrapped lines joined, trailing spaces trimmed, no escape sequences). The file is
  created with mode 0600 (owner read/write only), because scrollback may hold secrets.
- **FR-MENU-5** Print (Shell > Print..., Cmd+P): prints the selection or the whole buffer
  through the standard macOS print panel as clean dark text on white in the configured font;
  the lamp, paper and ink effects are not printed. Colours print only when `colors.mode =
  "exact"` is chosen in the print accessory option (SHOULD).

### 4.12 Effects

Clear-screen letter fall: when the primary screen of a pane is fully cleared, the glyphs visible
just before the clear drop under gravity, bounce off the pane's sheet edges and fade out (2.6 s
by default), while the cleared screen and the new prompt are drawn underneath from the first
frame and take input at once. Full detail (physics table, delivery, lifecycle):
`docs/specs/clear-fall.md`. Decisions D142..D153.

- **FR-FX-1** Trigger (D142..D145): an ED 2 (`CSI 2 J`) on the **primary screen** of an
  **armed** pane, viewport at the bottom, with at least one glyph in the snapshot. Never: the
  alternate screen, partial clears (ED 0/1, EL, DECSEL, ECH, DL, scrolling), DECSED, ED 3 alone,
  RIS / `reset`, Clear Scrollback. Ctrl+L, `clear` and Cmd+K (through the ED 2 the shell writes
  in answer to its `^L`) share one path; `clear` is one trigger. A pane arms at its first user
  input through `Terminal::write_input` (PTY replies do not arm it). Once armed, full clears
  written by programs on their own trigger too (OQ-FX-1). Storm guard: at most 2 triggers per
  pane in any rolling 2 s; further clears are instant.
- **FR-FX-2** Engine hook and delivery (D142, D146): hook in the handler wrapper's
  `clear_screen` before the erase, on the PTY thread under the engine lock; the `ClearSnapshot`
  (plain `inkterm-term` data: glyph cells, zero-width marks, `serial`, `user_caused`) goes to a
  per-pane pending list that `snapshot_into` moves into `Snapshot.full_clears` on publish (not a
  `TermEvent`), so the first frame showing the cleared screen already shows the glyphs. Inside a
  2026 hold it is taken at the ED 2's stream position and delivered with the hold's publish.
  When the effect is off, the hook costs one atomic load (`fall_wanted`).
- **FR-FX-3** Snapshot content (D147): one entry per visible glyph (atlas glyphs, colour emoji,
  procedural box/block glyphs; wide characters once) in its effective colour (the snapshot carries raw cells; the app resolves colours with the function pass A uses in `convert.rs`, clear-fall.md FR-FX-3). Washes,
  decorations, cursor, marks, preedit, images, spacers, hidden and blank cells vanish at once.
- **FR-FX-4** Rendering (D148): drawn in pass B after the content composite and before chrome
  (5.6), one instance per glyph from the existing atlas, lit with the shared WGSL lighting on
  the dark-ink path only, no dither, scissored to the pane sheet; no extra render target; pass A
  is never re-rendered for the effect. The layer is non-interactive (hit testing, selection,
  links, pointer shape and lamp carry ignore it).
- **FR-FX-5** Physics (D149): points and seconds, fixed 1/240 s step counted from `t0`, no
  glyph-glyph collision, unrotated collision boxes, SplitMix64 seeded per trigger. Defaults:
  gravity 2400 pt/s^2, restitution 0.42 (+-20% jitter, capped at 0.95), friction 0.86 per 1/60 s,
  stagger 0.24 s (bottom rows first), duration 2.6 s, fade 0.6 s.
- **FR-FX-6** Sound (D151, amended by FR-SND-10 / D169): a `Land` tick on a bouncing floor
  impact, from the active sound pack; only while `sound.enabled` and `effects.sound` are on, in
  the key window, not muted by Secure Input, and only for a user-caused trigger (user input in
  that pane at most 1 s before the ED 2; OQ-FX-2). Level `sound.volume` x 0.25 x impact factor;
  at most 2 `Land` voices and 30 per second per window; never steals a voice.
- **FR-FX-7** Switches (D152): runs when `effects.enabled = true` and macOS "Reduce motion" is
  off (read through a `MotionPolicy` seam; `--reduce-motion` forces it); otherwise the clear is
  instant and the hook does not run. Turned off mid-fall: glyphs freeze and fade over 150 ms.
  Physics keys apply to the next trigger; `enabled` and `sound` at once.
- **FR-FX-8** Limits (D150): `effects.max_glyphs` (default 4000) live glyphs per window; over the
  cap whole rows are dropped from the top while the snapshot is built; a merge evicts the oldest
  glyphs first; about 150 B per glyph, buffers released after the last glyph.
- **FR-FX-9** Panes, windows and events (D145, D152): glyphs stay in their pane's sheet; a repeated
  clear merges (old glyphs continue); resize keeps glyphs inside the new box; tab switch,
  occlusion, minimise, pane close, font zoom and scale change end falls at once; a clear in a
  pane that is not drawn is instant; falls are never session state and never terminal content.

**Wanderer (Father Frost).** In December, January and February, about once a minute Father Frost
(full colour, about 120 pt tall) falls into the unlit bottom-right corner of the focused pane's
sheet, lands on his back, gets up, dusts himself off, straightens his hat and walks out to the
right. Purely decorative. Full detail (timeline, port, box, tests): `docs/specs/wanderer.md`.
Decisions D183..D195 (D183..D186 superseded), D316..D319.

- **FR-WAN-1** Figure and timeline (D316): a faithful port of the owner's prototype
  (`fallPose`, Hermite ground keys with leg IK, planted-foot walk, hat-tail spring, snow flakes;
  no camera shake), 1 prototype unit = 1 pt, standing height 112..128 pt. Anchored to the
  sheet's right `R`, bottom `B` and top edges: falls from above the top edge and lands at
  `R - 160` on the floor `B - 24` at 1.2 s whatever the pane height, lies, sits up, gets up,
  dusts off (5.45..7.05 s after landing), straightens his hat, walks out past `R`; over at
  13.1 s; clipped to the pane sheet.
- **FR-WAN-2** Frames (D317): 24 fps, `T = n / 24`, `n = 0 .. 315`; the wall clock selects the
  latest due `n`, frames are skipped under load, never interpolated; spring and flakes simulated
  at 1/120 s with a fixed seed from `T = 0` and cached, so the same `n` always gives the same
  figure.
- **FR-WAN-3** Where (D186, D318): only the focused pane of the key window's active tab, and only
  if the region `[R - 250, R - 125] x [B - 150, B - 24]` has `LampField::light * vignette`
  (unflickered, before the bottom-model floor) `<= 0.25` on a 6 x 6 grid at that moment's lamp
  pose; lamp off fails; panes narrower than 300 pt never qualify; a failed check skips the cycle.
- **FR-WAN-4** Scheduler (D187, D399): gap `visitors.interval_s` s (5..600, default 45) after enable (launch included) and after each
  appearance ends or is skipped; app-wide, starts are at least the same interval apart, an earlier start is
  deferred to its end (D195). Hard conditions skip the cycle: somebody in `[visitors]` may come (Father Frost on `auto`:
  local month 12, 1 or 2, D319, D383), not plain mode, theme not `daylight`, Reduce Motion off (`MotionPolicy` seam of FR-FX-7), key window
  visible, not minimised or occluded, not the hotkey window, FR-WAN-3 passes. Soft conditions
  defer the start to `max(last_input, last_output) + 3 s` (input or content-changing output in
  the focused pane within 3 s), at most 60 s, then skip. One one-shot deadline through
  `App::next_deadline`, no polling; app-level `WandererDriver` beside `FallDriver`.
- **FR-WAN-5** During an appearance (D188): typing, output and a clear fall in the same pane do
  not stop him (falling letters draw above him); pane focus change in the visible tab, pane,
  window or split resize, and switching him off (config, plain mode, daylight, Reduce Motion)
  fade him out over 150 ms; tab switch, pane or window close, font zoom, scale change, loss of
  key status, occlusion, minimise, hide end him at once; lamp moves do not affect him; he is
  never terminal content (selection, search, Export Text, Print ignore him).
- **FR-WAN-6** Rendering (D189, D190, D316): pass B composite above the paper and below the ink
  (`paper * (1 - a) + rgb`, premultiplied linear, unlit) from region 0 of the figure atlas. The
  figure is filled and stroked on the CPU with `tiny-skia` 0.11.4 in full colour (red coat and
  hat, white fur and beard, black boots, gold buckle; no glow) into a fixed 218 x 168 pt box at
  device scale that follows him in x and y; shapes are clipped to the box; scissored to the pane
  sheet.
- **FR-WAN-7** Configuration (D383, D384): `visitors.father_frost = "auto"` (or `"on"`, `"off"`),
  global, live, independent of `effects.enabled`; Settings General > Visitors; no accessibility
  element. The eight visitors beside him: `docs/specs/visitors.md` (FR-VIS-1..10).
- **FR-WAN-8** Cost (D192): 0 frames and only the one scheduler deadline while idle; during an
  appearance 24 fps, CPU <= 12% of one core averaged over the 13.1 s and <= 1.5% over any 60 s window (hard gate), rasterise + upload <= 1.0 ms
  per frame at 2x; back to 0 frames within one frame of `T = 13.1`; one bitmap and texture per
  window, released at the end (9). **M9 WP2** moves the drawing onto the GPU stroke layer
  (FR-WGPU-1..6, D209..D214, `docs/specs/result-mark.md` Part B): rasterisation becomes CPU
  flattening plus GPU capsule/fan drawing into atlas region 0, the tiny-skia path is removed in
  a separate commit after the equivalence and capture checks, and the budget becomes a median
  <= 3% of one core and <= 0.5% over any 60 s once armed after the step 0 spike (until then
  the rows above).

**Result mark (M9).** After a command finishes, a small Lottie clip plays once at the top-right
of the pane's sheet: the owner's yellow thumbs-up "like" on success, a red disc with a white X on
failure, in their own colours, for 2.0 s, fading at its end. Full detail:
`docs/specs/result-mark.md` Part A (Amendment 2). Decisions D197..D199, D201, D205, D206, D208,
D230, D234..D241, D246 (D200, D202..D204, D207, D215 superseded).

- **FR-MARK-1** Source (D197): only a qualifying OSC 133 `D` (a `C` since the latest `A`, a
  parsable status); never inferred; nested shells, ssh, tmux, multiplexers and alt-screen
  programs give marks only when OSC 133 reaches the pane.
- **FR-MARK-2** Result (D198): 0 the OK clip; 130 (Ctrl+C) and 146/148 (Ctrl+Z) none; everything
  else the fail clip.
- **FR-MARK-3** Placement (D199, D237): every visible pane, its own mark in the band above its
  grid (top padding; strip plus padding for the top pane under the title bar). Framed by recorded
  visible bounds (layers at >= 0.5 opacity at the final pose) inside a drawing box (all layers,
  ratio `k`); band >= 18 pt: the box stays inside the band, `H = min(24, (band - 4) / k, 32 / k)`
  pt; 12..18 pt band: `H = min(24, 32 / k)` pt, extending below the ink; none below a 12 pt band
  or in a sheet too narrow for the box; the window title in the strip is an estimate (`chars x
  7.5 pt + 16 pt` centred; traffic lights 0..78 pt); drawing box <= 32 pt; right edge 7 pt in, origin floored to whole px (clear of the scrollbar
  track); above the paper and the wanderer, below the ink and overlays; unlit; ends while search
  is open in that pane.
- **FR-MARK-4** Clips (D234, D235, D246): `assets/lottie/mark-ok.json` (= `like button.json`) and
  `assets/lottie/mark-fail.json` (`Bouncy Fail.json` with its expressions baked offline by
  `scripts/lottie-bake-fail.mjs`, no `x`/`ef`); own colours, source-over, no glow. **No backing
  plate** (D236, owner 2026-11-20): on lit paper and in daylight the OK clip reads at
  1.05..2.12:1 and the fail disc at 2.44 / 3.23:1, an accepted trade-off; the mark never changes
  the ink state (3.5, Q17 and T-CONTRAST unchanged).
- **FR-MARK-5** GPU stroke layer (D201, D230, D238, D247, D248): CPU flattening into persistent
  buffers allocated once and never reallocated (6144 instances, 8192 fan vertices; region 0 and
  seven per-mark sub-ranges; a fixed 896-slot, 224 KiB parameter buffer), one `write_buffer`
  per buffer spanning the used slots; opaque Lottie strokes only; instanced capsule
  SDF (max-blend runs for the wanderer, source-over for Lottie figures), stencil fill fans, glow
  for the wanderer only, a per-window figure atlas at binding 6 (mark slots of 36 pt) with
  `Post.fig: array<FigBox, 8>`.
- **FR-MARK-6** Lifecycle (D239, D240): each clip plays once (2.0 s), drawn at 30 fps at
  fractional composition frames, its last 0.3 s fading; latest wins (at most one restart per
  0.25 s per pane; a coalesced `D` of the same kind also restarts the clip); never blocks typing; Reduce Motion: the final pose for 1.0 s; the M10 love cat
  may replace the OK clip (D226).
- **FR-MARK-7** Config (D205): `effects.result_mark = true` (7), global, live; off in plain
  mode; on in the hotkey window and in daylight (own colours); Settings row under Advanced >
  Shell integration.
- **FR-MARK-8** Accessibility (D206): no VoiceOver announcement (Q7); Increase Contrast keeps the
  own colours, no plate (D236).
- **FR-MARK-9** Cost (D241): 0 idle frames and timers, at most 61 frames per mark, GPU <= 0.15
  ms per mark frame at 2x, own CPU <= 0.30 ms per frame, whole-window CPU target <= 150 ms per OK
  mark (gated by `just bench-mark`, median of 5 rounds; 141 ms measured in WP1e) (9).

### 4.13 Settings window

A native Settings window that **edits the same TOML file**; the file stays the single source of
truth (answers Q1). Full detail (full row map per section, write rules, tests):
`docs/specs/settings-window.md`. Decisions D154..D163.

- **FR-SET-1** Window (D154): native AppKit (`objc2-app-kit`), no web view, no winit window; one
  per app, 920 x 660 pt, not resizable, frame autosaved; sections General, Appearance, Lamp, Text,
  Sound, Hotkey window, Advanced; the artboard's paper look in both appearances (window appearance
  Aqua; text and controls of enabled rows >= 4.5:1, dimmed rows >= 3:1); footer shows the actual
  config path and an Open config file button. New `KeyWindow::Settings`: Cmd+W closes it,
  Cmd+[ / Cmd+] change its section. Opening it from the hotkey panel hides the panel first.
  No custom animations.
- **FR-SET-2** Rows and controls (D155, D163, D170): every config key has a row or is file only
  (keybindings, profiles, palette, clear-fall physics), enforced by a test over
  `schema::FIELDS`; each row shows its label, hint and config key. Slider ranges are the schema
  ranges unless the artboard's range is narrower and inside them. Optional theme-default keys get
  a Default button that removes the key. Sound section: "Typing sounds" (`sound.enabled`),
  "Sound pack" (`sound.pack`), volume, Secure Input mute, landing ticks (`effects.sound`), and a
  Play sample button that plays a short phrase with the pack and volume shown in the window,
  disabled while Typing sounds is off. Appearance has the `effects.enabled` toggle. The
  shortcut recorder suspends the Carbon hotkey while recording and uses the shared physical-key
  table.
- **FR-SET-3** Writing the file (D156, D157): edits through `toml_edit` keep comments, layout and
  value decor; new keys in the table's existing form. Atomic write (temporary file in the target's
  directory, `O_EXCL`, mode 0600, `fsync`, rename, directory `fsync`); symlinks resolved; no write
  to a file that is foreign-owned, lacks the owner write bit, has `uchg` / `schg`, is not regular,
  exceeds `MAX_CONFIG_BYTES` or has `st_nlink > 1`; a TOML syntax error is never overwritten;
  external edits are re-based per key with an `fstat` re-check before rename (3 tries). Keys set
  in `[profiles.default]` or the default profile are read-only (D159).
- **FR-SET-4** Live apply (D158): every change is written and applied at once through the existing
  reload path (`ConfigState::apply`, `UserEvent::ConfigReloaded`) without the 200 ms debounce
  (`ConfigWatcher::note_written` skips the watcher event of that write); slider drags coalesced
  to one write per 100 ms; rows show the file value with a note when the effective value differs;
  a Settings write to a lamp or theme key clears that key's per-window run-time override in every
  window.
- **FR-SET-5** Validation (D161): the schema rules and existing `Diagnostic` texts; typed numbers
  clamped with an inline warning; a Revert button after an error.
- **FR-SET-6** Menu and shortcuts (D160): Settings... (Cmd+, , `open_settings`) opens the window;
  new bindable action `open_config_file` (no default chord) opens the file in the default editor
  (the old FR-CFG-3 behaviour); the quick bar's config icon opens the window.
- **FR-SET-7** Security (D162): no new privileges or entitlements; the recorder uses a
  window-local key monitor; no WebKit and no URL loading (net-guard grep and `otool -L` check,
  8); values written only through `toml_edit` escaping; logs carry key names, never values;
  turning `images.kitty_file_transfer` on needs a confirmation sheet (SEC-5).

---

## 5. Architecture

### 5.1 Stack

Versions are the latest known on 2026-11-16; **verify at start** against crates.io and the
crates' current docs, then pin exactly in `Cargo.lock` and record in `docs/STACK.md`.

| Concern | Crate | Version | Notes |
|---|---|---|---|
| VT parser, grid, scrollback, selection, regex search, tty | `alacritty_terminal` | 0.26.0 | Apache-2.0. Use its `tty` module (not `portable-pty`), `Term`, and its `vte` re-export (`alacritty_terminal::vte`, no separate `vte` dependency); do **not** use its `EventLoop` (5.3). API is not semver-stable: wrap it |
| Window, events | `winit` | 0.30.x | IME events and Option-as-Alt support unverified - builder must check |
| GPU | `wgpu` | 30.x | Metal backend only |
| Shaping, rasterising | `cosmic-text`, `swash` | 0.19.x, 0.2.x | Own glyph atlas; do **not** use `glyphon` (the glyph pass must be ours) |
| Native menus | `muda` | 0.21.x | |
| AppKit gaps | `objc2` 0.6.x, `objc2-app-kit` 0.3.x, `objc2-foundation` 0.3.x | see names | NSTextInputClient work, secure input, notifications, fullscreen details |
| Clipboard | `arboard` | 3.7.x | Styled copy may need direct NSPasteboard |
| Audio | `rodio` | 0.23.x | |
| Global hotkey | `global-hotkey` | latest | unverified - builder must check that it needs no Accessibility permission |
| Config | `serde`, `toml`, `notify` | latest | |
| Config editing (Settings window, 4.13) | `toml_edit` | =0.25.19 | via `[workspace.dependencies]`, `default-features = false` + `parse`, `display`; MIT OR Apache-2.0; format-preserving edits (D156) |
| Images | `image` (PNG, JPEG, GIF, WebP, BMP only), own sixel decoder | latest | decode limits, section 8 |
| 2D vector stroking (wanderer, FR-WAN-6) | `tiny-skia` | =0.11.4 | direct workspace dependency, `default-features = false` + `std`, `simd`; BSD-3-Clause; already in the lock file via `sctk-adwaita` on Linux (D190) |
| Lottie parsing and evaluation (M9 WP1d result marks, M10 corner actors; FR-LOT-1) | `velato` (no default features) with `kurbo`, `peniko` (no default features), `color`, `linebender_resource_handle`, `serde_repr`; transitive `polycool` (and `euclid`, in `Cargo.lock` only); `serde_json` as a normal dependency (D265) | =0.12.0, =0.13.1, =0.6.1, =0.3.3, 0.1.1, 0.1.21; 0.4.0, 0.22.14 (exact pins in `Cargo.lock`) | Apache-2.0 OR MIT; drawing stays on the M9 GPU stroke layer, no vello; `cargo fetch` approved by the owner (2026-11-20), exact versions pinned in `Cargo.lock`, `cargo deny` clean; STACK.md and NOTICE rows (D216, D228, D229) |
| Errors, logs | `thiserror`, `anyhow` (binary only), `tracing` | latest | logs to `~/Library/Logs/Inkterm/`, never terminal content at info level |
| Tests | `insta` (snapshots), `proptest`, `cargo-fuzz`, `criterion` | latest | |

Adding a dependency beyond this table requires a line in `docs/STACK.md` with licence and
reason. Licences MUST be MIT, Apache-2.0, BSD, ISC, Zlib, MPL-2.0 or OFL (fonts); `cargo deny`
enforces it.

### 5.2 Workspace layout

```
inkterm/
  Cargo.toml                 # workspace
  justfile
  crates/
    inkterm-term/            # terminal core: wrapper trait, pre-parser, images, shell marks
    inkterm-input/           # key and mouse encoders (pure, no windowing types)
    inkterm-render/          # atlas, glyph pass, post-process, golden-image harness
    inkterm-config/          # schema, defaults, validation, reload
    inkterm-audio/           # sound bank, mixer front-end
    inkterm-app/             # binary: windows, tabs, splits, menus, IME, hotkey, session
  assets/                    # fonts, sounds, shell-integration, icon, ASSETS.md
  shaders/                   # *.wgsl
  tests/                     # ref streams, golden images, esctest known-good list
  fuzz/
  docs/                      # STACK.md, DEVIATIONS.md, TESTING.md, reference/ (git-ignored)
```

`inkterm-term`, `inkterm-input` and `inkterm-config` MUST NOT depend on winit, wgpu or AppKit,
so they are testable headless. Settings window (4.13): the window code lives in `inkterm-app`
(AppKit glue, `unsafe` only per SEC-13); the edit and write logic lives in `inkterm-config` (no
AppKit, `forbid(unsafe_code)` kept).

### 5.3 Terminal core wrapper

**What is used from the core.** `alacritty_terminal`'s `EventLoop` is **not** used (it owns
the read loop and leaves no place for the pre-parser). We use its `tty` module to create the
PTY and child (`tty::Pty`), its `Term` as the grid/state, and the ANSI processor from the
crate's own re-export `alacritty_terminal::vte` (never a separately versioned `vte`
dependency), driven by **our own read loop**: read PTY -> pre-parser (5.4) ->
`Processor::advance` into a handler -> `Term`. Our loop therefore also owns what the upstream
loop did: PTY write queue and back-pressure, resize, child-exit detection and wakeup
coalescing. Exact type and method names are unverified - builder must check against the
pinned version.

**Synchronized output (mode 2026) - the processor never buffers.** The upstream processor
buffers the byte stream internally between BSU and ESU (unverified - M0 audit). That would
make pre-parser side events (images, OSC 133, OSC 7) run ahead of the grid and see a stale
cursor. Therefore:

- The pre-parser **consumes** the synchronized-update controls itself: `CSI ? 2026 h` / `l`
  (when 2026 shares a sequence with other modes, it is removed and the rest is forwarded) and
  the legacy `DCS = 1 s` / `DCS = 2 s`. The processor never sees them, so it parses every byte
  immediately and side events are applied in exact stream order with the true cursor.
- We keep the 2026 state ourselves and answer `DECRQM` for it.
- Only **snapshot publishing to the renderer** is held: between BSU and ESU the grid keeps
  updating but no wakeup/snapshot is delivered. The hold ends at ESU, after a **150 ms**
  timeout, on resize, or when the pane is closed; nested BSU restarts nothing, a second ESU
  is ignored. User scrolling during a hold shows the last published snapshot.
- If the pinned version offers a supported way to disable its internal buffering (for example
  a custom timeout type), using it is acceptable as long as the three properties above hold;
  record the choice in `docs/STACK.md`.

**Line identity (the core exposes neither ids nor generations).** The handler passed to the
processor is a thin delegating wrapper around `Term` that observes operations before
forwarding them:

- `evicted`: count of rows dropped from the old end of history. A row enters history when a
  line feed, wrap or scroll-up moves the top row of the main screen out while the scroll
  region starts at row 0 and the alternate screen is not active; the wrapper counts these
  (`pushed`), and `evicted += pushed - growth of history size`.
- **Absolute line id** of a physical row = `evicted + index of the row counted from the oldest
  history row`. It is stable while the row exists and never reused. The alternate screen has
  its own id space (row index).
- **Generation counter** per row: bumped for every row the core reports as damaged after a
  parse batch (with the damaged column span when the core provides it - unverified), and for
  every row touched by an erase, insert/delete-line or scroll inside a region. Counters live
  in a ring aligned with the row ids.
- **Reflow** (column count change) renumbers rows. Ink seeds may change (allowed by 3.5), but
  anchors must survive: before the resize every anchor (image placement, prompt mark,
  selection) is converted to (logical line ordinal, cell offset within the logical line),
  where a logical line is a run of soft-wrapped rows; after the resize it is converted back.
  An image that no longer fits the new width is dropped.
- **Row-only resize** (line count change, same columns) does not reflow but moves rows across
  the history boundary: shrinking pushes top rows of the screen into history (and may evict
  the oldest), growing pulls rows back out of history. The wrapper computes the moved row
  count from the history size and cursor position before and after the resize, adjusts
  `evicted` exactly as for scrolling, and keeps every id attached to its row (ids never change
  in a row-only resize).
- Clear history (`CSI 3 J`), RIS and scrollback-size changes drop the anchors in the removed
  range.
- A property test validates the tracking: random streams with unique line tags, random
  resizes of all three kinds (rows only - shrink and grow, columns only, both), with full and
  non-full history; the ids recovered from the tags must match the tracked ids (suite T-SEED / T-PRE).

**Public surface.** `inkterm-term` exposes one trait-shaped API (`Terminal`) and plain data
types; nothing from `alacritty_terminal` leaks out of the crate. Minimum surface: create(size, scrollback, pty
options); write input bytes; resize; a **snapshot** call returning renderable cells for the
viewport (char, fg, bg, flags, hyperlink id, absolute line id), cursor (position, shape,
visibility), modes relevant to input (mouse mode and encoding, bracketed paste, app cursor,
kitty keyboard flags, alt screen), damage (changed line ranges), selection range, search
matches, image placements, prompt marks; scroll viewport; selection operations; search
operations; event stream (title, bell, clipboard store/load request, cwd, child exit, wakeup,
PTY write-back for reports). The snapshot also carries `full_clears: Vec<ClearSnapshot>` for the
clear-screen letter fall (FR-FX-2, D146): filled by `snapshot_into` from the per-pane pending
list on publish, not a `TermEvent`.

### 5.4 Pre-parser (protocol layer above the VT core)

Bytes read from the PTY pass through a small streaming state machine **before** the VT parser:

- It recognises complete OSC, DCS and APC strings **and tokenises CSI sequences** (parameters,
  private markers, intermediates, final byte), correctly handling ST, BEL termination, CAN/SUB
  aborts and sequences split across reads.
- **Explicit consume list.** A sequence is consumed only if it is on this list; everything
  else is forwarded byte-identical. Each entry is either "ours" unconditionally or "ours only
  if the M0 audit shows the core lacks it" (marked *audit*):

  | Sequence | Handling |
  |---|---|
  | `CSI ? 2026 h/l`, `DCS = 1 s`, `DCS = 2 s` | ours (5.3, synchronized output) |
  | `CSI ? 2026 $ p` (DECRQM) | ours |
  | APC `G` (kitty graphics), sixel DCS, OSC 1337 | ours |
  | OSC 133 | *audit* |
  | OSC 7 | *audit* |
  | `CSI > q` (XTVERSION) | *audit*; reply `DCS > | Inkterm <version> ST` |
  | `CSI ? 1016 h/l` and its DECRQM (SGR-pixel mouse) | *audit*; state kept in our mode store |
  | `CSI 14 t`, `CSI 16 t`, `CSI 18 t` (size reports) | *audit* per report |
  | `DCS $ q ... ST` (DECRQSS) | *audit*; ours answers only `m` (SGR), ` q` (DECSCUSR), `r` (DECSTBM) from current state, anything else gets the "invalid request" reply; the request text is never echoed (SEC-1) |
  | `DCS + q ... ST` (XTGETTCAP) | *audit*; fixed table |
  | Kitty keyboard `CSI > u`, `CSI < u`, `CSI = u`, `CSI ? u` | *audit*; forwarded if the core tracks the flag stack |
  | `CSI ... * y` (DECRQCRA) | consumed and answered **only** under `cfg(feature = "esctest-harness")`; otherwise forwarded (and ignored by the core) |

  Replies generated by consumed sequences go through the same ordered PTY write queue as the
  core's own replies.
- **UTF-8 awareness:** the stream is UTF-8, so the bytes `0x80..0x9F` are continuation bytes
  of multi-byte characters and MUST NOT be interpreted as 8-bit C1 controls (`0x9B` CSI,
  `0x9D` OSC, `0x90` DCS, `0x9F` APC, `0x9C` ST). Only the 7-bit forms (`ESC [`, `ESC ]`,
  `ESC P`, `ESC _`, `ESC \`) introduce and terminate sequences. The pre-parser tracks UTF-8
  state across read boundaries; a test feeds text whose encodings contain those bytes (for
  example `U+00DB`, `U+015D`, CJK) inside and outside sequences.
- **DCS discrimination:** a DCS is sixel only when its final byte is `q` with **no
  intermediate bytes** (`ESC P <params> q`). `ESC P $ q` (DECRQSS) and `ESC P + q` (XTGETTCAP)
  and every other DCS are not sixel and are forwarded to the core (or answered per FR-VT-5).
- Consumed sequences become typed events applied to side stores **at the exact stream
  position**: the parser is advanced up to the sequence first, then the event is applied with
  the then-current cursor position.
- Image placement reserves cells by moving the core's cursor exactly as the protocol specifies
  (feeding the equivalent cursor movement / line feeds to the core), and registers the
  placement in an `ImageStore` keyed by absolute line id + column (5.3). The store drops
  placements whose lines leave scrollback or whose cells are overwritten or erased (rules in
  FR-IMG-4). No per-row damaged-span store is kept: the handler wrapper reports the cell spans
  or whole rows each operation erases, overwrites or moves to the image state at the moment of
  the operation (D92); when the span is unknown the placement is dropped (never draw a stale
  image).
- **DA1** is answered by the handler wrapper (`identify_terminal`), not by a consume entry
  (FR-VT-5, D91).
- **Asynchronous decode (D93).** Pixels decode on the 2-thread pool (5.5) while the cell span
  and cursor movement are fixed at the command's stream position from the image header (image
  header, kitty `s`/`v`, sixel size after its own decode). The queue MUST hold at most 64
  commands and keep its decoded bytes within `images.memory_limit_mb`; a command over either
  bound is dropped (kitty answers `EBUSY`). Commands apply in stream order (a put after a
  transmit, a delete after a display see each other); the PTY thread polls every 4 ms while
  decodes are in flight and writes the kitty reply when the decode ends.
- Hard limits (section 8) are enforced here; an over-limit sequence is discarded in O(1) memory.

**M0 capability audit (written to `docs/STACK.md`).** For the pinned `alacritty_terminal`, by
reading its source and by test: does it handle OSC 7, OSC 133, XTVERSION, mode 1016 and its
DECRQM, `CSI 14/16/18 t`, DECRQSS, XTGETTCAP, the kitty keyboard flag stack, DECRQCRA; does
its processor buffer synchronized updates and can that be disabled; does `Term` keep SGR
blink; what damage information it exposes (rows, column spans); how row-only resize moves rows
to and from history. Anything handled natively is removed from the consume list, not
duplicated.

### 5.5 Threading model

| Thread | Work |
|---|---|
| Main | AppKit / winit event loop, menus, IME, input encoding, layout, rendering submission |
| PTY I/O, one per pane (our own loop, 5.3) | read PTY -> pre-parser -> ANSI processor -> VT core under a fair mutex; write queue to PTY; synchronized-output snapshot hold and its 150 ms timeout; posts a coalesced wakeup to the main thread |
| Image decode pool (2 threads) | decode with limits and a 2 s timeout; results posted back |
| Audio | owned by rodio; main thread only enqueues; the audio worker owns the key pressed table (FR-SND-7) and the mixer tracks `Voice.class` (Down, Up, Land, Bell; FR-SND-9) |
| Config watcher | file events -> parsed config -> main thread |

Rules: the renderer holds a pane's lock only to copy a snapshot (target under 0.3 ms for a
200x60 grid); no blocking I/O or decoding on the main thread; a PTY flood must not starve
input: the PTY thread yields the lock at least every 64 KiB parsed or 2 ms. Clear-screen letter
fall (FR-FX-2): the hook runs on the PTY thread under the engine lock; physics, instance build
and the `Land` sound run on the main thread at frame time.

### 5.6 Render pipeline

Per frame, per window:

1. **Collect:** for each visible pane take a snapshot if damaged; rebuild that pane's instance
   buffers only for damaged lines.
2. **Pass A - content (offscreen, linear, premultiplied):** target A holds two layers:
   (A1) washes: cell backgrounds, selection, search highlights; images are drawn in their own
   window-sized `Rgba8UnormSrgb` layers (`z < 0` below the washes and ink, `z >= 0` over the
   ink; FR-IMG-4, D88), present only while a drawn pane holds placements for them, with
   unreferenced textures in an LRU capped at 256 MiB; (A2) ink: glyph
   instances from the atlas with per-instance seed, colour, style, plus procedural box/block
   glyphs, underlines, cursor. Ink perturbation (3.5) is applied in the glyph shader; bleed is a
   small separable blur baked per glyph-style into the atlas at rasterisation time (preferred,
   cheaper) or a shader-side blur - builder picks after measuring.
3. **Pass B - post-process (to the swapchain):** paper albedo + texture, composite washes and
   ink, lamp, vignette, flicker, the wanderer between the lit paper and the ink (FR-WAN-6, D189:
   `paper = paper * (1 - w.a) + w.rgb` after `paper = albedo * lit` and before the ink load,
   `w` from `@binding(6) wanderer_tex`, a 1x1 transparent stand-in while no appearance runs,
   read only inside the `Post.wan` box of pane `wan_pane`; unlit; **M9:** binding 6 becomes
   `figure_tex`, the per-window figure atlas of the GPU stroke layer, and `Post.wan`/`wan_pane`
   become `Post.fig: array<FigBox, 8>` + `fig_count`, applied in index order, wanderer then
   result marks (FR-MARK-5, D201, D230; Lottie marks without glow); its coverage, glow (wanderer
   only) and combine passes run in the same
   encoder before pass B), per-cell lit dark ink or emissive ink read from the ink-state map
   (3.5; a small per-pane texture updated on the CPU, so a lamp move never forces pass A to
   re-render), desk outside sheets, the falling glyphs of the clear-screen letter fall
   (FR-FX-4, D148: after the content composite, before the chrome, scissored to each pane's
   sheet, no dither on them), chrome
   overlays (tab bar, quick bar, search, banners, scrollbar), dither.
4. **Present** with vsync; ProMotion displays run at their native rate when frames are needed.

Frame scheduling: redraw only on damage, cursor blink, lamp motion, animations or flicker.
With flicker on, pass A is **not** re-rendered when only the lamp changed: pass B reuses
target A. Atlas: one grayscale-alpha texture array for text, one RGBA for colour emoji; LRU
eviction; keyed by (font id, glyph id, size, subpixel bucket (4 in x), style); atlas overflow
re-creates a larger page up to 4 pages of 2048x2048, then evicts.

HiDPI: all layout in points; rasterisation at the backing scale; moving a window between
displays with different scales rebuilds the atlas without a visible glitch longer than 1 frame.

### 5.7 Data flow

```
key/mouse/IME -> inkterm-input encoder -> PTY write queue -> child process
child output  -> PTY read -> pre-parser -> VT core (grid) + side stores (images, marks, cwd)
                                   -> wakeup -> main: snapshot -> pass A -> pass B -> present
reports (DA, DSR, kitty query, graphics replies) -> PTY write queue
```

### 5.8 App bundle

`just bundle` produces `target/release/Inkterm.app` with `Info.plist` (bundle id, version,
`NSHighResolutionCapable`, minimum system version, `LSApplicationCategoryType` developer
tools), an original app icon (`.icns` generated from an SVG drawn by the builder), and the
shell-integration scripts copied to `Contents/Resources/shell-integration/` (FR-SH-4); fonts
and sounds are compiled into the binary, so the bundle ships no font or WAV files (D95).
Universal binary (arm64 + x86_64) via `lipo`.
Ad-hoc code signature only (`codesign -s -`), needed for Apple Silicon to run it.

---

## 6. Default keybindings (macOS)

| Action | Shortcut |
|---|---|
| New window / new tab | Cmd+N / Cmd+T |
| Close pane (then tab, then window) | Cmd+W |
| Close window | Cmd+Shift+W |
| Split right / split down | Cmd+D / Cmd+Shift+D |
| Focus pane by direction | Cmd+Opt+Arrow |
| Next / previous pane | Cmd+] / Cmd+[ |
| Resize pane | Cmd+Ctrl+Arrow |
| Zoom pane toggle | Cmd+Shift+Enter |
| Equalise panes | Cmd+Ctrl+= |
| Next / previous tab | Cmd+Shift+] / Cmd+Shift+[ (also Ctrl+Tab / Ctrl+Shift+Tab) |
| Rename tab (inline editor; Enter commits, Escape cancels, empty restores the automatic title) | no shortcut: Window menu "Rename Tab…" or double-click the tab label |
| Go to tab 1..8 / last tab | Cmd+1..8 / Cmd+9 |
| Copy / paste | Cmd+C / Cmd+V |
| Paste escaped (as one line) | Cmd+Opt+V |
| Select all | Cmd+A |
| Find / next / previous | Cmd+F / Cmd+G / Cmd+Shift+G |
| Clear buffer (screen + scrollback) | Cmd+K |
| Clear scrollback (keep the screen; see D72) | Cmd+Option+K |
| Export text / print | Cmd+S / Cmd+P |
| Context menu | Right-click or Ctrl-click |
| Carry the lamp / put it back | Option+click on the lit area (Shift+Option+click while a mouse mode is active, 3.3.1 b) / any key except the listed exceptions (3.3.1 e), Esc |
| Scroll line / page / top / bottom | Cmd+Shift+Up, Cmd+Shift+Down / Shift+PageUp, Shift+PageDown (plain PageUp / PageDown always go to the program; assumed for M4, Q18 (i), D76) / Cmd+Home / Cmd+End |
| Jump to previous / next prompt (OSC 133 marks, FR-SH-2; without marks: scroll one line) | Cmd+Up / Cmd+Down |
| Select last command output | Cmd+Shift+A |
| Zoom in / out / reset | Cmd+= / Cmd+- / Cmd+0 |
| Fullscreen | Cmd+Ctrl+F |
| Settings window (`open_settings`, FR-SET-6) | Cmd+, |
| Open the config file in the default editor (`open_config_file`, FR-SET-6) | none (bindable) |
| Toggle lamp | Cmd+L |
| Toggle theme lamp/daylight | Cmd+Shift+L |
| Toggle plain mode | Cmd+Shift+P |
| Toggle quick bar | Cmd+Shift+B |
| Narrow light / widen light (bottom model, half angle -/+ 2 degrees within 20..90, 3.3.2; see D70, D71) | Cmd+Option+[ / Cmd+Option+] |
| Tilt light left / right (bottom model, tilt -/+ 2 degrees, 3.3.2; see D70) | Cmd+Option+, / Cmd+Option+. |
| Toggle hotkey window (global; only when `hotkey_window.enabled = true`) | Ctrl+grave (backtick key) |
| Inkterm help (see D72) | Cmd+Shift+/ (Cmd+?) |
| Quit | Cmd+Q |

Cmd+L and others shadow nothing the shell needs (Cmd is never sent to the PTY in legacy mode).
With the kitty protocol active, shortcuts bound in Inkterm are still consumed by Inkterm.

Temporary development shortcuts used while building are not part of this spec; they are documented in `docs/TESTING.md` until M4.

---

## 7. Configuration schema

File: `$XDG_CONFIG_HOME/inkterm/inkterm.toml`, default `~/.config/inkterm/inkterm.toml`.
All keys optional; unknown keys produce a warning banner, not an error.

```toml
[general]
default_profile = "default"
confirm_close_running = true
on_exit = "auto"                 # close | hold | auto

[window]
columns = 100                    # 2..1000
rows = 30                        # 1..500
padding = 14                     # pt, 0..100, sheet inner padding; bottom raised to the fixture minimum if smaller (3.3.3)
desk_margin = 0                  # pt, 0..40, desk frame around the sheets; 0 = paper edge to edge (3.2), earlier look 8
tab_bar = "auto"                 # auto | always | never
quick_bar = false
restore = true
new_tab_cwd = "inherit"          # inherit | home

[appearance]
theme = "lamp"                   # lamp | daylight
follow_system = false
plain = false
# vignette = 0.55                # theme default: lamp 0.55, daylight 0.15

[lamp]
# enabled = true                 # theme default when absent: lamp theme on, daylight off
model = "bottom"                 # bottom | fan; 1.1 update, owner decision (3.3, 3.3.2)
coverage = 0.50
brightness = 1.00
warmth = 0.55
ambient = 0.16
drop = 3.5                       # fan model only
half_angle = 56                  # fan model; 1.1 update, owner decision (1.0: 76)
edge = 18                        # fan model; 1.1 update (1.0: 12)
core_radius = 4.0
band_height = 2.0                # fan model; 1.1 update (1.0: 0.9)
spill = 0.06
below_ratio = 0.12
tail = 0.35
flicker = 0.015
follow_ms = 60                   # tau of the follow spring; 1.1 update (1.0: 120)
unfocused_dim = 0.85
reading_mode = true
carry = true                     # pick the lamp up with the mouse (3.3 Carry)
carry_modifier = "option"        # option | none ("none" disables the gesture)

[lamp.bottom]                    # bottom model (3.3.2): physical cone, D71
half_angle = 56                  # 20..90 degrees, half opening of the cone; owner choice 2026-11-17 (3.3.2, D71)
edge = 8                         # 2..30 degrees, angular penumbra half-width (3.3.2, D71)
gates = "mock"                   # mock | midway | strict; owner decision Q17: mock-exact dark corners (3.3.2, 3.11); the CLI-only alias `--lamp-gates off` (= mock) is not a config value
# floor = 0.0                    # optional advanced override 0..1 (0 = no floor); when absent the floor is derived from gates (off for mock, computed for midway / strict, 0.6002 for strict)
colour = "#F9E3DD"               # bottom model's lamp colour, used instead of warmth (fan keeps warmth); 1.1 update, mock match
tilt = 0                         # -30..30 degrees, beam axis tilt, positive = right (3.3.2, see D70)

[paper]
# color = "#EADBD0"               # theme default when absent: lamp #EADBD0, daylight #EFE6D6
texture = 1.0                    # 0..2

[ink]
style = "fresh"                  # fresh | seasoned | worn | clean; 1.1 update, mock match (1.0: seasoned)
darkness = 1.2                   # 0.6..1.2; 1.1 update, part of the mock-exact legibility decision Q17 (spec 1.0: 1.0)
glow_in_shadow = true            # fan model only; the bottom model always uses dark ink (3.5)
glow_hysteresis = 1.10
strike_animation = true

[colors]
mode = "ink"                     # ink | exact
# foreground, background, cursor, selection, and palette = ["#..", x16] may be set

[font]
family = "Courier Prime"
size = 15.0                      # 4..96
line_height = 1.25               # 0.8..3
letter_spacing = 0.0             # pt, -2..10
ligatures = false
weight = "medium"                # 3.7: regular | medium | semibold | bold; 1.1 update, mock match (medium synthesised on Courier Prime; bold 700)
embolden = 0.0                   # 3.7: 0..1 device px synthetic emboldening
bold_is_bright = false

[cursor]
skin = "guide"                   # guide (serifed I-beam, no dots since the 1.1 update) | classic
blink = true                     # 3.8; DECSCUSR / mode 12 from the application override it
blink_interval_ms = 600          # 100..5000; half period, visible this long then hidden this long (3.8, see D57)
blink_timeout_s = 0              # 0..86400; 3.8; stop blinking after N s without input, 0 = never

[scrollback]
lines = 10000

[scroll]
multiplier = 3                   # 1..100
alt_screen_arrows = true

[input]
option_as_meta = "left"          # none | left | right | both

[selection]
copy_on_select = true            # owner decision Q12 (1.0: false)
word_separators = " \t\"'`()[]{}<>|,;:"

[paste]
confirm_multiline = true
confirm_control_chars = true

[clipboard]
osc52_write = true
osc52_read = false
osc52_max_bytes = 786432         # 0..786432, decoded bytes; the most that fits in the SEC-6 1 MiB base64 payload; larger values act as 786432 (see D60)

[links]
schemes = ["http", "https", "mailto", "file"]
detect_urls = true

[bell]
audio = true
visual = true
strength = "medium"              # soft | medium | strong

[sound]
enabled = false
pack = "mechanical"              # mechanical | typewriter (FR-SND-5); global, not in profiles; default mechanical (D178)
volume = 0.5
mute_on_secure_input = true

[effects]                        # letter fall, wanderer and result mark (FR-FX-*, FR-WAN-*, FR-MARK-7); global only, not in profiles (D153)
enabled = true                   # off: clears are instant; also off while macOS Reduce Motion is on
gravity = 2400.0                 # pt/s^2, 200..10000
restitution = 0.42               # 0..0.95, bounce energy kept on the floor (speed factor)
jitter = 0.20                    # 0..0.5, +- fraction applied to restitution per bounce
friction = 0.86                  # 0..1, horizontal speed kept per 1/60 s while resting on the floor
stagger = 0.24                   # s, 0..1, spread of start delays, bottom rows first; clamped to duration - fade at trigger time
duration = 2.6                   # s, 0.5..5, whole effect; every glyph is gone at this time
fade = 0.6                       # s, 0..duration, linear fade at the end; larger values clamped to duration
max_glyphs = 4000                # 100..20000, live falling glyphs per window (FR-FX-8)
sound = true                     # landing ticks; only while sound.enabled = true (FR-FX-6)
# enabled and sound apply at once; the physics keys apply to the next trigger (FR-FX-7).
result_mark = true               # a small mark at the top-right of a pane when a command
                                 # finishes (OSC 133 shell integration); off in plain mode
                                 # (FR-MARK-7, D205; live, global; the owner's Lottie clips)
# The visitors of the dark corner have their own section, [visitors] (docs/specs/visitors.md, D388).
# Settings window: enabled (Appearance) and sound (Sound) have rows; the physics keys are file only.

[shell_integration]
notify_after_s = 30              # 0..86400
prompt_marks = true

[images]
enabled = true
kitty_file_transfer = false
max_pixels = 67108864            # per image (64 MP), 1..268435456
max_dimension = 16384            # 1..65535
memory_limit_mb = 320            # per pane, LRU eviction, 0..4096
sixel_color_registers = 256      # 2..1024 (FR-IMG-3, D85)
# `enabled` switches kitty, iTerm2 and sixel together (no per-protocol keys). The limits and
# `kitty_file_transfer` are not settable on the command line; config file or Settings window
# only (turning `kitty_file_transfer` on in the window asks for confirmation, FR-SET-7).

[hotkey_window]
enabled = false                  # off by default: the default key collides with other apps' shortcuts
key = "ctrl+grave"
height = 0.45                    # 0.1..1
hide_on_blur = true
profile = "default"

[keybindings]
# "cmd+shift+d" = "split_down"   # action names are listed by `inkterm --list-actions`

[profiles.default]
# command = ["/bin/zsh", "-l"]
# cwd = "~"
# env = { KEY = "value" }
# any of [appearance] [lamp] [lamp.bottom] [paper] [ink] [colors] [font] [cursor] [scrollback] may be nested here
```

Validation: every numeric key is clamped to its documented range with a warning; an invalid
type or enum value rejects the whole reload (FR-CFG-1).

Not configurable: the soft lamp of the fan model (3.3) is always on and has no key (see D55), and the bottom
model's vignette factor 0.77 (3.3.2) has no key.

---

## 8. Security requirements

Terminal output is untrusted input. Each item is a MUST with a test.

- **SEC-1 No reporting of attacker-controlled strings.** Title report (CSI 21 t), icon label
  report, DECRQSS reflection of invalid input, and font/keyboard-layout queries are not
  answered. Answerback (ENQ) is empty. XTGETTCAP answers only from a fixed table.
- **SEC-2 OSC 52.** Write allowed up to `osc52_max_bytes` and only to the system clipboard
  (`c`/`p`/`s` all map to it); **read is off by default** and, when enabled, each read shows a
  confirmation naming the pane. Invalid base64 is ignored.
- **SEC-3 Paste protection.** The end-of-paste marker `ESC[201~` and all other C0/C1 control
  characters except TAB, LF, CR are stripped from pasted text when bracketed paste is active.
  A confirmation sheet showing the text (control characters made visible) appears when
  (a) the paste has more than one line and bracketed paste is not active, or (b) it contains
  control characters. Applies to Cmd+V, drag-and-drop, services and middle-click.
- **SEC-4 Links.** Only schemes in `links.schemes` are clickable. Opening needs Cmd-click and
  shows the full target beforehand; `file://` only for the local host and is revealed in
  Finder rather than executed; no link is ever opened without a click.
- **SEC-5 Images.** Limits of `[images]` enforced before allocation (header inspection, then
  decoder limits); decode off the main thread with a 2 s timeout through a bounded queue
  (64 commands, decoded bytes within `images.memory_limit_mb`, 5.4, D93); decoders restricted
  to the listed formats; sixel bounded by the same pixel limits. Kitty `t=s` is always
  refused (`ENOTSUP`, FR-IMG-1); kitty `t=f/t` disabled by default;
  when enabled: regular files only, no symlinks outside `$TMPDIR` for `t=t`, never device
  files, size limit applied, and deletion of `t=t` files only inside `$TMPDIR`. Turning
  `images.kitty_file_transfer` on in the Settings window shows a confirmation sheet first
  (Cancel the default; FR-SET-7, D162).
- **SEC-6 Sequence limits.** OSC payload max 1 MiB (images: streamed to the decoder with the
  image limits), DCS/APC max per the image limits (a kitty APC is buffered up to the base64
  length of the payload limit plus 4 KiB; iTerm2 and sixel data stream to the decoders without
  further buffering, D93), title max 4096 bytes, hyperlink URI max
  2083 bytes and id max 250 bytes, parameters capped per the VT core. Over-limit input is
  dropped without unbounded buffering. No input can cause a panic: PTY threads run under
  `catch_unwind` and a parser fault closes only that pane with a visible message.
- **SEC-7 No network.** The app opens no network sockets (no `AF_INET` / `AF_INET6`, no DNS).
  The only socket is the local IPC Unix socket of FR-CFG-6, restricted to the same uid. No
  telemetry, remote fonts or crash upload. Two things reach the network outside the app's own code: Sparkle, which
  looks for updates, and the system's `ssh`, which runs in a pane when the person connects to a host
  (`docs/specs/hosts.md`, D416). Inkterm never checks by itself whether a host is up (D424). A test runs the app under a sandbox
  profile that denies network access and asserts normal operation. No web content either: no
  WebKit (`WKWebView`, `WebView`) and no URL loading; `just net-guard` (D138) also greps
  `WKWebView|NSURLRequest|NSURLSession` and lists `objc2-web-kit` in `net_crates`, and the dist
  check asserts that `otool -L` of the binary lists no `WebKit.framework` (FR-SET-7, D162).
- **SEC-8 Notifications and titles** are plain text, length-capped, control characters removed.
- **SEC-9 Secure Keyboard Entry** as FR-IN-7.
- **SEC-10 Files.** Session and log files are created with mode 0600 in user-only directories.
  Logs never contain terminal content, pasted text or clipboard data unless
  `INKTERM_LOG=trace` is set explicitly. The Settings window writes only the config file
  (mode 0600, atomic rename, FR-SET-3) and its temporary file, and logs writes by outcome and key
  name only, never the value (FR-SET-7). A saved password of a host or gateway is in the login Keychain and
  nowhere else, read and written only by `inkterm-askpass` (`docs/specs/hosts.md`, FR-HOST-8).
- **SEC-11 Environment hygiene.** The child gets no Inkterm-internal file descriptors (all
  CLOEXEC) and no build-machine paths.
- **SEC-12 Supply chain.** `cargo deny check licenses bans sources` (offline) runs in
  `just check`; advisory checks (`cargo audit`, `cargo deny check advisories`) need the network
  and run in the separate `just audit`, at least at the end of every milestone;
  `Cargo.lock` is committed; no build script downloads anything.
- **SEC-13 `unsafe`** only in `inkterm-app` AppKit glue and where a dependency requires it,
  each block with a `// SAFETY:` comment; `#![forbid(unsafe_code)]` in `inkterm-input`,
  `inkterm-config`, `inkterm-audio`.

---

## 9. Performance budgets

Reference machine: Apple Silicon M1, built-in Retina display, release build, default config,
one window, 200x60 grid unless stated. Measured by `just bench` and recorded in
`docs/PERF.md` per milestone.

| Metric | Budget |
|---|---|
| Key latency (p99): key event received -> frame containing the echoed character submitted for present, measured against the fixed local echo program `echo-loop`, a binary target of `inkterm-term` run as `cargo run --release -p inkterm-term --bin echo-loop` (raw mode, writes each byte back immediately; D113), never against the user's shell | <= 8 ms |
| Frame CPU time, full-screen damage (pass A + B encode) | <= 4 ms |
| Frame CPU time, lamp-only change (pass B only) | <= 1 ms |
| GPU time per frame at 2x scale | <= 4 ms |
| Throughput: `cat` of a 100 MB mixed ASCII/UTF-8 file to completion | >= 40 MB/s, UI responsive (no frame gap > 100 ms; when the 1-minute load average both before and after the throughput loop is at least half the logical cores, an over-budget gap is PROVISIONAL, not PASS, D261) |
| Idle CPU, static screen, flicker off, cursor blink off | <= 0.3% of one core, 0 frames rendered |
| Idle CPU with cursor blink on (flicker off) | <= 0.5% of one core; blink-only frames redraw the cursor only |
| Idle CPU, flicker on (30 fps) | <= 3% of one core (only drawn panes can request a frame, D263) |
| Occluded or minimised window | 0 frames rendered |
| Memory, one pane, 10 000 lines scrollback (D136, D264) | <= 150 MB phys_footprint (`footprint -p`), steady state: settled samples (within 1 MB, at >= 21 s, bound 30 s) after the fill, median of the valid runs of 5 (at least 3, else FAIL); transient peak <= 300 MB |
| Memory per additional pane (10 000 lines) | <= 40 MB (phys_footprint, same protocol, D264) |
| Cold start: process launch to first frame containing the first output of `echo-loop` (D113) used as the profile command (the user's shell and rc files are excluded) | <= 400 ms |
| Resize (live drag) | reflow + redraw within one frame for 10 000 lines; no blank frames |
| Sound latency | <= 20 ms |
| Clear fall at the cap (4000 glyphs; scripted full clear of a full 200x60 screen): frame CPU added (physics + instance build + upload + its pass B encode) | <= 1.0 ms (physics alone <= 0.4 ms per 1/60 s simulated) |
| Clear fall at the cap plus full-screen damage / with no other change (pass B only) | <= 5 ms / <= 2 ms frame CPU |
| Clear fall at the cap: GPU time at 2x, key latency p99 during the fall | the rows above hold (<= 4 ms, <= 8 ms) |
| Clear fall: average CPU over the whole effect | <= 15% of one core at 60 Hz, <= 30% at 120 Hz |
| Clear fall hook: effect off or pane disarmed / snapshot build (200x60, PTY thread) | one atomic load per ED 2, no allocation / <= 0.3 ms |
| After the last falling glyph is gone | the idle rows apply from the next frame (0 frames, no timer, fall buffers released) |
| Wanderer idle (no appearance) | 0 frames; no timer except the one scheduler one-shot; the idle rows above unchanged (FR-WAN-8, D192) |
| Wanderer during an appearance | 24 frames per second; CPU <= 12% of one core averaged over the 8.4 s and <= 1.5% averaged over any 60 s window (hard gate); rasterise + upload <= 1.0 ms per frame at 2x (D192) |
| After an appearance | 0 frames within one frame of `T = 8.4`; the figure bitmap and texture released |
| Result mark idle | 0 frames, no timer, no buffer or atlas write (FR-MARK-9, D241) |
| Result mark | at most 61 frames per mark (30 fps for both clips); GPU <= 0.15 ms per mark frame at 2x (per-process GPU counter, D262); own CPU <= 0.30 ms per frame (tight loop, 2x); whole-window CPU target <= 150 ms per OK mark, median of 5 rounds alone, gate value set from and re-measured after WP1d, raised only by a new decision (FR-MARK-9, D241); WP1e: `just bench-mark` gates it at 150 ms, measured median 141 ms |
| Wanderer on the GPU (M9 WP2) | median <= 3% of one core over the appearance and <= 0.5% over any 60 s (hard), armed after the step 0 spike; CPU per frame <= 0.15 ms and GPU <= 0.30 ms at 2x (FR-WGPU-5, D213; GPU from the per-process counter, D262) |

Clear-fall rows: method and details in `docs/specs/clear-fall.md` section 4. Binary size: the
mechanical sound pack adds at most 768 KiB of samples (D171).

The two memory rows are measured without images: image memory is excluded from them and bounded
separately by `images.memory_limit_mb` (default 320 MB per pane, LRU) and the renderer's
256 MiB texture cache for unreferenced images (D88, D96).

---

## 10. Test plan

All automated tests run headless under `just check`. `docs/TESTING.md` lists every suite, how
to run it and how to update snapshots.

| Suite | What | Covers |
|---|---|---|
| T-REF | Alacritty-style ref tests: recorded PTY byte streams replayed into `inkterm-term`, grid + cursor + modes snapshot compared. Import the upstream fixtures (licence permitting) and add our own for every bug fixed | FR-VT-* |
| T-ESC | `esctest2` against a headless harness, see "T-ESC harness" below | FR-VT-* |
| T-VTT | `vttest` manual checklist with expected screenshots, run at M1, M3, M6 | FR-VT-* |
| T-PRE | Pre-parser unit + property tests: any byte stream split at any offsets yields identical events and identical forwarded bytes; non-consumed input is byte-identical | 5.4, SEC-6 |
| T-FUZZ | `cargo-fuzz` targets: PTY stream into pre-parser + core with interleaved resizes; kitty graphics parser; sixel decoder; iTerm2 OSC 1337; key encoder; config parser. Corpus checked in. Gate: 30 CPU-minutes per target without crash at M6, 2 minutes per target in `just check-long` | SEC-5, SEC-6 |
| T-KEY | Table tests for the three key encoders: every key x modifier combination against expected bytes (legacy from xterm docs, kitty from the protocol spec tables); mouse encoders for all modes/encodings | FR-IN-1, FR-VT-7 |
| T-GOLD | Golden-image render tests on the wgpu headless/Metal path with shader time, flicker and animation frozen: default scene, each ink style, both themes, plain mode, colour table, box drawing alignment, wide/emoji, selection, search, split spill, reading mode, cursor shapes, images, lamp carried (pointer at the top-left quarter, text cursor at the bottom row, after a sweep); **bottom lamp** (default model): the mock scene of `design-mock-9.webp` (the 22 lines of `ls -la`, `git status -sb`, `git log --oneline -3`, `cargo build --release` output with the cursor after the last prompt, bold prompt and directories), fixture in the bottom padding under the cursor column, plus the cursor in the first and last column (fixture clamped), reading mode (fixture centred), a 2-pane split, lamp off (no fixture), plain mode, and the carried fixture at the top-left quarter and after its eased return; every fan-model scene above is kept with `lamp.model = "fan"`; M4 multi-pane and chrome scenes (`crates/inkterm-render/tests/t_multipane.rs`): `bottom_split_2pane`, `split_spill`, `split_2x2`, `tabbar_paper`, `search_pill`, `banner` (33 goldens in `tests/golden/` in total). Tolerance: per-channel delta <= 2 on 99.9% of pixels | section 3 |
| T-CONTRAST | Gates G1 and G2 of 3.11, computed per cell from the model for every ink style and both themes, static, after a cursor sweep and after a carried-lamp sweep; plus the model-vs-render paper check. For each `lamp.model`: fan with the fan gates; bottom with the bottom gates of the selected `lamp.bottom.gates` level (default `"mock"`: measured regression floor; `"midway"` 4.5:1 / 3.0:1; `"strict"` 7:1 / 4.5:1 / Worn 3.0:1; on every cell of every sheet, including first/last column and top/bottom row cursors, reading mode, a 2x2 split and a carried-fixture sweep), all three levels exercised, zero emissive cells in the bottom model, and the floor value, minima and their cells per level recorded in `docs/STACK.md` | 3.11, 3.5, 3.3.2 |
| T-LAMP | Unit tests of the lamp target state machine (headless, pure): event sequences (Option down/up with and without movement past 4 pt, inside/outside the lit area, with/without mouse mode, Shift, Ctrl, Cmd, keys, modifier-only kitty events, Esc, paste, focus loss, pane switch, Cmd+F, lamp off, plain mode, reading-mode triggers, config reload) -> expected state, target and routing (carry / rectangular selection / forwarded to the application / consumed); return is eased, never a jump; reduced-motion crossfade; slide or crossfade of cursor moves (D245): Enter after a short and after a long line slides, a soft wrap, a blank-line prompt, output then prompt and a same-row CR slide, a move on the bottom row while scrolling slides, up by 1..2 rows slides, alternate screen with the cursor down 30 rows slides, scroll back 3 lines and return with the cursor visible slides, `tput smcup` while scrolled back crossfades, output in a hidden tab then a switch places the lamp with no sweep, focus a pane with a hidden cursor and show it later: no instant jump (the reveal is classified against the row stored while hidden), split: the old pane is placed after the reflow with no slide, a reset is consumed on the first fresh snapshot even with the cursor hidden, a cursor scrolled out of view then back slides (a fresh placement only when a reset was consumed while it was out of view), a hidden ED 2 then a reveal crossfades, a carry return clears a pending reset and stays eased, up by more than 2 rows, ED 2 / RIS and alternate-screen enter or exit crossfade, bottom model `clear` with the same column starts no crossfade, a burst is judged by its end points only (a cursor-up-5 progress redraw in one burst slides), reduced motion still crossfades every move; the same cases through a real PTY and the real engine (`lamp_pty_real`) and Enter / `clear` / pane switch / output in a hidden tab then a switch in the hidden real binary (`lamp_e2e`); bottom model: x-only follow with fixed y, clamp at the first/last column, crossfade on pane focus change, 2D detach while carried (`o = m + (0, 1.5 ch)`) and 2D eased return to the bottom-edge anchor; fixture rectangle never intersects a grid cell while resting, for every font size and `window.padding` (minimum bottom padding of 3.3.3); idle with the flicker on draws only gated frames, an undrawn pane never keeps the frame gate open (`idle_flicker_draws_only_gated_frames`, `just e2e-lamp`, D263) | 3.3 Carry, 3.3.1, 3.3.2, 3.3.3 |
| T-BLINK | Unit tests of the cursor blink state machine (headless, pure, fake clock): config default on/off, DECSCUSR 0..6, mode 12 set/reset, RIS/DECSTR reset, focus loss (steady hollow), occluded/minimised/app inactive (no timer), Reduce motion (steady), key input / output / cursor move (solid, resume after ~0.5 s idle), `blink_timeout_s` expiry and restart -> expected visibility per tick and timer armed/disarmed; plus a T-GOLD frame of each phase | 3.8 |
| T-SEED | Property test: redrawing, scrolling and resizing without reflow never change the seed of an unchanged cell | 3.5 |
| T-CFG | Schema round-trip, defaults snapshot, clamping, invalid file keeps last good config, reload applies without restart; render side in `crates/inkterm-render/tests/t_render_config.rs` (paper, cursor and selection colours, spacing, ligatures, preedit drawn at its cell) | FR-CFG-* |
| T-SEC | One test per SEC item (title report unanswered, OSC 52 read denied, paste sanitising, link scheme filter, image limits, oversize sequences, file modes) | section 8 |
| T-IMG | Protocol conformance for kitty graphics (using kitty's documented examples), iTerm2 and sixel sample files; placement, scroll, erase, memory eviction | FR-IMG-* |
| T-SH | OSC 133/7 streams -> marks, jump targets, cwd; scripts tested in zsh, bash, fish via PTY harness | FR-SH-* |
| T-LAYOUT | Split tree operations, resize distribution, session save/restore round-trip; window model tests in `crates/inkterm-app/src/layout/model.rs` (hit test, close cascade, zoom keeps the PTY size, per-pane PTY size, inherited cwd, refusal past `MAX_PANES` for splits and new tabs) | FR-SPL-*, FR-WIN-2 |
| T-BENCH | `criterion` + scripted throughput/latency runs against section 9; the max frame gap row load-gated (D261); GPU time from the per-process AGX counter, SKIP `no-agx` without it, FAIL `insufficient-runs` below 3 valid runs (D262); memory rows on settled phys_footprint with a peak ceiling, RSS as info (D264) | section 9 |
| T-APP (manual matrix) | Real applications: zsh, bash, fish, vim, neovim (truecolor theme, mouse, kitty keyboard), tmux (splits, mouse, copy mode), htop, less, man, ssh to a remote host, git (log, diff, add -p), fzf, lazygit, emacs -nw, mc; emoji, CJK, combining, RTL text display, powerline prompt, `kitty +kitten icat`, `imgcat`, `img2sixel`, `chafa`; lamp carry in vim and tmux with mouse on (Option+click reaches the application, Shift+Option+click carries, nothing is forwarded while carried) | all |
| T-IME (manual matrix) | Japanese (Hiragana -> Kanji), Pinyin, Korean 2-Set, US-International dead keys, Option-as-Meta left/right (and Option+click carry with either Option key), emoji picker (Ctrl+Cmd+Space), dictation text; type Korean, click another window or app, return: one syllable, no duplicate; switch pane / tab during a composition: committed once, no leftover marked text (D78). Unit tests of the IME reducer in `crates/inkterm-app/src/win/ime.rs` (preedit never reaches the PTY, Enter commits without CR, Korean syllable kept by a key or a flush, preedit cleared on pane switch, window blur commits once, IME cursor area follows the focused pane) | FR-IN-2, FR-IN-3 |
| T-MULTIPANE | `crates/inkterm-render/tests/t_multipane.rs`: the multi-pane goldens of T-GOLD, sheets reach the window edges with desk dividers, chrome drawn after the sheets, fixture clamped to the focused pane, pane-focus crossfade, unfocused sheets dimmed on the lamp term with equal ambient (D77), T-CONTRAST `bottom_2x2_split`, four-pane frame time | 3.2, 3.3, 4.5, 5.6 |
| T-SOAK | 8-hour run: 4 panes with continuous output, periodic resize, tab open/close; no crash, RSS growth < 5% after the first hour (gate on phys_footprint: D134) | section 9 |
| T-FALL | Clear-screen letter fall: trigger rules (real PTY ED 2, `clear` as one trigger, alt screen, partial clears, ED 3, RIS, arming, storm guard, scrolled back), snapshot content, 2026 hold delivery, deterministic and analytic physics, bounds, cap, lifecycle, Reduce Motion seam, sound gating and user-caused ticks, a T-GOLD mid-fall frame, idle after the end; list in `docs/specs/clear-fall.md` section 5 | 4.12 |
| T-SET | Settings window: every key placed, format-preserving edits, value format, atomic write, symlink kept, refusal of unsafe or unparseable files, external-edit rebase, one reload per write, drag coalescing, effective-value notes, shortcut recorder, kitty transfer confirmation, validation, profile read-only, menu and actions, no WebKit, offscreen window writes, offscreen section renders; list in `docs/specs/settings-window.md` section 2 | 4.13 |
| T-SND | Sound packs (additions): typewriter unchanged, mechanical class mapping and call site, key-up pairing, repeat-only rate limit, up gain, voice priority, live pack switch, `Land` uses the pack, asset format, size and provenance, latency with the mechanical pack (T-BENCH), Settings sound-pack row; list in `docs/specs/sound-pack.md` section 5 | 4.10 |
| T-WAN | Wanderer (Father Frost): phases and poses, season months, deterministic frames (`insta`), motion port against poses recorded from the prototype (`scripts/santa-vectors.mjs`, within 1e-6; height 112..128 pt), box containment and full colour, T-GOLD frames (fall, lying, dusting, walking; below-ink check; split clip), scheduler gap and suppression (fake clock, one timer, no idle frames), unlit-area check, lifecycle, idle after the end, per-frame cost (T-BENCH), a hidden real-path e2e (`just e2e-wanderer`), Settings row; list in `docs/specs/wanderer.md` section 3 | 4.12 Wanderer |
| T-MARK | Result mark: OSC 133 cycle and `ran`, exit-status table, real PTY with zsh, bash 3.2 and (when installed) bash >= 4.4 and fish (exit 0 -> OK, 1 -> X, 130 -> none, empty Enter -> none), debounce, lifecycle, layout property test (visible bounds, drawing box, band >= 18 pt rule, 7 pt edge), clip checks (velato parse, no `x`/`ef`, bounds, per-slot buffer maxima, geometry hash), the fail-clip bake check (skipped without the uncommitted source), the contrast table, stroke-layer unit tests, T-GOLD marks, hidden real-path idle e2e (`just e2e-mark`), `mark_gpu` and `mark_cpu` benches; the wanderer GPU additions to T-WAN (equivalence, GPU goldens, ink-over, counts, `wan_gpu`, tiny-skia audit); list in `docs/specs/result-mark.md` sections 3 and 6 | 4.12 Result mark, FR-WGPU |
| T-CI | The test tooling itself: `just ci` fixture profile (pass, fail, listed and unlisted recipe skip, silent skip in the bare and the libtest-prefixed form, no tests, declared skip, timeout, crash, temp-dir leak, environment, line cap) against a golden `last.txt` and exit codes, retention, lock, interrupt, `ci-meta` findings, the git hooks in a scratch repository; acceptance runs: live state untouched, IPC tests 200 times under load, no leaks, timings, no rebuild on a second run; list in `docs/specs/ci.md` section 11 | 10 `just ci` (D250..D260) |

`just check` = `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
`cargo test --workspace`, T-ESC, `cargo deny check licenses bans sources`. It MUST pass fully
offline on a clean checkout after `just setup` (which runs `cargo fetch` and fetches the pinned
test tools). `just audit` = `cargo audit` + `cargo deny check advisories`; it needs the network,
is not part of `just check`, and is run and recorded at the end of every milestone.

**`just ci` and git hooks (D250..D260, `docs/specs/ci.md`).** `just ci` runs every automatable
gate as one command, judged by tooling so that agents read results instead of logs (owner
request 2026-11-20). Profile `full` (default): `ci-meta`, `ci-selftest`, `fmt-check`, `clippy`,
`test`, `esc`, `deny`, `single-pane-guard`, `net-guard`, `fuzz-check`, `wanderer-hook-guard`,
every `e2e-*` recipe, then T-BENCH (`bench`, `bench-wanderer`, `bench-stroke-gpu`); profile
`fast`: `fmt-check`, `clippy-fast`, `test-unit`. Every stage is one justfile recipe run under
`env -i` with stdin from `/dev/null`, `PATH=/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin` (no rustup) on the
owner's machine, a fresh temporary `HOME`, XDG directories and `TMPDIR`, offline, hidden or
offscreen windows only, in its own process group with a hard timeout; it never touches the
owner's running Inkterm, its socket directory `$TMPDIR/inkterm-<uid>`, config or session state,
and the live app's defaults domain (`dev.inkterm.Inkterm`) is never touched; test binaries may
write their own per-binary domains. All stages run, then the exit code is 0 (all PASS or
SKIP), 1 (any FAIL), 2 (driver error) or 130 (interrupted). Full logs go to
`target/ci/<run>/<stage>.log`; `target/ci/last.txt` has one PASS / FAIL / SKIP
line per stage with seconds and counts and, for failures only, the failing test or item with
`<log>:<line>` (at most stages + 19 lines); the newest 5 runs are kept. SKIP only when declared
(`CI_SKIP`), when there is no GUI session (the only probe), for `e2e-hotkey` without
`CI_VISIBLE=1`, for `fuzz-check` without its pinned nightly, or for `bench-stroke-gpu` when the
GPU timestamps are unusable (`reason=timestamps`, with the wall-clock `proxy=`), or for the
GPU-time bench without an Apple GPU counter (`reason=no-agx`, D262); a missing GPU or
audio device, a silent early-return skip, a libtest stage that runs no test or an unexpected
recipe skip is FAIL. The `bench` stage line carries the load average sampled right before and after
the throughput loop; the max frame gap row is PROVISIONAL (not PASS, not counted) only when the
lower sample is at least half the logical cores (D261); `CI_STRICT=1` makes it FAIL, and the
pre-push hook prints every stage line carrying `provisional=`. `bench-wanderer` stays an
honest FAIL until the M9 WP2 GPU port; there is no known-fail allowlist. Versioned hooks in `scripts/hooks/`
(`just install-hooks` sets `core.hooksPath`): pre-commit runs `just ci fast` (median <= 120 s
warm), pre-push runs `just ci`; bypass (`--no-verify`) is for the owner in an emergency only,
never for agents. A temp-dir leak in a stage's `TMPDIR` fails that stage; test temp paths come
from `tempfile`. `.github/workflows/ci.yml` runs the same driver with declared skips for the GPU,
window and audio stages (job timeout 90 minutes) and stays `workflow_dispatch`-only until the
repository is published.

**T-ESC harness.** `esctest2` (Python) is not vendored: `just setup` fetches it at a pinned
commit into the git-ignored `tools/esctest2/` (licence and current invocation flags unverified -
builder must check). The harness is a headless test binary in `inkterm-term`
(`esctest-harness`): it creates a PTY, runs esctest2 as the child, and drives the master side
with exactly the production path (pre-parser -> VT core -> report write-back) at a fixed 80x24.
esctest2 reads the screen through DECRQCRA (rectangle checksum), which the shipped app does not
answer (it discloses screen content); the harness answers it from the grid under a
`cfg(feature = "esctest-harness")` that is never enabled in the app build (a test asserts
this). Results are compared with two checked-in lists:

- `tests/esctest/known-good.txt`: every test listed MUST pass; a regression fails `just check`.
- `tests/esctest/known-fail.txt`: non-blocking; each entry carries a reason category
  (`unsupported-report`, `xterm-specific`, `core-limitation`, `not-in-scope`). Tests that need
  reports Inkterm deliberately does not implement (other DECRQCRA-style disclosure reports,
  title reports, DECRQSS reflection) belong here permanently. A test that starts passing is
  reported so it can be promoted.

The first known-good list is produced in M1; the M6 gate is that every `known-fail` entry has a
reviewed reason and no entry is in category `core-limitation` without a note in
`docs/DEVIATIONS.md`. If `tools/esctest2` is missing, `just check` fails with a message to run
`just setup`.

Definition of "bug-free" for sign-off: all automated suites green, every manual matrix row
passed and recorded with date in `docs/TESTING.md`, zero open defects of severity "wrong output,
data loss, crash, hang or security", and every fixed bug has a regression test.

---

## 11. Milestones

Work strictly in order. Each milestone ends with: `just check` green, the demo checklist
performed and recorded, `docs/PERF.md` updated, and an owner review before the next starts.

### M0 - Look prototype (go/no-go on the aesthetic)

- **Deliverables:** repo scaffold (workspace, `justfile`, `cargo deny` config, docs skeleton);
  crate/API verification written to `docs/STACK.md` (versions, IME support in winit, global
  hotkey permission model, and the full capability audit of the pinned `alacritty_terminal`
  listed in 5.4); a standalone example in `inkterm-render` that draws a static 100x30 screen of
  sample shell text with pass A + pass B, parameters adjustable live by keys, cursor movable
  with arrows; font candidates rendered side by side. Optionally a Ghostty custom-shader sketch
  (it exposes cursor uniforms) if that is faster for tuning.
- **Acceptance:** side-by-side image of the prototype and reference screenshots 4 and 8 shows
  matching mood (owner judges); contrast requirements of 3.11 met on the prototype output;
  frame budgets of pass B met; final defaults for section 3 tables and the font recorded.
- **Demo:** move the cursor and watch the lamp follow; switch ink styles; toggle themes, plain
  mode, flicker; resize the window.

### M1 - Terminal core on screen

- **Deliverables:** `inkterm-term` wrapper over the pinned core with the tty; window with one
  pane; glyph atlas with fallback and procedural box glyphs; legacy key encoder; resize;
  scrollback by wheel; clean (un-skinned) rendering path; T-REF harness; T-ESC harness with
  the first known-good list.
- **Acceptance:** T-REF green; vttest sections 1, 2, 8 match expected; vim, less, htop usable;
  `cat` throughput budget met; no frame rendered when idle.
- **Demo:** shell session, `vim`, `htop`, resize while `yes` runs, 100 MB `cat`.

### M2 - Skin

- **Deliverables:** full section 3: lamp with follow, reading mode, focus dim; paper; ink model
  with stable seeds; colour mapping both modes; both themes; plain mode; cursor skins;
  reduced-motion and increase-contrast handling; T-GOLD, T-CONTRAST, T-SEED. The lamp target
  is one abstract source (text cursor / reading light / carried pointer) so the carry plugs in
  at M3 without touching the follow. The 1.1 proposals (narrower fan, higher gates outside the
  fan, heavier type) are prepared as switchable variants with T-CONTRAST results for each.
- **Acceptance:** golden suite green; contrast requirements met; frame budgets met with
  flicker on; no shimmer of static text (T-SEED); box drawing in `tmux`/`mc` tiles with no gaps.
- **Demo:** typing at a prompt; `vim` with a colour scheme; `htop` (hidden cursor, the look stays
  unchanged); scrollback reading; theme and plain toggles; the owner compares `half_angle` 76 / 45
  (with the matched `drop` / `core_radius` / `band_height`), the gate variants of 3.11 and the
  font weights of 3.7, and confirms the defaults (Q8, Q10, Q11). Outcome recorded in the 1.1
  update: soft lamp, `half_angle` 56, `edge` 18, `band_height` 2.0, `follow_ms` 60 (Q10
  decided); Q8 and Q11 still open.
- **Post-demo change (1.1 update):** after the M2 demo the owner chose the bottom lamp from a
  design mock (3.3.2, 3.3.3). It is new M2 work on the finished skin, not part of the demo
  outcome above: add `lamp.model` with `bottom` as default and the decided fan kept as `fan`,
  the bottom light field and floor, the fixture in pass B, the dot-less guide cursor (3.8),
  the `font.weight` proposal default `regular` (3.7; `medium` since the mock-match update), the bottom-lamp T-GOLD scenes and the
  bottom gates of T-CONTRAST. Acceptance: those suites green for both models, and the owner
  compares the rendered bottom lamp with `design-mock-9.webp` (mood, not pixels) before M3.

### M3 - Interaction and protocols

- **Deliverables:** selection (all kinds), clipboard, paste protection, search overlay, mouse
  reporting all modes, focus events, bracketed paste, OSC 8 + URL detection, OSC 52, kitty
  keyboard + modifyOtherKeys encoders, synchronized output, colour queries, drag-and-drop;
  lamp carry (3.3 Carry) with the 3.3.1 resolutions, for the bottom model as the detached
  fixture of 3.3.2 (Q15); T-KEY, T-LAMP, T-SEC (items available so
  far).
- **Acceptance:** T-KEY green; neovim with kitty keyboard works (e.g. distinguishes Ctrl+I from
  Tab); tmux and vim mouse work; all SEC tests for implemented features green; T-LAMP green
  and the carried-lamp T-GOLD scene green.
- **Demo:** select/copy/paste scenarios, multi-line paste confirmation, search with regex,
  Cmd-click links, mouse in tmux; carry the lamp over scrollback and put it back by typing
  and by Esc; Option-drag still selects a rectangle.

### M4 - Application shell

- **Deliverables:** tabs, splits in one surface with lamp spill, native menus, custom tab bar,
  quick bar, profiles, config file with live reload and banner, font config and zoom, IME via
  NSTextInputClient work as needed, Option-as-Meta, Secure Keyboard Entry, close confirmations,
  CLI flags, single instance over the IPC socket and Apple Events (FR-CFG-6), opening folders
  and Finder services (FR-CFG-7), context menu, Export Text, Print, session restore, `.app`
  bundle with icon.
- **Acceptance:** T-CFG, T-LAYOUT green; T-IME matrix passed; relaunch restores a 2-window,
  5-tab, nested-split layout with cwds; every menu item works and shows its shortcut.
- **Demo:** build a layout, quit, relaunch; edit config while running; type Japanese and Korean.

### M5 - Extras

- **Deliverables:** shell integration (marks, jumps, select output, notifications, scripts for
  zsh/bash/fish), image protocols (kitty, iTerm2, sixel) with the image store and limits,
  hotkey drop-down window, sounds with the sound bank and `assets/ASSETS.md`.
- **Acceptance:** T-IMG, T-SH green; `kitty +kitten icat`, `imgcat`, `img2sixel` display
  correctly, scroll and erase correctly; memory cap enforced; hotkey works from another app
  without any permission prompt; sound latency budget met; sounds default off.
- **Demo:** prompt jumps and failed-command marks; images in scrollback; hotkey window over a
  fullscreen app; typing with sound on.

### M6 - Hardening

- **Deliverables:** full fuzzing gate, T-SOAK, complete T-APP matrix, vttest complete pass,
  all performance budgets verified, universal binary, `README.md` (build, install, config,
  shell integration, troubleshooting), final `docs/DEVIATIONS.md`. Decisions: fuzzing D103
  (WP1); vttest D109 (WP4); budgets D105, D113, D114 (WP5); T-SOAK D112, D114 (WP6); T-APP
  tools D102 (WP7); universal binary and `dist` profile D104, D110, D124..D126 (WP8);
  fixes D119..D123 (D121, D122: WP2; D123: WP1); vttest gaps D127..D129 (WP4); fuzz D130;
  budgets D131..D133, D136 (WP5); T-SOAK gate D134 (WP6); CI D135, MSRV D137 (WP10).
- **Pre-publication security audit (owner decision, 1.1 update):** the owner intends to publish
  the repository on GitHub, so before publication M6 delivers `docs/SECURITY-AUDIT.md`
  covering:
  1. Known terminal-emulator vulnerability classes checked against our code, each with a
     regression test: escape/OSC injection and echo-back (title report, DECRQSS, answerback,
     colour queries), OSC 52 clipboard, paste injection and bracketed-paste escape, link
     opening (schemes, `file:`, argument injection), image decoders, escape-sequence DoS and
     memory growth, IPC socket permissions.
  2. Comparison with the published security advisories and fix commits of Ghostty, WezTerm,
     Alacritty and kitty (read only; no GPL code copied; web research D108, WP3).
  3. Repository hygiene: no personal paths, e-mail addresses or names in the tree or in the
     git history (commit author metadata included), reference screenshots and other
     third-party assets not published, licences and `NOTICE` complete, `cargo deny` and
     `cargo audit` clean. History rewrite and public identity: D100, D101 (WP11); unused fonts
     D115 (WP9).
  Every finding is fixed before publication. Nothing is pushed or published anywhere without
  the owner's explicit approval.
- **M6 release readiness (owner decisions, 2026-11-17):**
  - **Licence:** dual `MIT OR Apache-2.0`; `LICENSE-MIT` and `LICENSE-APACHE` at the repository
    root, `license = "MIT OR Apache-2.0"` in the workspace manifest.
  - **Signing and distribution:** no notarization and no Developer ID; the release is an
    ad-hoc signed (`codesign -s -`) `Inkterm.app` in a DMG. `README.md` documents the
    Gatekeeper steps for an unnotarized app (System Settings > Privacy & Security > Open
    Anyway, or `xattr -d com.apple.quarantine` on the installed app; D135: the README names
    the System Settings path only).
  - **Homebrew:** a cask in the project's own tap (not `homebrew/cask`, which may refuse an
    unsigned app). Cask caveats only, no quarantine removal (D116, WP10).
  - **No auto-update and no in-app network access:** updates come through the tap or a new
    DMG; the app makes no network request of its own.
  - **Scope:** dual licence files; `cargo deny` (licences, bans, sources, advisories) and
    `cargo audit` clean; `README.md` with screenshots and install steps; `CONTRIBUTING.md`;
    `SECURITY.md` (how to report a vulnerability); `CHANGELOG.md`; semantic versioning;
    GitHub Actions CI (`cargo fmt --check`, `clippy -D warnings`, tests on macOS,
    `cargo deny`); a release workflow that builds the universal (arm64 + x86_64) binary,
    stripped, with LTO, and produces the DMG; the tap's cask; the pre-publication security
    audit above, including a git history rewrite to a public author identity; the audit
    re-checks every `cargo deny` advisory ignore (D99: RUSTSEC-2026-0192, `ttf-parser`
    unmaintained) and removes it once an upgrade allows. Decisions: `SECURITY.md` contact D106
    and version D107 (WP9); CI and release workflow D102, D104, D111, D117 (WP10); D99
    re-check D118 (WP12); placeholders for the public identity D101 (WP9, WP10, WP11).
  Nothing of this is published or pushed without the owner's explicit approval.
- **Acceptance:** the "bug-free" definition of section 10 is met; all budgets of section 9 met
  and recorded; `just bundle` on a clean checkout produces a working `Inkterm.app`; the
  security audit has no open findings.
- **Demo:** owner uses Inkterm as the only terminal for one working day; defects found are
  fixed with regression tests before sign-off.

### M7 - Next milestone (proposed, after the M6 sign-off; awaiting owner approval)

- **WP1 Clear-screen letter fall** (4.12, `[effects]`, D142..D153,
  `docs/specs/clear-fall.md`). Acceptance: T-FALL green, the clear-fall rows of section 9 met.
- **WP2 Settings window** (4.13, FR-CFG-3, `open_config_file`, `toml_edit`, D154..D163,
  `docs/specs/settings-window.md`). Acceptance: T-SET green; the section renders compared with
  the approved artboard before the owner sees them.
- **WP3 Mechanical keyboard sound pack** (FR-SND-5..10, `sound.pack`, D164..D171,
  `docs/specs/sound-pack.md`). **Blocked** until the owner approves the exact sample source URLs
  and downloads them (nothing is downloaded before that); the code paths that need no samples
  (rate-limit fix, voice classes, key-up pairing) may start earlier. Acceptance: T-SND additions
  green, the owner's listening test passed (otherwise the pack does not ship and the default
  stays `typewriter`, D171). Files also include the stale comment at `crates/inkterm-audio/src/mixer.rs:11` ("starting another steals the oldest"), updated with the voice classes.
- Order: WP1 before WP2 (Settings has the `effects.*` rows); WP3's Settings row lands with or
  after WP2.

### M8 - Wanderer

- **WP1 Wanderer** (4.12 Wanderer, FR-WAN-1..8, `effects.wanderer`, `tiny-skia`, D183..D193,
  `docs/specs/wanderer.md`). Acceptance: T-WAN green, the wanderer rows of section 9 met, and
  the offscreen captures listed in the annex (section 3) checked by the coordinator before the
  owner sees them.

### M9 - Result mark and GPU stroke layer (approved 2026-11-20 after the 4th review; WP1 in build)

- **WP1 Result mark and stroke layer** (4.12 Result mark, FR-MARK-1..9, `effects.result_mark`,
  D197..D208, D230, D234..D241, D246, `docs/specs/result-mark.md` Part A, Amendment 2), in five
  steps: **WP1a** engine `ran` and the mark driver (done); **WP1b** stroke layer core (capsules,
  atlas, `Post.fig`); **WP1c** fill layer (stencil fans); **WP1d** Lottie layer (velato 0.12.0
  and the D228 crates, the flattening sink, own-colour and tone modes, the in-memory `r`
  insertion and `catch_unwind` around parsing, D265; `docs/specs/lottie.md`
  FR-LOT-1, -2, -9, D229); **WP1e** the result mark clips (`mark-ok.json`, the baked
  `mark-fail.json`; built 2026-11-20: wired into the app, `win/mark.rs`, `just e2e-mark`,
  `just bench-mark`). Acceptance: T-MARK green (and T-LOT `lottie_features`, `lottie_counts`,
  `lottie_bounds`, `lottie_frames` for the mark clips), the result-mark rows of section 9 met
  (the whole-window CPU gate: 150 ms, 141 ms measured in WP1e), the offscreen captures (both clips mid and final
  pose, lit paper, split) checked by the coordinator before the owner sees them.
- **WP2 Wanderer on the GPU** (FR-WGPU-1..6, D209..D214, Part B; after WP1). Steps 0..3 of
  FR-WGPU-4 (spike, GPU path, GPU default, removal of the CPU path and tiny-skia in a separate
  commit). Acceptance: T-WAN with the GPU additions green, the wanderer GPU row of section 9
  met (or the coordinator's decision after the spike), the capture check passed.

---

## 12. Risks and mitigations

| # | Risk | Mitigation |
|---|---|---|
| 1 | IME, dead keys, Option-as-Meta and marked text through winit are incomplete or buggy on macOS | Verify in M0; budget direct `NSTextInputClient` implementation on the view via `objc2` in M4; T-IME matrix is a hard gate |
| 2 | Native feel: tabs, splits, menus, fullscreen and settings are all own code | Keep chrome minimal and custom-drawn; use `muda` for menus; settings = TOML + quick bar + a native Settings window editing the same file (4.13); manual UX checklist per milestone |
| 3 | Key and mouse encoders are reimplemented (they live in the Alacritty binary, not the crate - unverified) | Pure crate `inkterm-input` with exhaustive table tests against the specs; cross-check outputs against Alacritty/kitty in T-APP |
| 4 | `alacritty_terminal` API churn; missing graphics / OSC 133 | Exact version pin; wrapper trait; pre-parser layer; audit in M0 recorded in `docs/STACK.md`; upgrade only as a planned task with T-REF + T-ESC as the safety net |
| 5 | Image placement tracking against a grid we do not own (reflow, erase, scroll) | Anchor by absolute line id + generation counters; conservative rule: when unsure, drop the placement rather than draw a stale image; T-IMG property tests |
| 6 | Legibility: dark text far from the lamp, ink effects on small sizes | Emissive ink in shadow with a contrast-driven per-cell switch, ambient floor, reading mode, contrast tests as gates, plain mode, perturbations scaled down below 12 pt |
| 7 | Power: flicker forces continuous redraw | Pass B-only redraw, 30 fps cap, stop when inactive/occluded, flicker amplitude 0 under reduced motion, budgets in section 9 |
| 8 | Golden-image tests flaky across GPUs / OS versions | Freeze time; tolerance thresholds; goldens generated and verified on the owner's machine class; software-independent checks (contrast, seeds) separate from pixel goldens |
| 9 | Typewriter fonts are often not truly monospace or lack coverage | Decide in M0 with metrics checks; procedural box/powerline glyphs; fallback chain |
| 10 | Scope: the feature list is large for one builder | Strict milestone order with gates; SHOULD items may be deferred only via `docs/DEVIATIONS.md` and owner approval |
| 11 | Hotkey window over another app's fullscreen Space: needs panel behaviour winit does not provide, and macOS changes this area between releases | FR-HK-3 plan through `objc2` (non-activating panel, `canJoinAllSpaces` + `fullScreenAuxiliary`, floating level, activation policy unchanged); 2-day spike first in M5; documented fallback needs owner approval |
| 12 | Line identity is derived by observing the core, not provided by it; a missed scroll path desynchronises image anchors, prompt marks and ink seeds | Delegating handler with a property test against tagged streams (5.3); conservative drop of anchors on any inconsistency; debug assertion comparing tracked and actual history size after every batch |
| 13 | winit 0.30 owns the `NSApplication` delegate, so open-document / reopen Apple Events (FR-CFG-6, FR-CFG-7) and `NSServices` (Finder services) are not delivered to us by winit (unverified - builder must check) | Do not replace winit's delegate. Register Apple Event handlers directly with `NSAppleEventManager` (`kAEOpenDocuments`, `kAEReopenApplication`, `kAEGetURL`) and set `NSApp.servicesProvider` to our own object, both through `objc2`, after winit has finished launching; spike in M4 before building on it; fallback for folders is the IPC socket via a small `open`-style helper, recorded in `docs/DEVIATIONS.md` |

---

## 13. Rules for the builder

1. Work milestone by milestone in order; do not start the next before the owner's review.
2. Before designing any subsystem, verify the relevant crate versions and APIs against current
   official documentation (training knowledge may be stale) and note findings in
   `docs/STACK.md`. Resolve every "unverified - builder must check" item touching that subsystem.
3. Never state that something works without having run it: `just check` output for code,
   recorded manual checklist for interactive behaviour. Report failures verbatim.
4. No commits, pushes, tags or remote creation without the owner's explicit approval each time.
   The repo is local (`git init` is allowed). Commit messages follow Conventional Commits.
   **No AI attribution anywhere** (no co-author trailers, no "generated with" lines) in commits,
   code, docs or the app.
5. Everything written to files is English: code, comments, docs, commit messages.
6. No secrets, personal paths (other than the documented default locations), or third-party
   assets without a recorded compatible licence. Reference screenshots stay git-ignored.
7. No network access at runtime. Build-time network is allowed only for `cargo fetch` of
   pinned crates, `just setup` (pinned test tools such as esctest2) and `just audit`.
8. Deviations from this spec are written to `docs/DEVIATIONS.md` with reason and impact, and
   need owner approval when they touch a MUST.
9. Every bug fixed gets a regression test in the suite that would have caught it.
10. Keep modules small and testable headless; no `unwrap`/`expect` on data derived from PTY
    input, config or files; clippy pedantic warnings are reviewed, not blanket-allowed.
11. Do not install system-wide tools or change system settings without asking; needed tools
    (`just`, `cargo-deny`, `cargo-fuzz`, `esctest2`, `vttest`) are listed first and installed
    after the owner agrees.
12. Default behaviour MUST match mainstream macOS terminals (Terminal.app, iTerm2, Ghostty,
    WezTerm, Alacritty) unless this spec says otherwise; when in doubt, check their
    source/defaults and record the decision in `docs/STACK.md`.
13. **Builder rule (spec first):** implementation agents implement this SPEC only; a gap or
    ambiguity is reported, not decided in code. The decision is written into this SPEC (with
    its `docs/DEVIATIONS.md` D-number) before any code for it is written.

---

## 14. Open questions for the owner

Defaults below are what the builder does if no answer is given before the relevant milestone.

| # | Question | Default | Needed by |
|---|---|---|---|
| Q1 | Is TOML + quick bar enough, or is a full graphical Preferences window required? | **Answered (2026-11-19):** TOML + quick bar, plus a native Settings window that edits the same TOML file (4.13, D154; owner approved the design) | - |
| Q2 | Global hotkey for the drop-down window, and whether it should be on by default | Ctrl+grave, feature off by default | M5 |
| Q3 | Sounds: synthesised by a tool in the repo, or CC0 recordings (needs downloading samples)? | Synthesised (the `typewriter` pack). 2026-11-19 note: the mechanical pack uses CC0 recordings (D171), downloaded only after the owner approves the sources | M5 |
| Q4 | Minimum macOS version | macOS 14 | M0 |
| Q5 | Reading mode (3.3) was added by the spec author, not requested: keep the wide reading light when the viewport is scrolled away from the cursor or search is open (a hidden cursor no longer triggers it, D139)? | Keep, on by default (`lamp.reading_mode`) | M2 |
| Q6 | Should scrollback text be restored after relaunch (privacy and disk trade-off)? | No, layout and cwd only | M4 |
| Q7 | Is VoiceOver support needed in v1? | No | M4 |
| Q8 | Font: clean Courier Prime, or a heavier/more distressed face if M0 finds a truly monospace one? 1.1: the owner finds the type too thin; proposal `font.weight = "medium"` (3.7). 1.1 update: the chosen bottom-lamp mock uses regular 400 with SGR bold 700 | **Decided (1.1 update, mock match):** `medium` (synthesised on Courier Prime, bold 700), from the owner's "font bolder" request and his approval of the mock-match look (3.7, 7) | - |
| Q9 | Lamp carry: confirm the assumption 3.3.1 (d); (a), (b), (e) decided 2026-11-16, (c) decided via Q13 | The assumption in 3.3.1 (d) | M3 |
| Q10 | Narrower fan. **Decided (1.1 update, after the M2 demo):** soft lamp, `half_angle` 56, `edge` 18, `band_height` 2.0, `follow_ms` 60 (3.3, 7) | Decided | - |
| Q11 | Higher gates outside the fan, i.e. legibility of text in the lamp's shadow (3.11 proposal: 4.5:1 / 3.0:1, which removes emissive shadow; or the fallback about 3.5:1 / 2.9:1). Still open after the M2 demo. 1.1 update: for the default bottom model the gates are G1 >= 7:1 / G2 >= 4.5:1 everywhere (3.11, proposed with the bottom lamp); the question stays open only for `lamp.model = "fan"`. Q17 update: the bottom default is now `lamp.bottom.gates = "mock"` (3.11) | Bottom: `"mock"` (Q17); fan: 1.0 gates until the owner decides | M2 |
| Q12 | Copy-on-select (`docs/PARITY.md` SEL-11): keep off, copy to the system clipboard on mouse-up (iTerm2, WezTerm), or a separate selection pasteboard pasted with Cmd+Shift+V (Ghostty)? | **Decided (1.1 update):** on, copy to the system clipboard on mouse-up; Cmd+C keeps working (`selection.copy_on_select = true`, FR-SEL-2, 7) | - |
| Q13 | Option+click (`docs/PARITY.md` KEY-8): keep it for lamp carry, move the shell cursor on Option+click without drag only when the lamp is not under the pointer, or move carry to another gesture (Terminal.app, iTerm2 and Ghostty move the cursor)? | **Decided (1.1 update):** lamp carry only, Option+click never moves the cursor (3.3.1 (a), (c)) | - |
| Q14 | Cmd+Up / Cmd+Down (`docs/PARITY.md` SCR-11): scroll one line, or jump to previous / next prompt as Terminal.app and Ghostty do (prompt jumps need shell integration, M5)? | **Decided (1.1 update):** Cmd+Up/Down jump to previous / next prompt (OSC 133 marks; one-line scroll when the pane has no marks), Cmd+Shift+Up/Down scroll one line (section 6, FR-SH-2) | - |
| Q15 | Lamp carry with the bottom model: (a) the fixture detaches and follows the pointer freely in 2D, light rising from it, and on release eases back to the bottom edge under the cursor; (b) carry only slides the fixture along the bottom edge to the pointer's x; (c) carry applies only to the fan model | **Decided (1.1 update): (a)**; release by typing / paste / Esc as in 3.3.1; the fan model keeps its carry unchanged (3.3 Carry, 3.3.2) | - |
| Q16 | Tab bar without the dark frame: drawn in the paper tone on the sheet with slightly darker paper tabs and ink labels (3.9), or keep the 1.0 dark tab bar? This is an assumption derived from the owner's "remove the black frame" request, not his decision | Paper-tone tab bar (3.9 ASSUMPTION); owner confirms in the M4 demo | M4 |
| Q17 | Corner darkness of the bottom lamp: the mock's corners (L* 33-39, about 2.5:1) are darker than the bottom gates allow. (a) strict: keep G1 >= 7:1 / G2 >= 4.5:1 everywhere, corners at the gate minimum (L* about 66); (b) midway: lower the bottom gates to 4.5:1 / 3.0:1; (c) mock-exact: `lamp.bottom.floor = 0` (the mock's formula, darkest dark-ink cell 1.82:1) | **Decided (1.1 update): (c) mock-exact as the default** (owner: "Maketin eyni"), knowing the darkest text gets faint: `lamp.bottom.gates = "mock"`, floor off, dark ink everywhere (no emissive ink in the bottom model), paper not lightened; the gate is a measured regression floor recorded in `docs/STACK.md` by M2. (a) `"strict"` and (b) `"midway"` stay selectable; plain mode and "Increase contrast" give full legibility (3.3.2, 3.5, 3.11, 7) | M2 |
| Q18 | M4 behaviour assumptions (the owner may change any of them at the M4 demo): (a) close confirmation only when a pane's foreground program is not the shell, with one aggregate dialog on Quit; (b) restore brings back layout and folders only, no scrollback (owner chose; Q6); (c) tab bar merged into the transparent title bar and hidden with one tab (owner chose; refines Q16); (d) unfocused panes dimmed by `lamp.unfocused_dim` on the lamp term only (D77); (e) a new tab or split inherits the focused pane's folder (OSC 7); (f) a folder from the Dock or `open` makes a new window; (g) a per-pane search pill at the top right; (h) Secure Keyboard Entry stored in the user defaults and applied only while Inkterm is active (D68, assumption, not owner-approved); (i) plain PageUp / PageDown go to the program, Shift+PageUp / Shift+PageDown scroll (section 6, D76); (j) the app keeps running after its last window (D73); (k) Cmd+Option+K Clear Scrollback and Cmd+? Help (D72); (l) at most 16 panes per window, splits and new tabs refused with a notice, session restore skips the tabs that would exceed it (D79); (m) Dock Quit, logout or AppleScript `quit` with running programs cancels the quit and shows the aggregate dialog; a logout must be started again after confirming (D80). The IME event routing in `app.rs` (preedit with selection, enabled, disabled) is wired. The P9 app-side chrome (search pill, quick bar, rendered banner) is implemented; the lamp icon scroll / drag and the AX labels are deferred (D82, D83) | As listed (implemented in M4) | M4 demo |
| OQ-FX-1 | Do full clears that programs write on their own (not right after a user action) also trigger the letter fall? | **Answered (2026-11-19, "Beli, tokulsun"):** yes, every armed full clear triggers (FR-FX-1, D144) | - |
| OQ-FX-2 | Do landing ticks play for every fall, or only for user-caused clears (FR-SND-1)? | **Answered (2026-11-19, "Beli, yalniz menim silmemde"):** only a clear within 1 s of user input in that pane ticks; the fall always shows (FR-FX-6, D151) | - |
