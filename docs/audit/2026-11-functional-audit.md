# Functional audit 2026-11: combined summary

Branch `m10-night-theme`, HEAD `300847d`. This page merges the two verified audits and is the entry point for the fix
spec. Full detail (repro, expected / actual, root-cause prose, verification marks) stays in:

- [A: Settings](2026-11-functional-audit-A-settings.md) (23 findings, `A-001`..`A-023`), "A doc" below.
- [B: Features outside Settings](2026-11-functional-audit-B-features.md) (29 findings, `B-001`..`B-029`), "B doc" below.

Findings only; no production code was changed by either audit. Severities are those of the A / B documents with
two decisions applied here:

- **A-011 = MED.** The release build is verified SAFE (measured: objc2 encoding check is `cfg(debug_assertions)`, a
  release build runs the Settings window and applies the swatch outline). It must still be fixed because the
  dev/CI gate test `settings_e2e::set_offscreen_window_writes_file` (and `just e2e-settings` / `just ci`) fails in
  debug builds. The A doc text says HIGH; this page uses MED.
- **B-005 = HIGH** (verifier suggestion; adopted). Abort (exit 134) at large font size / columns / rows; config
  values abort every launch, so the app cannot start until the file is edited by hand.
- **A-012 covers 7 keys**, not 6: `ink.darkness`, `lamp.brightness`, `lamp.ambient`, `lamp.below_ratio`,
  `font.line_height`, `hotkey_window.height` (lower bound) plus `effects.restitution` (UPPER bound 0.95, file-only).
- B-025 is LOW in the B doc (verifier suggests MED to match A-016). It is kept LOW in the raw counts, and it
  disappears in the deduplicated counts (it is a duplicate of A-016, MED).

## 1. Summary table of all findings

Columns: ID, area, severity, title, one-line root cause (file:line), failing test, design-decision flag (Y/N).
`bridge` = `crates/inkterm-app/src/config_bridge/audit_a_tests.rs`; `e2e-A` = `crates/inkterm-app/tests/audit_e2e_settings.rs`;
`cfg-A` = `crates/inkterm-config/tests/audit_settings_rows.rs`; `e2e-B` = `crates/inkterm-app/tests/audit_e2e_features.rs`;
`unit-B` = `crates/inkterm-app/src/audit_b_tests.rs`; `proto-B` = `crates/inkterm-term/tests/audit_b_protocols.rs`.
"(dup of X)" marks an ID that shares its root cause with another (see section 3).

### Area A: Settings

