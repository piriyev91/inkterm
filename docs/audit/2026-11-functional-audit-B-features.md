# Functional audit 2026-11, area B: user-facing features outside the Settings window

Repository `~/Documents/inkterm`, branch `m10-night-theme`, HEAD `300847d`. Auditor: Sonnet agent, area B
(area A audits the Settings window in `2026-11-functional-audit-A-settings.md`). Findings only: nothing in
`crates/*/src` was fixed. Every finding gives the root cause (file:line, function) and a failing test; no fix
instructions.

## Verification note (2026-11-24)

[verified 2026-11-24] A second reviewer re-checked every finding against the code and re-ran the failing tests (isolated, `env -i`, temp HOME, `--locked --offline`, main `target/`): `audit_b_protocols bug_b_001` fails (`left: 6, right: 2`); the 10 `audit_b_tests` bug tests fail; the 10 `audit_e2e_features bug_b_*` tests fail for the stated reasons (B-003, 004, 005, 006, 007, 016, 017, 018, 019, 026); B-025 and B-028 reproduced by hand; B-005 and B-007 reproduced by hand with the exact measurements added below. All 29 findings stand; no finding was removed. Corrections are marked inline: B-001 (line), B-002 (extra consumer), B-005 (help text states no ranges; exact failure chain; thresholds; `[font] size` / `window.rows` / `window.columns` in the file also abort), B-008 (no non-test callers), B-012 and B-014 (line numbers), B-020 (both lamp scenarios; `e2e-si` uses a temporary `ZDOTDIR`), B-021 (the sheet does print an elision marker), several NOT AUTOMATABLE reasons (section 3), and the missing coverage rows (section 1, part 10). Severity suggestions: B-005 HIGH; B-025 MED (to match A-016). Groupings with the Settings audit: B-006 = A-009, B-012 = A-008, B-025 = A-016, B-027 = A-022, B-024 with A-019, section 4 candidate 2 = A-023. Cross-references: matrix rows for URL detection and word selection pass only at core level (A-006, A-007).

## 0. How this audit was run

- Real binary: `target/debug/inkterm`, started hidden (`--bench-hidden --exit-after`, D133) under `env -i` with a
  fresh HOME / XDG_CONFIG_HOME / XDG_STATE_HOME / XDG_CACHE_HOME / TMPDIR under `/tmp` (or the test's own
  `tempfile` dir) and a child started with `-e /bin/sh -c SCRIPT`. The child talks to the terminal through the
  tty (writes a query, reads the reply with `perl`, writes what it saw to `$OUT`).
- Socket / lock check: an automation run never claims the instance lock (`instance.rs:253 is_automation`:
  `--shot-after`, `--bench-cat` or `--exit-after`), so no socket exists. Verified: the sandbox `TMPDIR` stays empty
  after a run (test `an_automation_run_takes_no_instance_lock_and_writes_no_session`); the real
  `$TMPDIR/inkterm-501`, `~/.config/inkterm`, `~/Library/Application Support/Inkterm`, `~/Library/Logs/Inkterm`,
  the defaults domain and `/Applications/Inkterm.app` were not touched. Logs of the sandboxed runs are under
  `<sandbox HOME>/Library/Logs/Inkterm/`.
- Disclosure (see B-020): two of my diagnostic runs used the existing lamp hook `INKTERM_LAMP_E2E=hidden` to get a
  second tab for a screenshot. A pane that is not started with `-e` goes through `/usr/bin/login`, which resets
  `HOME` to the real home, so that second tab ran the owner's login zsh with the real rc files (read only; the
  shell exited with the app; nothing was typed). The existing `just e2e-lamp` stage does the same by design. I did
  not repeat it; all later runs use `-e`. The screenshots
  (`.../scratchpad/tab-night.png`, `tab-paper.png`) show that prompt and must not be published.
- Existing stages re-run in isolation (`env -i`, temp HOME, same recipe commands, cargo `--locked --offline`):
  `e2e-fall`, `e2e-lamp` (3 tests), `e2e-wanderer`, `e2e-mark`, `e2e-si`, `e2e-sound`, `bench-wanderer` (wan_cpu),
  T-ESC, and the whole `cargo test --workspace` baseline (all green before and after my files). `just ci fast`: PASS
  (fmt, clippy-fast, 746 unit tests passed, 29 ignored). `just ci-meta`: ok.
- Per-run logs of the above are in the session scratchpad (`auditB-*.log`, `e2e-*.log`; note: my `e2e-fall.log`,
  `e2e-lamp.log`, `e2e-wanderer.log` overwrote same-named older scratch logs).

### New test files and changes (all test-only; no production code edited)

| File | What |
|---|---|
| `crates/inkterm-term/tests/audit_b_protocols.rs` | 34 core-level tests (33 pass, 1 `#[ignore]` bug test): reports, OSC, titles, cwd, clipboard, marks, cursor, mouse, alt screen, ED2/RIS, Unicode, selection, search, links, scrollback |
| `crates/inkterm-app/src/audit_b_tests.rs` | 28 unit tests of the bin crate (18 pass, 10 `#[ignore]`d bug tests): keybindings, tabs, panes, close dialogs, paste plan, UI wiring contracts |
| `crates/inkterm-app/tests/audit_e2e_features.rs` | 29 tests: 6 plain CLI tests (in `just test`), 13 hidden-binary tests (`#[ignore]`, `just e2e-audit`), 10 `bug_b_*` tests |
| `src/main.rs` | one line: `#[cfg(test)] mod audit_b_tests;` (test-only module registration) |
| `justfile`, `scripts/ci/run.sh`, `docs/specs/ci.md` | new recipe and stage `e2e-audit` (see end of section 0) |

No e2e hook was added; `tests/hook_guard.rs` is unchanged.

### Recipe `e2e-audit`

```
just e2e-audit
# = cargo test --release --locked --offline --features e2e-hooks -p inkterm-app \
#     --test audit_e2e_settings --test audit_e2e_features -- --ignored --test-threads=1 --skip bug_ --skip audit_a0
```

`--skip bug_` leaves out area B's bug tests; `--skip audit_a0` leaves out area A's (`audit_a0NN_...`, which do not
start with `bug_`). The recipe creates `audit_e2e_settings.rs` with a placeholder only when the file is missing (it
exists now). `scripts/ci/run.sh`: `FULL_STAGES` (after `e2e-sound`), `stage_timeout` 900, `stage_needs_gui`;
`stage_kind` already matches `e2e-*`. `docs/specs/ci.md`: new row 18 (rows 18..22 became 19..23) and the
section 2.3 recipe list. `just ci-meta` passes. Run result of the recipe under `env -i`: see section 5.

Run one bug test (each fails today, by design):

```
cargo test --locked --offline -p inkterm-app --test audit_e2e_features -- --ignored bug_b_005
cargo test --locked --offline -p inkterm-app --bin inkterm audit_b_tests::bug_b_008 -- --ignored
cargo test --locked --offline -p inkterm-term --test audit_b_protocols -- --ignored bug_b_001
```

## 1. Coverage matrix

Result: PASS, BUG B-nnn, NA (not automatable, section 3). "Existing" names a test that already covers the item and
that I re-ran. Spec = SPEC.md section or annex in `docs/specs/`.

### 1. CLI (`inkterm --help`, `cli.rs`)

| Item | How checked (real path) | Spec | Result | Test |
|---|---|---|---|---|
| `--help`, `-h`, `--version`, `-V` exit 0, text | real binary, no window | FR-CFG-5 | PASS | `cli_help_and_version_exit_zero` |
| every documented flag is in the help text (49 flags) | real binary | FR-CFG-5 | PASS | `cli_every_documented_flag_appears_in_the_help_text` |
| bad value / unknown flag: exit 2, message names the flag, nothing on stdout (31 cases incl. nan, ranges, `--bench-hidden` rules, `--config` missing, `--profile` unknown, shell-integration errors) | real binary | FR-CFG-5 | PASS | `cli_bad_values_and_unknown_flags_exit_two_with_a_message` |
| `--print-default-config` parses with no error/warning | real binary + `inkterm_config::parse` | FR-CFG-3 | PASS | `cli_print_default_config_is_valid_and_lists_no_error` |
| `--list-actions` lists every default chord | real binary vs `default_bindings()` | SPEC 6 | PASS | `cli_list_actions_matches_the_default_binding_table` |
| `shell-integration zsh|bash|fish` one quoted source line to an existing file; unknown shell exit 2 | real binary | FR-SH-4 | PASS | `cli_shell_integration_prints_one_source_line_for_each_shell` |
| `-e CMD ARGS...` takes the rest of the line; env of the child (`TERM`, `COLORTERM`, `TERM_PROGRAM`, version, `INKTERM_PANE_ID`, `LANG`) | hidden run | FR-PTY-2 | PASS | `pty_environment_and_size_of_the_child`; existing `cli::tests::command_takes_the_rest` |
| `--cols/--rows` flag beats `[window]`, file beats default, per key | hidden run, `stty size` | FR-CFG-5, SPEC 7 | PASS | `cols_and_rows_flags_win_over_the_file_and_the_file_over_the_default` |
| `--cols/--rows` out of range (clamped; `99999` rejected as "not a number") | hidden run | WIN-1 | BUG B-016 | `bug_b_016_...` |
| `--scheme` beats file `appearance.scheme`, also after live reload | hidden run, OSC 11 | night-scheme 1 | PASS | `osc_colour_queries_...`, `live_reload_of_the_file_...` |
| `--theme`, `--look-preset`, `--lamp-*`, `--ink-style`, `--colors`, `--cursor-skin`, `--plain` ... start | hidden runs (log `look preset=...`) | 3.3-3.10 | PASS (start only; effect on pixels not asserted) | manual; parse in existing `cli::tests::look_flags_and_preset_env` |
| `--lamp-set` / `--lamp-half-angle` validation | hidden run | help text | BUG B-019 | `bug_b_019_...` |
| `--working-directory`: valid dir is the child's cwd; missing dir falls back to home | hidden run, `pwd -P` | FR-CFG-5 | PASS | `working_directory_flag_sets_the_child_cwd_...` |
| `--working-directory` missing dir gives no message | hidden run | FR-CFG-5 | BUG B-018 | `bug_b_018_...` |
| `--font` unknown family: fallback chain + WARN | hidden run | 3.7 | PASS | `a_font_family_that_is_not_installed_falls_back_with_a_warning` |
| `--font-file` missing: exit 1 after the window exists, no flag name; non-font file accepted silently | hidden run | FR-CFG-5 | BUG B-017 | `bug_b_017_...` |
| `--font-size 96`, `--cols 1000 --rows 500` (accepted maxima) [verified 2026-11-24: the help text states no ranges; they come from `cli.rs:770,786-787` and the schema] | hidden run | cli.rs / schema | BUG B-005 (abort, exit 134) | `bug_b_005_...` |
| `--profile NAME`: env and cwd of the profile reach the child | hidden run | FR-CFG-2 | PASS | `profile_env_and_cwd_reach_the_child_...` |
| `--config PATH` missing: exit 2 | real binary | FR-CFG-5 | PASS | in the bad-values test |
| `--shot-after MS PNG`, `--select`, `--focus`, `--render-occluded`, `--bench-cat` | `--shot-after` run by hand (PNG written, 1856x1252); others parse only | internal | PASS (manual) | no test (pixel content is area-A/golden territory: `t_gold`) |
| subcommands: only `shell-integration`; IPC verb `new_window` | see 9 | FR-CFG-6 | PASS / NA | -- |
| exit codes: 0 ok, 2 usage/config, 1 event-loop or window failure, abort 134 on panic | all runs | -- | PASS, one inconsistency | B-017, B-005 |

