# Inkterm - Testing

`just check` is the offline gate: `cargo fmt --check`, `cargo clippy --workspace
--all-targets -- -D warnings` (pedantic, reviewed exceptions in `Cargo.toml`), `cargo test
--workspace`, T-ESC (`just esc`, needs `just setup` once), `cargo deny check licenses bans sources`, `just net-guard` (SEC-7, D138: no network crates in the aarch64 / x86_64 dependency trees, no direct network APIs in app source; UnixStream / UnixListener are allowed). `just audit` runs the advisory
checks (network). Suites follow SPEC 10.

## Automated runs: `just ci` (D250..D260, `docs/specs/ci.md`)

`just ci [profile] [stage...]` runs the gates and judges them by tooling; an agent reads one
summary file, `target/ci/last.txt`, and a stage log only for a `fail` line (D259). `just check`
is unchanged and stays the SPEC 10 gate.

- **Profiles.** `full` (default; pre-push hook): `ci-meta`, `ci-selftest`, `fmt-check`, `clippy`,
  `test` (`--no-fail-fast`, both lines run), `esc`, `deny`, `single-pane-guard`, `net-guard`,
  `fuzz-check`, `wanderer-hook-guard`, `e2e-fall`, `e2e-lamp`, `e2e-wanderer`, `e2e-actor`, `e2e-settings`,
  `e2e-sound`, `e2e-hotkey`, `bench`, `bench-wanderer`, `bench-stroke-gpu`, and since the workspace sidebar
  (WP-SB10) `e2e-sidebar` and `bench-sidebar`. `fast` (pre-commit hook):
  `fmt-check`, `clippy-fast`, `test-unit`. Stage names run only those stages (`just ci full e2e-fall`,
  header `subset=1`). Not in ci: `audit`, `soak*`, `vttest`, `fuzz*`, `check-long`, `latency-owner`,
  `bench-cat`, `bench-proto`, `shots*`, `bundle`, `dist` (D251). The audit e2e tests set
  `INKTERM_TEST_SHELL=/bin/sh` (test-only, `e2e-hooks` builds only; the pane then runs no `login(1)`,
  D-FIX-22). `test` and `test-unit` pass `-- --nocapture`, so the skip lines reach the log (D-FIX-07).
- **Isolation (D252).** Every stage runs under `env -i` (stdin `/dev/null`, `PATH` = `CI_PATH`,
  default `/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin`, own `HOME` / `XDG_*` / `TMPDIR` under `/tmp/ikci.XXXXXX/<nn>`,
  `CARGO_NET_OFFLINE`, proxy variables pointing at a closed port), in its own process group with a hard
  timeout. The live `$TMPDIR/inkterm-<uid>`, `/Applications/Inkterm.app` and a running Inkterm are never
  touched. `e2e-hotkey` shows a real panel for about 2 s, so it is SKIP unless `CI_VISIBLE=1`
  (`CI_VISIBLE=1 just ci full e2e-hotkey` once per milestone).
- **Results (D253).** `target/ci/<run>/<stage>.log` (complete), `target/ci/<run>/last.txt` and the copy
  `target/ci/last.txt` (at most stages + 19 lines). `grep -E '^(ci|fail)' target/ci/last.txt` gives the
  verdict and every failure; each `fail` line ends in `<log>:<line>`. The newest 5 runs are kept.
  Exit codes: 0 PASS (SKIPs allowed), 1 FAIL, 2 driver error (unknown profile or stage, lock held),
  130 interrupted. One run per checkout (`target/ci/.lock`); the driver takes over a stale lock itself.
- **SKIP vs FAIL (D254).** SKIP only for `declared` (`CI_SKIP`, `CI_SKIP_REASON`), `gui`, `visible`,
  `recipe` (`fuzz-check` without the pinned nightly) and `timestamps` (`bench-stroke-gpu`, with
  `proxy=<ms>`); a silent early-return skip of a gated test is FAIL `reason=unexpected-skip`.
  `CI_STRICT=1` turns every SKIP into FAIL.
- **Temp dirs (D257).** Test temporary directories come from `tempfile` (removed on drop); after each stage
  the driver lists the stage's own `TMPDIR` and fails the stage (`reason=leak`) on an `inkterm-*` or
  `ik-*` entry. `just ci-meta` fails on a `temp_dir()` call in `crates/` that is not on
  `scripts/ci/temp-dir-allow.txt`, on a workflow `uses:` that is not a 40-hex SHA or a `<SHA_...>`
  placeholder, on an `e2e-*` / `bench*` recipe that is neither a stage nor excluded, and on a missing
  or non-executable hook.
- **Hooks (D255).** `just install-hooks` sets `core.hooksPath` to `scripts/hooks` (refuses when it holds
  another value; `just uninstall-hooks` unsets it only when it is `scripts/hooks`). `pre-commit` runs
  `just ci fast` (skipped for docs-only commits), `pre-push` runs `just ci` (skipped for docs-only pushes;
  refuses a tree that differs from what is pushed). Bypass, owner only: `git commit --no-verify`,
  `git push --no-verify`, `just uninstall-hooks`. A relative `core.hooksPath` resolves from the top of each
  worktree (checked with `git worktree`, 2026-11-20).
- **T-CI (D260).** `just ci-selftest` (stage 2 of `full`) runs the driver on fixture stages
  (`INKTERM_CI_FIXTURES=1 scripts/ci/run.sh fixtures`, output in `target/ci-selftest`), compares
  `last.txt` with `scripts/ci/fixtures/last.golden` and checks the lock, retention, interrupt, line caps,
  the hooks (scratch repository, stub `just`) and `ci-meta` (fixture copies). T-CI-9..13 below are one-off
  acceptance runs.

### `just ci` acceptance records (T-CI-9..13, 2026-11-20, warm `target/`)

- **T-CI-12 timing.** One full run (`ci full`, 589 s in all): ci-meta 1 s, ci-selftest 21 s, fmt-check 0 s,
  clippy 7 s, test 49 s, esc 36 s, deny 1 s, single-pane-guard 3 s, net-guard 1 s, fuzz-check 1 s (the pinned
  nightly is installed: a real type-check), wanderer-hook-guard 38 s, e2e-fall 18 s, e2e-lamp 23 s,
  e2e-wanderer 23 s, e2e-settings 4 s, e2e-sound 4 s, e2e-hotkey SKIP (`visible`), bench 188 s, bench-wanderer
  166 s, bench-stroke-gpu 5 s (PASS). `just ci fast` after `touch crates/inkterm-app/src/ipc.rs`: 17 s, 16 s,
  16 s, median 16 s (budget 120 s). A cold `target/` adds the compile time to the first stage of each profile.
- **T-CI-13.** A second `just ci fast` right after a first one: no `Compiling` line in `clippy-fast.log`
  or `test-unit.log`.
- **T-CI-9.** Before and after the full run: the live `$TMPDIR/inkterm-<uid>` directory, its socket and lock
  (inode, mtime), `~/.config/inkterm`, `~/Library/Application Support/Inkterm`, `~/Library/Logs/Inkterm`,
  `defaults read dev.inkterm.Inkterm` (checksum) and the pid list of `/Applications/Inkterm.app` are identical.
  The only change in `~/Library/Preferences` is the mtime of the unbundled test binary's own domain
  `inkterm-<hash>.plist` (the `secure_input` defaults test; the plist is empty after the run, no scratch key).
- **T-CI-11.** No stage reported `leaks`; the `inkterm-*` / `ik-*` entries of the real `$TMPDIR` are the same
  before and after the run.
- **IPC flake (D256, T-CI-10).** `cargo test -p inkterm-app --lib ipc::tests --test-threads=16`
  passed 200 consecutive times while one `yes >/dev/null` per logical core (10) loaded the machine.

## Suites present in M0