| ID | Area | Sev | Title | Root cause (file:line) | Failing test | DD |
|---|---|---|---|---|---|---|
| A-001 | Settings / Appearance | MED | `window.padding` has no consumer | `config_bridge.rs` `effective_options` never reads it; layout uses const `PADDING_PT` (`inkterm-render/src/model/geometry.rs:42`, `layout/model.rs:153`) | e2e-A `audit_a001_window_padding_changes_the_render`; bridge `audit_a001_window_padding` | N |
| A-002 | Settings / General | MED | `window.tab_bar` has no consumer | `win/mod.rs:619` passes literal `TabBarMode::Auto` | e2e-A `audit_a002_tab_bar_always_shows_the_bar`; bridge `audit_a002_window_tab_bar` | N |
| A-003 | Settings / General | MED | `window.quick_bar` has no consumer | `win/mod.rs:713` `Overlays::default()`; key never read | e2e-A `audit_a003_quick_bar_true_shows_the_bar`; bridge `audit_a003_window_quick_bar` | Y |
| A-004 | Settings / Text | MED | `font.line_height`, `font.letter_spacing`, `font.ligatures` have no consumer | `Renderer::set_cell_spacing` (`inkterm-render/src/gpu.rs:1192`) / `set_ligatures` (`gpu.rs:1210`) have no caller in the app | e2e-A `audit_a004_{line_height,letter_spacing,ligatures}_*`; bridge `audit_a004_font_*` | N |
| A-005 | Settings / General | MED | `scroll.multiplier`, `scroll.alt_screen_arrows` have no consumer | `win/input.rs:706` (`y * 3.0`), `:714-718` literal `true` | bridge `audit_a005_scroll_multiplier`, `audit_a005_scroll_alt_screen_arrows` | N |
| A-006 | Settings / Advanced | HIGH | `links.schemes`, `links.detect_urls` have no consumer (SEC-4) | `win/mod.rs:686-689`, `win/panes.rs:177-180` build `LinkPolicy` with defaults; no `detect_urls` field in `inkterm-term/src/types.rs:750` | bridge `audit_a006_links_schemes`, `audit_a006_links_detect_urls` | Y |
| A-007 | Settings / Advanced | MED | `selection.word_separators` has no consumer | `inkterm-term/src/engine.rs:188` uses const `types.rs:782`; `TerminalConfig` (`types.rs:604`) has no field | bridge `audit_a007_selection_word_separators` | N |
| A-008 | Settings / Sound | MED | `bell.visual` has no consumer (dup of B-012) | `win/events.rs:69-73` -> `Win::bell` (`win/mod.rs:873`), audio only | bridge `audit_a008_bell_visual` (B: unit-B `bug_b_012_a_bell_can_flash_the_sheet`) | Y |
| A-009 | Settings / Appearance | MED | `colors.background`, `colors.cursor`, `colors.selection` have no consumer (dup of B-006) | `set_selection_colour` (`gpu.rs:1442`), `set_cursor_colour` (`gpu.rs:1450`) have no app caller; `config_bridge.rs` `tuning()` uses `paper.color` only | e2e-A `audit_a009_colors_background_changes_the_render`; bridge `audit_a009_colors_{background,cursor,selection}` | Y |
| A-010 | Settings / Appearance | MED | `ink.strike_animation` has no consumer | `inkterm-render/src/model/look.rs:1059` `strike = !plain && !reduce_motion`; `Tuning` (`cli.rs:65-86`) has no field | bridge `audit_a010_ink_strike_animation` | N |
| A-011 | Settings window | MED | Settings window panics in a debug build (CGColor msg_send encoding); release SAFE (measured) | `settings/mod.rs:365` `paint_colour_well`: `msg_send![&*ink, CGColor]` declared `*const c_void` (`^v`) vs real `^{CGColor=}`; introduced in `6493095` | existing `settings_e2e.rs::set_offscreen_window_writes_file`; e2e-A `audit_a011_settings_window_opens_in_a_debug_build` | N |
| A-012 | Config / sliders | MED | A float bound written as its decimal text loads with a false "outside the range" warning (7 keys incl. `effects.restitution` upper bound) | `inkterm-config/src/parse.rs:395` compares `f64` value with `f32` bound widened to `f64` | cfg-A `audit_a012_slider_ranges_are_reachable_values_of_the_schema`; e2e-A `audit_a012_a_range_minimum_reloads_without_a_warning` | N |
| A-013 | Settings / a11y | MED | Colour row accessibility label and help do not follow the active scheme | `settings/build.rs` `build_row` (:570-668) sets label/help once (:818); `settings/mod.rs::update_row` (:286-294) refreshes text fields only | e2e-A `audit_a013_colour_well_accessibility_label_follows_the_scheme`, `..._help_follows_the_scheme` | N |
| A-014 | Settings / Text | LOW | Font row does not say a family change needs a restart | `inkterm-config/src/rows.rs` Font row has no `.hint`; `win/mod.rs:481` reads the family at window creation only | e2e-A `audit_a014_font_family_row_says_it_needs_a_restart` | Y |
| A-015 | Settings / Hotkey | MED | `hotkey_window.profile` does not apply to an existing hotkey window | `app.rs:944-947` `apply_hotkey` updates `height` / `hide_on_blur` only; profile read in `create_hotkey_win` (`app.rs:960-1000`) | none (needs the event loop; NOT AUTOMATABLE) | Y |
| A-016 | CI | MED | `test` / `test-unit` recipes hide the skip lines the ci driver looks for (dup of B-025) | `justfile` 88-94 and 101-102 run `cargo test` without `--nocapture`; `scripts/ci/run.sh:91-108` `silent_skip_patterns` | e2e-A `audit_a016_test_recipes_print_the_skip_lines` | Y |
| A-017 | Settings / Lamp | LOW | Fan-only lamp rows enabled under the bottom model | `inkterm-config/src/rows.rs` rows "Core radius", "Below ratio", "Tail" use `.dep(LAMP)` only | cfg-A `audit_a017_fan_only_lamp_rows_dim_in_the_bottom_model` | Y |
| A-018 | Settings / Lamp | LOW | Rows stay enabled where the render ignores their key (Daylight, plain, Night) | `rows.rs` `Dep::Lamp` / `settings.rs` `row_enabled` ignore plain mode, Daylight forced values, scheme | cfg-A `audit_a018_lamp_value_rows_dim_when_the_render_ignores_them` (night/glow case untested) | Y |
| A-019 | Docs | LOW | Stale docs and comments (dup group with B-024) | `docs/specs/settings-window.md` FR-SET-2; `win/config.rs:102`; `config_bridge.rs:581` | none (documentation) | N |
| A-020 | Settings / Appearance | LOW | Theme row is silent while `appearance.follow_system` is on | `win/config.rs:272-285` ignores `theme` under `follow_system`; Theme row has no dep (`rows.rs`, `settings.rs`) | cfg-A `audit_a020_theme_row_is_dimmed_or_noted_while_follow_system_is_on` | Y |
| A-021 | Lint hygiene | LOW | `#[allow(clippy::too_many_lines)]` sits above `key_at`, not `update_row` | `settings/mod.rs:504-513` | none | N |
| A-022 | Build | LOW | `Segments::segment_rect` is dead code in release builds (dup of B-027) | `settings/widgets.rs:451`, only caller is debug-only selftest | none (compiler warning) | N |
| A-023 | Shell integration | LOW | `zsh -lic ...` is not injected (by design, undocumented; same as B doc section 4 candidate 2) | `inkterm-term/src/sys.rs:103-108` `zsh_args_allow_injection`, `:114-124` `injection_for` | none (existing `sys::tests::zsh_injection_only_for_interactive_or_login_zsh` pins it) | Y |