### 2. Keybindings and menu

| Item | How checked | Spec | Result | Test |
|---|---|---|---|---|
| every default chord of SPEC 6 is bound to the named action | `default_bindings` vs SPEC 6 table (by hand) and `Bindings::route_chord` for all 66 chords | SPEC 6 | PASS | `every_default_chord_routes_to_its_action_through_the_winit_path` |
| shortcuts resolved by layout letter, else physical key (Dvorak, Russian, Azerbaijani schwa, Option-produced char), Shift ignored | `Bindings::route` with winit keys | FR-IN-1 | PASS | `shortcuts_resolve_by_layout_letter_then_by_physical_key` |
| typing is never a shortcut | same | SPEC 6 | PASS | same |
| user rebinding replaces the default, `"none"` frees the chord, added chord keeps the default | `Bindings::new` | SPEC 7 | PASS | `rebinding_replaces_the_default_and_none_frees_the_chord` |
| Cmd+Shift+= finds the Cmd+= binding | same | -- | PASS | `cmd_shift_equal_finds_...` |
| user binding on a fixed chord wins and is reported | `shadowed_fixed` | -- | PASS | `a_user_binding_on_a_fixed_chord_wins_and_is_reported` |
| chord parser rejects bare characters, unknown modifiers, repeated modifiers, F21 | `Chord::parse` | SPEC 7 | PASS | `a_bare_character_chord_is_rejected_by_the_parser` |
| `shift+letter` is accepted as a chord | `Chord::parse("shift+d")` | rule of the parser itself | BUG B-010 | `bug_b_010_...` |
| conflicts between defaults | fixed chords listed (10 look-comparison chords, 2 search chords) | -- | PASS (existing `menu::tests`, `shortcuts::tests`) | -- |
| menu structure, item enabled state per key window, check marks, shown shortcut = effective binding, rebinding refreshes titles | existing unit tests of `menu.rs` (12) | FR-MENU-1/3 | PASS (model level) | existing `t_menu_*`, `items_follow_the_key_window` |
| a click on an NSMenu item, validation by AppKit, check mark after a click | -- | FR-MENU-1 | NA | -- |
| every action doing its documented thing in a window (new tab, split, zoom, find, clear, export, print, fullscreen ...) | model-level tests (section 3) | SPEC 6 | PASS at model level, NA in a window | `audit_b_tests::*`, existing `layout::tests` |

### 3. Windows, tabs, panes

| Item | How checked | Spec | Result | Test |
|---|---|---|---|---|
| new / close tab, close pane cascade (pane, tab, window) | `Workspace` model | FR-TAB-1, FR-SPL-1 | PASS | `closing_tabs_moves_the_active_index_correctly`; existing `close_pane_cascades_to_tab_and_window` |
| goto tab 1..8 / last tab / cycle with wrap | `Window` model | SPEC 6 | PASS | `goto_tab_n_cycle_and_last_tab` |
| reorder keeps the active tab | model | FR-TAB-1 | PASS | `reorder_keeps_the_active_tab_active_and_clamps` |
| move a tab to another window (model) | model | FR-TAB-1 | PASS (model); no UI: BUG B-009 | existing `move_tab_between_windows`, `bug_b_009_...` |
| rename a tab (double-click) | -- | FR-TAB-1 | BUG B-008 | `bug_b_008_...` |
| activity dot / bell mark only in the background, cleared on select | model | FR-TAB-1 | PASS | `activity_and_bell_marks_set_only_in_the_background_and_clear_on_select` |
| splits right/down any depth, focus follows, close rebalances, zoom ends on split/close/focus move | `Tab` model | FR-SPL-1 | PASS | `split_ends_zoom_focus_follows_and_close_rebalances`; existing 30 `layout::tests` incl. tiling proptest |
| equalise while zoomed | model | FR-SPL-1 | BUG B-011 | `bug_b_011_...` |
| focus by direction, keyboard resize, divider drag, min pane size | existing `layout::tests` (`focus_direction_table`, `divider_hit_and_drag`, `min_pane_size_blocks_split...`) | FR-SPL-1 | PASS (existing) | existing |
| 16 panes per window across tabs; notice text `" at most 16 panes per window "` | model; text read at `win/panes.rs:440-446` [verified 2026-11-24: was 443-448, `too_many_notice`] | D79 | PASS (model); text NA | `sixteen_panes_per_window_across_tabs_then_a_notice` |
| titles: OSC 0/2 set, empty resets, control characters stripped, 4096-byte cap | core level + `win/events.rs:60-70` | FR-VT-6, SEC-6/8 | PASS | `osc_0_1_2_...`, `osc_title_strips_...` |
| title fallback `<process> - <cwd basename>` | read code | FR-WIN-1 | BUG B-002 | `bug_b_002_...` |
| quit / close confirmation: text per scope, asks only if something runs and the setting is on, program names sanitised | `close.rs` | FR-PTY-5 | PASS | `close_dialog_text_...`, `close_asks_only_...`, `control_and_bidi_characters_never_reach_...` |
| the NSAlert itself, foreground detection on a live PTY | -- | FR-PTY-5 | NA | existing `close::tests` (fake process table) |
| native fullscreen, free pixel resize | -- | FR-WIN-1 | NA | -- |

### 4. Search, selection, clipboard, paste, URLs, drag and drop

