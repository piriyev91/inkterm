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

## Suites of the terminal core (`inkterm-term`, M3)

| Suite | Where | Run | Notes |
|---|---|---|---|
| M3 protocols | `crates/inkterm-term/tests/m3_protocols.rs` | `cargo test -p inkterm-term --test m3_protocols` | OSC 52: `c`/`p`/`s`/empty selector all to the system clipboard, `osc52_max_bytes`, 512 KiB write and the exact 786 432-byte default boundary, invalid base64 / UTF-8 / selector ignored, write disabled, read as an event answered only through `answer_clipboard_load` (declined, read turned off). OSC 8 id/URI in `Snapshot::hyperlinks`, URI 2083 / id 250 limits; URL detection over a wrapped row with its cell range, a URL followed by 100 KiB of `]` (regression: was quadratic, now under 100 ms release / 500 ms debug), detection overlapping an OSC 8 run skipped, scheme list, `file://` local host only, OSC 8 with a disallowed scheme. OSC 4/10/11/12 queries with `set_palette`, overrides, 104 (one / all) and 110/111/112 resets, 256-colour cube. Focus reports with 1004 only; mouse modes 9/1000/1002/1003 and encodings 1005/1006/1016. Search: literal vs regex, case toggle, matches spanning wrapped rows (absolute line ids), next/previous wrap with the counter, focus and counter stable while new output scrolls the matches into history |

## T-SEC (core items available at M3)

One test per SEC item the core enforces, through the public API:
`crates/inkterm-term/tests/t_sec.rs`, run with `cargo test -p inkterm-term --test t_sec`.
App-side items (SEC-3 paste sanitising, SEC-7 no network, SEC-9 secure keyboard entry, SEC-10
file modes) and SEC-5 images (M5) are tested in their crates when they land.

| Test | SEC item | Checks |
|---|---|---|
| `sec1_title_report_is_unanswered` | SEC-1 | after setting a title and icon: `CSI 21 t`, `CSI 20 t`, ENQ, DA3 give no bytes; DECRQSS and XTGETTCAP of unknown names reply "invalid" without echo |
| `sec2_osc52_read_denied_by_default` | SEC-2 | `OSC 52 ; c ; ?` and `; p ; ?` produce no reply and no request event with the default config; a later `answer_clipboard_load` writes nothing |
| `sec2_osc52_write_limit_and_invalid_base64` | SEC-2 | writes over `osc52_max_bytes` and invalid base64 give no clipboard event |
| `sec4_link_scheme_filter` | SEC-4, SEC-6 | `check_link`: allowed `http`/`https`/`mailto`/`file`, refused `javascript:`, `ftp`, custom schemes, hostless `http:`, whitespace and control characters, remote `file://` hosts, relative `file:`, URIs over 2083 bytes, `file` when not in the scheme list |
| `sec6_oversize_osc_and_dcs_are_dropped` | SEC-6 | title over 4096 bytes, OSC 52 and an unknown OSC over 1 MiB, DECRQSS over its limit (no echo), a 2 MiB sixel DCS: all dropped, no panic, the text after each prints |
| `sec6_hyperlink_limits` | SEC-6 | OSC 8 URI of 2084+ bytes and id of 251 bytes start no link (snapshot and link detection) |
| `sec8_title_and_notification_text_is_sanitised` | SEC-8 | title events carry no bidi override; `sanitize_text` removes C0/C1 controls and bidi override / isolate characters and caps the length |