### Area B: features outside Settings

| ID | Area | Sev | Title | Root cause (file:line) | Failing test | DD |
|---|---|---|---|---|---|---|
| B-001 | Unicode width | LOW | ZWJ emoji and VS16 take one cell per emoji, not one cluster (D24) | `inkterm-term/src/handler.rs:251` zero-width storage; no grapheme clustering in the core | proto-B `bug_b_001_emoji_zwj_sequence_is_one_two_cell_cluster` | Y |
| B-002 | Window title | MED | Title falls back to constant "Inkterm", not `<process> - <cwd basename>` | `win/panes.rs:243` `refresh_title` (`unwrap_or(DEFAULT_TITLE)`, `win/mod.rs:63`); `win/tabbar.rs:25` ignores cwd | unit-B `bug_b_002_window_title_falls_back_to_process_and_cwd` | Y |
| B-003 | Config diagnostics | LOW | A config file with errors writes nothing to the log | `config_bridge.rs:470-473` logs `notes()` only; banner at `:535`, `:362`; reload `:570` | e2e-B `bug_b_003_config_errors_are_written_to_the_log` | N |
| B-004 | Logging / SEC-10 | LOW | Existing log dir and rotated log keep wide modes | `inkterm-app/src/logging.rs:74` `open_log`: mode applies only to created dir; `rename` before `set_permissions` | e2e-B `bug_b_004_existing_log_dir_and_rotated_file_are_made_private` | N |
| B-005 | CLI / start-up | HIGH | Documented max font size and grid abort the app (surface larger than the GPU limit) | `win/mod.rs:494-569` and `win/frame.rs:720` `surface.configure` with no clamp to `max_texture_dimension_2d`; `inkterm-render/src/gpu.rs:140` default limits (8192) | e2e-B `bug_b_005_documented_maximum_font_size_and_grid_start_without_aborting` | Y |
| B-006 | Protocols | MED | OSC 11 / 12 do not answer `colors.background` / `colors.cursor` (dup of A-009) | `win/mod.rs:900` `sync_palette`; `ColorPolicy` (`convert.rs:15-26`, `config_bridge.rs:300-304`) carries no background / cursor | e2e-B `bug_b_006_osc_11_and_12_answer_the_configured_background_and_cursor` | Y |
| B-007 | PTY / SEC-11 | MED | Child shell inherits the GPU stack's descriptors (fds 6-9, Metal caches) | `inkterm-term/src/terminal.rs:83` `tty::new` (and `sys.rs:155`) spawn without closing fds above 2 | e2e-B `bug_b_007_child_inherits_no_descriptor_beyond_stdio` | N |
| B-008 | Tabs | MED | Tab rename (double-click) has no UI | `layout/window.rs:189` `Window::rename`, `layout/tab.rs:246` have no non-test caller; `win/input.rs:909` has no double-click arm | unit-B `bug_b_008_a_tab_can_be_renamed_from_the_ui` | Y |
| B-009 | Tabs | LOW | A tab cannot be dragged out to a new / another window | `layout/window.rs:358` `move_tab`, `:384` `move_tab_to_new_window` never called; drag only reorders (`win/input.rs:804-809`) | unit-B `bug_b_009_a_tab_can_be_moved_to_another_window_from_the_ui` | N |
| B-010 | Keybindings | LOW | `shift+<letter>` is accepted as a chord | `inkterm-config/src/keys.rs:179` modifier check counts Shift | unit-B `bug_b_010_shift_plus_a_letter_is_not_a_valid_chord` | Y |
| B-011 | Splits | LOW | Equalise Panes while zoomed changes the hidden layout and leaves zoom on | `layout/tab.rs:453` `Tab::equalise` does not touch `zoomed` | unit-B `bug_b_011_equalise_while_zoomed_has_a_visible_effect` | Y |
| B-012 | Bell | MED | Visual bell is not implemented (dup of A-008) | `win/mod.rs:873` `Win::bell` has no visual branch; `Options` (`cli.rs:215,217`) has no `bell_visual` | unit-B `bug_b_012_a_bell_can_flash_the_sheet` | N (A-008 says Y, see section 4) |
| B-013 | Scrolling | MED | Overlay scrollbar of SPEC 3.9 is not drawn | `inkterm-render/src/mark.rs:218` `scrollbar_track` called only from a test | unit-B `bug_b_013_the_overlay_scrollbar_is_drawn` | N |
| B-014 | Bell | LOW | No Dock badge on BEL while the app is inactive | `win/mod.rs:881-884` `Win::bell`: `request_user_attention` only; no `NSDockTile` | unit-B `bug_b_014_bell_while_inactive_sets_a_dock_badge` | Y |
| B-015 | Drag and drop | LOW | Dropped text is not pasted (only files) | `app.rs:1467-1470` handles `DroppedFile` only; no string `NSDraggingDestination` | unit-B `bug_b_015_dropped_text_is_pasted_with_the_paste_protection` | N |
| B-016 | CLI | LOW | `--cols` / `--rows` clamp silently, unlike other numeric flags | `cli.rs:786-787` `.clamp(2, 1000)` / `.clamp(1, 500)` | e2e-B `bug_b_016_cols_and_rows_out_of_range_are_rejected_like_the_other_numeric_flags` | Y |
| B-017 | CLI | LOW | Missing `--font-file` is a late, unnamed error (exit 1); non-font file accepted | `cli.rs:774` accepts any path; read at `win/mod.rs:476-479` after the window exists | e2e-B `bug_b_017_missing_font_file_is_a_usage_error` | N |
| B-018 | CLI | LOW | `--working-directory` with a missing dir is only a log warning | `instance.rs:158-165` `resolve_cwd` logs and falls back | e2e-B `bug_b_018_missing_working_directory_is_reported_to_the_user` | Y |
| B-019 | CLI | LOW | `--lamp-set` clamps values the dedicated flags reject | `cli.rs:571-583` -> `LampParams::set` (`inkterm-render/src/model/look.rs:413`) clamps | e2e-B `bug_b_019_lamp_set_rejects_what_the_dedicated_flags_reject` | Y |
| B-020 | Test infrastructure | MED | Isolated e2e runs and ci stages start the owner's login shell with the real home | `inkterm-term/src/sys.rs:155-196` `command` / `account()`; `login(1)` resets HOME; `scripts/ci/run.sh:execute` leak check lists only `TMPDIR` | none (product-correct; evidence is a screenshot) | Y |
| B-021 | Paste / SEC-3 | MED | Paste confirmation sheet shows only the first 24 lines / 2000 chars | `macos.rs:84-110` `confirm_paste` (`MAX_LINES`, `MAX_CHARS`) | none (NSAlert, NOT AUTOMATABLE) | Y |
| B-022 | Paste | LOW | A paste over the 16 MiB queue is dropped with only a log line | `inkterm-term/src/pane.rs:103`, `terminal.rs:184`; `win/input.rs:252-254` no notice | none fails (limit pinned by passing `input_queue_refuses_a_write_beyond_16_mib_all_or_nothing`) | N |
| B-023 | Paste / FR-IN-4 | LOW | Bracketed paste keeps LF / CRLF; spec says CR | `paste.rs:80` `plan_with` converts only the unbracketed path | unit-B `bug_b_023_bracketed_paste_converts_line_endings_to_cr` | Y |
| B-024 | Docs | LOW | Stale or contradictory statements (PARITY, DEVIATIONS, SECURITY-AUDIT, cli.rs USAGE, SPEC 6, TESTING) (dup group with A-019) | `docs/PARITY.md` WIN-3/4, BEL-2, SCR-9; `docs/DEVIATIONS.md:58`; `docs/SECURITY-AUDIT.md:309`; `cli.rs:403,415,482`; `SPEC.md:2051`; `docs/TESTING.md:15-18` | none (B-026 pins one) | N |
| B-025 | CI | LOW | `test` stage cannot see the silent-skip lines (dup of A-016; verifier suggests MED) | `scripts/ci/run.sh:91-103`; `justfile:88-94` no `--nocapture` | none (commands in the B doc are the evidence) | Y |
| B-026 | CI docs | LOW | `docs/specs/ci.md` stage table has no row for `e2e-si` | `scripts/ci/run.sh` `FULL_STAGES` (24) vs table (23 rows) | e2e-B `bug_b_026_the_ci_spec_table_lists_every_full_stage` | N |
| B-027 | Build | LOW | Release build warns `segment_rect` is never used (dup of A-022) | `settings/widgets.rs:451`; `settings/mod.rs:19-20` gates the selftest | none (compiler output) | N |
| B-028 | CI / clippy | MED | `just clippy` fails at HEAD on its `e2e-hooks` line | `crates/inkterm-app/tests/shell_inject_e2e.rs:33`, `:138` `clippy::items_after_statements` (from `3396c85`) | the clippy command `cargo clippy -p inkterm-app --all-targets --features e2e-hooks --locked --offline -- -D warnings` | N |
| B-029 | Quick bar | LOW | Quick bar "sound" button toggles only the bell, not typing sounds | `win/quickbar.rs:105-112` flips `bell_audio`; `quick_state` (:62) | none (needs a click) | Y |

