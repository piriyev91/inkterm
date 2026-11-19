# Clear-screen letter fall - specification draft

Status: reviewed (Opus PASS 2026-11-19), merged into SPEC.md; awaiting owner approval. This file is the detailed annex.

History: **draft for owner approval** (2026-11-19). Written as a separate file so it can be merged
into `SPEC.md` later; section "Merge map" at the end lists where each part goes. Decisions made
here carry D142..D153 (`docs/DEVIATIONS.md` ends at D141, verified 2026-11-19). Both owner
questions (OQ-FX-1, OQ-FX-2) were answered on 2026-11-19; none is open.

Owner decisions this draft is built on (relayed by the coordinator on 2026-11-19, labels verbatim):

| Topic | Owner's choice | Meaning in this spec |
|---|---|---|
| Trigger | "Butun ekran silmeleri (Recommended)" | Only full clears of the primary screen (Ctrl+L, `clear`, Cmd+K); never on the alternate screen (FR-FX-1) |
| Default | "Yanili, Settings-de sondurmek olar (Recommended)" | On by default, `effects.enabled`, a Settings toggle, off under Reduce Motion (FR-FX-7) |
| Sound | "Beli, typewriter sesleri yanilidirsa (Recommended)" | Light landing ticks only while `sound.enabled`, scaled by `sound.volume`, polyphony capped (FR-FX-6) |
| Blocking | "Bloklamasin (Recommended)" | The new prompt shows at once and takes input; the falling glyphs are a non-interactive overlay (FR-FX-4) |
| OQ-FX-1 (2026-11-19) | "Beli, tokulsun (Recommended)" | Full clears that programs write on their own also trigger the fall (FR-FX-1) |
| OQ-FX-2 (2026-11-19) | "Beli, yalniz menim silmemde (Recommended)" | Landing ticks play only for a user-caused clear, within 1 s of user input in that pane (FR-FX-6) |

Design reference: the canvas "Inkterm Settings", artboard "Clear screen: letters fall
(prototype)" (`project/ClearFall.dc.html`, read 2026-11-19 as design data). The prototype's
numbers below are taken from its source; where the prototype is frame-rate dependent or
window-wide, this spec makes it time-based and pane-based (D149).

---

## 1. Behaviour summary

When the primary screen of a pane is fully cleared, the glyphs that were visible just before the
clear do not vanish: they drop under gravity (bottom rows first), hit the bottom edge of the
pane's sheet, bounce like small real objects with some sideways scatter and spin, bounce off the
pane's side edges, slide to rest with friction and fade out. The whole effect lasts 2.6 s by
default. The cleared screen, the new prompt and the cursor are drawn normally underneath from the
first frame and take input at once; the falling glyphs are drawn above the content, lit by the
lamp like normal text, and never receive mouse or keyboard input.

---

## 2. Functional requirements

### FR-FX-1 Trigger: what counts as a full clear (D142, D143, D144)

- **Trigger:** an **ED 2** (`CSI 2 J`, `ClearMode::All`) processed while the pane is on the
  **primary screen**, the pane is **armed**, the viewport is at the bottom (display offset 0) and
  the snapshot taken before the erase holds **at least one glyph** (FR-FX-3).
- **Never a trigger:**
  - anything on the alternate screen (1049, 47, 1047 active): ED 2, RIS, scrolling;
  - partial clears: ED 0 (`CSI J`, `CSI 0 J`), ED 1, EL (`CSI K`, `CSI 1 K`, `CSI 2 K`), DECSEL, ECH, DL,
    scrolling; DECSED (`CSI ? 2 J`) is a selective erase, not a partial clear, and never reaches
    `clear_screen`;
  - **ED 3** (`CSI 3 J`) on its own: it removes scrollback only, so nothing visible disappears.
    ED 3 never emits an event; it is still processed as today;
  - **RIS** (`ESC c`) and therefore `reset` / `tput reset` (D143);
  - Clear Scrollback (Cmd+Option+K, D72): the screen is kept;
  - an ED 2 while the pane is **not armed** (see below) or while the user has scrolled the
    viewport away from the bottom (display offset > 0: the cleared rows are not on screen).
- **`clear` is one trigger.** ncurses `clear` with `TERM=xterm-256color` writes `CSI H CSI 2 J
  CSI 3 J` (terminfo `clear` plus `E3`; unverified for every ncurses version, the test pins the
  bytes it sends). The `CSI 2 J` triggers with a snapshot of the screen; the following `CSI 3 J`
  is not a trigger (above). A second `CSI 2 J` on the now blank screen yields an empty snapshot
  and emits nothing. No timing window is involved: coalescing follows from "a trigger needs at
  least one glyph", so it holds however the bytes are split across reads.
- **Ctrl+L** reaches the shell, whose clear-screen widget (zsh, bash readline, fish) writes the
  terminfo `clear` string (`CSI H CSI 2 J`); that ED 2 triggers.
- **Cmd+K** (Clear Buffer, also Edit > Clear Buffer and the context menu) clears the history
  with an ED 3 through the handler wrapper and writes `^L` to the PTY
  (`crates/inkterm-app/src/act/shell.rs:25`, verified). The trigger is the ED 2 the shell writes
  in answer, so Cmd+K, Ctrl+L and `clear` share one path. When the foreground program does not
  clear the screen on `^L` (for example `cat` reading the terminal), nothing disappears and
  nothing falls (D142).