Older SEC-1 / SEC-6 checks remain in `src/tests/engine.rs` (`sec1_unanswered_reports`,
`sec6_oversized_strings_are_dropped_without_panic`) and the pre-parser unit tests.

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
| T-GOLD | `crates/inkterm-render/tests/t_gold.rs`, goldens `tests/golden/*.png` | `cargo test -p inkterm-render --test t_gold -- --nocapture` | 27 scenes in `t_gold.rs` (33 goldens in `tests/golden/` with the six M4 multi-pane scenes of `t_multipane.rs`, below) rendered headless through Metal (pass A + pass B into `Rgba8Unorm`, sRGB encode and dither as on screen) with the look state from `skin::Skin` (the app's code), flicker frozen at 1.0, animations snapped, fixed 48x12 grid at 1x (one scene at 2x), bundled Courier Prime: default (Fresh), default_2x, style_seasoned/worn/clean, daylight, plain, plain_daylight, ref_preset, increase_contrast, colors_ink, colors_exact, boxdraw, wide_emoji, reading_mode, cursor_block/underline/bar, cursor_unfocused (hollow, 70% blur dim), cursor_on_reverse, fan_default, fan_desk_margin, bottom_strict, bottom_desk_margin, bottom_cursor_corner, carried, carried_fan (27 scenes; the last two are listed under T-LAMP). Tolerance: per-channel delta <= 2 on >= 99.9% of pixels. On a mismatch the actual image and a difference map go to `target/golden-diff/`. **Update after an intended change:** `INKTERM_UPDATE_GOLDEN=1 cargo test -p inkterm-render --test t_gold`, then review every changed PNG. Also: rendering the same scene twice is pixel-identical; the full-width `U+2500` line of the box scene has no lighter pixel at any cell edge (1x and 2x, M2 acceptance "tiles with no gaps"). The wide/emoji scene uses macOS system fonts (D50). Selection, search, split spill and images are added in M3-M5. Skips with a message without a Metal adapter |
| T-CONTRAST (M2 additions) | `crates/inkterm-render/tests/t_contrast.rs`, `tests/model_vs_render.rs` | as M0 | unchanged gates for both presets (still the gate; numbers in docs/STACK.md unchanged by M2), plus "Increase contrast": `light >= 0.40`, no emissive cell, dark ink >= 4.5:1 on every cell, both presets, cursor at the centre and in two corners. Model-vs-render: 2% at every cell centre (four scenes, worst 0.09%) plus every 7th pixel of the pixel row through the lamp origin at 1x (regression for the Metal `atan2` fan bug, docs/STACK.md "M2 skin decisions") |
| T-SEED | `crates/inkterm-app/src/convert.rs` (`tests::t_seed`) | `cargo test -p inkterm-app t_seed`; more cases with `PROPTEST_CASES=3000` (release) | property test through the production path (headless `Terminal` -> snapshot -> `row_into` -> `GridRow::seed`, the function pass A uses): random tagged lines with SGR attributes; after redraw, output scroll, viewport scroll back, row-only resize (no reflow), scroll back after it and resize back, every tagged line has exactly the seeds it had when first shown. 256 cases by default; run 2026-11-16 with 3000 cases: green |
| Skin state | `crates/inkterm-render/src/skin.rs` (tests) | `cargo test -p inkterm-render --lib skin -- --nocapture` | lamp path while typing (one column every 60-140 ms, stepped at 120 Hz): continuous (< one cell per frame), monotone, never past the cursor, no crossfade, settles; backspace reversal never passes the new target; long jump and reduced-motion crossfades; settles within 200 frames of a one-cell move and then reports no animation; ink-state map while typing with the eased lamp: no cell of the cursor row within 20 columns flips and no cell flips twice within 200 ms; focus dim to 0.70 and reading-mode ease; strikes 60% -> 100% over 60 ms, last 32 cells, none in plain mode; prints the settle time of both `follow_ms` readings (D40) |
| Lamp and ink model (M2 additions) | `src/model/lamp.rs`, `src/model/ink.rs` (tests) | `cargo test -p inkterm-render --lib` | row-wise lamp evaluation equals the point formula (1e-5) for a pose, a crossfade and reading mode; threshold decisions equal the contrast decisions at every `light * v` step; ink states move with their line ids on scroll |
| Look proposals (D52-D54) | `crates/inkterm-render/tests/t_contrast.rs`, `src/text.rs` (tests), `src/skin.rs` (tests) | `cargo test -p inkterm-render --test t_contrast -- --nocapture` | `lamp_candidates_a_and_b` (gate): every gate for candidates a (45 / band 3.0) and b (56 / band 2.0), typing flips nothing within 10 columns and no cell twice; `proposal_half_angle_45` (gate): every gate at 45; printed diagnostics `diagnostic_rows_above_while_typing` (flip counts per half angle / drop / core / band) and `proposal_shadow_gate_4_5`, `proposal_shadow_gate_without_switch` (G1 outside the fan per ambient / emissive Y / vignette); `text::weights_use_real_faces_and_synthesise_the_rest`; `skin::point_target_equals_its_cell`. Images: `just shots-m2-proposals` (`docs/m2/lamp-half45.png`, `lamp-candidates.png`, `shadow-legibility.png`, `font-weights.png`) |
| Soft lamp, async map (D55, D56) | `src/model/lamp.rs`, `src/skin.rs`, `tests/model_vs_render.rs`, `tests/t_contrast.rs` | `cargo test -p inkterm-render` | `soft_lamp_has_no_kink_at_the_lamp_row`; two soft scenes in model-vs-render; spec soft and candidates a/b with and without soft in `lamp_candidates_a_and_b`; `async_map_job_equals_the_synchronous_update_and_drops_stale_results`. Image `docs/m2/lamp-soft.png` (`just shots-m2-proposals`) |
| Cursor blink (D57) | `crates/inkterm-render/src/model/blink.rs`, `src/content.rs`; `crates/inkterm-app/src/convert.rs`, `src/cli.rs`; `crates/inkterm-term/src/tests/engine.rs` | `cargo test -p inkterm-render --lib blink`, `cargo test -p inkterm-app blink`, `cargo test -p inkterm-term cursor_blink` | State machine with a frozen clock: default blinks (500 ms hold, 600 ms off / on), every deadline lands on a phase change and no extra update changes anything, typing shows the cursor at once and pauses, idle timeout (optional, default none) ends with the cursor on and no deadline, unfocused / hidden / occluded / Reduce motion steady and visible, application request overrides `cursor.blink` both ways. Cell level: a blink phase rebuilds no row, only the I-beam instance comes and goes. End to end (headless `Terminal` -> snapshot -> inputs -> overlay): DECSCUSR 0-6, RIS, mode 12 set / reset (including `cnorm` on the default cursor) and the phase sequence of the guide cursor, steady hollow when unfocused. Not covered by T-GOLD (a blink phase is the existing cursor goldens with and without the overlay) |
| Interaction pulled forward (D58) | `crates/inkterm-app/src/paste.rs`, `src/select.rs`, `src/convert.rs`, `src/cli.rs`; `crates/inkterm-term/src/tests/engine.rs` | `cargo test -p inkterm-app`, `cargo test -p inkterm-term --lib` | Paste: bracketed wrapping, C0/C1 stripping (ESC, the end marker, BEL, NUL, DEL, C1 CSI), TAB/LF/CR kept, unbracketed single line sent, multi-line and CR refused, empty refused; dropped paths shell-escaped. Selection: click counting (single / double / triple, cycle, timeout, other cell), cell side, auto-scroll direction; viewport spans for the highlighter (multi-row, clipped select-all); word selection with SPEC 7 separators; line selection joins wrapped lines and trims trailing spaces. Engine: `clear_history` (Cmd+K) drops history and keeps the screen, `jump_to_prompt` moves between OSC 133 `A` marks and reports `false` without marks. CLI: 100x30, copy-on-select, bell and `--select` flags. Screenshot of the highlighter: `docs/m2/selection.png` (`target/release/inkterm --render-occluded --focus on --cols 60 --rows 12 --select 1,6-3,14 --shot-after 2500 docs/m2/selection.png -e /bin/sh -c 'printf ...; sleep 10'`; `--select R1,C1-R2,C2` selects viewport cells before the shot). Not automated (needs a person at the keyboard and mouse): drag gestures, NSAlert on close, NSBeep, Dock bounce, key repeat without the accent chooser, pointer hiding, IME candidate position, font zoom, fullscreen |
| Bottom lamp model (SPEC 3.3.2 / 3.3.3) | `crates/inkterm-render/tests/t_contrast.rs` (`bottom_gates_everywhere`), `tests/model_vs_render.rs`, `tests/t_gold.rs`, `src/skin.rs` (`bottom_model_fixture_rests_in_the_padding_and_follows_x_only`), `crates/inkterm-app/src/cli.rs` | `cargo test -p inkterm-render` | Default (no floor, Q17): relaxed regression floors G1 1.80, G2 1.80 (Worn 1.70) with the worst cells printed and no ink flips (`bottom_relaxed_gates`); strict gates (`--lamp-gates strict`) G1 >= 7, G2 >= 4.5 (Worn 3.0) on every cell with zero emissive cells: cursor centre and four corners, reading mode, fixture carried over the window; prints the computed floor and per-style minima with their cells (docs/STACK.md). Model-vs-render with floor and tint (four bottom scenes). Goldens: every lamp-lit scene re-rendered for the bottom model (margin 0, I-beam, fixture), new `fan_default`, `fan_desk_margin`, `bottom_strict`, `bottom_desk_margin`, `bottom_cursor_corner`. Skin: fixture rests in the bottom padding, typing down the page never moves it vertically, clamp at the first / last column, carry hook detaches 1.5 cell heights below the pointer and returns. The fan tests (`spec` rows of T-CONTRAST, D52 candidates, kink test, crossfade) now set `lamp.model = fan` explicitly. Comparison images: `tests/tools/bottom/compare.sh` -> `docs/reference/compare-bottom-mock9.png` and `-closeup.png`; sampled dE against the mock in docs/STACK.md "Mock match"; cone shape in `t_lamp_shape` (D71) |
| Bottom lamp cone shape (SPEC 3.3.2, D71) | `crates/inkterm-render/tests/t_lamp_shape.rs` | `cargo test -p inkterm-render --test t_lamp_shape` | CPU model only, 100x30: `straight_edge_through_the_fixture` (half angle 44 / 56, tilt 0 / +-20: the edge is a straight line through the fixture), `penumbra_widens_linearly_with_the_distance`, `illuminance_matches_the_law_on_the_axis` (`E = (1 + r^2 / h^2)^-1.5`), `no_horizon_ridge_at_the_cursor_row`, `narrow_cone_leaves_the_top_corners_dark` |
| T-LAMP (carry, M3) | `crates/inkterm-app/src/carry.rs`, `crates/inkterm-render/src/skin.rs` (`carry_grab_follow_and_eased_return`), `src/model/geometry.rs` (`resting_fixture_never_intersects_the_grid`), `tests/t_gold.rs` (`carried`, `carried_fan`) | `cargo test -p inkterm-app carry`, `cargo test -p inkterm-render` | Option+click on / off the lit area, past 4 pt (rectangle), mouse mode (Option to the app, Shift+Option carries), Ctrl / Cmd precedence, disabled (plain / lamp off), mouse while held (local, nothing forwarded, re-grab no-op, rectangle keeps the lamp), keys (modifier-only, Cmd shortcut, delivered key, Esc consumed, ending shortcuts, paste, end); skin: grab crossfade by the 40% rule, pointer motion never crossfades, return is a continuous sweep, reduced-motion crossfades; resting fixture never intersects a grid cell (6-48 pt, 1x / 2x, margins, odd window sizes). Not yet: pane switch and config reload (no splits / config before M4) |
| Paste, search, links (M3) | `crates/inkterm-app/src/paste.rs`, `src/search.rs`, `src/shortcuts.rs`, `src/convert.rs` | `cargo test -p inkterm-app` | SEC-3 plan: bracketed without controls sent, with controls confirmed and stripped; unbracketed single line sent, any line break or control confirmed (LF / CRLF -> CR); controls made visible; search matches mapped from line ids to viewport marks and following new output, bar text (invalid regex, counter, cap); link ranges clipped to the viewport; title sanitising (bidi). Interactive parts (alerts, Cmd-hover, typing into the search bar) are not automated |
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

## T-LAYOUT (M4)

Pure tests of `crates/inkterm-app/src/layout/` (no window, no GPU): `cargo test -p
inkterm-app layout::`. File: `crates/inkterm-app/src/layout/tests.rs`.

| Group | What is checked |
|---|---|
| Split tree | split right/down/left/up (sibling insert in a same-axis split, else a 50% split), three splits right flatten to one split and equalise to exact thirds, close gives the space to the previous sibling (next when first), one-child splits collapse and flatten into the grandparent, duplicate / unknown ids refused |
| Min size and resize | `can_split` refuses when a new pane would fall below the minimum (cells x cell size + padding); keyboard resize moves the divider in the arrow direction by the step and stops at the neighbour's minimum; nested drags respect the whole subtree's minimum |
| Rectangles | single pane fills the content with `desk_margin` 0 and runs under the title strip (`grid_top_inset`), tab bar 30 pt below the strip, margin insets and desk-facing edges, 6 pt divider / 10 pt hit area, exact tiling at scales 1, 1.5, 2, 3 and fractional sizes |
| Focus | focus-by-direction table on a 4-pane layout (nearest edge, then overlap, then most recently focused), next/previous order wraps, zoom fills the area with no dividers and restores, focus change ends zoom |
| Divider drag | hit area bounds, T-junction preference, grab offset kept while dragging, clamping at the minimum size |
| Tabs | new, next/previous wrap, Cmd+1..8 / Cmd+9 last, reorder keeps the active tab, rename (blank clears, control characters stripped), activity and bell only for background tabs and cleared on activation, tab bar auto/always/never, close activates the right neighbour then the left, Cmd+W cascade pane -> tab -> window, move tab to another window (empty source closes) and to a new window |
| Session | M4 acceptance: 2 windows, 5 tabs, nested splits with a resized divider, rename, zoom, frames, fullscreen, per-pane profile and cwd saved, loaded and restored to identical sessions and identical rectangles; file 0600, directory 0700, no temp file left; missing, corrupt, empty, other-version, unknown-node, oversized (> 4 MiB) files ignored; bad ratios repaired, invalid tabs / windows / frames dropped, too-deep trees refused; unknown keys such as scrollback are never written back (Q6); debounce with a fake clock |
| Property | 256 random sequences of up to 60 operations (split, close, focus, focus by direction, cycle, zoom, equalise, resize, drag) at scales 1 / 1.5 / 2, with and without margin and tab bar: tree invariants (>= 2 children, ratios finite, positive, sum 1, no same-axis nesting, unique ids), focus history equals the pane set, sheets plus dividers tile the area with no overlap, and a session JSON round trip gives the same focus, zoom and rectangles within 1 px (serde_json parses floats to within 1 ulp). Run longer with `PROPTEST_CASES=5000`. Seeds of past failures are in `crates/inkterm-app/proptest-regressions/layout/tests.txt` |

Window model tests in `crates/inkterm-app/src/layout/model.rs` (`cargo test -p inkterm-app
layout::model`): hit test routes to the pane, closing the last pane closes the tab then the
window, zoom hides the siblings and keeps the PTY size, per-pane PTY size after a split, tab bar
hidden with one tab, new tab inherits the cwd, a new pane's size is known before its child
spawns, a press on the desk is classified as desk, background tabs follow the window size,
splits and new tabs refused past `MAX_PANES` (16, D79).

## Renderer suites (M4)

| Suite | Location | Command | What it checks |
|---|---|---|---|
| Multi-pane | `crates/inkterm-render/tests/t_multipane.rs` | `cargo test -p inkterm-render --test t_multipane -- --nocapture` | Goldens `bottom_split_2pane`, `split_spill`, `split_2x2`, `tabbar_paper`, `search_pill`, `banner` (T-GOLD tolerance, `INKTERM_UPDATE_GOLDEN=1` to regenerate); sheets reach the window edges and dividers are desk; chrome rects and text drawn after the sheets; fixture clamped to the focused pane; crossfade on a pane-focus change; unfocused sheets dimmed on the lamp term and fading with the focus, ambient equal on focused and unfocused panes (D77); T-CONTRAST `bottom_2x2_split`; `height_factor_is_the_named_constant` (`BOTTOM_HEIGHT_FRAC`); four-pane frame time. GPU tests skip without a Metal adapter |
| Render config | `crates/inkterm-render/tests/t_render_config.rs` | `cargo test -p inkterm-render --test t_render_config` | Paper colour replaces the theme paper and is the rendered sheet; cursor colour recolours the cursor; selection colour is the highlighter; spacing changes the cell metrics and glyphs still draw; ligatures shape across cells only when on and change the rendered cells; preedit drawn underlined at its cell |

## T-IME (M4)

Unit tests of the IME reducer in `crates/inkterm-app/src/win/ime.rs` (`cargo test -p
inkterm-app ime`): preedit never reaches the PTY, Enter commits without CR, a Korean syllable is
kept by a key or a flush, preedit cleared on a pane switch, window blur commits once, the release
of an IME-consumed press is dropped, the selected range is counted in characters, the IME cursor
area follows the focused pane. Known winit 0.30 gaps: D78.

Human matrix (to run at the M4 demo; not run yet):

| Row | Steps | Expected |
|---|---|---|
| Japanese | Hiragana, convert to Kanji, Enter | inline composition at the cursor, one commit, no CR sent |
| Pinyin | type, pick a candidate | candidate window at the cursor, committed text only reaches the PTY |
| Korean 2-Set | type syllables, end one with an arrow or Backspace | syllable kept (the ending key may be lost, D78) |
| Korean, focus away | type Korean, click another window or app, return | one syllable, no duplicate |
| Pane / tab switch | start a composition, switch pane or tab | committed once in the old pane, no marked text carried over |
| Dead keys | US-International `'` + `e` | `e` with acute accent |
| Emoji picker, dictation | Ctrl+Cmd+Space; dictation | text inserted at the cursor |

## T-CFG (`inkterm-config`, M4)

| Suite | Where | Run | Notes |
|---|---|---|---|
| Schema, defaults, round trip | `crates/inkterm-config/src/schema.rs`, `src/lib.rs` (tests) | `cargo test -p inkterm-config --lib` | every key of SPEC 7 has one field; each field's default survives get/set, lies in its range and is a valid enum name; `default_config_toml()` parses back to exactly `Config::default()` with no warning; uncommenting every commented example of the default file still parses |
| Defaults snapshot | `src/snapshots/inkterm_config__tests__default_file_snapshot.snap`, `..._keys__tests__list_actions_snapshot.snap` | same | `insta` snapshots of the generated default file (`inkterm --print-default-config`) and of `inkterm --list-actions`. **Update after an intended change:** `INSTA_UPDATE=always cargo test -p inkterm-config --lib`, then review the snapshot diff |
| Validation | `src/parse.rs` (tests) | same | numeric keys clamped to their range with a warning at the value's line and column (float, integer, `osc52_max_bytes` 1048576 -> 786432, D60); unknown keys and tables warn at the key's line and column, nested tables included; wrong types, invalid enum values, colours, palettes, chords, unknown actions, non-finite numbers, bad profile `command` / nested tables reject the whole file with every error located; TOML syntax errors and invalid UTF-8 located; duplicate chords warn; a missing `general.default_profile` warns |
| Keys | `src/keys.rs` (tests) | same | chord parsing (aliases, `cmd++`, `ctrl+grave`, f-keys, case) and canonical form, rejection of malformed chords and bare character keys, the SPEC 6 default table parses, is canonical, has no duplicate and covers every action except the global hotkey; `[keybindings]` replaces and `"none"` removes defaults |
| Paths | `src/path.rs` (tests) | same | `$XDG_CONFIG_HOME` (absolute only) then `~/.config`; none without either |
| Profiles, last good config, reload | `crates/inkterm-config/tests/t_cfg.rs` | `cargo test -p inkterm-config --test t_cfg` | profile resolution base -> `[profiles.default]` -> named profile (font, ink, lamp incl. `lamp.bottom`, appearance, scrollback, command, cwd, env merge), clamping and the per-profile `[window]` warning inside profiles, `--profile` with an unknown name; `LiveConfig` keeps the last good config on a rejected reload and shows its errors; a real FSEvents watcher on a temp dir under `target/tmp`: plain write, invalid file (errors, config kept), editor atomic save (write + rename), a burst of five saves gives one reload with the final content, identical content and unrelated files deliver nothing, deletion keeps the config; a file created later inside directories that do not exist yet (the default file via `create_default_file`, never overwritten) and edited afterwards. About 4 s (quiet periods of 0.8 s are part of the test) |

## M5 suites (extras: hotkey window, sounds, images, shell integration)

All rows below run inside `just check` (`cargo test --workspace`) unless marked otherwise.

| Area | Suite | Command | What it checks |
|---|---|---|---|
| Hotkey | `crates/inkterm-app/src/hotkey.rs` (tests) | `cargo test -p inkterm-app hotkey::` | chord table, `ctrl+grave` registers the ANSI (0x32) and ISO (0x0A) physical keys, modifier mapping, media keys and unsupported characters refused with a message (D6), `enabled = false` plans nothing and creates no manager, default settings register nothing |
| Hotkey | `crates/inkterm-app/src/hotkey_panel.rs` (tests) | `cargo test -p inkterm-app hotkey_panel` | pure geometry and motion: full-width frames hanging from the top, height clamped and rounded, screen under the mouse else the first, monotone easing with fixed ends, hide is the time mirror of show, Reduce Motion fades instead of moving (D86), slide summary, direction check, a slow frame counts as a failure |
| Hotkey | headless focus proof (debug builds, `INKTERM_HOTKEY_SELFTEST`) | see `docs/STACK.md` "Hotkey window" | panel becomes key over another frontmost app, `Focused(true)` and a key event reach the pane, `NSApp.isActive` true while the frontmost application is unchanged (D89). Not part of `just check` |
| Hotkey | `crates/inkterm-app/tests/hotkey_lifecycle.rs` (real windows, debug hook `INKTERM_HOTKEY_LIFECYCLE`) | `just e2e-hotkey` | D119: the panel shown, hidden and shown again, then quit while shown, hidden or sliding, or closed while shown or sliding, through `App::exiting` and `App::close_win`; the process exits 0 without a panic (before the fix: SIGABRT in winit's `WindowDelegate` drop). Needs a GUI session; not part of `just check` |
| Sounds | `crates/inkterm-audio/src/*.rs` (unit) | `cargo test -p inkterm-audio --lib` | deterministic generator, committed WAVs equal the generator output (`gen-sounds --check`), WAV round trip and bad input, embedded bank layout, no immediate repeat over 10k draws, pitch / gain ranges, limiter 12/s, strength -> bell family, voice cap 8 (oldest stolen), output clamped |
| Sounds | `crates/inkterm-audio/tests/engine.rs` | `cargo test -p inkterm-audio --test engine` | engine against a fake output (no device): lazy open, pre-open, close after silence and reopen, `play` never blocks, key repeat limit, bell not limited, mute silences typing but not the bell, volume, stale typing sounds dropped after a slow open, bell throttle, health and recovery after a failed open |
| Sounds | latency (`#[ignore]`) | `cargo test -p inkterm-audio -- --ignored latency` | enqueue -> first output callback <= 20 ms on a real device (FR-SND-2, SPEC 9). Manual: needs an audio output; result goes to `docs/PERF.md` |
| Sounds | `crates/inkterm-app/src/sound.rs` (tests) | `cargo test -p inkterm-app sound::` | user key -> sound kind table (program output never plays), Secure Keyboard Entry mute matrix and live changes (FR-SND-3), bell plays with `sound.enabled = false`, `macos::beep` fallback when the device failed or there is no engine, pre-open when sound turns on |
| Images (T-IMG) | `crates/inkterm-term/tests/t_img_core.rs` | `cargo test -p inkterm-term --test t_img_core` | pure kitty / iTerm2 / sixel parsers and decoders under the SEC-5 limits: header limits before allocation, zlib bomb and input cap, oversized PNG refused by peak memory, file transfer refused by default (D84), decode pool timeout and panic survival, bounded queue, store LRU and delete targets, never-panic property tests |
| Images (T-IMG) | `crates/inkterm-term/tests/t_img.rs` | `cargo test -p inkterm-term --test t_img` | images in the engine: placement at the stream position, cursor rules (D90), replies and quiet modes, delete with and without free, erase / scroll / scroll region / alternate screen / reflow rules (D92), DA1 with sixel only while images are on (D91), memory limit evicts the least recently used image, `memory_limit_mb = 0` refuses images, disabled path discards without replies, property "placements never outlive their cells" |
| Images | `crates/inkterm-render/tests/t_images.rs`, `t_gold.rs` (`golden_images`), `t_multipane.rs`, `model_vs_render.rs` | `cargo test -p inkterm-render` | texture cache upload budget, keys by id and generation, eviction of unreferenced textures (256 MiB LRU, D88); goldens `image_kitty`, `image_sixel`, `image_scrolled`, `image_clipped`, `image_selection`, `image_z_above` (`t_gold.rs`) and `image_split_clipped` (`t_multipane.rs`); image pixels equal source x `lit(p)`. GPU tests skip without a Metal adapter |
| Images | app glue, end-to-end and memory cap | see `docs/m5/images.md` | WP9 records the headless end-to-end test and the manual `kitty +kitten icat`, `imgcat`, `img2sixel` checks there |
| Shell integration (T-SH) | `crates/inkterm-term/tests/t_sh.rs` | `cargo test -p inkterm-term --test t_sh` | OSC 133 marks and jump targets through scrollback and reflow, command output ranges (D-on-one-row, no trailing newline, next prompt without D, none on the alternate screen), `CommandFinished` status and duration, duplicate marks once, OSC 7 local hosts only and percent decoding, OSC 1337 CurrentDir absolute only, `prompt_marks = false`; the shipped `inkterm.zsh` / `.bash` / `.fish` run in a real PTY (each skipped with a message when that shell is not installed) |
| Shell integration | `crates/inkterm-app/src/act/shell.rs`, `notify.rs`, `cli.rs` (tests) | `cargo test -p inkterm-app` | output ends found by line identity, outside the viewport, alternate screen id space, output longer than three pages selected whole; notification policy (threshold, attended pane, first-use permission, denied / unbundled fallback, banner needs a visible pane, texts; D94); `inkterm shell-integration` prints one quoted `source` line per shell, rejects unknown / missing shells and extra arguments, prefers the bundle folder over the repository |
| Shell integration | gutter marks | `cargo test -p inkterm-render --test t_gold` | golden `prompt_marks` (3 pt bar, red when failed, lit by the lamp) |

### M5 manual checks (need a person, a display or a bundled app)

| Area | Steps | Where recorded |
|---|---|---|
| Hotkey | real key press over another app's fullscreen Space, typing at once, hide returns focus, slide timing lines, ISO key | `docs/m5/hotkey.md` |
| Sounds | `sound.enabled = true`, type in a shell (key, space, return, backspace variants), hold a key (at most 12/s), `printf '\a'` with sound off (bell still plays when `bell.audio = true`), Secure Keyboard Entry on mutes typing; `--ignored latency` on the reference machine | M5 demo record |
| Images | `kitty +kitten icat`, `imgcat`, `img2sixel` display, scroll and erase correctly; memory cap | `docs/m5/images.md` |
| Shell integration | `inkterm shell-integration zsh >> ~/.zshrc` from `Inkterm.app`; prompt jumps (Cmd+Up/Down), failed-command gutter mark, "Copy command output" context item; command-finished notification from the bundled app: first-use permission prompt, notification with the app in the background, Dock bounce + banner when permission is denied and under `cargo run` | M5 demo record |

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
from the protocol documents, never from encoder helpers, each table citing its source, plus
literal strings as anchors. Run with `cargo test -p inkterm-input` (about 1 s in debug).

Sources: xterm "Control Sequences" (sections "PC-Style Function Keys", "Mouse Tracking" with
"Extended coordinates"); the kitty keyboard protocol specification
(https://sw.kovidgoyal.net/kitty/keyboard-protocol/: "Functional key definitions" table,
"Modifiers" bit field, "Event types", "Key codes", "Text as code points"); xterm's published
modifyOtherKeys output for an Apple US keyboard
(https://invisible-island.net/xterm/modified-keys-us-apple.html, cells stored verbatim with
attribution in `crates/inkterm-input/tests/data/xterm-modified-keys-us-apple.tsv`) and xterm
`input.c` for back-tab. Cross-checks: kitty's own expectations (`kitty_tests/keys.py`,
`test_encode_key_event`, expected strings only) and Ghostty's encoder tests (MIT,
`src/input/key_encode.zig`, cited by test name).