## 2. Counts by severity

| Scope | HIGH | MED | LOW | Total |
|---|---|---|---|---|
| A (23) | 1 (A-006) | 14 | 8 | 23 |
| B (29) | 1 (B-005) | 9 | 19 | 29 |
| **Combined, raw** | **2** | **23** | **27** | **52** |
| Duplicates removed (B-006 MED, B-012 MED, B-025 LOW, B-027 LOW, B-024 LOW merged into A-019) | 0 | -2 | -3 | -5 |
| **Combined, after dedup** | **2** | **21** | **24** | **47** |

MED lists. A: A-001, 002, 003, 004, 005, 007, 008, 009, 010, 011, 012, 013, 015, 016. B: B-002, 006, 007, 008, 012,
013, 020, 021, 028. After dedup the B MED items 006 and 012 are covered by A-009 and A-008.

The raw count is of finding IDs, not of keys or tests: for example A-004 is one finding for three keys, A-009 for
three keys. The A doc counts 16 keys with no consumer across A-001..A-010.

## 3. Duplicate groups (one fix item per group)

| Group | Members | Common root cause | Single fix item | Severity of the item |
|---|---|---|---|---|
| G1 | A-009 = B-006 | `colors.background`, `colors.cursor`, `colors.selection` have no consumer. Two facets: the drawn colours (A-009) and the OSC 10 / 11 / 12 answer palette (B-006) | One item: wire the three keys to the renderer (`set_cursor_colour`, `set_selection_colour`, sheet background) and to `inkterm_term::Palette` from one source, with the `paper.color` precedence and night-scheme rule decided first. Fixing both facets closes both tests (e2e-A `audit_a009_*`, e2e-B `bug_b_006_*`) | MED |
| G2 | A-008 = B-012 | `bell.visual` has no consumer; the visual bell is unimplemented | One item: implement the +25% / 120 ms pulse of SPEC 3.9 through the final brightness multiplier, off under reduced motion, honouring `bell.visual` and the 150 ms `BEEP_EVERY` limit. Closes bridge `audit_a008_bell_visual` and unit-B `bug_b_012_*` | MED |
| G3 | A-016 = B-025 | `test` / `test-unit` recipes run `cargo test` without `--nocapture`, so `eprintln!("skipped: ...")` lines never reach the ci log | One item: make skips visible to the driver (`--nocapture`, or tests that fail instead of skipping, or a channel the driver reads). About 40 skip sites are affected. Closes e2e-A `audit_a016_*` | MED (B doc says LOW; suggested MED for both) |
| G4 | A-022 = B-027 | `Segments::segment_rect` (`settings/widgets.rs:451`) is used only by the debug-only selftest, so release builds warn | One item: `#[cfg(debug_assertions)]` (or `cfg(test)`) on the method, or an allow with a reason | LOW |
| G5 | A-019 ~ B-024 | Documentation and comments not updated with the code (not the same file set, same class) | One documentation item: settings-window.md FR-SET-2, `win/config.rs:102`, `config_bridge.rs:581` (A-019) plus PARITY / DEVIATIONS / SECURITY-AUDIT / cli.rs USAGE / SPEC 6 / TESTING (B-024). Items tied to open bugs (A-001..A-010 "applied" claims, B-007 "covered+tested", B-002 WIN-3) must be re-checked after those bugs are fixed | LOW |
| G6 | A-023 = B doc section 4 candidate 2 (no B-ID) | `zsh -lic` is not injected (`sys.rs:103-108`): by design, undocumented | Counted once as A-023; resolved by the design decision (recognise combined flags or document the condition) | LOW |

