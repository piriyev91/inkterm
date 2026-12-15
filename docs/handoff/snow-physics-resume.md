# Snow physics (phase 3): resume note

Untracked working note. Branch `feat/snow-cycle-footprints` (from `main` at `2a05fbd`).
Nothing is committed or pushed, and nothing may be until the owner says so.
The progress log at the end is the current truth; append a dated line after each milestone.

## Safety rules (all still in force)

- The owner's live `/Applications/Inkterm.app` is running. Never `pkill`/`killall` by name,
  never `open -a Inkterm`, never read or write `~/.config/inkterm`,
  `~/Library/Application Support/Inkterm`, `~/Library/Logs/Inkterm`, `$TMPDIR/inkterm-501`
  or the live socket / `session.json`. Kill only PIDs you started.
- Every test run (also `-p inkterm-app --lib`) uses an isolated HOME, TMPDIR and
  INKTERM_MUX_DIR in the short directory `/private/tmp/ikiso` (Unix socket paths overflow in
  long paths); delete it at the end with `find /private/tmp/ikiso -depth -delete`.
- zsh: a glob with no match aborts the command line; use `find` for deletions.
- One checkout only (no git worktrees). No commit, no push, no PR. No AI attribution anywhere.
- All code, comments and docs in English.

Isolated runner used for every cargo command:

```sh
mkdir -p /private/tmp/ikiso/h /private/tmp/ikiso/t /private/tmp/ikiso/m
cd /Users/piriyevazer/Documents/inkterm
env HOME=/private/tmp/ikiso/h TMPDIR=/private/tmp/ikiso/t INKTERM_MUX_DIR=/private/tmp/ikiso/m \
    CARGO_HOME=/Users/piriyevazer/.cargo RUSTUP_HOME=/Users/piriyevazer/.rustup \
    cargo test ...
```

## The agreed rule set

Owner's complaints about phase 2: (1) flakes pass through things and ground snow appears from
nowhere; (2) the plow drives over Father Frost; (3) with no snow he must stand at the very
bottom (there was a 24 pt floor offset); (4) every motion and event needs matching physics.

### A. Flakes stay, then compact

- A landed flake STAYS visible where it landed, as a grain lying on the surface, drawn like a
  flake. It adds its FULL volume (PI r^2) to a fresh fluffy top layer at that spot (bell
  spread over +-3 columns as before).
- Per column `fresh` decays into `packed` with TAU = 4 s (tune 3..6); only 10% of the
  compacted fresh volume becomes packed height. Visible surface = packed + fresh. A grain
  sinks with the surface, shrinks as it compacts and is removed when merged (about 3 TAU).
- Net growth about 0.048 pt/s, 0 to full in roughly 6 minutes. Packed stops at 16 pt; with
  the fresh top (about 2 pt at equilibrium) the surface is about 18 pt and must NEVER exceed
  18.5 pt. At the cap grains still land, lie and settle away.
- Grain count bounded (limit 600, oldest merge early); cost constant. The angle-of-repose
  settle stays. Dents and prints are filled by fresh snow landing in them.

### B. Father Frost's footing (contact-point footing, owner decision)

- His ground is the bottom edge of the weather area (the sheet / window bottom). The 24 pt
  floor offset is removed.
- Rule: "whatever part of him touches the ground rests on the ground; nothing of his body
  goes below it". Impact, lying, sit-up: a lift follows the lowest point of his body per
  frame (deterministic, from the frames), so during the impact squash his underside stays on
  the ground and the rest compresses onto it. Interpolate the lift smoothly through the
  airborne bounce frames and blend to 0 as he sits up. No visible pops: if raw per-frame
  tracking jitters, low-pass it, but never let the body go more than 0.5 pt below the ground.
- Standing and walking: lift 0, flat soles exactly on the bottom edge. Accepted: the 2.5 pt
  toe dip below the line at push-off and the half-cut floor shadow. Do not lift the walk.
- On snow: lying body rests at surface minus min(PRINT_BODY 5, 50% depth), soles at surface
  minus min(PRINT_BOOT 3.5, 50% depth), measured on the surface without his own dents over
  the contact span. The print is pressed at touch-down (not at lift-off); he rests on the
  bottom of his own print (no gap, no delayed appearance). `SNOW_SINK` and the hold-back
  logic are gone. Blend the vertical offset smoothly between lying and standing depth. No
  vertical jitter while walking.