| Item | How checked | Spec | Result | Test |
|---|---|---|---|---|
| selection: drag text joins wrapped lines, trims trailing spaces; triple-click = logical line; block = rectangle; word | core `Terminal` | FR-SEL-1/2 | PASS [verified 2026-11-24: core level only; `selection.word_separators` is not passed by the app, see A-007] | `selection_text_joins_...`, `triple_click_line_selection_...`, `double_click_word_uses_the_separators` |
| search: literal, regex, case toggle, counter, wrap, invalid regex rejected | core | FR-SEA-1 | PASS | `search_literal_regex_case_wrap_and_invalid_regex` |
| URL detection: trailing punctuation, balanced parentheses, wrapped across rows, scheme filter | core | FR-LNK-1, SEC-4 | PASS [verified 2026-11-24: PASS at core level only; the app never passes `links.schemes` / `links.detect_urls` to the core, see A-006 (HIGH in the Settings audit)] | `detected_urls_trim_punctuation_...`; existing `m3_protocols` |
| OSC 8 scheme filter, size limits | existing `m3_protocols` | SEC-4/6 | PASS (existing) | existing |
| opening a link (Cmd-click, Finder reveal) | -- | SEC-4 | NA | -- |
| copy / copy-on-select writes the clipboard | OSC 52 write event at core level only (the real pasteboard is the owner's) | FR-SEL-2 | PASS (core) / NA (pasteboard) | `osc52_write_off_stores_nothing_and_selection_kinds_map` |
| paste plan: bracketed wrap, controls stripped, multi-line and controls ask, unbracketed LF to CR | `paste::plan` | FR-IN-4, SEC-3 | PASS | `paste_plan_table_matches_sec_3`; existing `paste::tests` |
| bracketed paste keeps LF / CRLF | `paste::plan` | FR-IN-4 text | BUG B-023 | `bug_b_023_...` |
| paste confirmation sheet shows the text | read `macos.rs:84-110` | SEC-3 | BUG B-021 (NA to automate) | -- |
| large paste (16 MiB queue, all or nothing) | core `write_input` | -- | PASS (limit documented) / BUG B-022 (no user feedback) | `input_queue_refuses_a_write_beyond_16_mib_all_or_nothing` |
| drag and drop of files: shell-escaped path through the paste path | existing `t_sec_app`, `paste::tests::dropped_paths_are_shell_escaped` | FR-IN-6 | PASS (existing) | existing |
| drag and drop of text | read `app.rs:1467` | FR-IN-6 | BUG B-015 | `bug_b_015_...` |

### 5. Quick bar, hotkey window, notifications, bell

| Item | How checked | Spec | Result | Test |
|---|---|---|---|---|
| quick bar: style cycle, per-window toggle (Cmd+Shift+B enabled only with a terminal window) | existing tests | 3.9 | PASS (model) | existing `win::quickbar::tests`, `menu::tests` |
| quick bar clicks, hover, lamp scroll / drag (D82 deferred) | -- | 3.9 | NA | -- |
| quick bar "sound" button flips the bell audio only | read `win/quickbar.rs:105-112` | 3.9 | BUG B-029 (design) | -- |
| hotkey window lifecycle | `e2e-hotkey` shows a real `NSPanel` ~2 s and registers a Carbon global hotkey: SKIP in ci without `CI_VISIBLE=1`; not run here | FR-HK-1..3 | NA | existing `hotkey.rs` (9), `hotkey_panel.rs` (9), `tests/hotkey_lifecycle.rs` (visible) |
| notification policy (threshold, focus, bundled, permission, fallback bounce + banner) | existing decision-table tests | FR-SH-2 / D94 | PASS (existing) | existing `notify::tests` (7) |
| a system notification, permission prompt | -- | FR-SH-2 | NA | -- |
| bell audio: synthesised bell with `bell.audio`, rate limit 150 ms, Dock bounce when inactive | read `win/mod.rs:873-885` [verified 2026-11-24: `Win::bell` starts at 873, ends 885; was 874-886] | FR-VT-8 | PASS (code); sound NA | existing `sound::tests::bell_*` |
| visual bell (+25% pulse 120 ms, `bell.visual`) | read code | 3.9, FR-VT-8 | BUG B-012 | `bug_b_012_...` |
| Dock badge on BEL when inactive | read code | FR-VT-8 | BUG B-014 | `bug_b_014_...` |

### 6. Sound, lamp, effects, marks, session, shell integration, OSC 133

| Item | How checked | Spec | Result | Test |
|---|---|---|---|---|
| sound pack, key classes, variants, mute matrix, pack switch, landing ticks | existing `sound::tests` (19), `inkterm-audio` tests | FR-SND-1..10 | PASS (existing; whole workspace green) | existing |
| real audio engine on the device at 1e-4 | `e2e-sound` re-run | FR-SND-9 | PASS (1 test, 2.9 s) | `sound::tests::mech_key_path_reaches_the_real_device` |
| audible output, latency perception | -- | FR-SND | NA | -- |
| lamp follow, D245 slide on Enter, crossfade on clear / alt screen / far jump, hidden-tab never sweeps | `e2e-lamp` re-run | 3.3, D245 | PASS (3 tests, 32 s) | `enter_slides_clear_and_pane_switch_crossfade`, `hidden_tab_output_then_switch_does_not_sweep` |
| flicker idle gate D263 | `e2e-lamp` | 3.3 | PASS | `idle_flicker_draws_only_gated_frames` |
| carry (Option+click, release on key / Esc / paste) | existing `carry::tests` (6) | 3.3 Carry | PASS (model); mouse NA | existing |
| letter fall on clear | `e2e-fall` re-run | FR-FX-1..9 | PASS (12 s) | `clear_makes_the_letters_fall_and_then_nothing_renders` |
| wanderer: 24 fps for 8.4 s then no frame; cost | `e2e-wanderer` re-run; `bench-wanderer` re-run | FR-WAN-1..8 | PASS; cost at the edge (section 4) | `one_appearance_runs_at_24_fps_...`, `wan_cpu` |
| strike animation | -- | 3.5 | NA (visual) | -- |
| result marks: OK / fail clip lifecycle, 0.25 s debounce, status classification (0, 130, 146/148), Reduce Motion, max 7, plain mode | existing unit tests + `e2e-mark` re-run | FR-MARK-1..9 | PASS (existing) | `mark_classify`, `mark_debounce`, `marks_past_the_slots_end_at_once`, `ok_and_fail_marks_show_a_figure_and_end` |
| OSC 133 A/B/C/D, status, `ran`, marks off | core | FR-SH-1 | PASS | `osc133_marks_and_command_finished_...`, `osc133_marks_off_...` |
| session write / restore, version, corrupt, oversize, symlink, pane and depth limits, 0600 file in 0700 dir | existing `layout::tests` (session_load_is_robust, session_restore_repairs_or_skips_bad_layouts, round trip, perms) | FR-WIN-2 | PASS (existing) | existing |
| session of a live app (write on change, restore at launch) | automation and `-e` runs write none (`app.rs:1565 session_enabled`), verified | FR-WIN-2 | PASS for the exclusion; live write NA | `an_automation_run_takes_no_instance_lock_and_writes_no_session` |
| shell integration auto-inject zsh / bare bash, opt-out, nested zsh, user env restored, custom ZDOTDIR, manual source line, login zsh e2e | existing `shell_inject_pty` (10) re-run + `e2e-si` re-run | FR-SH-4, D266 | PASS (existing) | `login_zsh_reports_ok_and_fail_marks_without_an_rc_edit` |
| fish and login bash are manual; `zsh -lic CMD` gets no injection | `sys.rs:99-110` | FR-SH-4 | PASS by design (candidate confirmed, section 4) | `zsh_injection_only_for_interactive_or_login_zsh` |

### 7. OSC and terminal protocols

| Item | How checked | Spec | Result | Test |
|---|---|---|---|---|
| DA1 (images on / off), DSR 5 / 6, XTVERSION, DECRQM, CSI 18 t answered; CSI 21 t, 20 t, DECRQSS echo unanswered | core and real PTY round trip | FR-VT-5, SEC-1 | PASS | `da1_...`, `dsr_...`, `xtversion_...`, `window_size_reports_...`, `decrqss_...`, `decrqm_...`, `reports_da1_dsr_xtversion_and_decrqm_...` |
| OSC 10/11/12/4 query answers in paper, night, daylight, daylight+night; file scheme; flag over file | real PTY | FR-VT-5, D314 | PASS | `osc_colour_queries_answer_the_exact_colours_of_each_scheme` |
| OSC 4 / 10 / 11 set, query, reset (104, 111) | core | FR-VT-6 | PASS | `osc_colour_set_then_query_then_reset_round_trips`, `set_palette_after_scheme_switch_...` |
| `colors.foreground` / `colors.palette` reach the answers in both schemes | real PTY | night-scheme 1.1 | PASS | `colors_foreground_and_palette_overrides_...` |
| `colors.background` / `colors.cursor` reach the answers | real PTY | FR-VT-5 | BUG B-006 | `bug_b_006_...` |
| OSC 0/1/2 titles | core | FR-VT-6 | PASS | see 3 |
| OSC 7 cwd: local hosts accepted, foreign host and non-file rejected, percent-decoding | core | FR-SH-3 | PASS | `osc7_accepts_local_hosts_and_rejects_foreign_ones` |
| OSC 8 hyperlinks | existing `m3_protocols` | FR-LNK-1 | PASS (existing) | existing |
| OSC 52: write limit, selectors, read off by default, invalid base64 ignored | core + existing | SEC-2 | PASS | `osc52_read_is_refused_...`, existing `osc52_*` |
| OSC 133 | see 6 | FR-SH-1 | PASS | -- |
| OSC 1337 images, kitty graphics, sixel, DCS limits | existing `t_img`, `t_img_core`, `t_sec`, `image_e2e` (all green in the baseline) | FR-IMG, SEC-5/6 | PASS (existing) | existing |
| mouse modes 9 / 1000 / 1002 / 1003 and encodings 1005 / 1006 / 1016 | core; encodings in `inkterm-input` `t_mouse` | FR-VT-4 | PASS | `mouse_modes_and_encodings_follow_decset` |
| bracketed paste, focus reporting 1004, alt screen 1049 / 47 / 1047, no scrollback on alt, primary restored | core | FR-VT-1/4 | PASS | `bracketed_paste_focus_reporting_and_alt_screen_modes`, `alt_screen_has_no_scrollback_...` |
| ED 2 / RIS bump the erase serial, RIS resets modes and cursor style | core | D245 | PASS | `ed2_and_ris_bump_the_erase_serial_and_ris_resets_modes` |
| cursor styles DECSCUSR 0..6, DECTCEM | core | FR-VT-8, 3.8 | PASS | `decscusr_shapes_and_blink_map_as_documented` |
| mode flip storm + ED2 / RIS / OSC 52 / OSC 8 / OSC 133 through the real app | hidden run | SEC-6 | PASS (no crash) | `mouse_alt_screen_and_bracketed_paste_modes_are_set_by_the_child_without_a_crash` |
| esctest harness (`just esc`) | re-run | T-ESC | PASS: 567 tests, 267 pass, 257 known-fail, 43 not run | section 4 |

### 8. Fonts and rendering

| Item | How checked | Spec | Result | Test |
|---|---|---|---|---|
| font selection, unknown family fallback chain | hidden run, log | 3.7 | PASS | `a_font_family_that_is_not_installed_...` |
| `--font-file` | see 1 | -- | BUG B-017 | -- |
| wide characters take 2 cells + spacer, combining marks attach, VS16 / ZWJ | core | FR-VT-2 | PASS (wide, combining); ZWJ BUG B-001 (documented deviation D24) | `wide_characters_...`, `combining_marks_...`, `bug_b_001_...` |
| SGR: 16 / 256 / truecolor, bold, italic, underline styles (single, curly, double, dotted, dashed), strike | core | FR-VT-1 | PASS | `sgr_colours_...`, `underline_styles_and_strike_...` |
| box drawing, ligature width, glyph drawing of every style, selection / cursor colours on screen, ANSI palette tone mapping in both schemes | existing render tests (`boxdraw`, `t_gold`, `t_contrast`, night palette tests) all green; pixels not re-inspected | 3.5-3.7 | PASS (existing) | existing |
| `colors.cursor` / `colors.selection` / `colors.background` keys | see B-006 | -- | BUG (area A: A-009) | -- |

### 9. Config handling, single instance, logging

| Item | How checked | Spec | Result | Test |
|---|---|---|---|---|
| first run: no file, no config directory, defaults start; no file is created | hidden run | FR-CFG-3 | PASS | all hidden tests start without a file |
| malformed TOML, unknown key / section, wrong type, bad enum, out-of-range, empty file: start with defaults, exit 0 | hidden run (6 files) | FR-CFG-1 | PASS | `a_malformed_or_unknown_config_never_stops_the_start` |
| the error is reported in the log | hidden run | FR-CFG-1, README troubleshooting | BUG B-003 | `bug_b_003_...` |
| profiles | see 1 | FR-CFG-2 | PASS | -- |
| live reload: file change applies, colour answers follow, a flag still wins after the reload | hidden run edits the file | FR-CFG-1 | PASS | `live_reload_of_the_file_changes_the_colour_answers_and_a_flag_wins_after_it` |
| reload debounce, last good config kept, banner text | existing `config_bridge` tests (23) and area A's live tests | FR-CFG-1 | PASS (existing) | existing |
| single instance: second launch hands off | automation never claims the lock; a non-automation run shows a window | FR-CFG-6 | NA | existing `ipc::tests` (9), `instance::tests` (11): socket in `0700` dir, `0600`, peer uid, stale socket, 64 KiB limit |
| log location, level from `INKTERM_LOG`, 0600 file, rotation at 8 MiB to `.1`, no titles or output at info / debug, titles at trace | hidden runs | SEC-10, SPEC 5.1 | PASS | `log_file_is_private_rotated_and_holds_no_terminal_content_below_trace` |
| log directory and rotated file modes when they already exist | hidden run | SEC-10 | BUG B-004 | `bug_b_004_...` |
| panic hook writes the record with backtrace before the abort | observed while reproducing B-005 (`PANIC thread 'main' panicked ...` + backtrace in `inkterm.log`) | README, D120 | PASS | existing `logging::tests` (6) |
| child inherits no descriptors beyond stdio | hidden run, perl lists `/dev/fd` | SEC-11 | BUG B-007 | `bug_b_007_...` |
| CI hygiene | `just clippy`, `just ci-meta`, docs | D250..D260 | BUG B-028, B-026; candidates B-025, B-027 | -- |

### 10. Coverage gaps found by the verification (2026-11-24)

[verified 2026-11-24] User-facing SPEC section 4 requirements that have no row in the matrix above (not checked by the verification either, except where noted):

| Requirement | What is missing | Where the code / tests are |
|---|---|---|
| FR-PTY-3 | resize reports (SIGWINCH on every resize); only the spawn size is checked (`stty size` row) | `inkterm-term` `window_size`, `win/panes.rs` `apply_relayout` |
| FR-PTY-4 | on child exit: `on_exit = close / hold / auto`, `--hold` / `--close`, the `[process exited with status N]` text and the key press that closes the pane | `win/events.rs:89`; `convert.rs:652 hold_message_never_hides_the_last_output`; a hidden run with `-e /bin/sh -c 'exit 3' --hold` is automatable |
| FR-PTY-6 | new tab / split starts in the cwd of the focused pane (OSC 7, fallback `proc_pidinfo`); only OSC 7 parsing is checked | `session_glue.rs:178-201`, `macos.rs:415 process_cwd`; automatable with a hidden hook (`Step::NewTab`) and `-e` |
| FR-VT-3 | scrollback default 10 000 lines, limits, clear | core tests; `win/` scroll wheel and `scroll.*` keys are in A-005 |
| FR-VT-7 | Kitty keyboard protocol (flags, push / pop, report events) | `inkterm-input/tests/t_key_kitty.rs`, `inkterm-term/src/modes.rs` |
| FR-IN-1, FR-IN-2 | key encoding of ordinary keys and `option_as_meta` (only chord routing is in the matrix) | `inkterm-input` tests |
| FR-IN-5 | mouse reporting vs Shift forcing local selection; scroll wheel; alt-screen arrow keys (`scroll.alt_screen_arrows`, A-005) | only the DECSET modes are in the matrix |
| FR-CFG-4 | font zoom Cmd+= / Cmd+- / Cmd+0 per window, not persisted | the font-zoom actions in `shortcuts.rs` / `act/`; chords are in row 2, the effect is not |
| FR-SH-2 | jump to previous / next prompt (Cmd+Up / Cmd+Down, scroll fallback), select last command output (wired: `act/mod.rs:110`), copy last output, left-padding prompt bars; only the notification policy is covered | `act/`, `win/mark.rs` |
| FR-SH-3 | OSC 1337 CurrentDir (only OSC 7 is checked) | `inkterm-term` handler |
| FR-MENU-3/4/5, FR-CFG-7 | context menu items, Export Text, Print, open-folder: named only inside NA rows (Print / Export panels, Apple Events); the model parts (`export.rs` 11 tests, `apple_events.rs`) are not listed as rows | `export.rs`, `apple_events.rs` |
| docs/specs/sidebar.md, lottie.md | spec-only annexes (no code; the only `sidebar` matches in `crates/` are the Settings window's own sidebar), correctly absent | -- |

## 2. Findings

### B-001 ZWJ emoji sequences and VS16 occupy one cell per emoji, not one cluster
- Severity: LOW
- Area/feature: Unicode width, FR-VT-2
- Repro: `cargo test --locked --offline -p inkterm-term --test audit_b_protocols -- --ignored bug_b_001` (feeds the family emoji `U+1F468 ZWJ U+1F469 ZWJ U+1F467`, `|`, then `U+2764 U+FE0F`, `|`).
- Expected (SPEC FR-VT-2): "emoji including ZWJ sequences and variation selectors". A reader expects the family to be one 2-cell cluster and the heart with VS16 (emoji presentation) to be 2 cells.
- Actual: the bar after the ZWJ family sits in column 6 (three separate 2-cell emoji, ZWJ stored as zero-width on the previous cell); the VS16 heart stays 1 cell wide (row text `👨 👩 👧 |❤|`).
- Root cause: the `alacritty_terminal` core has no grapheme clustering; `crates/inkterm-term/src/handler.rs` stores ZWJ/VS as zero-width characters of the previous cell (`handler.rs:251` `MAX_ZEROWIDTH_PER_CELL` = 16 [verified 2026-11-24: line was 249]). Recorded as deviation D24 (`docs/DEVIATIONS.md:43`, status "Pending"); the renderer clusters only the preedit (`crates/inkterm-render/src/content.rs:1744` test `preedit_combining_and_zwj_clusters_take_the_base_width`) [verified 2026-11-24: failing test re-run, fails with `left: 6, right: 2`].
- Failing test: `crates/inkterm-term/tests/audit_b_protocols.rs::bug_b_001_emoji_zwj_sequence_is_one_two_cell_cluster`; fails today with `left: 6, right: 2`.
- Design decision needed? yes: keep D24 (cell-per-emoji, drawing joined by the shaper) or implement cluster widths in the handler.

### B-002 Window title falls back to the constant "Inkterm", not `<process> - <cwd basename>`
- Severity: MED
- Area/feature: window title, FR-WIN-1
- Repro: run the app, open a shell that sends no OSC 0/2 (stock macOS zsh), read the window title; or `cargo test --locked --offline -p inkterm-app --bin inkterm audit_b_tests::bug_b_002 -- --ignored`.
- Expected (SPEC FR-WIN-1): "title from OSC 0/2 with fallback `<process> - <cwd basename>`".
- Actual: title stays "Inkterm". The tab label falls back to the process name only (no cwd).
- Root cause: `crates/inkterm-app/src/win/panes.rs:243 refresh_title` uses `self.pane.title.unwrap_or(DEFAULT_TITLE)` (`win/mod.rs:63`); `win/events.rs:65` sets `DEFAULT_TITLE` on `ResetTitle`; the tab label (`win/tabbar.rs:tab_label`) returns the cached `proc_name` of the child pid and ignores the cwd. `docs/PARITY.md` WIN-3 still lists this as "MISSING-SCHEDULED M4".
  [verified 2026-11-24: confirmed. `refresh_title` is `win/panes.rs:243` (the `unwrap_or` is line 244); `tab_label` is `win/tabbar.rs:25` (tab override, then OSC title, then the cached process name). One more consumer of the constant: `win/mark.rs:197` uses `DEFAULT_TITLE` for the same fallback. Severity MED kept: a specified field of FR-WIN-1 never shows the fallback.]
- Failing test: `crates/inkterm-app/src/audit_b_tests.rs::bug_b_002_window_title_falls_back_to_process_and_cwd` (source contract: the body of `refresh_title` must use the process or cwd); fails today.
- Design decision needed? yes: the tab label caches the shell's name once (`OnceLock`), so it never shows the foreground program; decide whether the fallback should follow the foreground job and the OSC 7 / process cwd.

### B-003 A config file with errors writes nothing to the log
- Severity: LOW
- Area/feature: config diagnostics, FR-CFG-1, README "Configuration has no effect"
- Repro: `cargo test --locked --offline -p inkterm-app --test audit_e2e_features -- --ignored bug_b_003` (config `[appearance] scheme = "purple"`, hidden run, `INKTERM_LOG` default).
- Expected (FR-CFG-1): "an in-window banner shows file, line and message". A headless run, an ssh run and a crash report have only the log; the problem should be named there too.
- Actual: the start succeeds with defaults and the log has no line mentioning the config problem (only `start`, `fonts loaded`, `look preset` ...). Same for garbage TOML, wrong type, unknown keys. Only the "notes" are logged.
- Root cause: `crates/inkterm-app/src/config_bridge.rs:470-473` logs `state.notes()` only; the located diagnostics (`LiveConfig::banner()`, `config_bridge.rs:535 banner`, `banner_text:362`) go to the banner text and nowhere else; the same on reload (`config_bridge.rs:570`).
- Failing test: `crates/inkterm-app/tests/audit_e2e_features.rs::bug_b_003_config_errors_are_written_to_the_log`; fails today (log has no `scheme` line).
- Design decision needed? no.

### B-004 An existing log directory and a rotated log keep their old (wide) modes
- Severity: LOW
- Area/feature: log files, SEC-10, README "directory mode 0700, file mode 0600"
- Repro: `cargo test --locked --offline -p inkterm-app --test audit_e2e_features -- --ignored bug_b_004` (pre-create `Library/Logs/Inkterm` as 0755 and a 9 MB `inkterm.log` as 0644, start once).
- Expected (SEC-10): session and log files in user-only directories, mode 0600.
- Actual: directory stays 0755; the old log is renamed to `inkterm.log.1` and keeps 0644 (the new `inkterm.log` is 0600). Verified by hand: `drwxr-xr-x` / `-rw-r--r--`.
- Root cause: `crates/inkterm-app/src/logging.rs:74 open_log`: `DirBuilder::mode(0o700)` applies only to a directory it creates; `rename` to `.1` happens before `set_permissions`, which is applied to the new file only.
- Failing test: `audit_e2e_features.rs::bug_b_004_existing_log_dir_and_rotated_file_are_made_private`; fails today.
- Design decision needed? no.

### B-005 Documented maximum font size and grid abort the app (surface larger than the GPU limit)
- Severity: MED (reproduced hidden; in a visible window the screen probably clamps the size, not verified)
  [verified 2026-11-24: suggest HIGH. It is a crash (abort, exit 134) at start-up from values that every validator accepts, and it recurs on every launch: `[font] size = 96` (also `9999`, clamped) or `[window] rows = 500` or `[window] columns = 500` in `inkterm.toml` each give rc=134 under `env -i`, so the owner cannot start the app until the file is edited by hand; the Settings slider for `font.size` offers the same range (`inkterm-config/src/rows.rs:845`, `schema.rs:1368`). In a visible window the first `surface.configure` (`win/mod.rs:569`) runs right after `create_window`, before the window is ever shown (when AppKit would constrain it to the screen), so the visible path is probably affected too; not verified because no visible window may be opened here.]
- Area/feature: start-up, `--font-size`, `--cols`, `--rows`, `[font] size`
- Repro:
  ```
  T=$(mktemp -d /tmp/ik.XXXXXX); mkdir -p $T/h $T/c $T/s $T/k $T/t
  env -i HOME=$T/h XDG_CONFIG_HOME=$T/c XDG_STATE_HOME=$T/s XDG_CACHE_HOME=$T/k TMPDIR=$T/t PATH=/usr/bin:/bin \
    target/debug/inkterm --bench-hidden --exit-after 2000 --font-size 96 -e /bin/sh -c true; echo rc=$?
  ```
  Same with `--cols 1000 --rows 500`, and with `[font] size = 9999` in the file (clamped to 96 internally).
- Expected: exit 0; the accepted ranges are 4..96 for the font size and 2..1000 x 1..500 for the grid.
  [verified 2026-11-24: correction. `--help` states no ranges (only "default 15" and "default 100 x 30", `cli.rs:386,391`). The ranges come from the CLI error text `--font-size must be between 4 and 96` (`cli.rs:769-770`), the clamps `cli.rs:786-787`, and the schema (`font.size` 4..96 `schema.rs:1368`, `window.columns` 2..1000 `:1268`, `window.rows` 1..500 `:1269`). Measured thresholds at the hidden-run scale 2.0 (all rc=134 above, rc=0 below): at 100x30 font 60 ok, 68 aborts; at font 15 `--cols` 450 ok, 460 aborts; `--rows` 210 ok, 220 aborts. So a user reaches it with font size >= about 68 pt, more than about 455 columns or more than about 214 rows (any config route or flag).]
- Actual: `rc=134` (SIGABRT). stderr / log: `wgpu: Validation Error ... In Surface::configure: Surface width and height must be within the maximum supported texture size. Requested was (11556, 7464), maximum extent for either dimension is 8192.` then `panic in a function that cannot unwind` in `WinitView::draw_rect`. The panic hook writes the record (works as README says).
- Root cause: `crates/inkterm-app/src/win/mod.rs:494-569`: the requested window size is `Geometry::window_for_grid_with(cols, rows, scale, cell)`; `surface.configure` at `mod.rs:569` and `win/frame.rs:720 resized` use `window.inner_size()` with no clamp to `device.limits().max_texture_dimension_2d` (8192 here). Nothing limits the window to the screen in the hidden path.
  [verified 2026-11-24: refinement of the exact chain. (1) the 8192 limit is ours: `inkterm-render/src/gpu.rs:140` requests `required_limits: wgpu::Limits::default()` (max_texture_dimension_2d 8192), not the adapter's maximum. (2) `surface.configure` fails; the wgpu error only reaches the `on_uncaptured_error` handler (`win/mod.rs:539`, logged `ERROR inkterm::win: wgpu: Validation Error`), the surface stays unconfigured. (3) the next `Win::redraw` calls `get_current_texture` (`win/frame.rs:606`); wgpu 30 `handle_error_fatal` panics with "Surface is not configured for presentation". (4) the panic crosses `WinitView::draw_rect` (an `extern "C"` boundary), hence "panic in a function that cannot unwind" and SIGABRT. The "Surface::configure ... Requested was (11556, 7464)" text in Actual is the logged error of step 2, not the panic message. Reproduced: `--font-size 96` rc=134 (11556 x 7464), `--cols 1000 --rows 500` rc=134 (18056 x 19112), `--rows 500` alone rc=134 (1856 x 19112).]
- Failing test: `audit_e2e_features.rs::bug_b_005_documented_maximum_font_size_and_grid_start_without_aborting`; fails today (`signal`/code 134).
- Design decision needed? yes: clamp the window, clamp the font / grid at validation time, or fail with exit 2 and a message.

### B-006 OSC 11 / OSC 12 do not answer `colors.background` / `colors.cursor`
- Severity: MED
- Area/feature: colour queries, FR-VT-5
- Repro: `cargo test --locked --offline -p inkterm-app --test audit_e2e_features -- --ignored bug_b_006` (file `[colors] background = "#405060", cursor = "#708090"`; the child sends `OSC 11 ; ? ST`).
- Expected (FR-VT-5 "reply with the effective exact-mode colour"; SPEC 7 `[colors]` lists background and cursor as settable; night-scheme 1.1: overrides apply in both schemes).
- Actual: the reply is the paper `rgb:eaea/dbdb/d0d0` (night: `3a3a/3a3a/3a3a`); the configured value is ignored. `colors.foreground` and `colors.palette` do work (`colors_foreground_and_palette_overrides_...` passes).
- Root cause: `win/mod.rs:900 sync_palette` builds the answer palette from `answer_colours(&eff, color_policy.foreground)` and `color_policy` only carries `bold_is_bright`, `palette`, `foreground` (`convert.rs:18-25`, `config_bridge.rs:303`). `colors.background`, `colors.cursor`, `colors.selection` have no consumer anywhere (area A: A-009).
- Failing test: `audit_e2e_features.rs::bug_b_006_osc_11_and_12_answer_the_configured_background_and_cursor`; fails today (`left eaea/dbdb/d0d0`).
- Design decision needed? yes (same question as A-009: should these keys exist at all in a paper-and-lamp renderer?).
  [verified 2026-11-24: confirmed; `sync_palette` is `win/mod.rs:900`, `ColorPolicy` `convert.rs:15-26`, built at `config_bridge.rs:300-304`; the test fails with `left eaea/dbdb/d0d0`, `right 4040/5050/6060`. SAME ROOT CAUSE as A-009 (`colors.background` / `colors.cursor` / `colors.selection` have no consumer): one fix spec item with two facets, the render (A-009) and the OSC 10/11/12 answer palette (this finding; `inkterm_term::Palette` needs `background` and `cursor` from the same source as the drawn colours).]

### B-007 The child shell inherits the GPU stack's descriptors (SEC-11)
- Severity: MED (security hygiene; the files are the owner's own Metal caches)
- Area/feature: PTY child environment, SEC-11
- Repro: `cargo test --locked --offline -p inkterm-app --test audit_e2e_features -- --ignored bug_b_007`, or by hand: hidden run with child `ls /dev/fd` (prints `0 1 2 3 4 6 7 8 9`) and `lsof -a -p $$ -d 3-255` (shows four regular files).
- Expected (SPEC SEC-11): "The child gets no Inkterm-internal file descriptors (all CLOEXEC)". `docs/SECURITY-AUDIT.md:309` lists this as "covered+tested".
- Actual: bash, and every program the user starts from it, holds descriptors 6, 7, 8, 9 open and inheritable (`os.get_inheritable` is `True`): `.../C/com.apple.metal/<id>/libraries.data` (36 MB), `libraries.list`, `functions.data`, `functions.list`. A plain `/bin/sh` outside the app shows none.
- Root cause: Apple's Metal opens its shader-cache files without `O_CLOEXEC` when the device compiles pipelines; the app spawns the child (`crates/inkterm-term/src/terminal.rs:83 tty::new`, `sys.rs:155 command` via `/usr/bin/env`) without closing descriptors above 2. The existing test `crates/inkterm-term/src/tests/pty.rs:123 child_gets_no_inherited_fds` runs in a process that never creates a GPU device, so it cannot see this.
- Failing test: `audit_e2e_features.rs::bug_b_007_child_inherits_no_descriptor_beyond_stdio`; fails today (`inherited descriptors [0, 1, 2, 3, 6, 7, 8, 9]`).
- Design decision needed? no.
  [verified 2026-11-24: reproduced by hand under `env -i` (hidden run, child `/bin/sh -c 'ls /dev/fd; lsof -a -p $$ -d 3-255'`): fds 6, 7, 8, 9 open `rw` (`6u`..`9u`), regular files in the per-user cache dir from `confstr` (`/private/var/folders/<..>/C/com.apple.metal/32024/libraries.data` 36 MB, `.../32024/libraries.list`, `.../16777235_339/functions.data`, `.../16777235_339/functions.list`), mode 0644, owner = the user. (`/bin/sh` is bash on macOS; fds 3 and 4 of `ls` are its own.) Not Rust std (which sets CLOEXEC): the files survive `exec`, so they are opened without `O_CLOEXEC` by the Metal framework when the GPU device compiles pipelines, in the app process, before the first pane spawn; every later pane inherits them too. `tty::new` (`terminal.rs:83`, under `SPAWN_LOCK`) is the single spawn point. `lsof` cannot show the flag; absence of CLOEXEC is inferred from survival across exec. Because they sit in the real user cache dir (not under `TMPDIR`/`HOME`), the sandbox does not move them. Severity: keep MED, not HIGH: same uid, user-owned non-secret shader caches the child could open by path anyway; the real harm is a violated MUST (SEC-11) and a false "covered+tested" in `docs/SECURITY-AUDIT.md:309`. Escalate to HIGH only if the spec treats any leaked fd as a security defect regardless of content (a hardening fix, closing fds > 2 between fork and exec, is cheap).]

### B-008 Tab rename (double-click) has no user interface
- Severity: MED
- Area/feature: tabs, FR-TAB-1
- Repro: double-click a tab title; or `cargo test --locked --offline -p inkterm-app --bin inkterm audit_b_tests::bug_b_008 -- --ignored`.
- Expected (FR-TAB-1): "rename (double-click)".
- Actual: nothing happens; no code path calls the rename.
- Root cause: `crates/inkterm-app/src/layout/window.rs:189 Window::rename` and `layout/tab.rs:246 set_title` exist; [verified 2026-11-24: correction: they have NO non-test caller at all (`rename` is called only from `layout/tests.rs` and the `session_glue.rs` test at :329); session restore sets titles through `Tab::from_parts` (`layout/tab.rs:215`, via `sanitise_title`), not through them] the window glue (`win/input.rs:909` `(B::Left, Some(TabHit::Select(i)))` arm: select + start drag only) has no double-click or edit field; `layout/mod.rs` marks the module `#[allow(dead_code, reason = "... tab rename and window moves are wired by later packages")]` and `TITLE_MAX_CHARS` "used by tab rename (later)".
- Failing test: `audit_b_tests.rs::bug_b_008_a_tab_can_be_renamed_from_the_ui` (source contract over the window glue); fails today.
- Design decision needed? yes: the editing UI (inline field vs alert) is not specified.

### B-009 A tab cannot be dragged out into a new window or into another window
- Severity: LOW (SHOULD in the spec)
- Area/feature: tabs, FR-TAB-1
- Repro: drag a tab out of the bar; or `cargo test ... audit_b_tests::bug_b_009 -- --ignored`.
- Expected (FR-TAB-1, SHOULD): "move tab to a new window by dragging out".
- Actual: the drag only reorders (`win/input.rs:804-809` calls `reorder`).
- Root cause: `layout/window.rs:358 Workspace::move_tab` and `:384 move_tab_to_new_window` are never called by the glue (same `dead_code` note as B-008).
- Failing test: `audit_b_tests.rs::bug_b_009_a_tab_can_be_moved_to_another_window_from_the_ui`; fails today.
- Design decision needed? no.

### B-010 `shift+<letter>` is accepted as a chord
- Severity: LOW
- Area/feature: `[keybindings]`, SPEC 7
- Repro: config `[keybindings] "shift+d" = "new_tab"`; every capital D is then swallowed. Or `cargo test ... audit_b_tests::bug_b_010 -- --ignored`.
- Expected: `Chord::parse` rejects "d" because "a character key needs a modifier (it would replace typing)"; Shift alone replaces typing a capital letter in the same way.
- Actual: `Chord::parse("shift+d")` is `Ok`; `Bindings::route_chord` (`shortcuts.rs:251`) then routes it. (Option+letter, which composes characters, behaves the same; left out here.)
- Root cause: `crates/inkterm-config/src/keys.rs:179`: the check is `mods.is_empty() && key is Char`; `shift` counts as a modifier.
- Failing test: `audit_b_tests.rs::bug_b_010_shift_plus_a_letter_is_not_a_valid_chord`; fails today.
- Design decision needed? yes: reject shift-only (and opt-only) chords, or warn.

### B-011 Equalise Panes while zoomed changes the hidden layout and leaves zoom on
- Severity: LOW
- Area/feature: splits, FR-SPL-1
- Repro: split, Cmd+Shift+Enter (zoom), Cmd+Ctrl+= ; nothing visible changes.
- Expected: every other layout command (`resize`, `split`, `close_pane`, a focus change) ends zoom so the result is visible.
- Actual: ratios are reset invisibly; the zoom stays.
- Root cause: `crates/inkterm-app/src/layout/tab.rs:453 Tab::equalise` calls `tree.equalise()` and does not touch `zoomed`.
- Failing test: `audit_b_tests.rs::bug_b_011_equalise_while_zoomed_has_a_visible_effect`; fails today.
- Design decision needed? yes (end zoom, or leave and document).

### B-012 Visual bell is not implemented
- Severity: MED
- Area/feature: bell, SPEC 3.9, FR-VT-8, `bell.visual`
- Repro: `printf '\a'` in a window with `[bell] visual = true` (the default); nothing flashes.
- Expected (SPEC 3.9): "whole-scene brightness pulse +25% for 120 ms through the final multiplier of 3.3 (skipped under reduced motion)"; night-scheme 2.5 and sidebar.md repeat it.
- Actual: only the audio bell and, when the window is not key, a Dock bounce happen.
- Root cause: `win/mod.rs:873 Win::bell` [verified 2026-11-24: line was 874] has no visual branch; `bell.visual` is parsed (`inkterm-config/src/schema.rs:1411`) and shown as a Settings row but has no consumer (area A: A-008); `Options` (`cli.rs`) has `bell_audio` and `bell_strength` but no `bell_visual`. `docs/PARITY.md` BEL-2 calls it "MISSING-NOT-IN-SPEC" although the spec lists it.
- Failing test: `audit_b_tests.rs::bug_b_012_a_bell_can_flash_the_sheet`; fails today.
- Design decision needed? no (specified).
  [verified 2026-11-24: confirmed (`win/mod.rs:873` `Win::bell`; `Options` has no `bell_visual`, `cli.rs:215,217`; the only consumer of the final dim multiplier is focus, `inkterm-render/src/gpu.rs:216`). SAME ROOT CAUSE as A-008 (`bell.visual` has no consumer): one fix item. Inconsistency to settle in the fix spec: A-008 says "Design decision needed? yes", this finding says no; SPEC 3.9 (`SPEC.md:1074`) fixes the effect (+25% for 120 ms through the final multiplier, off under reduced motion), so only the interplay with focus dim / bell rate limit (`BEEP_EVERY` 150 ms) remains open.]

### B-013 The overlay scrollbar of SPEC 3.9 is not drawn
- Severity: MED
- Area/feature: scrolling indicator, SPEC 3.9 and FR-MARK-3 ("clear of the scrollbar track")
- Repro: scroll back in a pane; no indicator.
- Expected (SPEC 3.9): "Scrollbar: 4 pt overlay, cream at 35%, appears while scrolling, fades after 800 ms".
- Actual: no scrollbar. The result-mark placement reserves its track only geometrically.
- Root cause: `crates/inkterm-render/src/mark.rs:218 scrollbar_track` is called only from a test (`tests/t_mark.rs:118`); no renderer or window code draws it (`docs/PARITY.md` SCR-9 "M4: build the 3.9 overlay scrollbar", never built).
- Failing test: `audit_b_tests.rs::bug_b_013_the_overlay_scrollbar_is_drawn` (source contract over the render sources); fails today.
- Design decision needed? no (specified).

### B-014 No Dock badge on BEL while the app is inactive
- Severity: LOW
- Area/feature: bell, FR-VT-8
- Repro: background the app, `printf '\a'`; the Dock icon bounces, no badge.
- Expected (FR-VT-8): "... and a Dock badge when the app is inactive".
- Actual: `request_user_attention` only.
- Root cause: `win/mod.rs:881-884 Win::bell` [verified 2026-11-24: lines were 882-885; the Dock bounce is the `if !self.focused` block]; no `NSDockTile` code anywhere (`docs/PARITY.md` BEL-3 "unscheduled"; `DEVIATIONS.md:58` D34 says "no ... Dock badge yet").
- Failing test: `audit_b_tests.rs::bug_b_014_bell_while_inactive_sets_a_dock_badge`; fails today.
- Design decision needed? yes: when is the badge cleared.

### B-015 Dropped text is not pasted (only dropped files are)
- Severity: LOW
- Area/feature: drag and drop, FR-IN-6
- Repro: drag selected text from another app onto the window; nothing is pasted.
- Expected (FR-IN-6): "dropped text is pasted with the same protection as FR-IN-4".
- Actual: only `WindowEvent::DroppedFile` is handled.
- Root cause: `app.rs:1467-1470` (winit 0.30 reports file drops only); no `NSDraggingDestination` / `performDragOperation` for strings in `macos.rs` or `responder.rs`.
- Failing test: `audit_b_tests.rs::bug_b_015_dropped_text_is_pasted_with_the_paste_protection`; fails today.
- Design decision needed? no.

### B-016 `--cols` / `--rows` clamp silently and disagree with every other numeric flag
- Severity: LOW
- Area/feature: CLI
- Repro: `inkterm --cols 1` runs with 2 columns, `--cols 1001` with 1000, `--rows 0` with 1; `--cols 99999` is "not a valid number" (u16 overflow). Test: `cargo test ... --test audit_e2e_features -- --ignored bug_b_016`.
- Expected: out of range is an error with exit 2 and a message naming the flag, as for `--font-size`, `--vignette`, `--desk-margin`, `--lamp-follow-ms`.
- Actual: clamped without a word; one overflow range differs.
- Root cause: `cli.rs:786-787`: `number::<u16>(..)?.clamp(2, 1000)` / `.clamp(1, 500)`.
- Failing test: `audit_e2e_features.rs::bug_b_016_cols_and_rows_out_of_range_are_rejected_like_the_other_numeric_flags`; fails today.
- Design decision needed? yes (clamp with a warning, or reject).

### B-017 A missing `--font-file` is a late, differently shaped error; a non-font file is accepted
- Severity: LOW
- Area/feature: CLI
- Repro: `inkterm --font-file /nonexistent/none.ttf` -> after the window is created: `inkterm: /nonexistent/none.ttf: No such file or directory (os error 2)`, exit 1; `--font-file /etc/hosts` exits 0 with no message.
- Expected: usage errors exit 2 and name the flag (`--config` does).
- Root cause: `cli.rs:774` accepts any path; the file is read only in `win/mod.rs:476-479` (`Win::new`, after the window exists) and the error string is `"{path}: {io error}"` with no flag name (`main.rs` prints it and `app.error` leads to exit 1); a file that is not a font (`/etc/hosts`) is skipped silently by the font system.
- Failing test: `audit_e2e_features.rs::bug_b_017_missing_font_file_is_a_usage_error`; fails today (exit 1, no flag name).
- Design decision needed? no.

### B-018 `--working-directory` with a missing directory is only a log warning
- Severity: LOW
- Area/feature: CLI
- Repro: `inkterm --working-directory /nonexistent/dir -e pwd` prints the home folder and exits 0; only the log has `open request: working directory is not a directory; using the home folder`.
- Expected: spec silent; `--config` / `--profile` mistakes exit 2 with a message, so a typo here is the one silent case.
- Root cause: `instance.rs:158-165 resolve_cwd` logs and falls back; no stderr.
- Failing test: `audit_e2e_features.rs::bug_b_018_missing_working_directory_is_reported_to_the_user`; fails today.
- Design decision needed? yes (message and continue, or exit 2).

### B-019 `--lamp-set` clamps out-of-range values the dedicated flags reject
- Severity: LOW
- Area/feature: CLI
- Repro: `--lamp-set follow_ms=500` (rc 0, clamped to 400) versus `--lamp-follow-ms 500` (exit 2); `--lamp-set bottom.half_angle=5` versus `--lamp-half-angle 19` (exit 2); `--lamp-set bottom.tilt=40` accepted.
- Root cause: `cli.rs:571-583` calls `LampParams::set`, documented "the value is clamped" (`inkterm-render/src/model/look.rs:413`).
- Failing test: `audit_e2e_features.rs::bug_b_019_lamp_set_rejects_what_the_dedicated_flags_reject`; fails today.
- Design decision needed? yes (the config file clamps with a warning by design; flags do not).

### B-020 Isolated e2e runs and `just ci` stages still start the owner's login shell with the real home
- Severity: MED (test infrastructure; contradicts `docs/specs/ci.md` section 3 "isolated from the owner's environment")
- Area/feature: `just e2e-lamp` (`INKTERM_LAMP_E2E=hidden` opens a tab with the default shell), `just e2e-si`, any pane started without `-e`
- Repro: `INKTERM_LAMP_E2E=hidden target/debug/inkterm --bench-hidden --exit-after 4500 --shot-after 2500 out.png -e /bin/sh -c 'sleep 6'` under `env -i HOME=/tmp/x ...`; the second tab in `out.png` shows `Last login: ...` and the owner's own prompt.
- Expected: no stage reads the owner's rc files, history or home.
- Actual: the default command is `/usr/bin/env ... /usr/bin/login -flp <user> /bin/zsh -fc 'exec -a -zsh /bin/zsh'` with `<user>` and the login shell taken from the directory service (`crates/inkterm-term/src/sys.rs:155-196 command`, `account()`), so `login(1)` sets `HOME` to the real home and zsh reads `~/.zshenv`, `~/.zprofile`, `~/.zshrc`; it also updates utmpx / lastlog.
- Root cause: FR-PTY-1 (login shell from the directory service) is applied unconditionally; the CI isolation (`scripts/ci/run.sh:execute`) only controls the environment variables, and its leak check lists only the stage `TMPDIR`.
- Failing test: none (a product-correct behaviour; the property is about the test environment). Evidence: scratchpad `tab-night.png` (do not publish).
- Design decision needed? yes: a test-only switch for the shell (such as the `INKTERM_SI_E2E` style hooks) or `-e` in every hook scenario.
  [verified 2026-11-24 (statically; not re-run, because the run would start the owner's login shell): the mechanism is right. `spawn_slot` builds `PtyOptions { command: None, .. }` for every pane after the first (`win/panes.rs:156-157`; only the first pane gets `opts.command`, `win/mod.rs:647`), so BOTH `INKTERM_LAMP_E2E` scenarios start the login shell: `basic` (a split) as well as `hidden` (a new tab); `tests/lamp_e2e.rs:19-50` sets only HOME/XDG/TMPDIR and uses `-e` for the first pane. Correction on `e2e-si`: `tests/shell_inject_e2e.rs:3-10` deliberately runs the login shell through `login(1)` but with a temporary `ZDOTDIR` that `login -p` keeps, so the owner's `~/.zshrc` / `~/.zshenv` / `~/.zprofile` are NOT read there; what still leaks is `login(1)`'s utmpx / lastlog write, `/etc/zshrc` and `~` = the real home. The isolation quote "isolated from the owner's environment" is `docs/specs/ci.md:22` (section 1; section 3 is "Isolation (D252)"). Severity MED kept (test infrastructure; no product bug).]

### B-021 The paste confirmation sheet shows only the first 24 lines / 2000 characters
- Severity: MED
- Area/feature: paste, SEC-3
- Repro: copy 30 lines whose line 28 holds a command (or text with an `ESC` at character 2500), paste into a shell that did not enable bracketed paste (or with control characters present); the sheet ends with `... (30 lines in all)`.
- Expected (SEC-3): "A confirmation sheet showing the text (control characters made visible)".
- Actual: lines 25+ and characters 2001+ are not shown, so the user confirms text they cannot see; the control-character case is checked on the full text but displayed truncated.
- Root cause: `macos.rs:84-110 confirm_paste` (`MAX_LINES = 24`, `MAX_CHARS = 2000`, "N lines in all").
- Failing test: none; NA (modal `NSAlert`, truncation inline in the AppKit function).
- Design decision needed? yes: scrollable full text, or a warning that part of the text is hidden.
  [verified 2026-11-24: code confirmed (`macos.rs:84-110`; sole caller `act/edit.rs:191`; preview = `paste::visible`, `paste.rs:127`). Two corrections to the wording: the sheet is NOT silent about the cut, it appends `... (N lines in all)` (`macos.rs:100-103`); and when only the character cap is hit the line reads e.g. "(1 lines in all)", which says nothing about the hidden characters. The security point stands (an `ESC` or a command past the cap is not visible to the user who confirms). Severity MED kept.]

### B-022 A paste that does not fit the 16 MiB input queue is dropped with only a log line
- Severity: LOW
- Area/feature: paste, large input
- Repro: paste more than 16 MiB while the child does not read (or one 17 MiB paste).
- Expected: the user is told.
- Actual: `Terminal::write_input` refuses all-or-nothing (`QueueFull`); `win/input.rs:252-254 Win::write` logs `input queue full; key dropped` at warn level and nothing else (also the first bracketed-paste marker is never sent, so the terminal state is consistent).
- Root cause: `crates/inkterm-term/src/pane.rs:103 push_input` / `terminal.rs:184 write_input`; no notice in `win/input.rs`.
- Failing test: none that fails (the refusal is correct; the missing notice needs a window). The limit is pinned by `audit_b_protocols.rs::input_queue_refuses_a_write_beyond_16_mib_all_or_nothing` (passes).
- Design decision needed? no.

### B-023 Bracketed paste keeps LF / CRLF; FR-IN-4 says line endings become CR
- Severity: LOW
- Area/feature: paste, FR-IN-4
- Repro: `paste::plan("a\nb\r\nc", true)` -> `ESC[200~a\nb\r\nc ESC[201~`. Test: `... audit_b_tests::bug_b_023 -- --ignored`.
- Expected (FR-IN-4, literal): "wrapped in bracketed-paste markers when mode 2004 is set; line endings converted to CR".
- Actual: converted only for the unbracketed path (`paste.rs:80 plan_with`); `docs/PARITY.md` SEL-12 describes the same split, the unit test `bracketed_wraps_and_strips_controls` pins it. xterm and Alacritty also send bracketed text unchanged.
- Failing test: `audit_b_tests.rs::bug_b_023_bracketed_paste_converts_line_endings_to_cr`; fails today.
- Design decision needed? yes: change the spec text (likely) or the code.

### B-024 Stale or contradictory statements
- Severity: LOW
- Items (each is wrong today):
  - `docs/PARITY.md` WIN-3 (title fallback "M4", still unbuilt, B-002), WIN-4 ("One window, one pane; Cmd+N/T/W/M do nothing"), BEL-2 ("MISSING-NOT-IN-SPEC" although SPEC 3.9 lists the visual bell), SCR-9 (scheduled for M4).
  - `docs/DEVIATIONS.md:58` D34 "no audio or visual bell and no Dock badge yet" (audio exists), D58 "Dock bounce ... no Dock badge yet".
  - `docs/SECURITY-AUDIT.md:309` "child gets no inherited descriptors ... covered+tested" (false in the real app, B-007).
  - `crates/inkterm-app/src/cli.rs` USAGE: "Look (temporary until the M4 config and menus ...)" (M4 is long done); `--bell-audio` "system beep on BEL" (the default is the synthesised bell, `sounds.bell()`, with `macos::beep` only as fallback, `win/mod.rs:878`).
  - SPEC section 6 last paragraph: development shortcuts "documented in `docs/TESTING.md` until M4"; they still ship (10 look-comparison chords in `inkterm --list-actions`).
  - `docs/TESTING.md` profile list (line ~17) omits `e2e-mark`, `e2e-si`, `bench-mark`.
- Failing test: none (documentation); B-026 pins one of them.
- Design decision needed? no.
  [verified 2026-11-24: every item re-read and still true (PARITY.md rows 70, 79, 80, 111, 112, 53; DEVIATIONS.md:58; cli.rs:403, :415, :482; SPEC.md:2051; TESTING.md:15-18). Group with A-019 (stale docs and comments in the Settings audit) as one documentation item of the fix spec.]

### B-025 The `test` stage cannot see the silent-skip lines it is told to watch (candidate, confirmed)
- Severity: LOW
- Area/feature: `scripts/ci/run.sh`, D254
- Repro: `ZDOTDIR=/tmp cargo test --locked --offline -p inkterm-app --bin inkterm shell_inject_pty` prints 10 `... ok` and **no** `skipped:` line; with `-- --nocapture` it prints `skipped: ZDOTDIR is set in the test environment (run with env -i)`.
- Actual: `scripts/ci/run.sh:91-103 silent_skip_patterns` greps the `test` / `test-unit` log for `skipped: ZDOTDIR is set ...` and `skipped: the login shell is X, not zsh`, but `just test` (`justfile:88-94`) runs plain `cargo test` and libtest captures the stderr of passing tests, so the guard never fires (it works for `bench-stroke-gpu`, which passes `--nocapture`). About 40 other `eprintln!("skipped: ...")` sites (no Metal adapter in `t_gold`, `t_stroke`, `t_multipane`, `model_vs_render`, `t_images`, `t_wanderer`, `t_fall`, `t_render_config`, `t_lottie`; zsh / bash / fish not installed in `mark_pty.rs`, `t_sh.rs`; `lamp_pty.rs:144`; `t_lottie.rs:670` "love-cat.json ships with M10") pass silently. In `env -i` ci the zsh skip is latent only because the owner's login shell is zsh.
- Failing test: none; the commands above are the evidence.
- Design decision needed? yes (`--nocapture` for the stage, or tests that fail instead of skipping).
  [verified 2026-11-24: reproduced (`ZDOTDIR=/tmp cargo test ... shell_inject_pty`: 10 `ok`, 0 `skipped:` lines). SAME ROOT CAUSE as A-016 (`test` / `test-unit` hide the skip lines): one fix item. Severity mismatch to settle: A-016 is MED ("a test that skips itself counts as PASS in the main gate"), this finding LOW; suggest MED for both.]

### B-026 `docs/specs/ci.md` stage table has no row for `e2e-si`
- Severity: LOW
- Repro: `cargo test --locked --offline -p inkterm-app --test audit_e2e_features -- --ignored bug_b_026`.
- Expected: the table of section 2.1 lists every `full` stage; `ci-meta` checks only the justfile against the stage list, not the document.
- Actual: `scripts/ci/run.sh` `FULL_STAGES` has 24 stages; the table has 23 rows (after my `e2e-audit` row); `e2e-si` is missing, `docs/TESTING.md` does not list it either.
- Failing test: `audit_e2e_features.rs::bug_b_026_the_ci_spec_table_lists_every_full_stage`; fails today (`["e2e-si"]`).
- Design decision needed? no.

### B-027 The release build warns `segment_rect` is never used (candidate, confirmed)
- Severity: LOW
- Repro: `touch crates/inkterm-app/src/main.rs && cargo build --release --locked --offline -p inkterm-app` -> `warning: method segment_rect is never used --> crates/inkterm-app/src/settings/widgets.rs:451`.
- Actual: the method is used only by `settings/selftest.rs:719,724`, compiled in debug builds only, so debug builds and `just clippy` (debug) are clean and the release build is not.
- Failing test: none (compiler output); `just dist` / `bundle` builds carry the warning.
- Design decision needed? no.
  [verified 2026-11-24: cause confirmed statically (`settings/mod.rs:19-20` gates `mod selftest` with `#[cfg(debug_assertions)]`; `segment_rect` is `widgets.rs:451`, only caller `selftest.rs`; the call lines are now `:721` / `:726` because area A edited `selftest.rs`). The release build was not repeated (it needs a touch of a source file). DUPLICATE of A-022 (same symbol, same severity): one fix item.]

### B-028 `just clippy` fails at HEAD on its `e2e-hooks` line
- Severity: MED (a `full` ci stage and `just check` are red)
- Repro: `cargo clippy -p inkterm-app --all-targets --features e2e-hooks --locked --offline -- -D warnings` -> two errors `adding items after statements is confusing` at `crates/inkterm-app/tests/shell_inject_e2e.rs:33` and `:138`, exit 101. The workspace line and the `soak` line pass.
- Root cause: commit `3396c85` added the test with `fn lock` / a helper declared after `let` statements (clippy::items_after_statements, rust 1.98.1).
- Failing test: the clippy command above. `just ci fast` does not run this line, so it stays green.
- Design decision needed? no.
  [verified 2026-11-24: re-run, same two errors at `shell_inject_e2e.rs:33` (`fn lock`) and `:138` (`fn unlock`), exit 101; `git log` shows the file only in `3396c85`. Severity MED kept (`just check` and the `clippy` ci stage are red).]

### B-029 The quick bar "sound" button toggles only the bell, not the typing sounds
- Severity: LOW
- Area/feature: quick bar, SPEC 3.9 ("sound toggle")
- Repro: `sound.enabled = true`, open the quick bar (Cmd+Shift+B), click the sound icon: the notice says "sound off", the typing sounds keep playing.
- Root cause: `win/quickbar.rs:105-112` flips `self.bell_audio`; `quick_state` (`:62`) shows `sound: self.bell_audio`; `self.sounds` (the typing engine, `sound.enabled`) is untouched. The value is window-local and not persisted.
- Failing test: none (needs a click).
- Design decision needed? yes: which of bell / typing / both "sound" means.

## 3. Not automatable (reason, nearest lower-level test)

| Check | Why | Covered by |
|---|---|---|
| Keyboard and mouse input into a window (key shortcuts in a live window, tab and divider drags, selection by mouse, Option+click carry, context menu, scroll wheel, URL hover / Cmd-click, drag and drop of files / text) | a hidden window receives no events; synthetic CGEvents need Accessibility and would reach the owner's focused app; the repo has no input-injection hook and adding one is out of scope | `layout::tests`, `audit_b_tests` (model), `paste::tests`, core selection / search tests  [verified 2026-11-24: reason true for CGEvent injection, but incomplete. The repo already has the in-process hook pattern (`win/lamp_e2e.rs` `Step::NewTab => win.new_tab()`, `INKTERM_SI_E2E` steps) that calls `Win` methods from a script inside a hidden window; extending it to `run_shortcut(Action::..)`, `mouse_press` and `key` drives tab rename, tab drag, equalise-while-zoomed, bell and split behaviour without Accessibility and without touching the owner's focus. Synthesised `NSEvent`s sent with `-[NSWindow sendEvent:]` inside the process need no Accessibility either. Not named by the document.] |
| NSAlert sheets: paste confirmation, close / quit confirmation, OSC 52 read confirmation, IPC command confirmation | modal, main thread, needs a visible window | `paste::plan`, `close::decide` / `texts`, `confirmed_clipboard_text`  [verified 2026-11-24: reason true (modal `runModal`, main thread). Missing lower-level option: the truncation of B-021 is a pure computation inline in `macos.rs:84-110`; extracted into a function it is unit-testable (the failing-test field of B-021 says "none" for that reason). An in-process hook can also end the modal with a timer (`NSApp.abortModal` / `performClick:` on the button) in a hidden-window run.] |
| AppKit menus (muda): clicking, validation, check marks after a click | needs the real menu bar of a visible app | `menu::tests` (12)  [verified 2026-11-24: "needs the real menu bar of a visible app" is too strong. A muda / `NSMenu` can be built in a hidden-window process and `-[NSMenu performActionForItemAtIndex:]`, `-[NSMenu update]` and `validateMenuItem:` run without any visible window (plausible AppKit behaviour, not tried); the Cmd+Shift+B enabled state "only with a terminal window" could be checked that way. Not named.] |
| Hotkey window (`e2e-hotkey`): Carbon `RegisterEventHotKey`, `NSPanel` over a fullscreen Space | shows a real panel for about 2 s and registers a global key (skipped in ci without `CI_VISIBLE=1`); not run in this audit | `hotkey.rs` (9), `hotkey_panel.rs` (9) |
| System notification (`UNUserNotificationCenter`), permission prompt | only for a bundled app; asks the user | `notify::decide` table (7)  [verified 2026-11-24: reason true (`UNUserNotificationCenter` needs a bundle id; permission prompt). The in-app fallback of D94 (Dock bounce + banner, unbundled run) is the path an unbundled hidden run takes and is not NA: a hidden run with `shell_integration.notify_after_s = 0` and an OSC 133 command could assert the fallback through the screenshot (banner) and the log (plausible, not tried). Not named.] |
| Audio output (audibility, bell sound), latency perception | no listener; `e2e-sound` proves the engine path at 1e-4 volume | `e2e-sound`, `sound::tests`, `inkterm-audio` tests |
| Real clipboard (Cmd+C, copy-on-select, OSC 52 write, Cmd+V) | would overwrite or read the owner's pasteboard | core `ClipboardStore` events, `paste::plan`  [verified 2026-11-24: reason true today, because `Win::clipboard` uses `arboard::Clipboard::new()` (the general pasteboard, `win/mod.rs:888-897`). A seam is possible: a named private pasteboard (`NSPasteboard pasteboardWithUniqueName`) or an injected clipboard trait would let Cmd+C, copy-on-select, OSC 52 write and paste run against a throw-away pasteboard. Not named.] |
| Second launch hand-off to a running instance (FR-CFG-6) | an automation run deliberately takes no lock (`instance.rs:253`); a non-automation instance shows a visible window and claims the real `$TMPDIR/inkterm-501` [verified 2026-11-24: half true. The lock and socket are under `std::env::temp_dir()` (`ipc.rs:335-338`), i.e. the sandbox `TMPDIR` under `env -i`, not the real one; the real obstacle is that a non-automation run cannot be hidden (`--bench-hidden` requires `--exit-after`, `cli.rs:810`, which makes it an automation run). A visible window opened offscreen is the only way; the lower-level `ipc::tests` / `instance::tests` stay the right cover.] | `ipc::tests` (9), `instance::tests` (11) |
| Live session write on change and restore at launch | `-e` and automation runs write none (`app.rs:1565`); a real run is a visible window | `layout::tests` session tests, `Saver` tests |
| Finder services, Dock reopen / open-folder Apple Events, fullscreen / Spaces, IME composition, Print / Export panels, Secure Keyboard Entry (system-wide state) | need real AppKit interaction or system-wide state | `apple_events.rs`, `win/ime.rs` (10), `export.rs` (11), `secure_input.rs` (5) |
| Banner text of a config error in the window | a hidden window is never inspected | `config_bridge::banner_text` tests, area A  [verified 2026-11-24: reason FALSE. A hidden window IS inspectable: `--shot-after MS PNG` writes the rendered surface of a hidden run (1856 x 1252 here). A hidden run with `[appearance] scheme = "purple"` and `--shot-after` shows the red banner strip with `inkterm.toml:2:10: error: appearance.scheme: invalid value "purple"` at the top of the sheet. A golden or a pixel test (banner colour present in the top strip) is feasible. The same holds for the next row.] |
| Pixel appearance (strike animation, tab-bar legibility, scrollbar, visual bell, lamp look) | no pixel oracle beyond the goldens | `t_gold`, `t_contrast`, `model_vs_render` (all green)  [verified 2026-11-24: "no pixel oracle beyond the goldens" is not true for window-level features: the hidden `--shot-after` path (used by the document itself for `tab-night.png`) renders tab bar, banner, overlays and the lamp. A scrollbar (B-013) or visual bell (B-012) fix can be asserted with a hidden run that scrolls / rings the bell, shoots at a chosen time and compares a region to the no-effect shot. Not named.] |
| GPU / frame timing in a visible window | needs a display | `bench`, `bench-wanderer`, `bench-mark` stages |
| Pane-limit notice text and the confirmation of a drop | rendered only in a visible window | model test + code read |

## 4. Candidates: confirmed or disproved

1. **The `test` ci stage hides `eprintln!` skip lines: CONFIRMED** (B-025). Proof: with `ZDOTDIR` set the ten `shell_inject_pty` tests report `ok` and print no skip line unless `--nocapture` is given; `just test` never passes it.
2. **`zsh -lic` gets no injection: CONFIRMED, by design.** `crates/inkterm-term/src/sys.rs:99-110 zsh_args_allow_injection` accepts only `-i -l -il -li --login --interactive`; `-c`, `-ic`, `-lic`, `-f`, a script file or any other word runs zsh as something else and gets no `ZDOTDIR`. Test `sys::tests::zsh_injection_only_for_interactive_or_login_zsh` (existing) lists `-c`, `-lc`, `-il -c` as "none". Consistent with SPEC FR-SH-4 ("a new zsh"); a profile `command = ["zsh","-lic","cmd"]` runs without marks.
3. **The night tab bar is very dim far from the lamp under the no-floor (`mock`) gates: numbers recorded only (accepted design).** Hidden run `--scheme night --no-flicker`, 100x30 at 2x (1856 x 1252 px), cursor at the bottom-left, two tabs, `tab-night.png`: strip background peak linear luminance 0.0046 (rgb 17,14,13), inactive tab label peak 0.0723 (rgb 85,74,67) = contrast about 2.2:1, active tab label peak 0.2100 (rgb 141,123,112) = about 4.8:1, body text near the cursor peak 0.2533 (154,134,122), body paper far right 0.0038 (14,12,11). Same scene in paper: inactive label peak 0.1438 over strip 0.06..0.16.
4. **`wan_cpu` (bench-wanderer) at the 1.5% edge: PARTLY DISPROVED as an "honest FAIL".** Run under `env -i` (release, `e2e-hooks`, 5 rounds, 161 s, with another agent compiling at times): median 0.819 s = 9.75% of one core over the appearance (budget 12%) and 1.36% over 60 s (budget 1.5%); per round 10.26 / 8.28 / 9.75 / 11.14 / 5.57% and 1.44 / 1.16 / 1.36 / **1.56** / 0.78%; mean 9.00% / 1.26%. The test passed (it gates on the median) but one round exceeded the 60 s budget and the median sits at 91% of it.
5. **`segment_rect` dead-code warning: CONFIRMED in release builds only** (B-027).
6. **Stale docs / README / SPEC statements:** B-024 and B-026 list them. README statements checked and found true: log directory / file modes (except B-004), 8 MiB rotation, panic record with backtrace, session file location, `inkterm --print-default-config`.

esctest result (`just esc`, T-ESC, run in isolation): **567 tests, 267 passed, 257 failed (all listed in `tests/esctest/known-fail.txt`), 43 not run (esctest known bug or VT level); "T-ESC: ok"**. Known failures by category: 148 core limitation (80 left/right margins DECLRMM / DECSLRM, 34 VT420 rectangle and column editing, 22 selective erase DECSCA / SPA, 10 reverse wraparound), 40 xterm-specific (28 xterm window operations, 14 Xcms colour specs), 37 unsupported report (22 unknown modes answered 0, 9 extended DSR, 5 DECRQSS limited by SEC-1, 4 DA1 / DA2 identity, 3 132-column switch), 32 not in scope (19 OSC 5 / 105 special colours, others). No test newly passes (none to move to `known-good.txt`).

## 5. Results of the new tests today

| Command | Result |
|---|---|
| `cargo test -p inkterm-term --test audit_b_protocols` | 33 passed, 1 ignored (bug_b_001) |
| `cargo test -p inkterm-app --bin inkterm audit_b_tests` | 18 passed, 10 ignored bug tests (all 10 fail when run with `--ignored`) |
| `cargo test -p inkterm-app --test audit_e2e_features` | 6 passed (CLI), 23 ignored |
| `cargo test -p inkterm-app --test audit_e2e_features -- --ignored --skip bug_ --test-threads=1` | 13 passed |
| `cargo test -p inkterm-app --test audit_e2e_features -- --ignored bug_b_ --test-threads=1` | 10 failed as designed (B-003, 004, 005, 006, 007, 016, 017, 018, 019, 026) |
| `just e2e-audit` command under `env -i` (temp HOME, release, `e2e-hooks`, `--locked --offline`) | exit 0: `audit_e2e_features` 13 passed (11.6 s), `audit_e2e_settings` 6 passed (53 s); area A's `audit_a0NN_` bug tests were skipped by `--skip audit_a0` (the recipe creates no placeholder: area A's file already existed) |
| `just ci fast` | PASS: fmt-check, clippy-fast, test-unit 746 passed / 0 failed / 29 ignored |
| `just ci-meta` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo clippy -p inkterm-app --all-targets --features e2e-hooks -- -D warnings` | FAILS in `tests/shell_inject_e2e.rs` (B-028, not my file) |