Related, but not duplicates (distinct fixes, same neighbourhood): A-009 / A-004 / A-001 are separate wiring tasks of
the same class; A-006 / A-007 need term-API changes; B-005 and B-016 touch the same CLI clamps (decide the
clamp-versus-reject policy once, see section 4).

## 4. Findings that need an owner design decision

The flag in the summary table is Y for these IDs. Every one of them stops a fix at a question the spec does not
answer.

A doc (11): A-003, A-006, A-008, A-009, A-014, A-015, A-016, A-017, A-018, A-020, A-023.

B doc (16): B-001, B-002, B-005, B-006, B-008, B-010, B-011, B-014, B-016, B-018, B-019, B-020, B-021, B-023, B-025,
B-029.

After dedup, 25 distinct decisions (B-006 is covered by A-009; B-025 by A-016):

| ID | Decision needed (one line) |
|---|---|
| A-003 | `window.quick_bar`: start state of new windows only, or also toggle open windows (the state is per window). |
| A-006 | Where `detect_urls` lives in the term API (`LinkPolicy` has no such field); does a live reload re-target already shown links. |
| A-008 / B-012 | Visual bell: effect is specified in SPEC 3.9 (B-012 says no decision needed); open parts are the interplay with focus dim and the 150 ms rate limit. The two docs disagree, settle once. |
| A-009 / B-006 | Does `colors.background` win over `paper.color`; meaning under the night scheme (`paper.color` is ignored there, D302); should these keys exist at all in a paper-and-lamp renderer. |
| A-014 | Hint text "needs a restart" on the Font row, or implement a live family change. |
| A-015 | Recreate the hotkey panel on a profile change, or document the restart. |
| A-016 / B-025 | `--nocapture` for the stages (long output) versus tests that fail instead of skipping, or another channel. |
| A-017 | Dim the fan-only rows under the bottom model, or make them act there too. |
| A-018 | Dim lamp value rows in Daylight / plain / Night, or give them an effect. |
| A-020 | Dim or annotate the Theme row while `follow_system` is on; make dependent rows follow the effective theme. |
| A-023 | Recognise `-lic`-style combined flags, or document the condition in the hint. |
| B-001 | Keep D24 (cell per emoji, joined by the shaper) or implement cluster widths in the handler. |
| B-002 | Should the fallback title follow the foreground job and the OSC 7 / process cwd (the tab label caches the shell name once). |
| B-005 | Clamp the window, clamp font / grid at validation time, or fail with exit 2 and a message. |
| B-008 | Editing UI for tab rename (inline field versus alert). |
| B-010 | Reject shift-only (and option-only) chords, or warn. |
| B-011 | Equalise while zoomed: end zoom, or leave and document. |
| B-014 | Dock badge: when is it cleared. |
| B-016 | `--cols` / `--rows`: clamp with a warning, or reject like other numeric flags. |
| B-018 | `--working-directory` missing dir: message and continue, or exit 2. |
| B-019 | `--lamp-set`: flags reject while the config file clamps with a warning; align or keep. |
| B-020 | Test-only switch for the shell (like the `INKTERM_SI_E2E` hooks) or `-e` in every hook scenario. |
| B-021 | Paste sheet: scrollable full text, or a warning that part is hidden. |
| B-023 | Change the FR-IN-4 text (likely, xterm and Alacritty send bracketed text unchanged) or the code. |
| B-029 | Quick bar "sound": bell, typing sounds, or both. |