- Impact on snow: a short puff of snow particles thrown up from the impact span, more for
  deeper snow, none without snow. The figure's own built-in landing puff (26 particles) and
  dusting flakes stay exactly as they are in every weather (owner-approved animation); the
  depth-scaled puff is added as weather particles from the layer.
- When the snow under him thaws he goes down with it (existing easing is fine).
- The animation (poses, timing) must not change; `wan_pose_port` and the determinism tests
  must pass. Goldens that only move because of the new footing may be regenerated: list each
  one and say why. Adjust the unlit-corner region to the new floor and report the numbers.
- Three accepted details: one smoothed offset for both boots with prints stamped flat at sole
  level; a per-column top outline from the current frame's alpha for flakes and rain;
  deferral on any horizontal overlap of plow, heap or the 12 pt gap with his landing span,
  as a new skip reason.

### C. The plow is a snow blower and a physical body

- Inertia: accelerates from rest and brakes smoothly (about 400 pt/s^2, tune), cruise as
  before (7 s for the width, clamped 100..300 pt/s). Wheels visibly turn at speed / radius.
- The blade collects the real volume it removes. In front lies a real heap, at most as high
  as the blade, with the repose slope; the excess is thrown out through a chute on the body
  as an arc of snow particles that fly up and out of the picture (fade out, never land
  again). The chute is part of the drawing. Volume accounting must close:
  removed = heap + thrown (+ what leaves with the plow). No hidden volume.
- Father Frost blocks it. Invariant: while he is active the plow (blade and heap included)
  never overlaps the horizontal span of his figure. It brakes to a stop with a 12 pt gap,
  waits with the beacon blinking, drives on (accelerating) when free, and may follow him at
  his pace as he walks out. If he is in the air it stops before his landing span. If the
  plow is inside his landing span when he is due, his appearance is deferred until it has
  passed (scheduler condition and skip reason in the existing style).
- Flakes do not pass through the plow: they land on its upward faces (cabin roof, body top,
  blade top) as a thin cap (at most about 3 pt) that travels and leaves with it. A flake the
  moving plow runs into is taken up the same way. Flakes landing on the heap join the
  carried snow.

### D. Flakes, rain and Father Frost

- Flakes do not pass through him: tested against his real silhouette (CPU raster alpha of
  the current frame). A flake meeting him from above rests on him while that part stays
  under it and falls on when he moves away. Bounded count.
- Rain drops splash on him and on the plow like on the ground.

### E. Unchanged

Thaw when the weather leaves Snow; the clear button; plow look and colours; left-to-right
drive; Reduce Motion behaviour; no new menu entry or command.

### Demo hook

`INKTERM_SNOW_E2E=<pt>` (`e2e-hooks` builds only): start with Snow weather in effect and a
packed layer of that depth, without touching any config file. Documented next to
`INKTERM_WANDERER_E2E`.

### Tests required

- Volume: fresh + packed accounting (landing adds the full volume; compaction keeps 10%);
  growth about 6 min; surface <= 18.5 pt over 30 simulated minutes; grain count bounded; a
  landed flake is still drawn right after landing.
- Footing: no snow, soles on the bottom edge in every phase; on snow sink = min(PRINT, 50%
  depth); print pressed at touch-down; sole / body rests on the print bottom (no gap) across
  all 315 frames at several depths; no jitter while walking.
- Plow: inertia, wheel angle, volume closes with heap + thrown, never overlaps his span in a
  sweep of start-time offsets (he on the ground, he in the air, he due while the plow is in
  his span), waits then resumes, appearance deferred.
- Collisions: flakes rest on the plow and leave with it; flakes rest on him and fall when he
  moves; rain splashes on both. Existing passing tests stay green.

### Verify and report

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked --offline -- -D warnings
cargo clippy -p inkterm-app --features e2e-hooks --all-targets --locked --offline -- -D warnings
cargo test --workspace --locked --offline --no-fail-fast          # report the totals
cargo deny --offline check licenses bans sources
# bench-wanderer: run alone, report the rounds and the machine load (uptime); gate 1.5%
cargo test --release --locked --offline -p inkterm-app --features e2e-hooks --test it -- \
    --ignored --nocapture --test-threads=1 wanderer_cpu::
