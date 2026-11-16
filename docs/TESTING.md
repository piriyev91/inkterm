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