Policy decisions worth taking together: B-005 / B-016 / B-019 (clamp versus reject for CLI numbers), and A-009 /
B-006 (what the `[colors]` keys mean in this renderer).

## 5. Requirements without a matrix row, and what is not automatable

### 5.1 FR-* requirements with no row in the B coverage matrix

From B doc, section 1 part 10 ("Coverage gaps found by the verification"). Not checked by the audit or its
verification unless stated.

| Requirement | Missing coverage |
|---|---|
| FR-PTY-3 | Resize reports (SIGWINCH on every resize); only the spawn size is checked. |
| FR-PTY-4 | Child exit: `on_exit = close / hold / auto`, `--hold` / `--close`, the `[process exited with status N]` text and the closing key. Automatable with a hidden run, e.g. `-e /bin/sh -c 'exit 3' --hold`. |
| FR-PTY-6 | New tab / split starts in the cwd of the focused pane (OSC 7, `proc_pidinfo` fallback). Automatable with a hidden hook (`Step::NewTab`) and `-e`. |
| FR-VT-3 | Scrollback default 10 000 lines, limits, clear (wheel and `scroll.*` keys are A-005). |
| FR-VT-7 | Kitty keyboard protocol (flags, push / pop, report events). |
| FR-IN-1, FR-IN-2 | Key encoding of ordinary keys and `option_as_meta` (only chord routing is covered). |
| FR-IN-5 | Mouse reporting versus Shift forcing local selection; scroll wheel; alt-screen arrow keys (A-005). |
| FR-CFG-4 | Font zoom Cmd+= / Cmd+- / Cmd+0 per window, not persisted (chords covered, effect not). |
| FR-SH-2 | Jump to previous / next prompt, select last command output, copy last output, left-padding prompt bars (only the notification policy is covered). |
| FR-SH-3 | OSC 1337 CurrentDir (only OSC 7 is checked). |
| FR-MENU-3/4/5, FR-CFG-7 | Context menu items, Export Text, Print, open-folder: model parts (`export.rs` 11 tests, `apple_events.rs`) not listed as rows. |