```

Also report how many shapes per frame the weather draws at most now versus on `main`.
Goldens: `INKTERM_UPDATE_GOLDEN=1 cargo test -p inkterm-render --test it wan_goldens`.

### Captures

Into `/private/tmp/claude-501/-Users-piriyevazer-Documents-work/e7d06dcc-68d9-4f80-9fe1-4d80e77afa67/scratchpad/snow-check/`
(clear the old PNGs first, with `find`), each cropped and zoomed 3x:

1. fresh grains lying on a half-grown layer; 2. full layer; 3. he stands with no snow, soles
on the bottom edge; 4. he lies in his dent right after impact, with the puff; 5. he walks on
a full layer, prints behind him; 6. plow mid-drive: heap, chute arc, snow cap on its roof;
7. plow stopped 12 pt before him; 8. flakes resting on him; 9. daylight variants of 6 and 5.
Two contact sheets (about 12 frames each): the plow meeting him and following him out, and
the landing with the puff. One more pair for the new footing: he lies with no snow
(underside on the bottom edge) and the impact frame with no snow.

Capture test: `INKTERM_SNOW_CAPTURES=<dir> cargo test -p inkterm-app --lib snow_captures -- --nocapture`
(in `crates/inkterm-app/src/win/weather/shots.rs`).

### Final report must contain

Files changed, `git diff --stat`, "Decisions I made", regenerated goldens (each with the
reason), verify results, capture paths (absolute), NOT VERIFIED.

## Design as implemented (for whoever continues)

- `crates/inkterm-render/src/wanderer.rs`: `FLOOR` removed (ground = `anchor.bottom`);
  `ground_table` gives a per-frame `lift` (lowest body point brought onto the ground,
  smoothstep through bounce gaps of at most 12 frames, 0 from the first walk frame) and
  `lying` (1 lying, smoothstep to 0 as he gets up); `Figure { lift, lying }`; shadow and his
  own particles stay on the true floor; `snow_sink(depth, lying)`,
  `snow_floor(anchor, depth, area_bottom, lying)` (negative = up), `on_snow`, `body_span`,
  `way_span`, `landing_span`; `standing_box = [right-250, bottom-126, right-125, bottom]`;
  `Footing` / `Print` / `PrintKind` / `SNOW_SINK` / `SNOW_RIM` removed.
- `crates/inkterm-render/src/wanderer/raster.rs`: `Outline` (per px column `[top, below the
  last]` rows of alpha >= 128, window px).
- `crates/inkterm-render/src/wanderer/sched.rs`: `Conditions.plow_until`, `Skip::Plow`.
- `crates/inkterm-app/src/wanderer.rs`: `Body { way, outline, floor, lying }`,
  `set_weather`, `body()`, ground closure `(span, lying)`, px hold (`SHIFT_HOLD`) against
  flicker; print tracking removed.
- `crates/inkterm-app/src/win/weather.rs`: `Sky` with `packed` / `fresh` / `dents` /
  `grains` / `resting` / `puffs` / `jets`, `meet(body)`, `imprint` (dent carved from his
  silhouette, clamped at his ground line, weather puff on first lying contact), `keep_out`
  (flake against his silhouette), plow with `v`, `turn`, `carried`, `out`, `thrown`,
  `removed`, `caught`, `cap`, `stop_for`, `drive`, `blow`, `plow_blocks`; hook module
  `snow_e2e` and `Win::snow_e2e`.
- `crates/inkterm-app/src/win/wanderer.rs`: `wan_conditions(t)` sets `plow_until`,
  `wan_frame` passes the body to the sky, `wan_end` clears it.

## Progress log

- 2026-12-15 09:35: note created. Done and compiling (`cargo check --workspace
  --all-targets --locked --offline` exit 0): everything listed under "Design as
  implemented". Render lib tests `wan` + `outline` pass (26). NOT yet done: (a) the weather
  tests and `weather/shots.rs` are disabled with `#[cfg(any())]` behind two `PHASE3-TODO`
  markers in `crates/inkterm-app/src/win/weather.rs` and must be rewritten; (b) nothing in
  `inkterm-app` has been run since the phase-3 edits (driver tests unverified); (c) the four
  `wan_*` scene goldens are not regenerated (they will fail until they are); (d) docs
  (`docs/specs/weather.md`, `docs/specs/wanderer.md`, `docs/MAP.md`) still describe phase 2;
  (e) no fmt / clippy / full test / deny / bench run; (f) no captures.
