# Inkterm - Testing

`just check` is the offline gate: `cargo fmt --check`, `cargo clippy --workspace
--all-targets -- -D warnings` (pedantic, reviewed exceptions in `Cargo.toml`), `cargo test
--workspace`, T-ESC (`just esc`, needs `just setup` once), `cargo deny check licenses bans sources`. `just audit` runs the advisory
checks (network). Suites follow SPEC 10.

## Suites present in M0

| Suite | Where | Run | Notes |
|---|---|---|---|
| Unit tests of the look model | `crates/inkterm-render/src/model/*.rs`, `boxdraw.rs`, `text.rs` | `cargo test -p inkterm-render --lib` | colour math vs spec luminances, lamp formula vs the worked numbers of SPEC 3.5, follower without overshoot, flicker range, switch point and hysteresis, palette tone mapping and contrast guard, seeds, procedural glyph tiling |
| T-CONTRAST | `crates/inkterm-render/tests/t_contrast.rs` | `cargo test -p inkterm-render --test t_contrast -- --nocapture` | G1/G2 of SPEC 3.11 per cell from the model, Fresh/Seasoned/Worn/Clean, lamp and daylight themes, plain mode, presets "spec" and "ref", 100x30 at 1x and 2x: cursor at the centre, and the final scene after a snake sweep over the window (eased lamp, hysteresis history kept, cursor back at the centre); typing along a row never flips nearby cells; prints both contrast tables recorded in `docs/STACK.md` |
| T-CONTRAST model-vs-render | `crates/inkterm-render/tests/model_vs_render.rs` | `cargo test -p inkterm-render --test model_vs_render -- --nocapture` | renders through Metal into `Rgba16Float` and checks paper luminance at every cell centre against the model within 2% (four scenes); skips with a message if no Metal adapter exists |
| T-ESC | `just esc` (part of `just check`) | needs `just setup` once | esctest2 (pinned commit, `tools/esctest2/`) runs as the child of a PTY pane at 80x24 through the production path; harness `crates/inkterm-term/src/bin/esctest_harness.rs` (feature `esctest-harness`, DECRQCRA). Every test in `tests/esctest/known-good.txt` must pass; `known-fail.txt` holds the rest with a reason category; a known-fail test that starts passing is reported for promotion; a test in neither list fails the run. Missing `tools/esctest2` fails with "run just setup". Also checks with `cargo tree` that `inkterm-app` does not enable the feature (plus `tests/feature_guard.rs`). Regenerate lists: `just esc-lists`. Run 2026-11-16: 567 tests, 266 passed, 258 known failures, 43 not run (esctest's own xterm known bugs / VT level) |

Ignored, non-gating diagnostic: `t_contrast::diagnostic_fan_gates_at_every_cursor_position`
takes the minimum over every frame of the sweep (cursor next to the window edges). It is not a
SPEC 3.11 gate and fails with the vignette (see `docs/DEVIATIONS.md` D8 for the optional
change). Run it with `cargo test -p inkterm-render --test t_contrast -- --ignored --nocapture`.

## Suites of the terminal core (`inkterm-term`, M1)

| Suite | Where | Run | Notes |
|---|---|---|---|
| T-PRE unit | `crates/inkterm-term/src/preparse.rs` (tests module), `src/reports.rs`, `src/modes.rs`, `src/lines.rs`, `src/sys.rs` | `cargo test -p inkterm-term --lib` | consume list, combined `?...2026...h`, legacy DCS sync, DECRQSS/XTGETTCAP (never echo), OSC 7/133/1337, image discard, CAN/SUB, UTF-8 `U+00DB`/`U+015D`/CJK and lone `0x9B..0x9F` never C1, incomplete UTF-8 cut by a consumed sequence, kitty stack, env/login shell |
| T-PRE properties | `src/tests/preparse_props.rs` | same | any split (random cut points and byte-at-a-time) of mixed streams gives identical events and forwarded bytes; non-consumed input is byte-identical; random UTF-8 text is never C1, inside or outside a consumed OSC. 256 cases each; more with `PROPTEST_CASES=30000` (run 2026-11-16: green) |
| Line identity / T-SEED basis | `src/tests/line_identity.rs` | same | random tagged streams with wrapped lines, cursor moves, ED 2, ED 3, resizes of all three kinds (rows only, columns only, both) at scrollback 0, 3, 20, 10 000: tracker length equals the core's, ids unique and never reused, a tag's id is unchanged without reflow, the seed basis `hash(id, column, char)` of an unchanged tagged row is unchanged, prompt-mark anchors survive reflow unless the core changed that line's text and never move to another line. Plus a fixed case for a row shrink with the cursor above the bottom. Run 2026-11-16 with `PROPTEST_CASES=50000` (release): green |
| Engine (SEC-1, SEC-6, reports, modes) | `src/tests/engine.rs` | same | stream order of mixed core/own replies, XTVERSION, `CSI 16/14/18 t`, DECRQSS, unanswered title/icon/ENQ/DA3 reports, oversized title/OSC 8/OSC 52/APC dropped, kitty push flood (core panic path) bounded, `modifyOtherKeys`, 1016, 9, 47/1047, OSC 7/133 events and marks, marks evicted with their line, colour queries with the configured palette, synchronized output hold (nested BSU, 150 ms timeout, second ESU, resize ends it, snapshot held), damage rows, wide/combining/hyperlink cells, selection, search |
| PTY | `src/tests/pty.rs` | same | real children: output written just before exit is never lost (600 000 lines then exit, all in grid/history), output and exit status, FR-PTY-2 environment (no `ALACRITTY_WINDOW_ID`/`WINDOWID`), no inherited fds (SEC-11, lsof in the child), resize reaches the PTY (`stty size`), input order, replies reach the child (XTVERSION read back in raw mode), drop does not block on a child ignoring SIGHUP, a parser fault stops only its pane (SEC-6). Ignored, manual: `login_shell_starts_and_exits` (runs the user's login shell and rc files; run 2026-11-16: green) |
| T-REF upstream | `src/tests/ref_upstream.rs`, fixtures `tests/ref/upstream/` | same | 39 alacritty ref fixtures replayed through pre-parser -> processor -> wrapper -> core; the final grid must equal the recorded one (anonymous OSC 8 ids renumbered: they come from a process-global counter) |
| T-REF own | `crates/inkterm-term/tests/t_ref.rs`, streams `tests/ref/ours/`, snapshots `tests/snapshots/` | `cargo test -p inkterm-term --test t_ref` | 18 recordings through the public API; grid, history, attributes, cursor, modes, replies and events compared with `insta`. Update after an intended change: `INSTA_UPDATE=always cargo test -p inkterm-term --test t_ref`, then review the snapshot diff |
| T-BENCH (core) | `crates/inkterm-term/benches/snapshot.rs` | `cargo bench -p inkterm-term` | `snapshot_into` 200x60 (budget 0.3 ms) and parse throughput; results in docs/STACK.md "M1 terminal core decisions" |
| `esctest-harness` feature | `cargo clippy -p inkterm-term --all-targets --features esctest-harness` | - | DECRQCRA compiled only with the feature (`decrqca_only_with_the_harness_feature` checks both builds) |

## Suites of the renderer and application (M1)

| Suite | Where | Run | Notes |
|---|---|---|---|
| Text / fallback | `crates/inkterm-render/src/text.rs` (tests) | `cargo test -p inkterm-render --lib text` | cell metrics 18 x 38 px at 2x; unknown configured family skipped; box drawing, CJK and emoji found through the chain; emoji rasterises as a colour image no taller than a cell; `e` + U+0301 shaped as one cluster inside its cell; wide glyph centred in two cells; subpixel buckets |
| Atlas | `crates/inkterm-render/src/atlas.rs` (tests) | `cargo test -p inkterm-render --lib atlas` | pages grow on demand, then the LRU page is evicted, cleared and its entries dropped; a page used in the current frame is never the victim while an older page exists; more distinct glyphs than the pages hold in one frame is reported as overflow; oversized or malformed bitmaps are blank. `content.rs` tests: after evictions every glyph instance's atlas entry is still valid, and a >4-page frame sets `atlas_overflow` |
| Procedural glyphs | `crates/inkterm-render/src/boxdraw.rs` (tests) | `cargo test -p inkterm-render --lib boxdraw` | as M0, plus 2/3/4-segment dashes (light, heavy, both directions) with the solid line's row and tiling rhythm, rounded corners meeting `U+2500`/`U+2502` exactly at the cell edges, diagonals reaching their corners, half lines, every code point of `U+2500..257F` procedural; curly/dotted/dashed underline patterns |
| Snapshot conversion | `crates/inkterm-app/src/convert.rs` (tests) | `cargo test -p inkterm-app` | colour slots (ANSI, bright, dim -> faint, defaults), SGR bold/curly/reverse, wide and spacer cells, combining marks, DECSCUSR shapes and DECTCEM, damage clipping, hold-message placement never hides the last output, title sanitising (SEC-8) |
| Key / mouse glue | `crates/inkterm-app/src/keys.rs` (tests) | same | non-Latin character with the US physical letter, named keys, F13, keypad by physical code, Space, dead keys and bare modifiers send nothing, protocol and mouse-mode selection from the snapshot modes, wheel accumulation with direction reset |
| CLI | `crates/inkterm-app/src/cli.rs` (tests) | same | `-e` takes the rest of the line, measurement flags, errors |
| Logging | `crates/inkterm-app/src/logging.rs` (tests) | same | `INKTERM_LOG` levels; other crates' targets (winit, wgpu) capped at warn unless `trace` (SEC-10); log directory `0700` and file `0600`, a wider file is tightened on open |
| Model vs render | `crates/inkterm-render/tests/model_vs_render.rs` | as M0 | unchanged, runs through the new damage-driven content path |

### M1 smoke scenes (scripted, no keyboard needed)

`just shots-m1` runs three scripted scenes as the pane command and writes the window through
`--shot-after MS PNG` (rendered by the same renderer into an offscreen target):

| Image | Script | Shows |
|---|---|---|
| `docs/m1/shell.png` | `tests/tools/m1/shell.sh` | prompt and real commands: `TERM`/`COLORTERM`/`TERM_PROGRAM` (FR-PTY-2), `stty size` and `tput cols/lines` = 24 x 80 (FR-PTY-3), `ls -l`, bold colour |
| `docs/m1/colors.png` | `tests/tools/m1/colors.sh` | 16 colours fg/bg, 256-colour cube and grey ramp as washes, truecolor ramp, bold/faint/italic/bold-italic/reverse/strike/hidden, single/double/curly/dotted/dashed underline, SGR 58 underline colour, combining mark, Cyrillic, Greek, CJK (wide), colour emoji, hollow cursor of an unfocused window |
| `docs/m1/boxdraw.png` | `tests/tools/m1/boxdraw.sh` (`--cols 100 --rows 26`) | the full `U+2500..257F` table, spaced and joined; rounded, dashed (3/4/2 segments, heavy) and double boxes; diagonals and half lines; block elements, eighths, braille, sextants, Powerline separators |

Run on 2026-11-16 (screen locked, `--render-occluded`): all three written and inspected. Also
run by hand the same way: `vim -u NONE -N -c 'syntax on' -c 'set number laststatus=2
cursorline'` on a source file (alternate screen, syntax colours, status line, cursor line
underline; screenshot inspected, not committed) and `top -l 0` (runs, exit 0). `htop` is not
installed on the build machine.

### Measurements

- Throughput: `just bench-cat --render-occluded` (docs/PERF.md "M1").
- Idle frames: `INKTERM_LOG=debug target/release/inkterm --render-occluded --exit-after 8000`,
  then count `frame` lines with `+3.000s` or later in `~/Library/Logs/Inkterm/inkterm.log`
  (docs/PERF.md "M1").

### Not verified in M1 (no unlocked display during the build)

Typing into the window (legacy encoder through winit, Option as Meta, Ctrl on a non-Latin
layout, IME commit), live resize while `yes` runs, wheel scrollback and alternate-screen
arrows with a real mouse, focus reporting, Cmd+Q, ScaleFactorChanged between displays, and
the visible (non-occluded) present path. Each is covered by unit tests of the mapping code
only; the manual matrix is still to be run at the M1 review.

## vttest (M1 acceptance "vttest sections 1, 2, 8 match expected")

`just vttest` (needs `vttest`, Homebrew 2.7 / 20251205; not in `just check`) runs
`crates/inkterm-term/tests/vttest.rs`: vttest is the child of a PTY pane at 80x24 (production
path, `Terminal::spawn`), the menu keys are typed through `write_input`, and every screen that
waits for <RETURN> is captured as text once output is quiet for 400 ms. The 35 snapshots
(`tests/snapshots/vttest__vttest_s{1,2,8}_NN.snap`) were checked by hand on 2026-11-16 against
the expectation vttest prints on each screen. Result: 26 screens pass, 9 differ (all 132-column mode, D38). Rendered screens (app `--shot-after`, replaying
a `script(1)` recording of vttest's output): `docs/m1/vttest-s1-cursor-frame.png`,
`vttest-s2-tabs.png`, `vttest-s2-sgr.png`, `vttest-s8-delete-char.png`.

| Section / screen | Verdict |
|---|---|
| 1.01 border of `*`/`+`, frame of E's (80 col) | pass |
| 1.02 same in 132-column mode | differs: 132-column switching (DECCOLM) is not supported (D38), text wraps at 80 |
| 1.03 autowrap with control characters (80 col) | pass (letters in order on both margins) |
| 1.04 the same in 132-column mode | differs: DECCOLM is not supported (D38); the screen is drawn at 80 columns (the letters still line up, but it is not the 132-column test) |
| 1.05 control characters inside ESC sequences | pass (four identical lines) |
| 1.06 leading zeros in ESC sequences | pass |
| 2.01 wrap-around mode (three lines of `*`) | pass |
| 2.02 tab setting/resetting | pass (two identical lines) |
| 2.03, 2.05 132-column light / dark | differs: DECCOLM (D38) |
| 2.04, 2.06 80-column light / dark | pass; the DECSCNM ("light background") screens are drawn inverted (renderer XORs reverse per cell, D37) |
| 2.07-2.10 soft / jump scroll in regions | pass (final states consistent: region [12..13] and [1..24]) |
| 2.11, 2.12 origin mode | pass (lines at the stated bottom / top) |
| 2.13, 2.14 graphic rendition pattern | pass (text and attributes; blink drawn steady per FR-VT-1). `vttest-s2-sgr.png` is 2.14 (DECSCNM set), drawn inverted. Re-taken after the renderer fix (strokes on reversed cells are knocked out; the cursor on a reversed cell is drawn inverted; regression tests in `crates/inkterm-render/src/content.rs`): underlines and the cursor are visible. Reproduce with `target/release/inkterm --render-occluded --shot-after 9000 docs/m1/vttest-s2-sgr.png -e python3 tests/tools/m1/vttest-s2-sgr.py` (drives vttest to 2.14) |
| 2.15 save/restore cursor | pass (5 x 4 A's, ten characters of each flavour) |
| 8.01-8.07 accordion (IL/DL), insert mode, delete character, staggered DCH, ANSI ICH (80 col) | pass |
| 8.08-8.12 the same tests in 132-column mode | differ: DECCOLM (D38; screens assume 132 columns) |
| 8.13, 8.14 staggered DCH and ICH after returning to 80 columns | pass |

## Suites of the skin (M2)

| Suite | Where | Run | Notes |
|---|---|---|---|
| T-GOLD | `crates/inkterm-render/tests/t_gold.rs`, goldens `tests/golden/*.png` | `cargo test -p inkterm-render --test t_gold -- --nocapture` | 20 scenes rendered headless through Metal (pass A + pass B into `Rgba8Unorm`, sRGB encode and dither as on screen) with the look state from `skin::Skin` (the app's code), flicker frozen at 1.0, animations snapped, fixed 48x12 grid at 1x (one scene at 2x), bundled Courier Prime: default (Fresh), default_2x, style_seasoned/worn/clean, daylight, plain, plain_daylight, ref_preset, increase_contrast, colors_ink, colors_exact, boxdraw, wide_emoji, reading_mode, cursor_block/underline/bar, cursor_unfocused (hollow, 70% blur dim), cursor_on_reverse, fan_default, fan_desk_margin, bottom_strict, bottom_desk_margin, bottom_cursor_corner (25 scenes). Tolerance: per-channel delta <= 2 on >= 99.9% of pixels. On a mismatch the actual image and a difference map go to `target/golden-diff/`. **Update after an intended change:** `INKTERM_UPDATE_GOLDEN=1 cargo test -p inkterm-render --test t_gold`, then review every changed PNG. Also: rendering the same scene twice is pixel-identical; the full-width `U+2500` line of the box scene has no lighter pixel at any cell edge (1x and 2x, M2 acceptance "tiles with no gaps"). The wide/emoji scene uses macOS system fonts (D50). Selection, search, split spill and images are added in M3-M5. Skips with a message without a Metal adapter |
| T-CONTRAST (M2 additions) | `crates/inkterm-render/tests/t_contrast.rs`, `tests/model_vs_render.rs` | as M0 | unchanged gates for both presets (still the gate; numbers in docs/STACK.md unchanged by M2), plus "Increase contrast": `light >= 0.40`, no emissive cell, dark ink >= 4.5:1 on every cell, both presets, cursor at the centre and in two corners. Model-vs-render: 2% at every cell centre (four scenes, worst 0.09%) plus every 7th pixel of the pixel row through the lamp origin at 1x (regression for the Metal `atan2` fan bug, docs/STACK.md "M2 skin decisions") |
| T-SEED | `crates/inkterm-app/src/convert.rs` (`tests::t_seed`) | `cargo test -p inkterm-app t_seed`; more cases with `PROPTEST_CASES=3000` (release) | property test through the production path (headless `Terminal` -> snapshot -> `row_into` -> `GridRow::seed`, the function pass A uses): random tagged lines with SGR attributes; after redraw, output scroll, viewport scroll back, row-only resize (no reflow), scroll back after it and resize back, every tagged line has exactly the seeds it had when first shown. 256 cases by default; run 2026-11-16 with 3000 cases: green |
| Skin state | `crates/inkterm-render/src/skin.rs` (tests) | `cargo test -p inkterm-render --lib skin -- --nocapture` | lamp path while typing (one column every 60-140 ms, stepped at 120 Hz): continuous (< one cell per frame), monotone, never past the cursor, no crossfade, settles; backspace reversal never passes the new target; long jump and reduced-motion crossfades; settles within 200 frames of a one-cell move and then reports no animation; ink-state map while typing with the eased lamp: no cell of the cursor row within 20 columns flips and no cell flips twice within 200 ms; focus dim to 0.70 and reading-mode ease; strikes 60% -> 100% over 60 ms, last 32 cells, none in plain mode; prints the settle time of both `follow_ms` readings (D40) |
| Lamp and ink model (M2 additions) | `src/model/lamp.rs`, `src/model/ink.rs` (tests) | `cargo test -p inkterm-render --lib` | row-wise lamp evaluation equals the point formula (1e-5) for a pose, a crossfade and reading mode; threshold decisions equal the contrast decisions at every `light * v` step; ink states move with their line ids on scroll |
| Look proposals (D52-D54) | `crates/inkterm-render/tests/t_contrast.rs`, `src/text.rs` (tests), `src/skin.rs` (tests) | `cargo test -p inkterm-render --test t_contrast -- --nocapture` | `lamp_candidates_a_and_b` (gate): every gate for candidates a (45 / band 3.0) and b (56 / band 2.0), typing flips nothing within 10 columns and no cell twice; `proposal_half_angle_45` (gate): every gate at 45; printed diagnostics `diagnostic_rows_above_while_typing` (flip counts per half angle / drop / core / band) and `proposal_shadow_gate_4_5`, `proposal_shadow_gate_without_switch` (G1 outside the fan per ambient / emissive Y / vignette); `text::weights_use_real_faces_and_synthesise_the_rest`; `skin::point_target_equals_its_cell`. Images: `just shots-m2-proposals` (`docs/m2/lamp-half45.png`, `lamp-candidates.png`, `shadow-legibility.png`, `font-weights.png`) |
| Soft lamp, async map (D55, D56) | `src/model/lamp.rs`, `src/skin.rs`, `tests/model_vs_render.rs`, `tests/t_contrast.rs` | `cargo test -p inkterm-render` | `soft_lamp_has_no_kink_at_the_lamp_row`; two soft scenes in model-vs-render; spec soft and candidates a/b with and without soft in `lamp_candidates_a_and_b`; `async_map_job_equals_the_synchronous_update_and_drops_stale_results`. Image `docs/m2/lamp-soft.png` (`just shots-m2-proposals`) |
| Cursor blink (D57) | `crates/inkterm-render/src/model/blink.rs`, `src/content.rs`; `crates/inkterm-app/src/convert.rs`, `src/cli.rs`; `crates/inkterm-term/src/tests/engine.rs` | `cargo test -p inkterm-render --lib blink`, `cargo test -p inkterm-app blink`, `cargo test -p inkterm-term cursor_blink` | State machine with a frozen clock: default blinks (500 ms hold, 600 ms off / on), every deadline lands on a phase change and no extra update changes anything, typing shows the cursor at once and pauses, idle timeout (optional, default none) ends with the cursor on and no deadline, unfocused / hidden / occluded / Reduce motion steady and visible, application request overrides `cursor.blink` both ways. Cell level: a blink phase rebuilds no row, only the I-beam instance comes and goes. End to end (headless `Terminal` -> snapshot -> inputs -> overlay): DECSCUSR 0-6, RIS, mode 12 set / reset (including `cnorm` on the default cursor) and the phase sequence of the guide cursor, steady hollow when unfocused. Not covered by T-GOLD (a blink phase is the existing cursor goldens with and without the overlay) |
| Interaction pulled forward (D58) | `crates/inkterm-app/src/paste.rs`, `src/select.rs`, `src/convert.rs`, `src/cli.rs`; `crates/inkterm-term/src/tests/engine.rs` | `cargo test -p inkterm-app`, `cargo test -p inkterm-term --lib` | Paste: bracketed wrapping, C0/C1 stripping (ESC, the end marker, BEL, NUL, DEL, C1 CSI), TAB/LF/CR kept, unbracketed single line sent, multi-line and CR refused, empty refused; dropped paths shell-escaped. Selection: click counting (single / double / triple, cycle, timeout, other cell), cell side, auto-scroll direction; viewport spans for the highlighter (multi-row, clipped select-all); word selection with SPEC 7 separators; line selection joins wrapped lines and trims trailing spaces. Engine: `clear_history` (Cmd+K) drops history and keeps the screen, `jump_to_prompt` moves between OSC 133 `A` marks and reports `false` without marks. CLI: 100x30, copy-on-select, bell and `--select` flags. Screenshot of the highlighter: `docs/m2/selection.png` (`target/release/inkterm --render-occluded --focus on --cols 60 --rows 12 --select 1,6-3,14 --shot-after 2500 docs/m2/selection.png -e /bin/sh -c 'printf ...; sleep 10'`; `--select R1,C1-R2,C2` selects viewport cells before the shot). Not automated (needs a person at the keyboard and mouse): drag gestures, NSAlert on close, NSBeep, Dock bounce, key repeat without the accent chooser, pointer hiding, IME candidate position, font zoom, fullscreen |
| Bottom lamp model (SPEC 3.3.2 / 3.3.3) | `crates/inkterm-render/tests/t_contrast.rs` (`bottom_gates_everywhere`), `tests/model_vs_render.rs`, `tests/t_gold.rs`, `src/skin.rs` (`bottom_model_fixture_rests_in_the_padding_and_follows_x_only`), `crates/inkterm-app/src/cli.rs` | `cargo test -p inkterm-render` | Default (no floor, Q17): relaxed regression floors G1 1.80, G2 1.80 (Worn 1.70) with the worst cells printed and no ink flips (`bottom_relaxed_gates`); strict gates (`--lamp-gates strict`) G1 >= 7, G2 >= 4.5 (Worn 3.0) on every cell with zero emissive cells: cursor centre and four corners, reading mode, fixture carried over the window; prints the computed floor and per-style minima with their cells (docs/STACK.md). Model-vs-render with floor and tint (four bottom scenes). Goldens: every lamp-lit scene re-rendered for the bottom model (margin 0, I-beam, fixture), new `fan_default`, `fan_desk_margin`, `bottom_floor_off`, `bottom_desk_margin`, `bottom_cursor_corner`. Skin: fixture rests in the bottom padding, typing down the page never moves it vertically, band follows the row, clamp at the first / last column, carry hook detaches 1.5 cell heights below the pointer and returns. The fan tests (`spec` rows of T-CONTRAST, D52 candidates, kink test, crossfade) now set `lamp.model = fan` explicitly. Comparison images: `tests/tools/bottom/compare.sh` -> `docs/reference/compare-bottom-mock9.png` and `-closeup.png`; sampled dE against the mock in docs/STACK.md "Mock match" |
| Cursor shapes, look flags | `crates/inkterm-app/src/convert.rs`, `src/cli.rs`; `crates/inkterm-term/src/tests/engine.rs` | `cargo test -p inkterm-app`, `-p inkterm-term` | DECSCUSR 1-6 honoured, DECSCUSR 0 gives the skin (guide / classic), hidden cursor; `cursor_style_requested` follows DECSCUSR and RIS; CLI look flags, `INKTERM_LOOK_PRESET` and its override |

### M2 screenshots (`just shots-m2`)

Rendered by the app (`--render-occluded --focus on --shot-after`), scripted scenes in
`tests/tools/m2/`; run 2026-11-16 on a locked screen and inspected:

| Image | Scene |
|---|---|
| `docs/m2/lamp-shell.png` | shell session with SGR attributes, then a command typed one key every 60 ms; the lamp follows the type-guide cursor |
| `docs/m2/lamp-vim-colors.png`, `lamp-vim-colors-exact.png` | `vim` with `termguicolors` and the `retrobox` scheme, `colors.mode` ink and exact |
| `docs/m2/daylight.png`, `plain.png` | the shell scene in the daylight theme and in plain mode |
| `docs/m2/reading-mode.png` | a full-screen program that hides the cursor: reading mode after 500 ms |
| `docs/m2/cursor-guide.png` | the type-guide cursor at 40 pt, cropped and enlarged 2x |
| `docs/reference/compare-m2-ref8.png` (git-ignored) | reference screenshot 8 next to `lamp-shell.png` |

### M2 measurements

`tests/tools/m2/perf.sh` drives full-screen redraws, typing and an idle prompt; frame times
come from the debug log (`INKTERM_LOG=debug`, `frame=` lines with `pass_a_us`, `pass_b_us`,
`map_us`, `animating`). Idle CPU with `ps -o time` over 30 s. Commands and results in
docs/PERF.md "M2".

### Not verified in M2 (no unlocked, awake display with a person at the keyboard)

Typing into a visible window and judging the lamp motion by eye (the motion is covered by
the skin unit tests and the scripted typing scene only), the Cmd+L / Cmd+Shift+L /
Cmd+Shift+P shortcuts (code path shared with the CLI flags, not pressed), live changes of the
macOS "Reduce motion" / "Increase contrast" settings (observer registered, not toggled; the
effects are covered by the flags and tests), `--follow-system` with a live appearance change,
window blur dim on a real focus change, `htop` (not installed), `tmux`/`mc` box drawing in a
live session (covered by the golden box scene and the M1 box-drawing screenshot).

## Prototype checks

- `just shots` regenerates `docs/m0/*.png` and the git-ignored reference comparisons.
- The window path can be driven without a keyboard:
  `cargo run --release -p inkterm-render --example proto -- --keys Up,Left,1,2,3,4,T,T,P,P,F,F,L,L,R,R,F2,F1,0,0,[,],-,=,comma,.,;,',z,x,c,v,b,n,q,w,j,k,u,i,y,o,g,h,5,6,m,Home,End,S,Esc`
  replays every live key through the same handler, renders frames in between and saves a
  screenshot to `target/proto-shots/`. Run on 2026-11-16: every key changed the expected
  parameter (stdout log), screenshot saved, exit 0.

## Manual matrix records

None yet (first manual matrices are at M1 / M2).

## T-KEY

Plain table tests (no snapshots) for `inkterm-input`; expected bytes are built in the tests
from the xterm "Control Sequences" document (sections "PC-Style Function Keys", "Mouse
Tracking" with "Extended coordinates"), each table citing its section, plus hand-written
literal strings as anchors. Run with `cargo test -p inkterm-input`.

| File | Covers | Combinations |
|---|---|---|
| `crates/inkterm-input/tests/t_key.rs` | legacy encoder: Enter, Tab, Backspace, Escape, arrows, Home/End, Insert/Delete, PageUp/PageDown, F1-F24, 18 keypad keys, 48 US-layout character keys; every modifier set (Shift, Ctrl, left/right Option, Cmd) x `option_as_meta` none/left/right/both x DECCKM x DECKPAM x press/repeat/release; composed and non-Latin text, Ctrl with the physical US/ANSI letter (`physical_base`); Cmd and release send nothing; modifyOtherKeys/kitty dispatch falls back to legacy until M3 | 110 592 generated + 65 literal |
| `crates/inkterm-input/tests/t_mouse.rs` | mouse modes 9/1000/1002/1003 x encodings default/1005/1006/1016 x press/release/motion of 9 buttons (incl. wheel 64-67, buttons 128/129) and bare motion x every modifier set x positions at the 223 and 2015 limits; wheel routing (report / alt-screen arrows / scrollback); 3 arrow keys per notch under DECCKM on and off | 157 696 generated + 18 literal |

Encoding decisions pinned by these tables:

- Option on keys with a modifier parameter (cursor, editing, function, application-keypad keys)
  reports Alt for either Option key, whatever `option_as_meta` says (as xterm and
  alacritty): Option+Left is `CSI 1 ; 3 D` with the left or the right Option. Only text and
  Enter/Tab/Shift+Tab/Backspace/Escape follow `option_as_meta` (ESC prefix for the Meta side, composed
  text for the other). The expectation is written from the ctlseqs parameter table, not from
  the encoder's rule.
- Shift+Tab sends bare `CSI Z` whatever else is held (Ctrl too), ESC-prefixed for a Meta
  Option, as legacy xterm (input.c, `XK_ISO_Left_Tab`); the parameterised `CSI 1 ; m Z` is
  left to the M3 modifyOtherKeys / kitty encoders.
- Mouse positions beyond the encoding limit (223 default, 2015 UTF-8) drop the event, as
  alacritty does; xterm clamps and sends a NUL past-end byte instead.

The kitty and modifyOtherKeys tables (from the kitty protocol spec and xterm's
modifyOtherKeys description) are added with those encoders in M3.

## Temporary comparison shortcuts (until the M4 quick bar and menus)

So the owner can compare looks live without command-line flags. All use Cmd+Option+Shift so
they do not collide with Cmd+S (export), Cmd+0 / Cmd+= / Cmd+- (zoom) or Cmd+1..9 (tabs):

| Keys | Action |
|---|---|
| Cmd+Option+Shift+M | lamp model: bottom <-> fan |
| Cmd+Option+Shift+G | bottom gates: mock -> midway -> strict -> mock (the light floor follows) |
| Cmd+Option+Shift+B | cursor blink on / off |
| Cmd+Option+Shift+S | soft lamp on / off (fan model, D55) |
| Cmd+Option+Shift+1 / 2 / 9 / 0 | fan cone candidate a / b / spec / default (D52) |

Plus the existing Cmd+L (lamp), Cmd+Shift+L (theme), Cmd+Shift+P (plain mode). Every Cmd
shortcut is resolved by `keys::shortcut_char` (the layout's Latin character, else the US
position of the physical key: Russian and other non-Latin layouts, Option-produced characters)
and `shortcuts::resolve`; `shortcuts::tests::every_binding_resolves_on_every_layout` checks the
whole table on US, Azerbaijani, Turkish-Q and Russian layouts, including the Option-produced
characters; `non_shortcuts_stay_unbound` adds Cmd+Shift+= (base `+`) and AZERTY Cmd+0 (base
`a` grave, physical fallback). Cmd+L in plain mode leaves plain mode with the lamp on, and
every lamp, theme or plain-mode toggle shows a short notice on the last row
(`cmd_l_from_every_state_gives_a_visible_lamp_change`). Every Cmd key is logged at debug level
(`cmd shortcut`, with the logical and physical key). Each change is logged (`lamp model`,
`bottom gates` with the floor, `cursor blink`). Not tested with a
keyboard in this session (no person at the display); `cargo test -p inkterm-app` covers the
option parsing only.