`docs/specs/sidebar.md` and `lottie.md` are spec-only annexes with no code; they are correctly absent from the matrix.

### 5.2 Not automatable items

Full tables with reasons and nearest lower-level coverage: A doc section 3, B doc section 3 (the B doc's
verification adds feasible in-process ways for several rows, listed there).

| Source | Items |
|---|---|
| A doc s.3 | Real window pixels (focus ring, switch / segment drawing, swatch outline pixels); window frame restore (`setFrameAutosaveName`); real mouse / keyboard in the Settings window (slider drag, Tab order, key recorder); the global hotkey, its panel and `hide_on_blur` (and A-015); mouse wheel (A-005); cursor and selection colour on screen (A-009), cursor skin look; system appearance (`follow_system`, A-020), Increase Contrast, Reduce Motion notes; audible output (`sound.*`, bell); real GPU colour accuracy; strike animation (A-010). |
| B doc s.3 | Keyboard and mouse input into a live window (shortcuts, tab / divider drags, mouse selection, Option+click carry, context menu, wheel, link hover, file / text drop); NSAlert sheets (paste, close / quit, OSC 52 read, IPC command); AppKit menu clicks and check marks; hotkey window (`e2e-hotkey`, needs `CI_VISIBLE=1`); system notification and permission prompt; audio output; real clipboard (Cmd+C, copy-on-select, OSC 52, Cmd+V); second-launch hand-off (FR-CFG-6); live session write / restore; Finder services, Dock reopen / Apple Events, fullscreen / Spaces, IME, Print / Export panels, Secure Keyboard Entry; banner text of a config error; pixel appearance (strike, tab-bar legibility, scrollbar, visual bell, lamp look); GPU / frame timing in a visible window; pane-limit notice text and the drop confirmation. |
| A-015, B-021, B-022, B-029 | Findings with no failing test for these reasons: event loop / panel needed (A-015), modal NSAlert (B-021), needs a window (B-022), needs a click (B-029). |

The B doc verification marks several of these rows as only "NA" because of a missing seam, not because it is
impossible (an in-process hook like `win/lamp_e2e.rs` `Step::NewTab`, a private `NSPasteboard`, hidden `--shot-after`
screenshots for banner and scrollbar / bell regions). They are candidates for the fix spec's test work.

## 6. How to run the audit tests

All commands assume `cd ~/Documents/inkterm`. Run them isolated from the live app: `env -i` with a fresh temp HOME,
XDG_CONFIG_HOME, XDG_STATE_HOME, XDG_CACHE_HOME and TMPDIR; the hidden binary (`--bench-hidden --exit-after`);
never the live `/Applications/Inkterm.app`, `~/.config/inkterm` or `$TMPDIR/inkterm-501`, and never kill by name.
The e2e helpers (`Dirs`) do this setup themselves; the commands below only need the environment of the cargo run.
Add `--locked --offline` (as written).

### 6.1 Area A