- **Arming (D144).** A pane starts **disarmed** and becomes armed for the rest of its life at
  the first user input written to its PTY through `Terminal::write_input` (a key, paste, IME commit,
  drop, or Cmd+K's `^L`). PTY replies generated by the engine do not arm it. Mechanism:
  `write_input` (`crates/inkterm-term/src/terminal.rs:182`) stores `last_input` (monotonic, from
  the engine's injectable clock) and sets `armed` in the pane's shared state (atomics, or under
  the `writes` lock); `push_reply` (DA1, focus reports, `terminal.rs:410`) touches neither; the
  hook reads both on the PTY thread at parse time. This excludes the
  first frames after launch, after session restore (FR-WIN-2 restores no scrollback, so every
  restored pane is a fresh shell), after a new tab or split, and any `clear` in an rc file that
  runs before the user types. A pane started with `-e CMD` that clears before any input never
  shows the effect for those clears.
- **Storm guard (D145).** A pane accepts at most **2 triggers in any rolling 2 s**; further full
  clears in that window are instant (today's behaviour). This keeps `while true; do clear; ...;
  done` loops and screen-repainting tools on the primary screen from turning into a constant
  animation.
- **Program-written clears (OQ-FX-1, answered by the owner 2026-11-19: "Beli, tokulsun").**
  Full clears that programs write on their own (a build tool or script that clears the primary
  screen while the user waits) trigger like user-caused ones: every armed full clear triggers;
  the storm guard bounds the cost. Whether a clear was user-caused matters only for sound
  (FR-FX-6).

### FR-FX-2 Engine hook and event (D142, D146)

- **Hook location:** the handler wrapper's `clear_screen` in `crates/inkterm-term/src/handler.rs`
  (the `fn clear_screen(&mut self, mode: ClearMode)` at line 944, verified), **before** it calls
  `self.term.clear_screen(mode)`. The hook runs only for `ClearMode::All` with `!b.alt` (the
  `before()` state the function already takes), the pane armed, display offset 0 and the storm
  guard open. It builds the snapshot (FR-FX-3) from the grid's screen rows (never history) and,
  when it holds at least one glyph, appends it to the pane's pending list (below). The hook runs
  on the PTY thread under the engine lock; physics, instance build and `Land` sound run on the
  main thread at frame time (5.5). In this spec a delivered `ClearSnapshot` is called an
  "event"; it is **not** a `TermEvent`.
- **Delivery:** not through `TermEvent` (events are drained by `take_events`,
  `win/events.rs:51`, under a different lock than the snapshot copy, so a clear event could
  arrive one frame before or after the cleared grid). The engine appends the `ClearSnapshot` to
  a **per-pane pending list under the engine lock**; `snapshot_into` (`win/frame.rs`) moves the
  pending list into a new field `Snapshot.full_clears: Vec<ClearSnapshot>` only when it
  publishes (during a 2026 hold it publishes nothing and the list stays); pane close drops it. Each publish replaces `out.full_clears` with the drained pending list (empty when none); `Terminal::snapshot()` does not drain it.
  `ClearSnapshot` is plain data of `inkterm-term`
  (nothing from `alacritty_terminal` leaks, 5.3): `cols`, `lines`, the cell size is not part of
  it (the app knows it), `glyphs: Vec<ClearGlyph>`, `zerowidth: Vec<char>`, and a `serial: u64`
  (per pane, counts triggers; used for the RNG seed, FR-FX-5), and `user_caused: bool` (decided by
  the hook: `last_input` at most 1 s before the ED 2 was parsed; FR-FX-6). `ClearGlyph` = `{ line: u16, col:
  u16, line_id: LineId, cell: Cell }`, reusing the existing `Cell` (`types.rs:218`: `ch`, `fg`,
  `bg`, `underline_color`, `flags`, `hyperlink`, `zw_start`, `zw_len`) with `zw_start` pointing
  into the snapshot's own `zerowidth`.
- **Ordering:** the snapshot is delivered in the same `Snapshot` publish that first shows the
  cleared screen. The main thread applies a pane's `full_clears` before it draws that pane's
  snapshot, so the first frame that shows the cleared screen
  already shows the glyphs at their cell positions (no blank frame, no frame with both the old
  text and the falling copy).
- **Synchronized output (D146).** Inside a 2026 hold (5.3) the hook still runs at the ED 2's
  exact stream position, so the snapshot is the grid as the program had drawn it up to the
  clear. It stays in the pending list while the hold suppresses publishing and is delivered with
  the publish that ends the hold (ESU, the 150 ms timeout, resize). If the pane closes during the
  hold it is dropped.
  Several clears inside one hold yield one event each only if each finds glyphs; the storm guard
  applies as usual. Reason: the snapshot must match the grid the following publish replaces;
  using the last published frame instead would need a second copy of the pane's cells on the
  main thread for every frame.
- **Cost when off:** when the effect is off (FR-FX-7) the app tells the engine through an
  `AtomicBool` per pane (`fall_wanted`), and the hook returns before building anything. The
  disarmed / off path costs one atomic load per ED 2.

### FR-FX-3 Snapshot content (D147)

Included, one entry per visible glyph of the screen rows just before the erase:

- every cell whose base character is not a space or NUL, or that carries zero-width marks
  (at most 16 per cell, D122). The snapshot carries **raw** cells; the app resolves effective
  colours (reverse video SGR 7, bold-is-bright, faint SGR 2, hyperlink colouring) with the same
  `crates/inkterm-app/src/convert.rs` function pass A uses, when it applies the snapshot; bold
  and italic select the face as in pass A;
- a wide character once, at its leading cell; its width (2 cells) is kept for the glyph's box;
- box-drawing and block elements (procedural glyphs of pass A, 5.6) and colour emoji.

Excluded:

- wide-character spacer cells and leading wide-char spacers;
- hidden cells (SGR 8), blank cells;
- cell background washes, selection, search highlights, underlines, strikethrough lines,
  hyperlink underlines, the cursor, prompt-mark gutter bars, the IME preedit: these vanish at
  once as today;
- images (kitty, iTerm2, sixel): placements are erased as today (`img_rows` in the same
  function) and never fall.

### FR-FX-4 Rendering (D148)

- **Layer:** the falling glyphs are drawn in **pass B** (5.6), after the content composite
  (paper, washes, ink, images) and **before** the chrome overlays (tab bar, quick bar, search
  pill, banners, scrollbar). They are above the new prompt and below the chrome. No extra
  render target is allocated: a window-sized Rgba16F layer at 2x would cost tens of MB for a
  2.6 s effect.
- **Instances:** one instance per glyph, from the existing glyph atlas (grayscale-alpha array
  for text, RGBA for colour emoji) and the procedural box/block path, with the cell's atlas key
  (font, glyph, size, subpixel bucket, style) and the cell's ink seed (absolute line id and
  column, 3.5) so the glyph at `t = 0` looks exactly like the cell it came from. Per-instance
  transform: centre position (pane-local points), rotation (radians, about the glyph's box
  centre), opacity (0..1).
- **Lighting:** the fall pipeline uses the same WGSL functions as the ink and post-process
  shaders (one shared module, no copies): ink perturbation of the cell's style and seed, then the
  lamp light, vignette and flicker evaluated at the fragment's position, then the **dark-ink**
  path. Falling glyphs never use emissive ink, also with `lamp.model = "fan"` and
  `ink.glow_in_shadow = true` (the per-cell ink-state map describes cells, not moving glyphs).
  Plain mode, daylight theme and lamp off light them exactly like normal text in those modes.
  Dither is not applied to them (dark ink on paper shows no banding).
- **Clipping:** a scissor to the pane's sheet rectangle; a glyph never draws over a divider,
  another pane, or the desk.
- **Non-interactive:** hit testing, selection, links, the mouse pointer shape and the lamp
  carry ignore the layer.
- **Atlas lifetime:** an atlas entry used by a live falling glyph counts as used in that frame
  for the LRU (5.6); if an entry is evicted anyway (atlas overflow), that glyph is removed, never
  drawn from a stale slot.
- **Frame scheduling:** while a pane has live glyphs the window renders at the display rate
  (ProMotion native rate allowed). The effect never forces pass A to re-render: when only the
  falling glyphs change, pass B reuses target A, as for a lamp-only change.

### FR-FX-5 Physics (D149)

All lengths in **points** (layout units, 5.6), times in seconds, angles in radians. Pane-local
coordinates, y down. The sheet rectangle of the pane (including its padding, excluding dividers
and desk) is the box: **floor** = its bottom edge, **walls** = its left and right edges. There
is no ceiling (a glyph above the top edge is clipped). Glyphs do not collide with each other.
Collision with floor and walls uses the **unrotated** box; rotation is visual only.

Per glyph `i`, with `w`, `h` = its box (cell width x cell count, cell height) and `r` its row
(0 = top) of `R` rows:

| Quantity | Value (defaults; config keys in 3) | Prototype source |
|---|---|---|
| Start position | centre of its cell box | same |
| Delay (stagger) | `stagger/2 * (R-1-r)/(R-1)` + `U(0, stagger/2)`; `R = 1`: `U(0, stagger/2)`; `stagger = 0.24` | `(1-row)*0.12 + rand*0.12` |
| Initial velocity | `vx = U(-60, 60)`, `vy = -U(0, 60)` pt/s | same |
| Initial spin | `w = U(-1.5, 1.5)` rad/s | same |
| Gravity | `gravity = 2400` pt/s² | same |
| Floor impact (bounce) | when the box bottom reaches the floor with `vy > 60` pt/s: `y` set on the floor, `vy = -vy * e`, `e = min(restitution * U(1 - jitter, 1 + jitter), 0.95)`, `restitution = 0.42`, `jitter = 0.20`; sideways kick `vx += U(-130, 130) + 40 * sign(x - pane_centre_x)`; new spin `w = U(-4.5, 4.5)` | same |
| Rest on the floor | when `vy <= 60` pt/s at the floor: `vy = 0`, `vx *= friction^(dt*60)`, `w *= 0.8^(dt*60)`, `friction = 0.86` (fraction kept per 1/60 s) | `vx *= 0.86`, `vr *= 0.8` per frame |
| Walls | box edge past a wall: placed against it, `vx = |vx| * restitution` away from the wall (no jitter) | same, with an 8 px margin |
| Opacity | 1 until `duration - fade`, then linear to 0 at `duration`; `t` counts from the trigger's `t = 0`, not from the glyph's delay; `fade = 0.6`, `duration = 2.6` | same |
| Removal | at `t >= duration` every glyph of that trigger is gone | same |

**Time origin:** `t = 0` of a trigger is the main-thread frame time at which its snapshot is
applied (the first frame showing the cleared screen); every later `t`, delay and fade counts from
it. Parse time on the PTY thread is never used (a 2026 hold or frame latency would otherwise start
glyphs mid-fall). `stagger` is clamped to `duration - fade` at trigger time.

Integration: **fixed step 1/240 s**, semi-implicit Euler (velocity, then position). Steps due
are `floor((now - t0) / (1/240))` computed from `t0`, never by summing frame times; at most 0.1 s
of catch-up per frame (time beyond that is skipped by moving `t0` forward, the effect does not
slow down). The prototype's per-frame step with a 0.033 s clamp
depended on the display rate; the fixed step makes 60 Hz, 120 Hz and irregular frames give the
same motion at the same `t`.

RNG: SplitMix64 in-crate (a few lines, no new dependency), seeded per trigger with
`seed = splitmix64(((pane_id as u64) << 32) ^ serial)`; draws are made in a fixed order (glyphs in row-major
order, then per impact in step order). Tests inject the seed.

Open details (draw order, delay, step order, rest contact, freeze fade, catch-up, impact speed) are fixed by D172.

Code placement (proposal): the simulation is a pure module without GPU or AppKit types
(`crates/inkterm-render/src/fall.rs`: state, step, instance build); the app converts
`ClearSnapshot` into it.

### FR-FX-6 Sound (D151)

Amended by `docs/specs/sound-pack.md` FR-SND-10 (D169): `Land` uses the active sound pack.

- A new sound kind **`Land`**: a short, soft paper tick, synthesised like the other sounds
  (FR-SND-4, Q3 synthesised), at least 4 variants, chosen without immediate repeat, +-4% pitch,
  +-2 dB gain (FR-SND-2 rules).
- Played on a **floor impact** that bounces (`vy > 60` pt/s), never on rest contacts or wall
  hits.
- **Gate:** `sound.enabled` and `effects.sound` both on; muted with the typing sounds under
  Secure Keyboard Entry (FR-SND-3); only while the pane's window is the key window of the active
  app (a clear in a background window is silent); never while the effect is off; only for glyphs of a user-caused trigger (below).
- **Level:** `sound.volume` x 0.25 (-12 dB against a key) x `clamp(vy_impact / 1200, 0.2, 1.0)`.
- **Limits:** at most **2** `Land` voices at once inside the global 8-voice limit
  (`MAX_VOICES`, `crates/inkterm-audio/src/mixer.rs:12`, verified); a `Land` request never steals
  a voice from a key, space, return, backspace or bell sound and is dropped when no voice is free;
  at most **30** `Land` sounds per second per window (impacts beyond that are silent; the first
  impacts of a burst win).
- **User-caused clears only (OQ-FX-2, answered by the owner 2026-11-19: "Beli, yalniz menim
  silmemde").** FR-SND-1 says sounds follow user key input, not program output. A trigger is
  **user-caused** when the pane received user input through `Terminal::write_input` (the same path
  that arms the pane, D144) at most **1 s** before the ED 2 was parsed; the flag is decided once
  per trigger and stored with that trigger's glyphs. Only glyphs of a user-caused trigger play
  `Land`; glyphs of other triggers fall silently. The fall itself always shows.

### FR-FX-7 Switches, Reduce Motion and accessibility (D152)

- The effect runs when **`effects.enabled = true` and macOS "Reduce motion" is off**. Reduce
  Motion is read from `NSWorkspace.accessibilityDisplayShouldReduceMotion` and observed live
  through the existing workspace observer (`crates/inkterm-app/src/a11y.rs`, `read` and
  `observe`, verified); the `--reduce-motion` CLI flag forces it (`cli.rs:533`, verified). The app
  reads it through a seam (a `MotionPolicy` value passed in, not a direct AppKit call in the fall
  code) so tests can set it.
- When the effect is off the clear is **instant, exactly as today**, and the engine hook is not
  run (`fall_wanted` false, FR-FX-2).
- **Change during an animation** (Reduce Motion turned on, `effects.enabled` set to false by a
  reload or the Settings toggle): every live glyph **stops moving at once and fades out over
  150 ms in place** (the cross-fade length 3.11 uses for the hotkey window), then the layer is
  gone. No glyph keeps moving after the switch. Turning the effect on again affects only later
  clears.
- Other live-reloaded keys (`gravity`, `restitution`, `jitter`, `friction`, `stagger`,
  `duration`, `fade`, `max_glyphs`) apply to the **next** trigger; a running fall keeps the
  parameters it started with. `effects.sound = false` or `sound.enabled = false` silences the
  ticks of a running fall at once.
- "Increase contrast", plain mode and the daylight theme do not switch the effect off.
- No animation runs while the window is occluded or minimised (3.11): see FR-FX-9.

### FR-FX-8 Limits (D150)

- **Glyph cap:** `effects.max_glyphs` (default 4000) is the most live falling glyphs **per
  window**, summed over its panes. A full 200x60 screen holds up to 12 000 glyphs.
- **Degrade by dropping top rows:** when a snapshot would hold more glyphs than the cap, whole
  rows are dropped **from the top** until it fits. The engine applies this while building (it
  reads `max_glyphs` from an atomic the app sets), so it never builds more than the cap; dropped rows vanish at once like today's clear.
  Reason: the bottom rows fall first and form the visible pile; a dropped top row reads as text
  that had already gone, while random sampling would knock letters out of every word in the
  first frame, a visible glitch on all text.
- When a new trigger (in any pane of the window) needs room, the **oldest live glyphs** (earliest
  trigger first, then top rows first) are removed to make it.
- Memory: about 150 B per glyph (state plus instance), under 1 MB per window at the default cap
  of 4000; the buffers are
  released when the last glyph is gone.

### FR-FX-9 Panes, windows and events during a fall (D152)

| Event | Behaviour |
|---|---|
| Split panes | Each pane's glyphs live in that pane's sheet: its edges are the floor and walls, its sheet rectangle the scissor. |
| Repeated clear in the same pane while a fall runs (D145) | **Merge:** the new snapshot's glyphs start their own fall with their own `t = 0`, `duration` and seed; the earlier glyphs keep falling and fade on their own schedule (subject to the cap and the storm guard). Not replace: replacing would make the earlier glyphs vanish mid-air, a visible jump. |
| New output mid-fall | No effect on the glyphs; the new content draws underneath. |
| Window resize, split divider drag, pane zoom toggle | Floor and walls follow the new sheet rectangle from the next step; a glyph now outside the box is moved inside it on that step, keeping its velocity. |
| Font zoom (Cmd+= / Cmd+- / Cmd+0), backing-scale change (window moved to another display), atlas rebuild | The falls of that window end at once (glyphs removed): their atlas entries and sizes no longer match. |
| Pane closed | Its glyphs are removed at once. |
| A clear in a pane that is not drawn (background tab, occluded or minimised window, hidden hotkey window, a non-zoomed pane while another is zoomed) | The snapshot is dropped on arrival: the clear is instant, nothing falls later. |
| Tab switch away from the tab | The hidden tab's falls end at once (removed); switching back shows no glyphs. |
| Window occluded, minimised, hotkey window hidden | All falls of that window end at once; 0 frames are rendered (3.11, SPEC 9). |
| App quit, window close | Nothing to save; falls are never part of session state. |
| Theme, plain mode, lamp move or carry | Glyphs are relit in the next frame (lighting is per frame, FR-FX-4). |
| Export Text, Print, selection, search | Unaffected: the falling glyphs are not terminal content. |

---

## 3. Configuration: `[effects]` (new section of SPEC 7)

```toml
[effects]                        # clear-screen letter fall (FR-FX-*); global only, not in profiles
enabled = true                   # off: clears are instant; also off while macOS Reduce Motion is on
gravity = 2400.0                 # pt/s², 200..10000
restitution = 0.42               # 0..0.95, bounce energy kept on the floor (speed factor)
jitter = 0.20                    # 0..0.5, +- fraction applied to restitution per bounce
friction = 0.86                  # 0..1, horizontal speed kept per 1/60 s while resting on the floor
stagger = 0.24                   # s, 0..1, spread of start delays, bottom rows first
duration = 2.6                   # s, 0.5..5, whole effect; every glyph is gone at this time
fade = 0.6                       # s, 0..duration, linear fade at the end; larger values act as duration
max_glyphs = 4000                # 100..20000, live falling glyphs per window (FR-FX-8)
sound = true                     # landing ticks; only while sound.enabled = true (FR-FX-6)
```

- Validation follows SPEC 7: numbers are clamped to their range with a warning; an invalid type
  rejects the reload (FR-CFG-1). `fade > duration` is clamped to `duration` with a warning.
- Live reload: as FR-FX-7 (enabled and sound at once, physics keys from the next trigger).
- Global only (D153): `[effects]` is not one of the tables a profile may nest (SPEC 7
  `[profiles.*]` list unchanged). The flat key names describe the clear fall; a later effect gets
  its own prefixed keys or sub-table.
- Settings window (docs/specs/settings-window.md): `effects.enabled` is a toggle in Appearance,
  `effects.sound` a toggle in Sound; the physics keys are file only.

---

## 4. Budgets (additions to SPEC 9)

Same reference machine and method as SPEC 9 (M1, release build, default config, one window,
200x60 grid), measured by `just bench` with a scripted full clear of a full screen (12 000
glyphs, capped to 4000), recorded in `docs/PERF.md`.

| Metric | Budget |
|---|---|
| Frame CPU time added by the fall at the cap (physics steps + instance build + upload + its pass B draw encode) | <= 1.0 ms (physics alone <= 0.4 ms for 4000 glyphs per 1/60 s of simulated time) |
| Frame CPU time, fall at the cap plus full-screen damage in the same frame | <= 5 ms (SPEC 9 full-damage 4 ms + the row above) |
| Frame CPU time, fall at the cap, no other change (pass B only) | <= 2 ms (SPEC 9 lamp-only 1 ms + the fall) |
| GPU time per frame at 2x scale with the fall at the cap | <= 4 ms (the SPEC 9 row is unchanged) |
| Average CPU over the whole effect | <= 15% of one core at 60 Hz, <= 30% at 120 Hz |
| Key latency p99 while a fall runs (input typed during the effect) | <= 8 ms (SPEC 9 row holds during the effect) |
| Hook cost with the effect off or the pane disarmed | one atomic load per ED 2; no allocation |
| Snapshot build in the hook (200x60, full screen), PTY thread | <= 0.3 ms (the SPEC 5.5 snapshot-copy target) |
| After the last glyph is gone | the SPEC 9 idle rows apply from the next frame: 0 frames, no timer, fall buffers released |

---

## 5. Tests (new suite T-FALL)

All headless under `just check` unless marked.

| Test | What it asserts |
|---|---|
| `fall_pty_ed2_emits_one_event` (real PTY) | A child `sh -c 'stty -echo; read x; printf "hello\nworld"; printf "\033[2J"; sleep 1'`; the test writes `\n` (arms the pane and releases `read`). Exactly **one** `ClearSnapshot` is delivered in `Snapshot.full_clears` within 2 s and none in the next 500 ms; its glyphs are `h e l l o` on line 0 cols 0..4 and `w o r l d` on line 1 cols 0..4 with default colours and correct `LineId`s; no other cells. |
| `fall_pty_clear_command_is_one_trigger` (real PTY) | The child writes the bytes of `clear` (`CSI H CSI 2 J CSI 3 J`, read from `TERM=xterm-256color infocmp` at test time and asserted to contain `CSI 2 J`), also split one byte per write: exactly one event. |
| `fall_excludes_alt_screen` | `CSI ? 1049 h`, text, `CSI 2 J`: no event; the same on 47 and 1047. |
| `fall_excludes_partial_clears` | ED 0, ED 1, EL 0/1/2, DECSED, ECH, DL each on a full screen: no event. |
| `fall_excludes_ed3_and_ris` | `CSI 3 J` alone, `ESC c`, and `ESC c` followed by `CSI 2 J`: no event. |
| `fall_needs_arming` | ED 2 before any `Terminal::write_input`: no event; a PTY reply (DA1) does not arm; after one input byte: event. |
| `fall_empty_screen_emits_nothing` | ED 2 on a blank screen: no event. |
| `fall_scrolled_back_emits_nothing` | Display offset > 0 at the ED 2: no event. |
| `fall_storm_guard` | Five full clears 100 ms apart (fake clock), text redrawn before each ED 2 so every snapshot has glyphs: two events; after 2 s quiet the next one triggers. |
| `fall_snapshot_content` | Wide CJK glyph once at its leading cell, no spacer; combining marks kept with their base; SGR 8 cells, blanks and images excluded; reverse cell carries raw (unswapped) colours plus the INVERSE flag (the app resolves them, FR-FX-3); box-drawing included. |
| `fall_sync_output_delivers_at_esu` | `CSI ? 2026 h`, text, `CSI 2 J`, prompt, then ESU: the event is delivered with the post-ESU publish, its snapshot holds the text; with no ESU, delivered at the 150 ms timeout. Drop on pane close during a hold is by construction (the pending list is owned by the pane; no seam to observe it). |
| `fall_physics_deterministic` | Seeded RNG: positions, angles and opacities of a fixed 3-row snapshot at t = 0.1, 0.5, 1.0, 2.0 s match the recorded snapshot (`insta`); the same seed stepped at 60 Hz, 120 Hz and random frame times (each < 0.1 s) gives bit-identical state at the same `t` (steps due computed from `t0`, FR-FX-5). |
| `fall_physics_analytic` | With `jitter = 0`, kick and spin off, initial `vx = vy = 0` and delay 0 (test-only parameters), a glyph dropped from `H = 400` pt: first impact time `sqrt(2H/g)` within one step; first rebound apex `u²/(2g)` within `u/480 + 0.5` pt, `u` the measured rebound speed (semi-implicit Euler undershoots by about `u*dt/2`). |
| `fall_physics_bounds_and_end` | Over the run no glyph box leaves the floor or the walls (property test over random pane sizes, seeds and cells); every glyph opacity is 0 and the state is empty at `t >= duration`. |
| `fall_cap_drops_top_rows` | 200x60 full screen, cap 4000: exactly the bottom rows that fit are kept, whole rows only; a merge at the cap removes the oldest glyphs first. |
| `fall_lifecycle` | Tab switch, occlusion, pane close, font zoom: glyphs removed at once; resize: glyphs moved inside the new box; Reduce Motion or `enabled = false` mid-fall: no position change after the switch, opacity 0 after 150 ms. |
| `fall_render_mid_frame` (T-GOLD, offscreen) | The default scene, `clear`, frozen time at t = 0.8 s with a fixed seed: golden image within the T-GOLD tolerance (per-channel delta <= 2 on 99.9% of pixels); a second golden at t = 0, with a child that leaves the screen blank after the clear (no new prompt), matches the pre-clear frame's glyph pixels (no jump); a 2-pane split golden shows glyphs clipped to their own sheet. Pixel goldens honour `INKTERM_SKIP_PIXEL_GOLDENS` (D135). |
| `fall_sound_gating` | Fake audio sink: no `Land` with `sound.enabled = false`, with `effects.sound = false`, under secure input with `mute_on_secure_input`, or in a background window; with all on: at most 2 concurrent and at most 30 per second, never stealing a key voice; gain follows `volume x 0.25 x impact factor`. |
| `fall_sound_user_caused_only` | Fake clock and sink, all sound gates on: an ED 2 parsed 0.9 s after a `Terminal::write_input` in that pane plays `Land`; one parsed 1.1 s after (program-written clear, OQ-FX-2) falls with no `Land`; input in another pane does not count; a merge of a silent and a user-caused trigger ticks only for the user-caused glyphs. |
| `fall_program_clear_triggers` (real PTY) | After one input byte arms the pane, a child that sleeps 1.5 s and then writes text and `CSI 2 J` with no further input still delivers one `ClearSnapshot` (OQ-FX-1), marked not user-caused. |
| `fall_reduce_motion_seam` | The `MotionPolicy` seam set to reduce: the hook is not run (`fall_wanted` false), the clear is instant; flipping it live mid-fall gives the 150 ms in-place fade; the production source is `a11y::read` (a test greps that the fall code calls no AppKit directly). |
| `fall_idle_after_end` (T-BENCH) | After the effect, the SPEC 9 idle row: 0 frames rendered over 5 s, no timer armed. |
| Manual (T-APP row) | zsh, bash and fish: Ctrl+L, `clear`, Cmd+K show one fall; vim, less, htop (alt screen) and `reset` never do; typing during the fall works at once. |

---

## 6. Decisions (rows for `docs/DEVIATIONS.md`)

| D | SPEC ref | Decision | Reason | Status |
|---|---|---|---|---|
| D142 | FR-FX-1, FR-FX-2 | The only trigger is an ED 2 on the primary screen, taken in the handler wrapper's `clear_screen` before the erase, with at least one glyph in the snapshot. ED 3 alone is never a trigger. Cmd+K triggers through the ED 2 the shell writes in answer to its `^L`; with no such answer nothing falls. `clear` (`CSI H CSI 2 J CSI 3 J`) is one trigger because only the ED 2 sees glyphs. | One path for Ctrl+L, `clear` and Cmd+K; coalescing without a timing window holds for any read split. ED 3 removes nothing visible. | Proposed: builder decision (2026-11-19), owner approves with this draft |
| D143 | FR-FX-1 | RIS (`ESC c`) and `reset` never trigger; RIS leaves the screen blank, so the ED 2 that `reset` may send next finds no glyphs. | Mainstream reading: `reset` is a recovery command used on a broken screen (binary output, stuck modes), not a "clear"; animating garbage would slow the recovery down. | Proposed: builder decision (2026-11-19) |
| D144 | FR-FX-1 | A pane is disarmed until its first user input through `Terminal::write_input`; no trigger while disarmed or while the viewport is scrolled back. Once armed, full clears written by programs on their own trigger too (OQ-FX-1). | Covers the first frame after launch and session restore, new tabs and splits, and rc-file clears, without a timer. A scrolled-back viewport does not show the cleared rows. | Proposed: builder decision (2026-11-19) |
| D145 | FR-FX-1, FR-FX-9 | A clear during a running fall **merges** (the new glyphs fall on their own schedule, the old ones continue); storm guard: at most 2 triggers per pane in any rolling 2 s. | Replacing would make glyphs vanish mid-air. The guard keeps clear loops from becoming a permanent animation. | Proposed: builder decision (2026-11-19) |
| D146 | FR-FX-2, 5.3 | The snapshot travels in a per-pane pending list that `snapshot_into` moves into `Snapshot.full_clears` on publish (not a `TermEvent`); inside a 2026 hold it is taken at the ED 2's stream position and delivered with the hold's publish (ESU, timeout, resize); dropped on pane close. `t = 0` is the main-thread frame time it is applied. | Keeps the event and the first cleared frame in the same frame; no second copy of the cells on the main thread. | Proposed: builder decision (2026-11-19) |
| D147 | FR-FX-3 | Only glyph ink falls (atlas glyphs, colour emoji, procedural box/block glyphs) in its effective colour; washes, decorations, cursor, marks, preedit, images, spacers, hidden and blank cells do not. | Matches the prototype (letters only) and keeps the overlay one instance per glyph. | Proposed: builder decision (2026-11-19) |
| D148 | FR-FX-4, 5.6 | The falling glyphs are drawn in pass B after the content composite and before chrome, with shared WGSL lighting, the dark-ink path only, no dither, scissored to the pane sheet; no extra render target; pass A is never re-rendered for the effect. | "Lit by the lamp like normal text" without a window-sized offscreen layer; emissive ink is a per-cell decision that moving glyphs do not have. | Proposed: builder decision (2026-11-19) |
| D149 | FR-FX-5 | Physics in points with a fixed 1/240 s step counted from `t0` (not accumulated), bounce factor capped at 0.95, unrotated collision boxes, seed `splitmix64((pane_id << 32) ^ serial)`, time-based friction (`friction^(dt*60)`), a 60 pt/s rest threshold, no glyph-glyph collisions, SplitMix64 seeded per trigger; all prototype constants kept. | The prototype stepped per display frame with a 33 ms clamp, so 60 Hz and 120 Hz displays would differ; tests need determinism. | Proposed: builder decision (2026-11-19) |
| D150 | FR-FX-8 | `max_glyphs` (4000) is per window; over the cap whole rows are dropped from the top while the engine builds the snapshot; a merge evicts the oldest glyphs first. | Bounds cost when several panes clear together; dropping top rows avoids a glitch in every word (sampling). | Proposed: builder decision (2026-11-19) |
| D151 | FR-FX-6 | New sound kind `Land`, -12 dB under a key and scaled by impact speed, at most 2 voices and 30 per second per window, never stealing a voice, only in the key window, muted with the typing sounds, and only for a user-caused trigger (user input in that pane at most 1 s before the ED 2; OQ-FX-2). | "Light" ticks that cannot drown typing or the bell; hundreds of impacts per second would otherwise saturate the 8 voices. | Proposed: builder decision (2026-11-19); user-caused gate: owner (OQ-FX-2, 2026-11-19) |
| D152 | FR-FX-7, FR-FX-9 | Reduce Motion or `enabled = false` mid-fall: glyphs freeze and fade over 150 ms; tab switch, occlusion, pane close, font zoom and scale change end falls at once; resize keeps them inside the new box. | No motion after the user asked for less motion, without a hard pop; hidden panes must not animate (3.11). | Proposed: builder decision (2026-11-19) |
| D153 | 7 | `[effects]` is global (not nestable in profiles); physics keys apply to the next trigger, `enabled` and `sound` at once. | An effect setting per profile has no use case; a running fall keeps consistent parameters. | Proposed: builder decision (2026-11-19) |
| D172 | FR-FX-5 | Physics details left open by the spec (WP1b): RNG draw order per glyph delay, vx, vy, spin and per bounce e, kick, spin (always drawn, even with test knobs off); `R` is the pane's screen rows (row clamped to R-1); a glyph waits motionless and fully opaque until its delay; per step velocity, position, floor, walls; a floor contact at `vy <= 60` is a rest (y on the floor, vy = 0); freeze fades linearly over 150 ms from the opacity at that moment without stepping first; over-cap input inside the module also drops top rows; catch-up beyond 24 steps moves `t0` forward; an impact reports the pre-bounce speed and only for bounces. | Mainstream, deterministic choices that keep the prototype's look; none is visible apart from timing below one frame. | Accepted: builder decision (2026-11-19) |
| D174 | FR-FX-2, FR-FX-1, FR-FX-3 | Engine details left open by the spec (WP1a): `ClearSnapshot.cols/lines` are `u16`; `fall_wanted` starts `false` and `max_glyphs` 4000 until the app sets them; the pending list holds at most 8 snapshots (oldest dropped) so an unpublished pane cannot grow without bound; the storm guard counts only emitted triggers, window exactly 2 s, `serial` from 0; tabs count as blank and SGR 8 cells are excluded even with zero-width marks; a snapshot taken before a resize is still delivered and the app drops one whose `cols`/`lines` differ from the pane's current size; `Terminal::snapshot()` leaves `full_clears` empty. | Safe defaults (nothing falls until the app opts in), bounded memory, consistent with how cells already render. | Accepted: builder decision (2026-11-19) |
| D179 | FR-FX-3, FR-FX-4, FR-FX-9 | App and render details left open (WP1c): a reverse-video cell falls in its explicit background colour as ink, else in its foreground colour (its wash is dropped like all washes); on the production non-sRGB (Bgra8Unorm) output the fall alpha is fitted so the encoded-space blend matches pass A's linear blend (paper approximated as albedo x light) so t = 0 does not pop; the lamp fixture in the sheet's bottom padding is drawn above the falling glyphs, so letters land behind or around it; during a fall the fixture's glow halo and edges blend in the output's encoded space (worst shift about 3 LSB) (coordinator decision 2026-11-19 after the capture check; the floor stays at the sheet bottom, FR-FX-5); new `Terminal::discard_fall_pending` drops queued snapshots of panes that are not drawn; a snapshot is also dropped when the pane has no fall geometry yet; the real-window e2e test is `#[ignore]` (needs a GUI session, run by `just e2e-fall`) and its `INKTERM_FALL_E2E` hook is debug-only. | Keeps reverse text visible, avoids a visible jump at t = 0, and never lets a hidden clear fall later. | Accepted: builder decision (2026-11-19) |

---

## 7. Owner questions

| # | Question | Owner answer (2026-11-19, verbatim) | Effect |
|---|---|---|---|
| OQ-FX-1 | Do full clears that programs write on their own (not right after a user action) also trigger the fall? | "Beli, tokulsun (Recommended)" | Every armed full clear triggers (FR-FX-1, D144). |
| OQ-FX-2 | Do landing ticks play for every fall, or only for user-caused clears (FR-SND-1)? | "Beli, yalniz menim silmemde (Recommended)" | Only a clear within 1 s of user input in that pane ticks; the fall always shows (FR-FX-6, D151). |

---

## 8. Merge map (where this goes in SPEC.md)

- 3.11: new bullet "Reduce motion: the clear-screen letter fall is off (FR-FX-7)".
- 4: new section "4.12 Effects" with FR-FX-1..FR-FX-9; FR-SND-1 gains a pointer to FR-FX-6.
- 5.3 Public surface: `Snapshot` gains `full_clears: Vec<ClearSnapshot>` (filled by `snapshot_into` from the per-pane pending list; not a `TermEvent`).
- 5.5 Threads: the hook runs on the PTY thread under the engine lock; physics, instance build and the `Land` sound run on the main thread at frame time.
- FR-SND-2 ("starting another steals the oldest", `mixer.rs:11`): add the `Land` no-steal exception; the mixer gains a start-without-stealing method.
- 5.6: pass B gains the fall draw between the content composite and the chrome overlays.
- 6: Clear buffer row unchanged (Cmd+K); no new shortcut.
- 7: the `[effects]` block of section 3 above, after `[sound]`.
- 9: the rows of section 4 above.
- 10: suite T-FALL.
- 11: a work package in the next milestone; 14: nothing open (OQ-FX-1, OQ-FX-2 answered 2026-11-19).
- `docs/DEVIATIONS.md`: rows D142..D153.
- `docs/specs/settings-window.md`: the `[effects]` rows and D163; `docs/specs/sound-pack.md` FR-SND-10 / D169 amends FR-FX-6 (`Land` uses the active pack).