- 2026-12-15 10:40: both `PHASE3-TODO` markers removed; the weather tests are rewritten
  (`mod tests` in `crates/inkterm-app/src/win/weather.rs`, with the `Stage` harness that runs
  the real driver on a `Sky`) and `weather/shots.rs` is rewritten for the phase-3 captures and
  contact sheets. `cargo check -p inkterm-app --all-targets` passes. NEXT: run
  `cargo test -p inkterm-app --lib weather::` and fix what fails (the new tests have never
  run); then goldens, docs, full verification, captures.
- 2026-12-15 12:10: `cargo test -p inkterm-app --lib -- weather:: wanderer::` passes (47 tests),
  `cargo test -p inkterm-render --lib -- wan outline` passes (26). Changes made while getting
  there: the lift table now measures his exact lowest point (`Shape::low`, sampled curves; the
  conservative bounds made him float about 1 pt), so the `wan_frames_deterministic` snapshot
  was regenerated again; his outline for the weather is taken before his own particles are
  painted (`Raster::render_outlined`); the puff is thrown while his body presses the snow
  during the landing (1 s), out of the pressed volume, count fixed by the depth at first touch;
  the surface cap is exact (18.5 pt); `Sky::depth` averages only columns inside the area (he no
  longer sinks while walking out); the print bottom follows his soles when he gets up.
  NEXT: raster test for `render_outlined`, regenerate the four `wan_*` scene goldens, captures
  (`INKTERM_SNOW_CAPTURES=<dir>`, test `win::weather::shots::snow_captures`) and look at them,
  docs (specs + MAP), full verification, bench, report.
- 2026-12-15 13:05: six scene goldens regenerated (`tests/golden/wan_{fall,lying,dusting,walking,
  split_fall,split_leave}.png`, floor 24 pt lower + lift); captures written and looked at
  (scratchpad `snow-check/`, 57 PNGs; they must be re-run if the code changes again). Seen and
  to report: at the impact frames 30-33 only the hat pompom touches the ground (head-down
  pose), torso about 10 pt above it; in deep snow the swinging boot drags a shallow furrow
  between the prints. NEXT: fmt + both clippy runs, docs (specs weather/wanderer + MAP, new
  decisions from D328), full workspace tests, cargo deny, bench-wanderer, shape count versus
  main, cleanup of /private/tmp/ikiso, report.
- 2026-12-15 14:00: both clippy runs clean after lint fixes; docs updated (weather spec D328,
  D329, D331, D332; wanderer spec D330; MAP). NEXT: `cargo fmt --all -- --check`, full
  `cargo test --workspace`, `cargo deny`, bench-wanderer (alone), shape count versus main,
  re-run the captures once more, cleanup of /private/tmp/ikiso, report.
- 2026-12-15 14:25: verification done on the final code: fmt 0, both clippy runs 0, workspace
  tests 1994 passed / 0 failed / 50 ignored, cargo deny ok, captures regenerated (57 PNGs in
  the scratchpad `snow-check`). bench-wanderer: 1.66 % over 60 s (gate 1.5 %; same as the
  1.67 % of the phase 2 runs on 2026-12-14), second run in progress. `Sky::clear` now resets
  the landing impact. NEXT: read the second bench run, delete /private/tmp/ikiso, report.
- 2026-12-15 14:40: phase 3 finished and reported. Second bench run 1.70 % over 60 s (gate
  1.5 %; the spec on main already notes the bench failing at 1.44-1.64 %). /private/tmp/ikiso
  deleted. Nothing committed or pushed. Open points for the owner are in the report: the
  bench gate, the lying pose resting on the coat hem / hat pompom, the furrow-like prints in
  deep snow, the unused `Figure::contact`.