| What | Command | Today |
|---|---|---|
| Write chain of every row, error paths (config crate) | `cargo test --locked --offline -p inkterm-config --test audit_settings_rows` | 12 pass, 4 ignored (bugs) |
| Consumer chain: every key reaches `Options` (bridge) | `cargo test --locked --offline -p inkterm-app --bin inkterm audit_a` | 3 pass, 16 ignored (bugs) |
| Real binary, hidden: live reload, renders, selftest, ci plumbing | `cargo test --locked --offline -p inkterm-app --test audit_e2e_settings -- --ignored --test-threads=1` | `audit_a_*` pass except the window check (A-011); `audit_a0NN_*` fail (bugs) |
| One bug, e.g. A-001 | `cargo test --locked --offline -p inkterm-app --test audit_e2e_settings -- --ignored audit_a001` | fails |
| All ignored bridge bug tests | `cargo test --locked --offline -p inkterm-app --bin inkterm audit_a -- --ignored` | 16 fail |
| All ignored config-crate bug tests | `cargo test --locked --offline -p inkterm-config --test audit_settings_rows -- --ignored` | 4 fail |
| Existing Settings window e2e (A-011) | `cargo test --locked --offline -p inkterm-app --test settings_e2e -- --ignored --test-threads=1` | `set_offscreen_window_writes_file` fails in debug (exit 101); the test does not exist in `--release` |

### 6.2 Area B

| What | Command | Today |
|---|---|---|
| Core protocols | `cargo test --locked --offline -p inkterm-term --test audit_b_protocols` | 33 pass, 1 ignored (bug_b_001) |
| Bin-crate unit tests | `cargo test --locked --offline -p inkterm-app --bin inkterm audit_b_tests` | 18 pass, 10 ignored bug tests |
| CLI tests plus hidden-binary tests | `cargo test --locked --offline -p inkterm-app --test audit_e2e_features` | 6 pass (CLI), 23 ignored |
| Hidden-binary tests that pass | `cargo test --locked --offline -p inkterm-app --test audit_e2e_features -- --ignored --skip bug_ --test-threads=1` | 13 pass |
| All B bug tests (e2e) | `cargo test --locked --offline -p inkterm-app --test audit_e2e_features -- --ignored bug_b_ --test-threads=1` | 10 fail as designed (B-003, 004, 005, 006, 007, 016, 017, 018, 019, 026) |
| One bug test | `cargo test --locked --offline -p inkterm-app --test audit_e2e_features -- --ignored bug_b_005` | fails |
| One unit bug test | `cargo test --locked --offline -p inkterm-app --bin inkterm audit_b_tests::bug_b_008 -- --ignored` | fails |
| One core bug test | `cargo test --locked --offline -p inkterm-term --test audit_b_protocols -- --ignored bug_b_001` | fails |
| B-028 | `cargo clippy -p inkterm-app --all-targets --features e2e-hooks --locked --offline -- -D warnings` | fails (2 errors in `tests/shell_inject_e2e.rs:33,138`) |
| B-025 / A-016 evidence | `ZDOTDIR=/tmp cargo test --locked --offline -p inkterm-app --bin inkterm shell_inject_pty 2>&1 \| grep -c skipped` (0 today; 1 with `-- --nocapture`) | shows the hidden skip |
| B-005 by hand | `env -i HOME=$T/h XDG_CONFIG_HOME=$T/c XDG_STATE_HOME=$T/s XDG_CACHE_HOME=$T/k TMPDIR=$T/t PATH=/usr/bin:/bin target/debug/inkterm --bench-hidden --exit-after 2000 --font-size 96 -e /bin/sh -c true` (with `T=$(mktemp -d /tmp/ik.XXXXXX)` and the five subfolders created) | rc=134 |

### 6.3 The `e2e-audit` recipe (passing audit tests, both areas)

```
just e2e-audit
# = cargo test --release --locked --offline --features e2e-hooks -p inkterm-app \
#     --test audit_e2e_settings --test audit_e2e_features -- --ignored --test-threads=1 --skip bug_ --skip audit_a0
```

`--skip bug_` leaves out area B's bug tests; `--skip audit_a0` leaves out area A's `audit_a0NN_...` bug tests. The
recipe is also a `full` ci stage (`e2e-audit` in `scripts/ci/run.sh` `FULL_STAGES`, timeout 900, GUI-needing; row 18
of `docs/specs/ci.md`). Observed under `env -i`: exit 0, `audit_e2e_features` 13 passed, `audit_e2e_settings` 6 passed.
A-011 keeps the window-level check of the settings file red in a debug run; the recipe runs `--release`, where
the window opens.

### 6.4 Baseline gates (observed green at HEAD, apart from the findings above)

- `just ci fast`: fmt-check, clippy-fast, `test-unit` 746 passed, 29 ignored: PASS.
- `just ci-meta`: ok.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `just esc` (T-ESC): 567 tests, 267 pass, 257 known-fail, 43 not run: ok.
- Red: `cargo clippy ... --features e2e-hooks` (B-028) and `just e2e-settings` in debug (A-011).