| Suite | Where | Run | Notes |
|---|---|---|---|
| Unit tests of the look model | `crates/inkterm-render/src/model/*.rs`, `boxdraw.rs`, `text.rs` | `cargo test -p inkterm-render --lib` | colour math vs spec luminances, lamp formula vs the worked numbers of SPEC 3.5, follower without overshoot, flicker range, switch point and hysteresis, palette tone mapping and contrast guard, seeds, procedural glyph tiling |
| T-CONTRAST | `crates/inkterm-render/tests/it/t_contrast.rs` | `cargo test -p inkterm-render --test it t_contrast:: -- --nocapture` | G1/G2 of SPEC 3.11 per cell from the model, Fresh/Seasoned/Worn/Clean, lamp and daylight themes, plain mode, presets "spec" and "ref", 100x30 at 1x and 2x: cursor at the centre, and the final scene after a snake sweep over the window (eased lamp, hysteresis history kept, cursor back at the centre); typing along a row never flips nearby cells; prints both contrast tables recorded in `docs/STACK.md` |
| T-CONTRAST model-vs-render | `crates/inkterm-render/tests/it/model_vs_render.rs` | `cargo test -p inkterm-render --test it model_vs_render:: -- --nocapture` | renders through Metal into `Rgba16Float` and checks paper luminance at every cell centre against the model within 2% (four scenes); skips with a message if no Metal adapter exists |
| T-ESC | `just esc` (part of `just check`) | needs `just setup` once | esctest2 (pinned commit, `tools/esctest2/`) runs as the child of a PTY pane at 80x24 through the production path; harness `crates/inkterm-term/src/bin/esctest_harness.rs` (feature `esctest-harness`, DECRQCRA). Every test in `tests/esctest/known-good.txt` must pass; `known-fail.txt` holds the rest with a reason category; a known-fail test that starts passing is reported for promotion; a test in neither list fails the run. Missing `tools/esctest2` fails with "run just setup". Also checks with `cargo tree` that `inkterm-app` does not enable the feature (plus `tests/it/feature_guard.rs`). Regenerate lists: `just esc-lists`. Run 2026-11-18: 567 tests, 267 passed, 257 known failures, 43 not run (esctest's own xterm known bugs / VT level) |

Ignored, non-gating diagnostic: `t_contrast::diagnostic_fan_gates_at_every_cursor_position`
takes the minimum over every frame of the sweep (cursor next to the window edges). It is not a
SPEC 3.11 gate and fails with the vignette (see `docs/DEVIATIONS.md` D8 for the optional
change). Run it with `cargo test -p inkterm-render --test it t_contrast:: -- --ignored --nocapture`.

## Suites of the terminal core (`inkterm-term`, M1)

| Suite | Where | Run | Notes |
|---|---|---|---|
| T-PRE unit | `crates/inkterm-term/src/preparse.rs` (tests module), `src/reports.rs`, `src/modes.rs`, `src/lines.rs`, `src/sys.rs` | `cargo test -p inkterm-term --lib` | consume list, combined `?...2026...h`, legacy DCS sync, DECRQSS/XTGETTCAP (never echo), OSC 7/133/1337, image discard, CAN/SUB, UTF-8 `U+00DB`/`U+015D`/CJK and lone `0x9B..0x9F` never C1, incomplete UTF-8 cut by a consumed sequence, kitty stack, env/login shell |
| T-PRE properties | `src/tests/preparse_props.rs` | same | any split (random cut points and byte-at-a-time) of mixed streams gives identical events and forwarded bytes; non-consumed input is byte-identical; random UTF-8 text is never C1, inside or outside a consumed OSC. 256 cases each; more with `PROPTEST_CASES=30000` (run 2026-11-16: green) |
| Line identity / T-SEED basis | `src/tests/line_identity.rs` | same | random tagged streams with wrapped lines, cursor moves, ED 2, ED 3, resizes of all three kinds (rows only, columns only, both) at scrollback 0, 3, 20, 10 000: tracker length equals the core's, ids unique and never reused, a tag's id is unchanged without reflow, the seed basis `hash(id, column, char)` of an unchanged tagged row is unchanged, prompt-mark anchors survive reflow unless the core changed that line's text and never move to another line. Plus a fixed case for a row shrink with the cursor above the bottom. Run 2026-11-16 with `PROPTEST_CASES=50000` (release): green |
| Engine (SEC-1, SEC-6, reports, modes) | `src/tests/engine.rs` | same | stream order of mixed core/own replies, XTVERSION, `CSI 16/14/18 t`, DECRQSS, unanswered title/icon/ENQ/DA3 reports, oversized title/OSC 8/OSC 52/APC dropped, kitty push flood (core panic path) bounded, `modifyOtherKeys`, 1016, 9, 47/1047, OSC 7/133 events and marks, marks evicted with their line, colour queries with the configured palette, synchronized output hold (nested BSU, 150 ms timeout, second ESU, resize ends it, snapshot held), damage rows, wide/combining/hyperlink cells, selection, search |
| PTY | `src/tests/pty.rs` | same | real children: output written just before exit is never lost (600 000 lines then exit, all in grid/history), output and exit status, FR-PTY-2 environment (no `ALACRITTY_WINDOW_ID`/`WINDOWID`), no inherited fds (SEC-11, lsof in the child), resize reaches the PTY (`stty size`), input order, replies reach the child (XTVERSION read back in raw mode), drop does not block on a child ignoring SIGHUP, a parser fault stops only its pane (SEC-6; `a_fault_closes_only_that_pane` with a panicking reader, `sec6_pty_thread_panic_closes_only_the_pane` with a real PTY child whose output makes the parser panic through a test-only marker, a sibling pane keeps echoing). Ignored, manual: `login_shell_starts_and_exits` (runs the user's login shell and rc files; run 2026-11-16: green) |
| T-REF upstream | `src/tests/ref_upstream.rs`, fixtures `tests/ref/upstream/` | same | 39 alacritty ref fixtures replayed through pre-parser -> processor -> wrapper -> core; the final grid must equal the recorded one (anonymous OSC 8 ids renumbered: they come from a process-global counter) |
| T-REF own | `crates/inkterm-term/tests/it/t_ref.rs`, streams `tests/ref/ours/`, snapshots `tests/it/snapshots/` (`it__t_ref__<name>.snap`) | `cargo test -p inkterm-term --test it t_ref::` | 18 recordings through the public API; grid, history, attributes, cursor, modes, replies and events compared with `insta`. Update after an intended change: `INSTA_UPDATE=always cargo test -p inkterm-term --test it t_ref::`, then review the snapshot diff |
| T-BENCH (session gates) | `crates/inkterm-mux/benches/ss_resize.rs` | `just bench-session` (`just ci full bench-session`) | D-SS-73 (d), WP-SS11: the `ss_resize` verdict lines (flood resize median p95 delta <= +2.0 ms and <= 8.3 ms, resync frame p95 <= 16.7 ms); FAIL on a MISS measured with the load below half the cores, NOT VERIFIED (exit 0) otherwise. The other FR-SS-4 rows (`ss_latency`, `ss_cat`, `ss_idle`, `ss_idle_detached`, `ss_cold`, `ss_attach`, `ss_mem`) are not automated yet |
| T-SS-COMPAT | `crates/inkterm-mux/tests/it/compat.rs`, `tests/it/fixtures/proto1-*.jsonl` | `just test` | AC-8.1: the recorded protocol-1 GUI requests replay against this server; the recorded server side parses; an older server (debug `INKTERM_MUX_TEST_PROTO=0`) is named by pid and replaced on restart; `inkterm-mux` starts a server only with no argument or `--detach`. Re-record the server side with `INKTERM_RECORD_FIXTURES=1` only on purpose |
| mux-guard | `justfile` `mux-guard` | `just mux-guard` (`just ci full mux-guard`) | AC-1.5: no GUI crate in the `inkterm-mux` tree; the release binary links no AppKit / Metal / WebKit / QuartzCore and carries no test hook |
| T-BENCH (session, PROVISIONAL) | `crates/inkterm-term/benches/session_provisional.rs` | `just bench-session-prov` (`just ci full bench-session-prov`) | D-SS-73: `replay()` serialise + apply at 100x30 and 200x60 with 10 000 lines (apply p95 vs 16.7 ms) and a flood-resize step on a mirror vs a monolithic `Terminal` (median delta vs +2.0 ms, absolute vs 8.3 ms), in-process, load average printed per round, a round with load >= 2.0 DISCARDED. A miss prints WARN, the exit code is always 0; it is a trend, not a gate (the gates are HARD in WP-SS5c / WP-SS11 on the real GUI path). The ci summary line carries `provisional=session-prov warn=<n> discarded=<n> loadavg=<start>,<end>` |
| T-BENCH (core) | `crates/inkterm-term/benches/snapshot.rs` | `cargo bench -p inkterm-term` | `snapshot_into` 200x60 (budget 0.3 ms) and parse throughput; results in docs/STACK.md "M1 terminal core decisions" |
| `esctest-harness` feature | `cargo clippy -p inkterm-term --all-targets --features esctest-harness` | - | DECRQCRA compiled only with the feature (`decrqca_only_with_the_harness_feature` checks both builds) |

## Suites of the terminal core (`inkterm-term`, M3)

| Suite | Where | Run | Notes |
|---|---|---|---|
| M3 protocols | `crates/inkterm-term/tests/it/m3_protocols.rs` | `cargo test -p inkterm-term --test it m3_protocols::` | OSC 52: `c`/`p`/`s`/empty selector all to the system clipboard, `osc52_max_bytes`, 512 KiB write and the exact 786 432-byte default boundary, invalid base64 / UTF-8 / selector ignored, write disabled, read as an event answered only through `answer_clipboard_load` (declined, read turned off). OSC 8 id/URI in `Snapshot::hyperlinks`, URI 2083 / id 250 limits; URL detection over a wrapped row with its cell range, a URL followed by 100 KiB of `]` (regression: was quadratic, now under 100 ms release / 500 ms debug), detection overlapping an OSC 8 run skipped, scheme list, `file://` local host only, OSC 8 with a disallowed scheme. OSC 4/10/11/12 queries with `set_palette`, overrides, 104 (one / all) and 110/111/112 resets, 256-colour cube. Focus reports with 1004 only; mouse modes 9/1000/1002/1003 and encodings 1005/1006/1016. Search: literal vs regex, case toggle, matches spanning wrapped rows (absolute line ids), next/previous wrap with the counter, focus and counter stable while new output scrolls the matches into history |

## T-SEC (core items available at M3)

One test per SEC item the core enforces, through the public API:
`crates/inkterm-term/tests/it/t_sec.rs`, run with `cargo test -p inkterm-term --test it t_sec::`.
App-side items are in `crates/inkterm-app/src/t_sec_app.rs` (below); SEC-5 images are in `t_img_core.rs` (see the Images row), SEC-10 file modes in their crates.

| Test | SEC item | Checks |
|---|---|---|
| `sec1_title_report_is_unanswered` | SEC-1 | after setting a title and icon: `CSI 21 t`, `CSI 20 t`, ENQ, DA3 give no bytes; DECRQSS and XTGETTCAP of unknown names reply "invalid" without echo |
| `sec1_font_and_colour_control_queries_are_unanswered` | SEC-1 | OSC 50 (font), OSC 21 (kitty colour stack, with newline / CR in the key), OSC 5522 and iTerm2 `ReportVariable` / `ReportCellSize` queries give no bytes and no clipboard / title event; parsing continues afterwards |
| `sec2_osc52_read_denied_by_default` | SEC-2 | `OSC 52 ; c ; ?` and `; p ; ?` produce no reply and no request event with the default config; a later `answer_clipboard_load` writes nothing |
| `sec2_osc52_write_limit_and_invalid_base64` | SEC-2 | writes over `osc52_max_bytes` and invalid base64 give no clipboard event |
| `sec4_link_scheme_filter` | SEC-4, SEC-6 | `check_link`: allowed `http`/`https`/`mailto`/`file`, refused `javascript:`, `ftp`, custom schemes, hostless `http:`, whitespace and control characters, remote `file://` hosts, relative `file:`, URIs over 2083 bytes, `file` when not in the scheme list |
| `sec6_oversize_osc_and_dcs_are_dropped` | SEC-6 | title over 4096 bytes, OSC 52 and an unknown OSC over 1 MiB, DECRQSS over its limit (no echo), a 2 MiB sixel DCS: all dropped, no panic, the text after each prints |
| `sec6_hyperlink_limits` | SEC-6 | OSC 8 URI of 2084+ bytes and id of 251 bytes start no link (snapshot and link detection) |
| `sec8_title_and_notification_text_is_sanitised` | SEC-8 | title events carry no bidi override; `sanitize_text` removes C0/C1 controls and bidi override / isolate characters and caps the length |
| `sec6_zero_width_flood_per_cell_is_capped` | SEC-6, D122 | 1 Mi U+0301 after `e`: the cell keeps 16 marks, the next cell is untouched and the following text prints; mixed ZWJ / VS16 / tag / combining marks keep the first 16 in order; a pending wrap and a wide base character cap the same way |
| `sec6_zero_width_cap_keeps_real_text` | SEC-6, D122 | an emoji tag sequence (6 marks) and 15 stacked diacritics survive intact |

Older SEC-1 / SEC-6 checks remain in `src/tests/engine.rs` (`sec1_unanswered_reports`,
`sec6_oversized_strings_are_dropped_without_panic`) and the pre-parser unit tests.

### T-SEC, app side (M6 WP2)

`crates/inkterm-app/src/t_sec_app.rs`, run with `cargo test -p inkterm-app t_sec_app`. They are unit tests of the app library (`--lib`); each drives the production function the window code calls (the window itself needs a GUI).

| Test | SEC item | Checks |
|---|---|---|
| `sec2_osc52_read_enabled_asks_before_answering` | SEC-2 | with `osc52_read = true` the request raises an event and nothing is sent before the answer; a declined confirmation sends nothing and never reads the clipboard; an accepted one answers with the base64 clipboard |
| `sec3_dropped_file_goes_through_the_paste_plan` | SEC-3 | a dropped path with LF, CR, ESC, `ESC[201~`, an OSC 52 sequence, C1 and shell metacharacters reaches the PTY escaped, without any control byte, wrapped in `ESC[200~ ... ESC[201~` when bracketed paste is on and plain when it is off |
| `sec4_open_link_reveals_files_and_never_executes` | SEC-4 | `open_link_args`: a URL is `-- URL`, a file is `-R -- PATH`; the target is the one operand after `--` even when it looks like an option or an application; no `-a` / `-b` / `-e` / `--args` option |
| `sec7_ipc_command_request_asks_first` | SEC-7, D121 | through a real socket: a `new_window` with a `command` is asked first with the exact command (quoted, control characters visible), the folder and the requester (own pid and path from `LOCAL_PEERPID`); confirm lets it proceed, cancel stops it, no command never prompts, Launch Services requests never prompt |
| `sec7_ipc_prompt_falls_back_and_refuses_unreadable_commands` | SEC-7, D121 | requester shown as pid only, or as an unknown process; a command over 4000 displayed characters is refused without a dialog |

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
| Model vs render | `crates/inkterm-render/tests/it/model_vs_render.rs` | as M0 | unchanged, runs through the new damage-driven content path |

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

## vttest (M1 acceptance "vttest sections 1, 2, 8 match expected"; M6 complete pass, D109)

`just vttest` (needs `vttest`, Homebrew 2.7 / 20251205; not in `just check`; prints SKIPPED
without it) runs `crates/inkterm-term/tests/it/vttest.rs`, two tests: `vttest_sections_1_2_8` and
`vttest_sections_3_6_10` (M6, D109; sections 3, 6 and 10 per menu item, snapshots
`vttest__vttest_s{3,6,10}_II_NN.snap`, II the menu item, NN the screen). vttest is the child of a PTY pane at 80x24 (production
path, `Terminal::spawn`), the menu keys are typed through `write_input`, and every screen that
waits for <RETURN> is captured as text once output is quiet for 400 ms. The 35 snapshots
(`tests/it/snapshots/it__vttest__vttest_s{1,2,8}_NN.snap`) were checked by hand on 2026-11-16 against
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

### vttest M6: sections 3, 6 and 10 (scripted), run 2026-11-18

Same harness (80x24, `Terminal::spawn`, each screen captured once output is quiet for 400 ms,
Return sent as a raw CR as the app's legacy encoder does). 3.12 is "not implemented" by vttest
itself; 3.13 (keyboard layout) needs real key presses and is in the manual list below. Items 3.1-3.7
only change vttest settings and show nothing. Every reference is the expectation vttest prints or
implies on the screen; "by eye" marks a reference judged from vttest's own description of a set or
report (there is no second terminal to diff against). A screen is a mismatch when its text
shows what vttest calls a failure; the snapshots hold what the engine produces today. Second run
with `INSTA_UPDATE=no`: identical (the snapshots are deterministic).

| Screen | Verdict | Cause / note |
|---|---|---|
| 3.8 `s3_08_01` VT100 character sets, G0 and G1 | mismatch (D127) | Sets B (US ASCII) and 0 (DEC special graphics) match (by eye: the line-drawing table is the standard one). Set A (British) shows `#` where `£` is expected, and set 2 (Alternate ROM special graphics) shows plain ASCII instead of graphics (set 1 is plain ASCII, as expected). Cause: `alacritty_terminal` 0.26.0 / `vte` 0.15.0 `esc_dispatch` (`ansi.rs:1783-1812`) designates only `B` and `0`; every other final byte is dropped. Out of scope: SPEC FR-VT-1 lists "charsets (DEC special graphics)" only |
| 3.9 `s3_09_01` SI/SO, G1 = ISO Latin-1 | mismatch (by eye, D127) | The G1 row (SO) shows ASCII where vttest expects the Latin-1 upper half (`¡¢£...`). Cause: the 96-character designations (`ESC - A`, `ESC . A`, `ESC / A`) are not dispatched (same lines). Out of scope as above |
| 3.10 `s3_10_01` VT220 locking shifts (LS1R, LS2, LS2R, LS3, LS3R) | mismatch (by eye, D127) | GL rows show ASCII, GR columns show U+FFFD: vttest writes raw 8-bit bytes, which a UTF-8 engine cannot take as GR, and LS2/LS3 (`ESC n`, `ESC o`) and LS1R..LS3R are not implemented. Cause: core limitation plus UTF-8 only input (FR-VT-1). Out of scope |
| 3.11 `s3_11_01`, `s3_11_02` VT220 single shifts (SS2, SS3) | mismatch (by eye, D127) | The printed table shows ASCII for every code where Latin-1 (G2 / G3) is expected: `ESC N` / `ESC O` are not dispatched (`ansi.rs:1800-1815`, the final match has no `N` / `O`). Core limitation, out of scope |
| 6.1 `s6_01_01` ENQ answerback | match | Empty answerback, as with the default xterm and as the core (ignores ENQ); nothing to display |
| 6.2 `s6_02_01` LF/NL mode, NewLine set | match | Prompt screen |
| 6.2 `s6_02_02`, `s6_02_03` Return with NewLine set | match (fixed) | Was a mismatch (Return sent CR only). `inkterm-input` `KeyModes.line_feed_new_line` (from `InputModes`, `keys.rs` `key_modes`) makes Return and the numeric-mode keypad Enter send CR LF while LNM is set (xterm `input.c`); kitty disambiguate keeps its plain CR (xterm has no kitty protocol), modifyOtherKeys falls back to the same legacy path. The harness sends Return as the app's encoder does. Tests: `t_key.rs` `lnm_return_sends_cr_lf`, `keys.rs` `lnm_set_by_a_child_makes_return_send_cr_lf` (real PTY) |
| 6.3 `s6_03_01` DSR 5, DSR 6 | match (fixed) | Was a mismatch (absolute row in origin mode). `handler.rs` `device_status` now answers CPR itself, relative to the scroll-region top while DECOM is set (xterm); screen reads `5;1R` in both parts. Test: `engine.rs` `cpr_in_origin_mode_is_relative_to_the_scroll_region` |
| 6.4 `s6_04_01` DA1 | match | `?62;4;22c` ("VT200 family", sixel, colour): images are on by default, DA1 is `?6c` when they are off (`handler.rs` `identify_terminal`, FR-VT-5, 4.8). vttest accepts any answer and prints it |
| 6.5 `s6_05_01` DA2 | match (informational) | `>0;2600;1c`, the core's own value; vttest only decodes it. xterm answers differently; listed as xterm-specific in `tests/esctest/known-fail.txt` |
| 6.6 `s6_06_01` DA3 | mismatch (D128) | "not supported": DA3 (unit ID, `CSI = c`) is VT420 only and is not answered. Out of scope: DA1 declares level 62 |
| 6.7 `s6_07_01` DECREQTPARM (args 0 and 1) | mismatch (D128) | No report ("Bad format"): `CSI x` is not dispatched by the core and the wrapper does not answer it; VT100 legacy, not answered by decision |
| 10.1 `s10_01_01`, `s10_01_02` RIS | match | Prompt, then a cleared screen with the cursor at home and the next prompt |
| 10.2 `s10_02_01`, `s10_02_02` DECTST | match (by eye) | `CSI 2 ; 1 y` is ignored (no hardware); vttest shows no error code, which is the pass state of its text |
| 10.3 `s10_03_01`, `s10_03_02` DECSTR | match | The screen is kept (a soft reset must not clear it), D28 |

Counts: section 3: 0 match, 5 mismatch (4 items, D127); section 6: 7 match, 2 mismatch
(9 screens, D128); section 10: 6 match, 0 mismatch (6 screens). With the M1 result: section 1: 4 / 2
(D38), section 2: 13 / 2 (D38), section 8: 9 / 5 (D38). Every mismatch now has a D entry (D38, D127,
D128). 3.13 (keyboard layout) is manual: see the 5.3 row below, which shows the same screen.

### vttest M6: manual checklist, sections 4, 5, 7, 9 and 11 (owner runs)

D109: these need a human eye, key presses or timing. Run with the release app: open a window,
type `vttest` at the prompt, use the 80x24 default size (resize first if you changed it), type the
section number and Return, answer each screen with Return unless the row says otherwise. Each
screen states its own expectation; a row passes when the screen matches it (or the difference has
a D entry), and the owner writes `pass` / `fail` / `D<n>` in the last column. Screen texts below
were read from vttest 2.7 (20251205) at 80x24 on 2026-11-18 through the headless engine; "engine
shows" notes are what the engine produced there (only what the screen text itself revealed;
nothing was judged on a rendered window).

**Section 4: double-sized characters** (5 screens, Return between them)

| Screen | What to look for | Result |
|---|---|---|
| 4.1 80 columns, plain | "80 column mode"; one normal line, one double-width line, two lines of double width and height (top and bottom half), a second such pair; the left-margin markers `v` / `^` line up; last line `This is not a double-width line` is single size. Expected to differ, D129: the engine shows the lines at normal size (no DECDWL / DECDHL handling in the core: `ESC # 3..6` is dropped) | |
| 4.2 80 columns, attributes | Same layout; last line reads `This **is** a double-width line` with `is` bold/blinking and double width | |
| 4.3 132 columns, plain | As 4.1 in 132-column mode (DECCOLM, D38: not switched; the screen is drawn at 80) | |
| 4.4 132 columns, attributes | As 4.2 in 132-column mode (D38) | |
| 4.5 double-size frame | A box of line-drawing characters, two text lines `* The mad programmer strikes again *` in double height and double width, blinking bold; the frame closes on all four sides with no gaps | |

**Section 5: keyboard** (menu 5; needs the real keyboard; "Finish with TAB" screens end on TAB)

| Screen | What to look for | Result |
|---|---|---|
| 5.1 LED lights (4 screens plus the first) | "These LEDs should be on: L1 L2 L3 L4", then fewer. A software terminal has no LEDs: expected gap, D129 | |
| 5.2 auto repeat | Auto Repeat OFF then ON: hold a letter key; with OFF the terminal should not repeat. macOS key repeat is the system's: expected gap, D129 | |
| 5.3 / 3.13 keyboard layout (3.13 is the same screen, moved here from the scripted section) | Press every key shown on the keyboard drawing, shifted and unshifted, finish with Return: each key's glyph echoes, nothing prints a different character | |
| 5.4 cursor keys (ANSI cursor mode reset, set, then VT52) | Press the four arrows: reset mode echoes `ESC [ A` .. `D`, set mode `ESC O A` .. `D`; VT52 screen is a known gap (section 7) | |
| 5.5 numeric keypad (ANSI numeric, ANSI application, VT52 numeric, VT52 application) | Digits and `. , - Enter` on the keypad: numeric mode echoes the characters, application mode echoes `ESC O p` .. `y`, `ESC O l/m/n/M`; VT52 screens as above | |
| 5.6 editing keypad (normal, VT52) | Find / Insert / Remove / Select / Prev / Next keys: macOS has no such keys: record which of these keys the keyboard has and what each sends | |
| 5.7 function keys (normal, VT52) | F1-F20: `Normal mode (F6-F20, except xterm also F1-F5)`: F6-F12 send `ESC [ 17 ~` .. `24 ~`; F1-F4 send `ESC O P` .. `S`; F13-F20 as the app's encoder maps them (judge by the screen text) | |
| 5.8 answerback | Instructions for loading an answerback in a DEC VT set-up: expected gap (no answerback, matches 6.1), record `n/a` | |
| 5.9 control keys | Push each of the 32 CTRL combinations twice, including CTRL-S and CTRL-Q (must reach the program, no flow-control stall), finish with DEL | |

**Section 7: VT52 mode** (3 screens)

| Screen | What to look for | Result |
|---|---|---|
| 7.1 VT52 cursor movement | The screen is cleared, a centred rectangle of `*` with `!` inside on the left and right, and nothing else. Engine shows garbage (staircase of `:5*`, `:3*` ..): the core has no VT52 mode (`CSI ? 2 l`, `ESC <`), so expect a fail, D129 | |
| 7.2 VT52 character sets | The normal character set line and the special graphics set line (VT52 graphics); same expectation and cause | |
| 7.3 back to ANSI | `Testing S8C1T`, the CUP/DSR response `ESC [ 1 ; 1 R ok`, the IDENTIFY response `ESC [ ? 6 2 ; 4 ; 2 2 c` (DA1 with images on), "Verify operating level after restoring ANSI mode"; the screen should be clean after leaving VT52 | |

**Section 9: known bugs** (menu 9; none of these may show the bug)

| Screen | What to look for | Result |
|---|---|---|
| 9.1 bug A, smooth scroll to jump scroll (12 screens: intro, then one more line per Return) | Lines `Softscroll bug test, line N` stack at the bottom, none duplicated, cursor never disappears or moves up | |
| 9.2 bug B, scrolling region (2 screens) | Line 11 double-wide, line 12 cleared, then letters A-P written at the start of lines 12-24 and A-E scrolled away; K-P not confused. Double-wide is not drawn by the engine (see 4.1) | |
| 9.3 bug C, wide to narrow screen (1 screen) | Except for the one line, the screen is blank | |
| 9.4 bug D, narrow to wide (3 screens) | Blinking text at the bottom line, `If you can see this then the bug did not appear`; `1` repeats the test, `0` exits; the last screen ("things much worse") shows only repeated lines | |
| 9.5 bug E, cursor from double to single-wide line (1 screen) | `X` at line 3 column 100 per the screen text: on an 80-column grid it ends at the right margin or is clipped; judge by the screen text | |
| 9.6 bug F, column-mode escape sequence (2 screens) | Part 1 should be reverse and 132 columns, part 2 non-reverse and 80 columns. 132 columns is D38; reverse video must follow | |
| 9.7 wrap around with cursor addressing (1 screen) | `+` along the top, `*` down the right edge, `Push <RETURN>` at the bottom left: no wrapped characters in the wrong place | |
| 9.8 erase right half of double-width lines (6 screens) | The 80-character and 132-character single-width lines come back whole after a double-width / single-width toggle. Needs DECDWL (D129, see 4.1) | |
| 9.9 funny scroll regions (2 screens) | 20 lines of text and a scroll region; lines end up as the screen text says, nothing left behind outside the region | |

**Section 11: non-VT100 terminals** (menu 11; vttest lists its items by terminal level and each leaf
below shows its own pass text on the screen; an item whose number carries `*` is one vttest itself
marks as unsupported by the terminal level reported in DA1, record `n/a`)

| Item | What to look for | Result |
|---|---|---|
| 11.1 VT220: .1 reporting, .2 screen-display, .3 S7C1T / S8C1T, .4 printer (MC), .5 soft character sets (DECDLD), .6 DECSTR, .7 user-defined keys (DECUDK) | Each screen's printed expectation; DECDLD, MC and DECUDK are expected gaps (record D entry) | |
| 11.2 VT320: .2 cursor movement, .3 page-format, .4 page-movement, .5 reporting, .6 screen-display (.1 repeats 11.1) | Same; page controls (NP, PP, PPA...) are expected gaps | |
| 11.3 VT420: .2 cursor movement, .3 editing sequences, .4 keyboard control, .5 DECDMAC (`*`), .6 rectangular area, .7 reporting, .8 screen-display (.1 repeats 11.2) | Same; rectangular operations (DECCRA, DECFRA, DECERA, DECSERA, DECCARA, DECRARA) and left/right margins are expected gaps (esctest2 lists them) | |
| 11.4 VT520: .2 cursor movement, .5 reporting, .6 screen-display (.3 and .4 are `*`; .1 repeats 11.3) | Same | |
| 11.5 ISO-6429 cursor movement: .1 HPA, .2 CBT, .3 CHA, .4 CHT, .5 HPR, .6 VPA, .7 CNL, .8 CPL, .9 VPR | The text on each screen lands in the box or row it names | |
| 11.6 ISO-6429 colours: .1 disable colour switching, .2 colour test pattern, .3 SGR 0 reset, .4 BCE with ED/EL, .5 BCE with ECH/indexing, .6 VT102 features with BCE, .7 other ISO-6429 with BCE, .8 screen features with BCE, .9 SGR 22-27 | Each colour block is solid and the right colour; BCE (erase in the current background colour) fills the erased cells | |
| 11.7 other ISO-6429: .1 protected areas, .2 REP, .3 SD, .4 SL, .5 SR, .6 SU | Scroll direction and the repeated character count as printed; SL / SR need left/right margins (expected gaps) | |
| 11.8 xterm: .2 reporting, .3 set window title, .4 font features, .5 mouse features, .6 Tektronix 4014, .7 alternate screen, .8 dtterm window modify, .9 dtterm window report (.1 repeats 11.4) | Title shows in the window title bar; mouse screen reports clicks, drags and wheel in each encoding; alternate screen leaves the main screen intact; Tektronix, fonts and window operations are expected gaps | |

Row granularity for section 11 is one row per leaf menu item, not per screen: vttest prints 1 to
about 12 screens per leaf (a loop that adds one line per Return, for example) and each screen carries
its own expected text, so the screen count was not enumerated.

## Suites of the skin (M2)

| Suite | Where | Run | Notes |
|---|---|---|---|
| T-GOLD | `crates/inkterm-render/tests/it/t_gold.rs`, goldens `tests/golden/*.png` | `cargo test -p inkterm-render --test it t_gold:: -- --nocapture` | 27 scenes in `t_gold.rs` (33 goldens in `tests/golden/` with the six M4 multi-pane scenes of `t_multipane.rs`, below) rendered headless through Metal (pass A + pass B into `Rgba8Unorm`, sRGB encode and dither as on screen) with the look state from `skin::Skin` (the app's code), flicker frozen at 1.0, animations snapped, fixed 48x12 grid at 1x (one scene at 2x), bundled Courier Prime: default (Fresh), default_2x, style_seasoned/worn/clean, daylight, plain, plain_daylight, ref_preset, increase_contrast, colors_ink, colors_exact, boxdraw, wide_emoji, reading_mode, cursor_block/underline/bar, cursor_unfocused (hollow, 70% blur dim), cursor_on_reverse, fan_default, fan_desk_margin, bottom_strict, bottom_desk_margin, bottom_cursor_corner, carried, carried_fan (27 scenes; the last two are listed under T-LAMP). Tolerance: per-channel delta <= 2 on >= 99.9% of pixels. On a mismatch the actual image and a difference map go to `target/golden-diff/`. **Update after an intended change:** `INKTERM_UPDATE_GOLDEN=1 cargo test -p inkterm-render --test it t_gold::`, then review every changed PNG. Also: rendering the same scene twice is pixel-identical; the full-width `U+2500` line of the box scene has no lighter pixel at any cell edge (1x and 2x, M2 acceptance "tiles with no gaps"). The wide/emoji scene uses macOS system fonts (D50). Selection, search, split spill and images are added in M3-M5. Skips with a message without a Metal adapter |
| T-CONTRAST (M2 additions) | `crates/inkterm-render/tests/it/t_contrast.rs`, `tests/it/model_vs_render.rs` | as M0 | unchanged gates for both presets (still the gate; numbers in docs/STACK.md unchanged by M2), plus "Increase contrast": `light >= 0.40`, no emissive cell, dark ink >= 4.5:1 on every cell, both presets, cursor at the centre and in two corners. Model-vs-render: 2% at every cell centre (four scenes, worst 0.09%) plus every 7th pixel of the pixel row through the lamp origin at 1x (regression for the Metal `atan2` fan bug, docs/STACK.md "M2 skin decisions") |
| T-SEED | `crates/inkterm-app/src/convert.rs` (`tests::t_seed`) | `cargo test -p inkterm-app t_seed`; more cases with `PROPTEST_CASES=3000` (release) | property test through the production path (headless `Terminal` -> snapshot -> `row_into` -> `GridRow::seed`, the function pass A uses): random tagged lines with SGR attributes; after redraw, output scroll, viewport scroll back, row-only resize (no reflow), scroll back after it and resize back, every tagged line has exactly the seeds it had when first shown. 256 cases by default; run 2026-11-16 with 3000 cases: green |
| Skin state | `crates/inkterm-render/src/skin.rs` (tests) | `cargo test -p inkterm-render --lib skin -- --nocapture` | lamp path while typing (one column every 60-140 ms, stepped at 120 Hz): continuous (< one cell per frame), monotone, never past the cursor, no crossfade, settles; backspace reversal never passes the new target; long jump and reduced-motion crossfades; settles within 200 frames of a one-cell move and then reports no animation; ink-state map while typing with the eased lamp: no cell of the cursor row within 20 columns flips and no cell flips twice within 200 ms; focus dim to 0.70 and reading-mode ease; strikes 60% -> 100% over 60 ms, last 32 cells, none in plain mode; prints the settle time of both `follow_ms` readings (D40) |
| Lamp and ink model (M2 additions) | `src/model/lamp.rs`, `src/model/ink.rs` (tests) | `cargo test -p inkterm-render --lib` | row-wise lamp evaluation equals the point formula (1e-5) for a pose, a crossfade and reading mode; threshold decisions equal the contrast decisions at every `light * v` step; ink states move with their line ids on scroll |
| Look proposals (D52-D54) | `crates/inkterm-render/tests/it/t_contrast.rs`, `src/text.rs` (tests), `src/skin.rs` (tests) | `cargo test -p inkterm-render --test it t_contrast:: -- --nocapture` | `lamp_candidates_a_and_b` (gate): every gate for candidates a (45 / band 3.0) and b (56 / band 2.0), typing flips nothing within 10 columns and no cell twice; `proposal_half_angle_45` (gate): every gate at 45; printed diagnostics `diagnostic_rows_above_while_typing` (flip counts per half angle / drop / core / band) and `proposal_shadow_gate_4_5`, `proposal_shadow_gate_without_switch` (G1 outside the fan per ambient / emissive Y / vignette); `text::weights_use_real_faces_and_synthesise_the_rest`; `skin::point_target_equals_its_cell`. Images: `just shots-m2-proposals` (`docs/m2/lamp-half45.png`, `lamp-candidates.png`, `shadow-legibility.png`, `font-weights.png`) |
| Soft lamp, async map (D55, D56) | `src/model/lamp.rs`, `src/skin.rs`, `tests/it/model_vs_render.rs`, `tests/it/t_contrast.rs` | `cargo test -p inkterm-render` | `soft_lamp_has_no_kink_at_the_lamp_row`; two soft scenes in model-vs-render; spec soft and candidates a/b with and without soft in `lamp_candidates_a_and_b`; `async_map_job_equals_the_synchronous_update_and_drops_stale_results`. Image `docs/m2/lamp-soft.png` (`just shots-m2-proposals`) |
| Cursor blink (D57) | `crates/inkterm-render/src/model/blink.rs`, `src/content.rs`; `crates/inkterm-app/src/convert.rs`, `src/cli.rs`; `crates/inkterm-term/src/tests/engine.rs` | `cargo test -p inkterm-render --lib blink`, `cargo test -p inkterm-app blink`, `cargo test -p inkterm-term cursor_blink` | State machine with a frozen clock: default blinks (500 ms hold, 600 ms off / on), every deadline lands on a phase change and no extra update changes anything, typing shows the cursor at once and pauses, idle timeout (optional, default none) ends with the cursor on and no deadline, unfocused / hidden / occluded / Reduce motion steady and visible, application request overrides `cursor.blink` both ways. Cell level: a blink phase rebuilds no row, only the I-beam instance comes and goes. End to end (headless `Terminal` -> snapshot -> inputs -> overlay): DECSCUSR 0-6, RIS, mode 12 set / reset (including `cnorm` on the default cursor) and the phase sequence of the guide cursor, steady hollow when unfocused. Not covered by T-GOLD (a blink phase is the existing cursor goldens with and without the overlay) |
| Interaction pulled forward (D58) | `crates/inkterm-app/src/paste.rs`, `src/select.rs`, `src/convert.rs`, `src/cli.rs`; `crates/inkterm-term/src/tests/engine.rs` | `cargo test -p inkterm-app`, `cargo test -p inkterm-term --lib` | Paste: bracketed wrapping, C0/C1 stripping (ESC, the end marker, BEL, NUL, DEL, C1 CSI), TAB/LF/CR kept, unbracketed single line sent, multi-line and CR refused, empty refused; dropped paths shell-escaped. Selection: click counting (single / double / triple, cycle, timeout, other cell), cell side, auto-scroll direction; viewport spans for the highlighter (multi-row, clipped select-all); word selection with SPEC 7 separators; line selection joins wrapped lines and trims trailing spaces. Engine: `clear_history` (Cmd+K) drops history and keeps the screen, `jump_to_prompt` moves between OSC 133 `A` marks and reports `false` without marks. CLI: 100x30, copy-on-select, bell and `--select` flags. Screenshot of the highlighter: `docs/m2/selection.png` (`target/release/inkterm --render-occluded --focus on --cols 60 --rows 12 --select 1,6-3,14 --shot-after 2500 docs/m2/selection.png -e /bin/sh -c 'printf ...; sleep 10'`; `--select R1,C1-R2,C2` selects viewport cells before the shot). Not automated (needs a person at the keyboard and mouse): drag gestures, NSAlert on close, NSBeep, Dock bounce, key repeat without the accent chooser, pointer hiding, IME candidate position, font zoom, fullscreen |
| Bottom lamp model (SPEC 3.3.2 / 3.3.3) | `crates/inkterm-render/tests/it/t_contrast.rs` (`bottom_gates_everywhere`), `tests/it/model_vs_render.rs`, `tests/it/t_gold.rs`, `src/skin.rs` (`bottom_model_fixture_rests_in_the_padding_and_follows_x_only`), `crates/inkterm-app/src/cli.rs` | `cargo test -p inkterm-render` | Default (no floor, Q17): relaxed regression floors G1 1.80, G2 1.80 (Worn 1.70) with the worst cells printed and no ink flips (`bottom_relaxed_gates`); strict gates (`--lamp-gates strict`) G1 >= 7, G2 >= 4.5 (Worn 3.0) on every cell with zero emissive cells: cursor centre and four corners, reading mode, fixture carried over the window; prints the computed floor and per-style minima with their cells (docs/STACK.md). Model-vs-render with floor and tint (four bottom scenes). Goldens: every lamp-lit scene re-rendered for the bottom model (margin 0, I-beam, fixture), new `fan_default`, `fan_desk_margin`, `bottom_strict`, `bottom_desk_margin`, `bottom_cursor_corner`. Skin: fixture rests in the bottom padding, typing down the page never moves it vertically, clamp at the first / last column, carry hook detaches 1.5 cell heights below the pointer and returns. The fan tests (`spec` rows of T-CONTRAST, D52 candidates, kink test, crossfade) now set `lamp.model = fan` explicitly. Comparison images: `tests/tools/bottom/compare.sh` -> `docs/reference/compare-bottom-mock9.png` and `-closeup.png`; sampled dE against the mock in docs/STACK.md "Mock match"; cone shape in `t_lamp_shape` (D71) |
| Bottom lamp cone shape (SPEC 3.3.2, D71) | `crates/inkterm-render/tests/it/t_lamp_shape.rs` | `cargo test -p inkterm-render --test it t_lamp_shape::` | CPU model only, 100x30: `straight_edge_through_the_fixture` (half angle 44 / 56, tilt 0 / +-20: the edge is a straight line through the fixture), `penumbra_widens_linearly_with_the_distance`, `illuminance_matches_the_law_on_the_axis` (`E = (1 + r^2 / h^2)^-1.5`), `no_horizon_ridge_at_the_cursor_row`, `narrow_cone_leaves_the_top_corners_dark` |
| T-LAMP (carry, M3) | `crates/inkterm-app/src/carry.rs`, `crates/inkterm-render/src/skin.rs` (`carry_grab_follow_and_eased_return`), `src/model/geometry.rs` (`resting_fixture_never_intersects_the_grid`), `tests/it/t_gold.rs` (`carried`, `carried_fan`) | `cargo test -p inkterm-app carry`, `cargo test -p inkterm-render` | Option+click on / off the lit area, past 4 pt (rectangle), mouse mode (Option to the app, Shift+Option carries), Ctrl / Cmd precedence, disabled (plain / lamp off), mouse while held (local, nothing forwarded, re-grab no-op, rectangle keeps the lamp), keys (modifier-only, Cmd shortcut, delivered key, Esc consumed, ending shortcuts, paste, end); skin: grab crossfade by the 40% rule, pointer motion never crossfades, return is a continuous sweep, reduced-motion crossfades; resting fixture never intersects a grid cell (6-48 pt, 1x / 2x, margins, odd window sizes). Not yet: pane switch and config reload (no splits / config before M4) |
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
| Multi-pane | `crates/inkterm-render/tests/it/t_multipane.rs` | `cargo test -p inkterm-render --test it t_multipane:: -- --nocapture` | Goldens `bottom_split_2pane`, `split_spill`, `split_2x2`, `tabbar_paper`, `search_pill`, `banner` (T-GOLD tolerance, `INKTERM_UPDATE_GOLDEN=1` to regenerate); sheets reach the window edges and dividers are desk; chrome rects and text drawn after the sheets; fixture clamped to the focused pane; crossfade on a pane-focus change; unfocused sheets dimmed on the lamp term and fading with the focus, ambient equal on focused and unfocused panes (D77); T-CONTRAST `bottom_2x2_split`; `height_factor_is_the_named_constant` (`BOTTOM_HEIGHT_FRAC`); four-pane frame time. GPU tests skip without a Metal adapter |
| Render config | `crates/inkterm-render/tests/it/t_render_config.rs` | `cargo test -p inkterm-render --test it t_render_config::` | Paper colour replaces the theme paper and is the rendered sheet; cursor colour recolours the cursor; selection colour is the highlighter; spacing changes the cell metrics and glyphs still draw; ligatures shape across cells only when on and change the rendered cells; preedit drawn underlined at its cell |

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
| Profiles, last good config, reload | `crates/inkterm-config/tests/it/t_cfg.rs` | `cargo test -p inkterm-config --test it t_cfg::` | profile resolution base -> `[profiles.default]` -> named profile (font, ink, lamp incl. `lamp.bottom`, appearance, scrollback, command, cwd, env merge), clamping and the per-profile `[window]` warning inside profiles, `--profile` with an unknown name; `LiveConfig` keeps the last good config on a rejected reload and shows its errors; a real FSEvents watcher on a temp dir under `target/tmp`: plain write, invalid file (errors, config kept), editor atomic save (write + rename), a burst of five saves gives one reload with the final content, identical content and unrelated files deliver nothing, deletion keeps the config; a file created later inside directories that do not exist yet (the default file via `create_default_file`, never overwritten) and edited afterwards. About 4 s (quiet periods of 0.8 s are part of the test) |

## Workspace sidebar (M10, WP-SB10, `docs/specs/sidebar.md` section 5)

| Suite | Command | What it checks |
|---|---|---|
| T-SB-PTY `sidebar_pty_real` (`crates/inkterm-app/src/sidebar_pty.rs`) | `cargo test -p inkterm-app sidebar_pty_real` (runs in `just test`) | A real PTY through the real engine feeds the workspace crate's `Sidebar` the way `win/events.rs` does, with the prompt marks on and off: `sleep 1` shows running (also with marks off, D294) then OK, `false` -> failed `1`, Ctrl+C -> no result, an empty Enter changes nothing, a `cd` emits `Cwd` and the automatic workspace name follows, `yes \| head -1000` while the window is unseen sets the unseen flag once (the app's gate `SidebarFeed::wants_output`). zsh and `/bin/bash` 3.2 always; Homebrew bash >= 4.4 and fish only when installed (a skip line otherwise). About 22 s. |
| T-SB-E2E `sidebar_e2e` (`crates/inkterm-app/tests/it/sidebar_e2e.rs`, ignored) | `just e2e-sidebar` | Real debug binary hidden (`--bench-hidden --no-flicker`, `e2e-hooks`, `env -i`, temporary HOME / XDG / ZDOTDIR / TMPDIR, no installed Inkterm touched), hook `INKTERM_SIDEBAR_E2E=script:<name>` (`src/win/sidebar_e2e.rs`): three workspaces through the real action dispatch, `true` / `false` / `sleep 3` typed into real zsh PTYs with OSC 133 (rows with marks and elapsed text reported to stderr), a switch to the first workspace (its unseen OK clears), then 0 frames, 0 applies, 0 outputs and 0 deadline recomputes over 5 s idle with the sidebar shown (FR-SB-16 R7); a two-workspace scenario; idle with `mode = "never"`: 0 sidebar views built in the whole run (R2); PTY-ALIVE: the child of a tab torn off into a new window (`UserEvent::TabDragReleased`) keeps its pid and keeps writing ticks. The relaunch and restore step of the spec is T-SB-SESSION: automation runs (`--exit-after`) never write the session file. Needs a GUI session. About 20 s for the four tests. |
| T-BENCH `sb_cpu`, `sb_mem`, `sb_mem64` (`crates/inkterm-app/tests/it/sidebar_cpu.rs`, ignored) | `just bench-sidebar` (`INKTERM_SB_BENCH_SMOKE=1` for a short run without gates) | Release binary hidden with the hook, run ALONE: 3 workspaces x 2 tabs, `sleep 120` with OSC 133 marks. Per round one run with the sidebar shown and one hidden (started together); CPU over the minute after the first one from `ps` at the hook's `armed` / `span` lines, shown minus hidden, median of 5 <= 0.3% of one core, frames <= 2 (FR-SB-15); `phys_footprint` after the span (D264 sampling) of a second pair without a running command (scenario `mem`, so both runs draw the same frames) shown minus hidden, median of 5 <= 2 MB. `sb_mem64`: 4 tabs x 16 panes in one 300x100 window against one pane: (footprint difference) / 63 <= 40 MB per additional pane (SPEC 9) and 0 frames / applies / recomputes over 30 s idle (FR-SB-16 R6, R7). About 12 minutes. |
| hook guard (`tests/it/hook_guard.rs`) | `just test`, `just wanderer-hook-guard` | A default (and release) build has no `INKTERM_SIDEBAR_E2E`, `INKTERM_SIDEBAR_E2E_SPAN`, `sidebar e2e: bench64` or `sidebar e2e: span` string. |
| Bench rows (`tests/tools/bench.sh`, stage `bench`) | `just bench` | "settings sidebar.width" (FR-SB-16 R5; its `atlas_or_pipeline_creations` = 0 is the R9 check) and the 64-pane rows: memory per additional pane <= 40 MB and 0 frames idle at 64 panes (R6, R7). |

## M5 suites (extras: hotkey window, sounds, images, shell integration)

All rows below run inside `just check` (`cargo test --workspace`) unless marked otherwise.

| Area | Suite | Command | What it checks |
|---|---|---|---|
| Hotkey | `crates/inkterm-app/src/hotkey.rs` (tests) | `cargo test -p inkterm-app hotkey::` | chord table, `ctrl+grave` registers the ANSI (0x32) and ISO (0x0A) physical keys, modifier mapping, media keys and unsupported characters refused with a message (D6), `enabled = false` plans nothing and creates no manager, default settings register nothing |
| Hotkey | `crates/inkterm-app/src/hotkey_panel.rs` (tests) | `cargo test -p inkterm-app hotkey_panel` | pure geometry and motion: full-width frames hanging from the top, height clamped and rounded, screen under the mouse else the first, monotone easing with fixed ends, hide is the time mirror of show, Reduce Motion fades instead of moving (D86), slide summary, direction check, a slow frame counts as a failure |
| Hotkey | headless focus proof (debug builds, `INKTERM_HOTKEY_SELFTEST`) | see `docs/STACK.md` "Hotkey window" | panel becomes key over another frontmost app, `Focused(true)` and a key event reach the pane, `NSApp.isActive` true while the frontmost application is unchanged (D89). Not part of `just check` |
| Hotkey | `crates/inkterm-app/tests/it/hotkey_lifecycle.rs` (real windows, debug hook `INKTERM_HOTKEY_LIFECYCLE`) | `just e2e-hotkey` | D119: the panel shown, hidden and shown again, then quit while shown, hidden or sliding, or closed while shown or sliding, through `App::exiting` and `App::close_win`; the process exits 0 without a panic (before the fix: SIGABRT in winit's `WindowDelegate` drop). Needs a GUI session; not part of `just check` |
| Sounds | `crates/inkterm-audio/src/*.rs` (unit) | `cargo test -p inkterm-audio --lib` | deterministic generator, committed WAVs equal the generator output (`gen-sounds --check`), WAV round trip and bad input, embedded bank layout, no immediate repeat over 10k draws, pitch / gain ranges, limiter 12/s, strength -> bell family, voice cap 8 (oldest stolen), output clamped |
| Sounds | `crates/inkterm-audio/tests/it/engine.rs` | `cargo test -p inkterm-audio --test it engine::` | engine against a fake output (no device): lazy open, pre-open, close after silence and reopen, `play` never blocks, key repeat limit, bell not limited, mute silences typing but not the bell, volume, stale typing sounds dropped after a slow open, bell throttle, health and recovery after a failed open |
| Sounds | latency (`#[ignore]`) | `cargo test -p inkterm-audio -- --ignored latency` | enqueue -> first output callback <= 20 ms on a real device (FR-SND-2, SPEC 9). Manual: needs an audio output; result goes to `docs/PERF.md` |
| Sounds | `crates/inkterm-app/src/sound.rs` (tests) | `cargo test -p inkterm-app sound::` | user key -> sound kind table (program output never plays), Secure Keyboard Entry mute matrix and live changes (FR-SND-3), bell plays with `sound.enabled = false`, `macos::beep` fallback when the device failed or there is no engine, pre-open when sound turns on |
| Images (T-IMG) | `crates/inkterm-term/tests/it/t_img_core.rs` | `cargo test -p inkterm-term --test it t_img_core::` | pure kitty / iTerm2 / sixel parsers and decoders under the SEC-5 limits: header limits before allocation, zlib bomb and input cap, oversized PNG refused by peak memory, file transfer refused by default (D84), kitty `t=t` sibling temp dir, FIFO (no blocking) and `t=s` refused (`sec5_*`), decode pool timeout and panic survival, bounded queue, store LRU and delete targets, never-panic property tests |
| Images (T-IMG) | `crates/inkterm-term/tests/it/t_img.rs` | `cargo test -p inkterm-term --test it t_img::` | images in the engine: placement at the stream position, cursor rules (D90), replies and quiet modes, delete with and without free, erase / scroll / scroll region / alternate screen / reflow rules (D92), DA1 with sixel only while images are on (D91), memory limit evicts the least recently used image, `memory_limit_mb = 0` refuses images, disabled path discards without replies, property "placements never outlive their cells" |
| Images | `crates/inkterm-render/tests/it/t_images.rs`, `t_gold.rs` (`golden_images`), `t_multipane.rs`, `model_vs_render.rs` | `cargo test -p inkterm-render` | texture cache upload budget, keys by id and generation, eviction of unreferenced textures (256 MiB LRU, D88); goldens `image_kitty`, `image_sixel`, `image_scrolled`, `image_clipped`, `image_selection`, `image_z_above` (`t_gold.rs`) and `image_split_clipped` (`t_multipane.rs`); image pixels equal source x `lit(p)`. GPU tests skip without a Metal adapter |
| Images | app glue, end-to-end and memory cap | see `docs/m5/images.md` | WP9 records the headless end-to-end test and the manual `kitty +kitten icat`, `imgcat`, `img2sixel` checks there |
| Hosts (T-HOST) | `crates/inkterm-askpass/tests/it/helper.rs` | `just askpass-test` | the real helper with the real `ssh` and `sshd -i` over a pipe, a keychain file of its own: one answer for each connection, no answer to a foreign prompt, hold, an updated bundle still reads |
| Hosts (T-HOST) | `crates/inkterm-app/tests/it/hosts_e2e.rs` | `just e2e-hosts` | the real app, hidden, with stubs for `ssh` and the helper: connect, refusal and hold, Enter, both forms, no password in any file, quit, attach and reboot |
| Shell integration (T-SH) | `crates/inkterm-term/tests/it/t_sh.rs` | `cargo test -p inkterm-term --test it t_sh::` | OSC 133 marks and jump targets through scrollback and reflow, command output ranges (D-on-one-row, no trailing newline, next prompt without D, none on the alternate screen), `CommandFinished` status and duration, duplicate marks once, OSC 7 local hosts only and percent decoding, OSC 1337 CurrentDir absolute only, `prompt_marks = false`; the shipped `inkterm.zsh` / `.bash` / `.fish` run in a real PTY (each skipped with a message when that shell is not installed), including `sh_osc7_hostile_directory_name_is_percent_encoded` (a directory name with ESC, BEL, newline, `\e`, `%`, quotes: no injected title / clipboard event, OSC not cut short, plain-character names round-trip exactly) |
| Shell integration | `crates/inkterm-app/src/act/shell.rs`, `notify.rs`, `cli.rs` (tests) | `cargo test -p inkterm-app` | output ends found by line identity, outside the viewport, alternate screen id space, output longer than three pages selected whole; notification policy (threshold, attended pane, first-use permission, denied / unbundled fallback, banner needs a visible pane, texts; D94); `inkterm shell-integration` prints one quoted `source` line per shell, rejects unknown / missing shells and extra arguments, prefers the bundle folder over the repository |
| Shell integration | gutter marks | `cargo test -p inkterm-render --test it t_gold::` | golden `prompt_marks` (3 pt bar, red when failed, lit by the lamp) |

### M5 manual checks (need a person, a display or a bundled app)

| Area | Steps | Where recorded |
|---|---|---|
| Hotkey | real key press over another app's fullscreen Space, typing at once, hide returns focus, slide timing lines, ISO key | `docs/m5/hotkey.md` |
| Sounds | `sound.enabled = true`, type in a shell (key, space, return, backspace variants), hold a key (at most 12/s), `printf '\a'` with sound off (bell still plays when `bell.audio = true`), Secure Keyboard Entry on mutes typing; `--ignored latency` on the reference machine | M5 demo record |
| Images | `kitty +kitten icat`, `imgcat`, `img2sixel` display, scroll and erase correctly; memory cap | `docs/m5/images.md` |
| Shell integration | `inkterm shell-integration zsh >> ~/.zshrc` from `Inkterm.app`; prompt jumps (Cmd+Up/Down), failed-command gutter mark, "Copy command output" context item; command-finished notification from the bundled app: first-use permission prompt, notification with the app in the background, Dock bounce + banner when permission is denied and under `cargo run` | M5 demo record |
| IPC command confirmation (D121) | With Inkterm running, from another app (for example Terminal.app, not from Inkterm) run `<path>/inkterm -e /bin/echo hi` (only `/bin/echo`, never another command). Expect the dialog with the caution icon, the command box, Folder, Requested by and Started by, Cancel highlighted (default) at the right and Run to its left. Press Return: the dialog closes, no window opens and nothing runs. Repeat and click Run once to see the window run `echo hi`. Offline look check without a dialog: `target/debug/inkterm --render-ipc-dialog out.png` (debug builds only; draws the same alert off screen, flatten the transparent PNG on a dark background to read it) | M6 owner check |

## T-FUZZ (M6 WP1)

`cargo-fuzz` crate in `fuzz/` (SPEC 10; not a workspace member, its own `Cargo.lock` copied from the root one so versions match). It builds with one pinned nightly through `rustup` (D103), `nightly-2026-11-15`, used only for fuzzing; the stable build is untouched. Install once: `brew install rustup`, `rustup toolchain install nightly-2026-11-15 --profile minimal`, `cargo +nightly-2026-11-15 install cargo-fuzz --locked` (rustup is keg-only: the recipes put `/opt/homebrew/opt/rustup/bin` and `~/.cargo/bin` first on `PATH` themselves).

| Target | Covers | Input format |
|---|---|---|
| `pty_stream` | PTY bytes into the pre-parser and the core (`Terminal::headless`), images on with small limits | raw stream; `FF FE rows cols` = resize, `FF FD` = end of a feed chunk |
| `kitty_graphics` | kitty APC assembler (`images::kitty::Assembler`) and decode of accepted transmissions; file transfer off | APC payloads (bytes after `G`) separated by `FF` |
| `sixel` | `images::sixel::SixelDecoder` in two chunks | byte 0 = P1, byte 1 = P2, byte 2 = split point, rest = data |
| `iterm_osc1337` | `images::iterm::Assembler` (File, MultipartFile, FilePart, FileEnd) and decode | OSC payloads (bytes after `1337;`) separated by `FF` |
| `key_encoder` | `encode_key` over legacy, modifyOtherKeys and kitty, all modes | `arbitrary::Unstructured` bytes |
| `config_parser` | `inkterm_config::parse` | UTF-8 TOML text |
| `mux_frames` | `inkterm_mux_proto` `Decoder`, `decode_control`, `DataFrame::from_frame` (T-SS-FUZZ) | byte 0 = read size - 1, rest = the byte stream |

Seed corpora are checked in at `fuzz/corpus/<target>` (small, hand-made). Runs write new inputs to `target/fuzz-work/<target>` (git-ignored), never to the checked-in corpus; crash reproducers go to `fuzz/artifacts/<target>/`. The fuzz build has debug assertions on, so `debug_assert!` failures count as crashes.

| Command | What it does |
|---|---|
| `just fuzz <target> [secs]` | one target, default 60 s |
| `just check-long` | every target 120 s (SPEC: 2 minutes per target) |
| `just fuzz-gate` | M6 gate: every target 1800 s (30 CPU-minutes, one process each), 3 h in all; a crash in one target does not stop the others and the recipe fails at the end |

`cargo fuzz` 0.13.2 has no `--locked` option: `fuzz/Cargo.lock` must match the root `Cargo.lock` for the shared crates (copy it again after a dependency bump, then let cargo add `libfuzzer-sys`).

`just check` includes `fuzz-check` (D130): a type-check of the fuzz crate with the pinned nightly, so API drift in the product crates fails the gate; skipped with a notice when the nightly is not installed.

Replay a reproducer: `cargo +nightly-2026-11-15 fuzz run --fuzz-dir fuzz <target> <file>`.

Gate run 2026-11-18 (`just fuzz-gate`, 1800 s per target; logs `target/fuzz-gate.log` and `target/fuzz-gate-rerun.log`, not tracked): `kitty_graphics` 12 049 369 runs, `sixel` 12 608 617, `iterm_osc1337` 9 384 886, `config_parser` 49 630 921, all clean. `pty_stream` crashed in the first pass (deadly signal; fixed in the engine, D123 and the TAB / pending-wrap line-tracker fix with regressions in `src/tests/line_identity.rs`) and `key_encoder` failed to build in the first pass (missing `line_feed_new_line` field, D130; not a crash); the rerun of both was clean: `key_encoder` 966 446 895 runs, `pty_stream` 1 626 039 runs. Engine or encoder changes made after the rerun are not covered by it: run `just fuzz-gate` again before the release tag (RELEASE.md, Release step 1).

## Skipping pixel comparisons (D111, D135)

`INKTERM_SKIP_PIXEL_GOLDENS=1` makes every test that compares rendered pixels with a golden image, the CPU lamp model or fixed colours print `skipped (INKTERM_SKIP_PIXEL_GOLDENS): pixel comparison` and return (helper `skip_pixel_goldens()` in `crates/inkterm-render/tests/common/mod.rs`). CI sets it (hosted runners have no stable GPU); the local `just check` does not, so the goldens run. The affected tests are listed in D135; render-versus-render and logic checks (counters, geometry, model maths, glyph presence) always run.

## Distribution build (M6 WP8, D104, D110)

`just dist` builds the universal, ad-hoc signed `target/dist-pkg/Inkterm.app` and the compressed `target/dist-pkg/Inkterm-<version>.dmg` (version from the workspace manifest, 0.1.0). Both targets (`aarch64-apple-darwin`, `x86_64-apple-darwin`) are built with `[profile.dist]` (inherits release: fat LTO, `codegen-units = 1`, `strip = "symbols"`, `panic = "unwind"` kept for SEC-6) through the rustup toolchain 1.98.1 (`/opt/homebrew/opt/rustup/bin` is put first on `PATH` inside the recipe only; installed with `rustup toolchain install 1.98.1 --profile minimal -t aarch64-apple-darwin -t x86_64-apple-darwin`, D102). The slices are joined with `lipo -create`; the bundle is assembled as in `just bundle`; `codesign --force --sign - --options runtime --timestamp=none` (hardened runtime, no entitlements, D125); `hdiutil create -format UDZO` of `Inkterm.app` plus an `/Applications` symlink (D126; macOS prints a deprecation warning for `hdiutil create`, kept). `RUSTFLAGS` remaps `$HOME/.cargo/registry/src` to `/cargo` and the workspace root to `/inkterm` (D124), and the shell-integration source-tree fallback exists only in debug builds. No notarization, no network (`--locked --offline`).

Checks after `just dist` (B = `target/dist-pkg/Inkterm.app/Contents/MacOS/inkterm`):

| Check | Command | Expected |
|---|---|---|
| Both slices | `lipo -archs B` | `x86_64 arm64` |
| Only system libraries | `otool -L B` | only `/System/...` and `/usr/lib/...`; nothing from `/opt/homebrew` |
| Signature | `codesign --verify --deep --strict target/dist-pkg/Inkterm.app` | exit 0 |
| No local paths | `strings B \| grep -c /Users/` | 0 (D124) |
| Size | `ls -l B target/release/inkterm` | dist universal vs release arm64 only |
| arm64 slice runs | `B --render-occluded --exit-after 3000 -e /bin/sh -c 'sleep 10'` | exit 0; `--exit-after` is an automation run, so it never forwards to a running instance |
| DMG | `hdiutil attach -readonly -nobrowse -mountpoint DIR target/dist-pkg/Inkterm-<version>.dmg`, `ls DIR`, `codesign --verify --deep --strict DIR/Inkterm.app`, `hdiutil detach DIR` | read-only mount, contains `Inkterm.app`, signature valid |

The x86_64 slice is never executed on the build machine (no Rosetta, D104); its smoke run is a CI job (WP10).

Run 2026-11-18 (macOS arm64): `lipo -archs` = `x86_64 arm64`; `otool -L` system only; `codesign --verify --deep --strict` passed (also on the mounted copy); binary 23 847 600 bytes universal (arm64 slice 11 461 296) vs 19 585 576 for the arm64 release binary (with line tables); arm64 launch with `--exit-after 3000` exited 0 and logged `session end`; DMG 14 100 644 bytes, mounted read-only (`hfs, read-only`), contains `Inkterm.app`.

Run 2026-11-18 with D124-D126 (macOS arm64): `lipo -archs` = `x86_64 arm64`; `otool -L` system only; `strings B | grep -c /Users/` = 0; `codesign -dv` flags `adhoc,runtime`, no entitlements; `codesign --verify --deep --strict` passed (also on the mounted copy); universal binary 23 798 416 bytes; arm64 launch with `--exit-after 3000 -e /bin/sh -c 'echo hi; sleep 10'` exited 0; DMG 14 917 879 bytes, mounted read-only, holds `Inkterm.app` and `Applications -> /Applications`. Shell-integration tests (`cargo test -p inkterm-app shell_integration`, `scripts_come_from_the_bundle...`) pass.

## Performance budgets (M6 WP5, SPEC 9, D105, D113, D114)

`echo-loop` (D113) is a binary target of `inkterm-term` (`crates/inkterm-term/src/bin/echo_loop.rs`): raw mode on stdin, prints `echo-loop ready` once, then writes every byte it reads straight back. Run it by hand with `cargo run --release -p inkterm-term --bin echo-loop`, or as the pane command: `target/release/inkterm -e target/release/echo-loop`.

`just bench` (`tests/tools/bench.sh`) runs every automatable row of SPEC 9 and prints the value next to its budget with PASS / FAIL (exit 1 on a FAIL). GUI rows run as separate automation instances (`--exit-after` / `--bench-cat`: no forwarding to a running instance) with `HOME` pointed at a scratch directory, `--bench-hidden --focus on` (D133: the window is created hidden and never ordered front, so the owner's screen is never disturbed; it needs `--exit-after`, implies `--render-occluded`, and frames go to the offscreen target because a hidden window has no drawable; the throughput run adds `--exit-after 300000` as a safety timeout). For a visible run set `INKTERM_BENCH_GUI_FLAGS="--render-occluded --focus on"` (or an empty string for a plain window) and a 200x60 grid. While a fuzz run is alive (`pgrep -f 'cargo-fuzz|libfuzzer|just fuzz'`) every row carries `PROVISIONAL (fuzz load)`.

| Row | How it is measured | Judged on |
|---|---|---|
| Throughput, max frame gap | `tests/tools/throughput.sh` (`--bench-cat`, 100 MB mixed file through the real PTY into the engine), 3 runs | lowest MB/s, longest gap |
| Cold start | release app with `echo-loop` as the pane command, 5 runs; info log line `first output frame after process start ms=N` (first presented frame whose snapshot holds visible text; the shell and rc files are excluded; the clock starts in `main()`, so process exec and dyld time, a few ms, is not counted). Warm file cache: a purge needs root and is not done | median |
| Idle CPU (3 cases) | 6 s warm-up, then 18 s: `ps -o cputime` delta of the process, `frame=` lines of the debug log | CPU %, frames (0 for the flicker-off, blink-off case) |
| Memory, one pane | 20 000 lines into one pane (10 000 lines scrollback); once the shell has written them (marker file) and 3 s have passed, five `ps -o rss` samples 1 s apart; `footprint -p` is printed as information only (D114); no images (D96) | largest sample |
| Sound latency | `cargo test --release -p inkterm-audio --test it engine:: -- --ignored latency --nocapture` (real output device, gain 0, silent) | worst of 20 |
| Hotkey slide | debug build, hook `INKTERM_HOTKEY_LIFECYCLE=quit-hidden` shows and hides the panel (a panel flashes on screen for about 2 s); the `SUMMARY` slide line is printed. SPEC 9 has no numeric budget (D86: 200 ms ease-out), so the row is INFO | - |
| Frame CPU (lamp-only, full damage), GPU time per frame | `proto --bench` (`just bench-proto`), 200x60 at 2x; CPU p95, GPU as the wall-time upper bound of 300 back-to-back frames | p95, wall |
| Criterion | `cargo bench -p inkterm-term --bench snapshot`: `snapshot_into` 200x60 (SPEC 5.5, 0.3 ms); the parse throughput is informational | mid estimate |

Not automated (no hook, manual): memory per additional pane (open a split in a release build with the same output and compare `ps -o rss`; budget 40 MB), occluded or minimised window 0 frames (put the display to sleep with a pane running, count `frame=` lines in `~/Library/Logs/Inkterm/inkterm.log` at `INKTERM_LOG=debug`), live resize.

Owner visible run (the real blink and flicker budgets; hidden mode renders offscreen without a present): quit other Inkterm instances, then `INKTERM_BENCH_GUI_FLAGS="" just bench` (plain visible window, real present; use `--render-occluded --focus on` instead on a locked screen). This run also executes the hotkey-slide row, which is skipped in hidden mode. Read the idle rows and the "(... per frame, offscreen)" lines of a hidden run only as relative numbers. Steps: docs/m6/SIGNOFF.md, step A.

### Key latency, owner run (`just latency-owner`, D105)

The owner types for 60 s in a live session; nothing is injected (no Accessibility permission, no event tool).

1. Stop other instances if you want a quiet machine (the recipe never touches them: it is a separate automation instance), and close heavy apps.
2. Run `just latency-owner`. A 200x60 Inkterm window opens with `echo-loop` and closes by itself after 60 s.
3. Click the window and type at your normal speed for the whole minute: letters, spaces, Return, no pasting (about 300 keys or more; the summary warns below 200).
4. The recipe prints one line, for example `key latency: 412 keys, p50 3.57 ms, p95 4.83 ms, p99 5.26 ms, max 5.68 ms; budget p99 <= 8 ms PASS`. Paste it into docs/PERF.md "M6".

How it works: with `INKTERM_LATENCY_LOG=<file>` the app stamps each key press when the key event is received (entry of `Win::key`), and stamps the frame submitted for present after the first pane snapshot with damage taken after the key was written (`echo-loop` writes nothing but the echo). One line `key_to_present_us N` per key goes to the file (`target/bench/latency.log`, mode 0600); without the variable no probe exists. `tests/tools/latency-summary.py FILE [--budget-ms 8]` prints count, p50, p95, p99 (nearest rank) and PASS / FAIL against the 8 ms p99 budget (exit 1 on FAIL or an empty log). Smoke test of the summariser on a generated log (no GUI): `python3 -I tests/tools/latency-summary.py FAKE.log`.

## T-SOAK (M6 WP6, SPEC 10, D112, D114)

SPEC T-SOAK: 8-hour run, 4 panes with continuous output, periodic resize, tab open/close; no crash, memory growth < 5% after the first hour (measured as phys_footprint, D134). The driver is the Cargo feature `soak` of `inkterm-app` (off by default; `just bundle` and `just dist` never enable it): `crates/inkterm-app/src/soak.rs`, started by the environment (`INKTERM_SOAK_SECS`, `INKTERM_SOAK_CSV`), driven by `tests/tools/soak.sh`. The release binary is built with the feature into its own target dir `target/soak-build` (it never overwrites `target/release/inkterm`) and copied to `target/soak/inkterm`; the run is a separate automation instance on a scratch `HOME` (never forwards to a running Inkterm).

What it does on the first window: splits to 4 panes (every pane runs `tests/tools/soak-output.sh`, about 800 colour / UTF-8 lines per second, so the scrollback churns), toggles the window between full and 3/4 size every 10 s, opens a tab (during a shrunk phase only) about every 40 s and closes it 5 s later. It samples every 10 s into `target/soak/soak-<stamp>.csv`: phys_footprint (`proc_pid_rusage`, the gate, D134), RSS (`ps -o rss=`, information only), threads (`ps -M`), open descriptors (`/dev/fd`), tabs, panes, window size, frame count and frames per second, panics (a panic hook counts every panic, also those SEC-6 catches around the PTY threads). The hotkey show / hide is not part of SPEC T-SOAK and is not driven (a hidden run registers no hotkey, D133).

Criteria printed at the end (`# verdict:` line, exit code 1 on FAIL): phys_footprint growth after the warm-up below 5% (D134; the gate uses only phase-aligned samples, one per full-size phase, 3 s after the resize and a presented frame, no tab open, marked `aligned` in the CSV `phase` column, because the GPU memory in the footprint moves with the window size; median of the first 5 against the last 5 aligned samples after the warm-up; the slope in MB per hour is printed), thread and descriptor medians not growing (allowed +2 threads, +4 descriptors: SPEC gives no number, so this is the driver's own limit), no panic, and a verdict at all (a crash or early exit leaves no verdict and the script prints FAIL).

Smoke runs 2026-11-18 (5 minutes, hidden, CSVs in `target/soak/`, not tracked): with the phase-aligned D134 gate (`soak-20261118-140815.csv`) footprint growth 0.37% (376.7 -> 378.0 MB), threads 13 -> 14, descriptors 30 -> 30, panics 0, `verdict: PASS`. The earlier run without phase alignment (`soak-20261118-140102.csv`) failed on footprint growth (24.34%), which led to the aligned sampling of D134. The 8-hour run has not been done.

`just soak-smoke`: 5 minutes, hidden (`--bench-hidden`, D133: no window), warm-up 60 s instead of the SPEC hour. It proves the driver and the plumbing, it is not the T-SOAK result. A running fuzz or other load makes its numbers provisional.

### Owner steps: the 8-hour overnight run

A run over 9 minutes cannot be hidden (D133 caps `--exit-after` of a hidden run at 600 s), so it opens a visible window with 4 panes of scrolling output. Start it when you will not use the Mac for 8 hours.

1. Plug in the power, close other heavy apps, quit other Inkterm instances (not required, the run is a separate instance with its own scratch `HOME`, but they add noise).
2. From the repository root, in an interactive terminal, run (without `--visible` or `INKTERM_SOAK_VISIBLE=1`, or without a TTY on stdin, the script refuses with exit 2; it then prints the visible-window notice; `caffeinate` keeps the Mac awake for the whole run, `-d` also the display, so lock the screen instead of closing the lid):

   ```
   caffeinate -dimsu just soak 480 --visible
   ```

   The run builds the feature release binary first (a minute or two), then ends by itself after 480 minutes (plus at most a 2 minute safety cap).
3. In the morning read the last lines of the terminal output, or:

   ```
   ls -t target/soak/soak-*.csv | head -1
   grep '^# ' "$(ls -t target/soak/soak-*.csv | head -1)"
   ```

   Expected: `footprint_growth: ... PASS`, `threads: ... PASS`, `handles: ... PASS`, `panics=0 PASS`, `verdict: PASS`. The exit code of `just soak 480 --visible` is 0 on PASS.
4. Look at the curve if a criterion fails: `awk -F, 'NR>1 && $1 ~ /^[0-9]/ {printf "%.0f min  %.0f MB  %s threads  %s fds\n", $1/60, $2/1024, $3, $4}' target/soak/soak-*.csv | awk 'NR%30==1'`. The app log of the run is kept next to the CSV (`target/soak/soak-<stamp>.log`); for more detail `soak.sh` sets `INKTERM_LOG=info` itself (edit that line for a debug run).
5. A shorter visible rehearsal (same script, warm-up 60 s so the growth is judged): `tests/tools/soak.sh 15 60` (a 15 minute visible run).

## T-APP (M6 WP7, manual matrix, SPEC 10, D102)

Owner session with the release app (`just bundle`, then open `target/release/Inkterm.app`; or the
DMG from `just dist`). Default config unless a row says otherwise. Write `pass`, `fail` (with what
was seen) or `skipped` and the date in the last column. "Tool" lists what the row needs; on the
build machine on 2026-11-18 (`command -v`) zsh, bash, vim, less, man, ssh, git, fzf and vttest
were present; fish, nvim, tmux, htop, lazygit, emacs, mc, kitty, imgcat, img2sixel and chafa were
not. D102: installing them is not approved, so their rows are `skipped (D102)` unless the owner
installs the tool himself.

| Row | Tool | Steps | Expected | Result |
|---|---|---|---|---|
| zsh | zsh | default shell; type, Tab completion, Ctrl+R, `ls -la`, Ctrl+C on `sleep 10` | prompt and completion menus draw cleanly; Ctrl+C stops the command | |
| bash | bash | `bash -l`, same as zsh | same | |
| fish | fish (missing) | `fish`, autosuggestion, Tab | suggestions grey, Tab menu clean | |
| vim | vim | `vim SPEC.md`: scroll, `/search`, visual mode, `:set mouse=a` then click and drag; `:q` | no leftover cells; mouse moves the cursor and selects; the screen comes back on quit | |
| neovim | nvim (missing) | truecolor theme (`:set termguicolors`), mouse, kitty keyboard (`:lua print(vim.o.term)`; keys like Ctrl+I vs Tab) | 24-bit colours; mouse works; Ctrl+I and Tab distinguishable | |
| tmux | tmux (missing) | `tmux`, split (prefix + `%`, `"`), `set -g mouse on`, click panes, wheel into copy mode, select and copy | splits draw; mouse selects panes; copy mode scrolls | |
| htop | htop (missing) | `htop`, sort with F6, mouse click on a row, `q` | bars and colours, no tearing; clean exit | |
| less | less | `less SPEC.md`, Space, `/text`, `q` | pages, search highlight, alternate screen restored | |
| man | man | `man ls` | bold and underline drawn, pager works | |
| ssh | ssh | `ssh` to a host the owner uses; run `ls`, `vim` there | remote session behaves like local (TERM, colours, keys) | |
| git | git | `git log --oneline --graph`, `git diff`, `git add -p` (answer `q`) | pager colours; interactive prompts take single keys | |
| fzf | fzf | `ls \| fzf`, type, arrows, Return | list redraws in place, selection printed | |
| lazygit | lazygit (missing) | open in a repository, move between panels | layout and colours correct | |
| emacs -nw | emacs (missing) | `emacs -nw`, `C-x C-f`, Meta keys with Option-as-Meta | Meta works, no stray characters | |
| mc | mc (missing) | `mc`, F-keys, mouse | line drawing intact, F-keys work | |
| Text: emoji, CJK, combining, RTL | none | `printf '\U1F600 \U1F44D\U1F3FD 漢字 かな e\u0301 \u05E9\u05DC\u05D5\u05DD\n'` | emoji and CJK take 2 cells; the combining accent sits on `e`; Hebrew shown (logical order, no bidi reordering is expected) | |
| Powerline prompt | a Powerline font or prompt (optional) | a prompt with U+E0B0 separators | separators join the segments (fallback glyph if the font lacks them) | |
| Images | kitty, imgcat, img2sixel, chafa (all missing) | `kitty +kitten icat x.png`, `imgcat x.png`, `img2sixel x.png`, `chafa x.png` | image shown at the cursor, scrolls with the text (docs/m5/images.md) | |
| Lamp carry in vim (mouse on) | vim | `:set mouse=a`; Option+click | the click reaches vim (cursor moves); Shift+Option+click carries the lamp; nothing is forwarded while carried | |
| Lamp carry in tmux (mouse on) | tmux (missing) | same in tmux with `mouse on` | same | |
| vttest manual sections | vttest | the checklist in "vttest M6: manual checklist" above (sections 4, 5, 7, 9, 11 and 3.13 = 5.3) | each row's expectation or its D entry | see that table |

T-IME rows: the "T-IME (M4)" human matrix above (not run yet), plus Option-as-Meta left / right
and Option+click carry with either Option key (SPEC 10 T-IME).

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
| `crates/inkterm-input/tests/it/t_key.rs` | legacy encoder: Enter, Tab, Backspace, Escape, arrows, Home/End, Insert/Delete, PageUp/PageDown, F1-F24, 18 keypad keys, 48 US-layout character keys; every Mac modifier set (Shift, Ctrl, left/right Option, Cmd) x `option_as_meta` none/left/right/both x DECCKM x DECKPAM x press/repeat/release; composed and non-Latin text, Ctrl with the physical US/ANSI letter (`physical_base`); Cmd and release send nothing; Caps Lock, Num Lock, Hyper and Meta change nothing; kitty with no flag is legacy; Menu `CSI 29 ~`, lock/media/modifier keys and F25+ send nothing | 110 592 generated + 65 literal |
| `crates/inkterm-input/tests/it/t_key_kitty.rs` | kitty protocol: all 82 functional keys of the spec table (Escape, Enter, Tab, Backspace, editing and cursor keys, F1-F35, lock keys, Print Screen, Pause, Menu, 13 media keys, 14 modifier keys) x all 512 modifier sets (Shift, Ctrl, left/right Option, Cmd = Super, Hyper, Meta, Caps Lock, Num Lock) x press/repeat/release x flags 0b1, 0b11, 0b1111, 0b11111 x Option side x DECCKM/DECKPAM; 18 keypad keys; 48 US text keys with shifted alternates and 32 Russian keys with shifted and base-layout alternates, associated text, every `option_as_meta`; flags without disambiguate equal legacy for presses; literal kitty / Ghostty / spec cases | about 3.7 M generated + 78 literal |
| `crates/inkterm-input/tests/it/t_key_mok.rs` | modifyOtherKeys levels 1 and 2: all 8 xterm modifier rows of the 48 US keys and of Escape, Return, Tab, BackSpace against xterm's table (CSI 27 cells exact, other cells = legacy output) x `option_as_meta` x Option side x DECCKM/DECKPAM x press/repeat/release, Cmd sends nothing; cursor, editing, function and keypad keys equal legacy for all 512 modifier sets; level 1 vs 2 literals incl. the Emacs bindings from modified-keys.html and Ghostty cases | about 960 000 generated + 29 literal |
| `crates/inkterm-input/tests/it/t_mouse.rs` | mouse modes 9/1000/1002/1003 x encodings default/1005/1006/1016 x press/release/motion of 9 buttons (incl. wheel 64-67, buttons 128/129) and bare motion x every modifier set x positions at the 223 and 2015 limits; wheel routing (report / alt-screen arrows / scrollback); 3 arrow keys per notch under DECCKM on and off | 157 696 generated + 18 literal |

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