- 2026-12-15 (follow-up): owner bug: with the weather on Rain no rain falls in the demo window
  (hook `INKTERM_SNOW_E2E=10`, then clicks; log shows Clear -> Rain). Task: reproduce, fix,
  add the test; make the hook set the weather like the button and keep the app-level weather
  in sync. /private/tmp/ikiso re-created (delete at the end). Status: investigating.
- 2026-12-15 (follow-up 2, queued after the rain bug): owner raises the snow limit from 18 pt
  to 45 pt: packed cap 43 pt, surface never above 45.5 pt, growth rate unchanged (about
  0.048 pt/s, full in about 15 min); the plow's blade must be taller than the layer (48 pt)
  with the vehicle scaled up in proportion (report new length and height); re-check all that
  assumed 18 pt (sink/prints at 45 pt, puff quota, unlit region, clear button rect, the
  "42 pt above the bottom edge does not block the plow" rule: he must block it on a full
  layer, only an upper pane must not, cap on the plow, `INKTERM_SNOW_E2E` up to the new cap);
  STOP if a rule breaks. Captures again: full layer, he walks on it, plow mid-drive, plow
  stopped before him, the plow-meets-him sheet. One combined report for both changes.
- 2026-12-15 10:55 (Opus): rain bug root cause found and fixed. `Win::weather_deadline` (win/frame.rs) gave a 1/60 s tick always ahead of the clock; `App::new_events` redraws a deadline only once it has passed, so the weather never drew its own frames (it moved only with his 24 fps, flicker, blink, output). Reproduced with the exact click path (temporary click replay, isolated HOME, `--render-occluded` interactive run): 0 frames after he left, rain never spawned. Fix: `weather_tick(epoch, sky_at)` = first grid tick after the last step. Tests: `the_weather_tick_is_drawn_by_the_event_loop_60_times_a_second` (frame.rs), e2e `snow_e2e` (`just e2e-snow`: 1.2 fps before, 37.7 fps after in debug). Hook: `Win::snow_e2e(&mut app weather)` called from `App::add_win_with`; first window turns the app weather to Snow (first click goes Snow -> Clear), no config write; test `the_demo_hook_snows_like_the_button_and_the_presses_go_on_to_rain`. All temporary traces removed. NEXT: task 2 (45 pt).
- 2026-12-15 11:40 (Opus): task 2 done in code, specs and captures. PACKED_MAX_PT 43, SURFACE_MAX_PT 45.5 (full after ~15 min); plow scaled 2x (116 x 84 pt, blade 48, wheels 13, chute mouth 72, CAP_COLS 58); upper-pane threshold stays PLOW_TALL_PT (now 84) so he blocks on a full layer; unlit corner rises via `Sky::stand_lift` (win/wanderer.rs `wan_conditions`); puff quota unchanged; new tests `on_a_full_layer_he_still_stops_the_plow_and_only_an_upper_pane_does_not`, `the_corner_he_needs_unlit_rises_with_the_snow_under_his_standing_box`; specs D333-D335. NEXT: full verify (fmt, clippy x2, workspace tests, deny, bench in /private/tmp/ikiso/tgt).
- 2026-12-15 11:55 (Opus): verified. fmt ok; clippy (workspace, and inkterm-app e2e-hooks) ok; workspace tests 1998 passed, 0 failed, 50 ignored; cargo deny ok; `just e2e-snow` 35 fps debug, release binary hidden 43 fps (about 1 before the fix); bench-wanderer median 1.67% over 60 s (gate 1.5%, unchanged from before this task, load 1.7-3.9). Captures regenerated (incl. 9_rain_after_snow). Wanderer goldens untouched by this task. Left uncommitted.
- 2026-12-15 12:10 (Opus): owner report "rain fix does not work in the visible window" investigated with visible windows (isolated, release, `INKTERM_WANDERER_E2E=1 INKTERM_SNOW_E2E=25`, temporary state trace since removed). Visible, focused, not occluded, nothing else animating (`--no-flicker --cursor-blink off`, no wanderer): main 2a05fbd 69 frames in 14 s (deadline always ~15.6 ms ahead, CPU ~0.01 s/s, flakes frozen, rain never drawn); branch 861 frames in 14 s (61 fps), 25 pt layer, rain falls. With flicker and wanderer: main 845 frames / 18 s, branch 1836 / 24 s when kept in front. Both stop drawing while macOS reports the window occluded (unchanged gate, same on main); the demo window was launched in the background behind other windows (first frame only when brought forward) and was under Slack when checked. weather_tick kept (not reverted: evidence contradicts the premise); regression test extended with the old rule (never due). NEXT: owner/orchestrator decision.
- 2026-12-15 14:00 (Opus): fourth round. (2) Uneven cap done (D336): every layer gets a smooth deterministic relief of 0..4 pt per column (`relief`, three waves 20..60 pt from the window seed and the layer number, fixed while the layer lives, new with a fresh layer); `surface_max(i)` = 45.5 pt and `packed_max(i)` = 43 pt less it, used by `press`, `settle`, `slide`, `sow` and the new layer; the plow cap gets `cap_max(i)` (3 pt less up to 1 pt). New test `every_layer_has_a_smooth_relief_of_its_own_and_keeps_it`; growth, half-hour, sow and plow-cap tests follow the per-column limits. Captures add `2_full_layer_paper*` and whole-width `2_full_layer_strip` / `_paper_strip`. fmt, both clippy runs ok; workspace tests 1999 passed, 0 failed, 50 ignored. (1) "Rain visible but not falling" NOT fixed and NOT root-caused: the owner's exact path (release e2e-hooks build in a temp target dir, background `nohup`, isolated HOME with `[effects] weather = "rain"`, no flags, then `NSRunningApplication activateWithOptions`) showed falling rain on the first run (two captures 0.3 s apart differed, drops moved, CPU 1.12 -> 1.53 s over 3.5 s); CPU then stopped and the screen was found locked (`CGSSessionScreenIsLocked`) from 12:42 until at least 14:00, so no further visible test was possible. A window created while the screen is locked latches `no_drawable` (frame.rs `get_current_texture` -> Occluded) with `occluded` false and no `WindowEvent::Occluded` at all; recovery on unlock is untested. Suspect to check next with the screen unlocked: the `no_drawable` latch (frame.rs no-surface-texture branch + `skin_deadline` returning None) when no occlusion notification follows. System Events sees 0 windows for a raw (unbundled) binary process (the "window 1 invalid index"); a Dock AXPress on the `inkterm-trace` Dock item works as a real activation.
- 2026-12-15 14:15 (Opus): issue 1 fix (D337), owner direction via the orchestrator. Main has the same latch (main frame.rs:75 `skin_deadline` None while `no_drawable`, :906 sets it on a failed acquire, only `WindowEvent::Occluded` clears it). Now `skin_deadline` goes through `gated_deadline` (win/frame.rs, `FrameGate`, `DRAWABLE_RETRY` 250 ms): occluded still gives none, without a drawable the wanted deadline is kept but no sooner than 250 ms after the failed acquire (`Win::drawable_retry`), nothing wanted gives no retry; the bench (`--bench-hidden`, render_occluded) is ungated as before. Test `a_window_without_a_drawable_tries_again_and_resumes_the_weather`. fmt, clippy x2 ok; workspace tests 2000 passed, 0 failed, 50 ignored; bench-wanderer median 1.78% (rounds 1.79/1.79/1.78/1.72/1.60; gate 1.5%, pre-existing failure, screen locked, load 2.4 at start). `target/release/inkterm` rebuilt (release, e2e-hooks). Unlock proof left running: /private/tmp/ikv/{rain,snow} launched while the screen was locked (owner's background path; latched instances use ~0.3% CPU for the 4 Hz retry), watcher /private/tmp/ikv/watch.sh writes /private/tmp/ikv/proof/result.log and the PNGs after the unlock.
- 2026-12-15 (orchestrator, final): owner stopped the rain work. Rain-specific code reverted to main (fall_rain is main's again: no rain collisions with Father Frost or the plow; the two rain-splash test parts removed, D332 note). Rain in a visible window with default settings (flicker on) still does not fall on this branch: open for the next developer; suspects are listed in the 14:15 entry and the owner's report (snow moves, rain frozen, CPU flat). The frame-path changes (D333 weather tick, D337 drawable retry) stay because the snow behaviour the owner accepted depends on them.