| File | Covers | Combinations |
|---|---|---|
| `crates/inkterm-input/tests/t_key.rs` | legacy encoder: Enter, Tab, Backspace, Escape, arrows, Home/End, Insert/Delete, PageUp/PageDown, F1-F24, 18 keypad keys, 48 US-layout character keys; every Mac modifier set (Shift, Ctrl, left/right Option, Cmd) x `option_as_meta` none/left/right/both x DECCKM x DECKPAM x press/repeat/release; composed and non-Latin text, Ctrl with the physical US/ANSI letter (`physical_base`); Cmd and release send nothing; Caps Lock, Num Lock, Hyper and Meta change nothing; kitty with no flag is legacy; Menu `CSI 29 ~`, lock/media/modifier keys and F25+ send nothing | 110 592 generated + 65 literal |
| `crates/inkterm-input/tests/t_key_kitty.rs` | kitty protocol: all 82 functional keys of the spec table (Escape, Enter, Tab, Backspace, editing and cursor keys, F1-F35, lock keys, Print Screen, Pause, Menu, 13 media keys, 14 modifier keys) x all 512 modifier sets (Shift, Ctrl, left/right Option, Cmd = Super, Hyper, Meta, Caps Lock, Num Lock) x press/repeat/release x flags 0b1, 0b11, 0b1111, 0b11111 x Option side x DECCKM/DECKPAM; 18 keypad keys; 48 US text keys with shifted alternates and 32 Russian keys with shifted and base-layout alternates, associated text, every `option_as_meta`; flags without disambiguate equal legacy for presses; literal kitty / Ghostty / spec cases | about 3.7 M generated + 78 literal |
| `crates/inkterm-input/tests/t_key_mok.rs` | modifyOtherKeys levels 1 and 2: all 8 xterm modifier rows of the 48 US keys and of Escape, Return, Tab, BackSpace against xterm's table (CSI 27 cells exact, other cells = legacy output) x `option_as_meta` x Option side x DECCKM/DECKPAM x press/repeat/release, Cmd sends nothing; cursor, editing, function and keypad keys equal legacy for all 512 modifier sets; level 1 vs 2 literals incl. the Emacs bindings from modified-keys.html and Ghostty cases | about 960 000 generated + 29 literal |
| `crates/inkterm-input/tests/t_mouse.rs` | mouse modes 9/1000/1002/1003 x encodings default/1005/1006/1016 x press/release/motion of 9 buttons (incl. wheel 64-67, buttons 128/129) and bare motion x every modifier set x positions at the 223 and 2015 limits; wheel routing (report / alt-screen arrows / scrollback); 3 arrow keys per notch under DECCKM on and off | 157 696 generated + 18 literal |

Encoding decisions pinned by these tables:

- Option on keys with a modifier parameter (cursor, editing, function, application-keypad keys)
  reports Alt for either Option key, whatever `option_as_meta` says (as xterm and
  alacritty): Option+Left is `CSI 1 ; 3 D` with the left or the right Option. Only text and
  Enter/Tab/Shift+Tab/Backspace/Escape follow `option_as_meta` (ESC prefix for the Meta side, composed
  text for the other). The expectation is written from the ctlseqs parameter table, not from
  the encoder's rule.
- Shift+Tab sends bare `CSI Z` whatever else is held (Ctrl too), ESC-prefixed for a Meta
  Option, as legacy xterm (input.c, `XK_ISO_Left_Tab`). No encoder sends `CSI 1 ; m Z` (xterm
  never does): modified back-tab is `CSI 27 ; m ; 9 ~` at modifyOtherKeys level 2 and
  `CSI 9 ; m u` in kitty.
- Mouse positions beyond the encoding limit (223 default, 2015 UTF-8) drop the event, as
  alacritty does; xterm clamps and sends a NUL past-end byte instead.
- modifyOtherKeys: only the `CSI 27 ; m ; code ~` form (`formatOtherKeys: 1`, `CSI code ; m u`,
  is an xterm resource without a control sequence and is not supported). The code is the
  produced (shifted) character, the key class comes from the layout's base character; Alt is
  only an Option key acting as Meta. Two deliberate differences from the us-apple table, both
  pinned: Shift+Tab is `XK_ISO_Left_Tab` (`CSI Z`; the table synthesises Tab+Shift as
  `CSI 27 ; 2 ; 9 ~`), and Backspace reports code 127 (the DEL it sends) or 8 with Ctrl, where
  the table's xterm sent BS for both.
- kitty (following kitty's `key_encoding.c` where the spec is open): the press event type `:1`
  is never written; a key that types text sends the text on press and repeat (release is
  `CSI u`) unless "report all keys"; Enter/Tab/Backspace send their legacy byte on press and
  repeat and no release without "report all keys"; Caps Lock/Num Lock bits are in every `CSI`
  form (Ctrl+a with Caps Lock is `CSI 97;69u`) but never turn text into an escape code;
  DECCKM/DECKPAM do not change `CSI` forms; only flags 0b100/0b10000 alone are legacy mode
  (legacy encoder for presses); "report event types" without disambiguate sends `CSI` forms for
  functional keys (F1 `CSI P`, Up `CSI A` under DECCKM) except unmodified Escape (ESC) and
  Enter/Tab/Backspace, keypad keys as their main-keyboard keys, and legacy bytes for Ctrl/Option
  text keys; the Alt bit is set for either Option, but a composing Option neither forces an
  escape code nor suppresses associated text or counts for the shifted alternate; Cmd is Super
  (bit 8) once disambiguated and sends nothing otherwise.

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
