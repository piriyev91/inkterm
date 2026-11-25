# Functional audit 2026-11: fix status

Branch `m10-night-theme`, base `300847d`, uncommitted WP-1..7 changes. Gate run on 2026-11-24 (final gate of
`2026-11-fix-spec.md` section 4). All 47 deduplicated findings of `2026-11-functional-audit.md`.

Status words: **fixed**; **rewritten-by-decision** (the code or spec was kept and the bug test rewritten, per a D-FIX
decision); **deferred** (a documented DEVIATIONS row, the test is `#[ignore]` as `deferred_*`); **not automatable**
(fixed, but only the nearest covering test is listed). Duplicates folded in: B-006 -> A-009, B-012 -> A-008,
B-025 -> A-016, B-027 -> A-022, B-024 -> A-019.

Test locations: `unit-B` = `crates/inkterm-app/src/audit_b_tests.rs`; `e2e-B` = `crates/inkterm-app/tests/audit_e2e_features.rs`;
`e2e-A` = `crates/inkterm-app/tests/audit_e2e_settings.rs`; `cfg-A` = `crates/inkterm-config/tests/audit_settings_rows.rs`;
`proto-B` = `crates/inkterm-term/tests/audit_b_protocols.rs`; `bridge` = `crates/inkterm-app/src/config_bridge/audit_a_tests.rs`.

| ID | Status | Covering test (or nearest) |
|---|---|---|
| A-001 | fixed | e2e-A `audit_a001_window_padding_changes_the_render`; bridge `audit_a_every_consumed_key_reaches_the_options` |
| A-002 | fixed | e2e-A `audit_a002_tab_bar_always_shows_the_bar` |
| A-003 | fixed | e2e-A `audit_a003_quick_bar_true_shows_the_bar` |
| A-004 | fixed (ligatures: asserts the value reaches `set_ligatures`, no pixel diff: bundled font has no ligatures) | e2e-A `audit_a004_line_height_changes_the_render`, `audit_a004_letter_spacing_changes_the_render`, `audit_a004_ligatures_reach_the_text_system` |
| A-005 | fixed | bridge `audit_a_every_consumed_key_reaches_the_options` (nearest) |
| A-006 | fixed | bridge `audit_a_every_consumed_key_reaches_the_options`; term `m3_protocols::detect_urls_false_finds_no_plain_url_but_keeps_osc8` |
| A-007 | fixed | bridge `audit_a_every_consumed_key_reaches_the_options` (nearest) |
| A-008 (+B-012) | fixed | unit-B `bug_b_012_a_bell_can_flash_the_sheet` |
| A-009 (+B-006) | fixed (OSC 11 answers the UNLIT sheet colour, amendment A-009/B-006) | e2e-A `audit_a009_colors_background_changes_the_render`; e2e-B `audit_b_006_osc_11_and_12_answer_the_configured_background_and_cursor` |
| A-010 | fixed | bridge `audit_a_every_consumed_key_reaches_the_options` (nearest) |
| A-011 | fixed | e2e-A `audit_a011_settings_window_opens_in_a_debug_build`; `just e2e-settings` (PASS in ci) |
| A-012 | fixed | cfg-A `audit_a012_slider_ranges_are_reachable_values_of_the_schema`; e2e-A `audit_a012_a_range_minimum_reloads_without_a_warning` |
| A-013 | fixed | e2e-A `audit_a013_colour_well_accessibility_label_follows_the_scheme`, `..._help_follows_the_scheme` |
| A-014 | fixed (hint "Applies to new windows", D-FIX-05) | e2e-A `audit_a014_font_family_row_says_it_needs_a_restart` |
| A-015 | fixed; not automatable (needs the event loop; hint "Look applies now") | nearest: `config_bridge` unit tests of the profile options; selftest `settings/selftest/audit.rs` |
| A-016 (+B-025) | fixed (`--nocapture` in `test` / `test-unit`) | e2e-A `audit_a016_test_recipes_print_the_skip_lines`; `just ci` stage `test` |
| A-017 | fixed | cfg-A `audit_a017_fan_only_lamp_rows_dim_in_the_bottom_model` |
| A-018 | fixed; rewritten-by-decision for the Brightness / Ambient assertions only (amendment A-018) | cfg-A `audit_a018_lamp_value_rows_dim_when_the_render_ignores_them`, `night_scheme_dims_the_glow_rows` |
| A-019 (+B-024) | fixed (docs); not automatable | nearest: e2e-B `bug_b_026_the_ci_spec_table_lists_every_full_stage` |
| A-020 | fixed | cfg-A `audit_a020_theme_row_is_dimmed_or_noted_while_follow_system_is_on` |
| A-021 | fixed (lint hygiene); not automatable | `just clippy` (clean) |
| A-022 (+B-027) | fixed; not automatable (compiler output) | `cargo build --release` (0 warnings) |
| A-023 | rewritten-by-decision (kept by design, D-FIX-11; hint reworded) | `inkterm-term` `sys::tests::zsh_injection_only_for_interactive_or_login_zsh` |
| B-001 | rewritten-by-decision (D24 kept, D-FIX-12) | proto-B `d24_zwj_sequence_keeps_one_cell_per_emoji` |
| B-002 | fixed | unit-B `bug_b_002_window_title_falls_back_to_process_and_cwd`; `win/tabbar.rs` `label_tests` |
| B-003 | fixed | e2e-B `audit_b_003_config_errors_are_written_to_the_log` |
| B-004 | fixed | e2e-B `audit_b_004_existing_log_dir_and_rotated_file_are_made_private` |
| B-005 | fixed | e2e-B `audit_b_005_documented_maximum_font_size_and_grid_start_without_aborting` |
| B-007 | fixed | e2e-B `audit_b_007_child_inherits_no_descriptor_beyond_stdio` |
| B-008 | fixed; the NSTextField editor is not automatable headless (verified in the test .app per the spec) | unit-B `bug_b_008_a_tab_can_be_renamed_from_the_ui`, `tab_rename_value_trims_and_empty_restores_the_automatic_title`, `tab_double_click_needs_the_same_tab_within_500_ms` |
| B-009 | fixed: drop onto another window, tear-off into a new window, the only tab of a window (tombstone pane; D-FIX-DEFER-B009) | unit-B `bug_b_009_a_tab_can_be_moved_to_another_window_from_the_ui` (grep guard), `bug_b_009_drop_targets_use_logical_points_skip_occluded_and_prefer_the_key_window`, `tab_dropped_outside_its_window_goes_to_the_window_under_the_point_or_a_new_one`, `the_tombstone_has_no_child_process_or_pty`; model tests in `layout/space.rs` (`a_moved_tab_keeps_its_status_and_joins_the_active_space`, `a_refused_move_leaves_both_windows_unchanged`, `a_window_opened_by_a_tab_move_holds_that_tab_and_its_statuses`, `the_only_tab_leaves_its_window_empty`, `restoring_a_taken_tab_keeps_the_order_and_the_shown_tab`) |
| B-010 | fixed | unit-B `bug_b_010_shift_plus_a_letter_is_not_a_valid_chord`; `responder.rs` shift-only / option-only routing test |
| B-011 | fixed | unit-B `bug_b_011_equalise_while_zoomed_has_a_visible_effect` |
| B-013 | fixed | unit-B `bug_b_013_the_overlay_scrollbar_is_drawn` |
| B-014 | fixed | unit-B `bug_b_014_bell_while_inactive_sets_a_dock_badge`; `win/mod.rs` `bell_badge_counts_while_inactive_and_clears_on_activate` |
| B-015 | deferred (D-FIX-DEFER-B015, winit NSView drag destination; dropped files still paste) | unit-B `deferred_b_015_...` (ignored) |
| B-016 | fixed | e2e-B `bug_b_016_cols_and_rows_out_of_range_are_rejected_like_the_other_numeric_flags` |
| B-017 | fixed | e2e-B `bug_b_017_missing_font_file_is_a_usage_error` |
| B-018 | fixed (home fallback + 4 s notice, amendment B-018) | e2e-B `bug_b_018_missing_working_directory_is_reported_to_the_user` |
| B-019 | fixed | e2e-B `bug_b_019_lamp_set_rejects_what_the_dedicated_flags_reject` |
| B-020 | fixed | e2e-B `working_directory_flag_sets_the_child_cwd_and_a_missing_one_falls_back_to_home`; `tests/hook_guard.rs::default_build_has_no_test_shell_hook`; ci `leak_check` |
| B-021 | fixed; not automatable (NSAlert) | nearest: `macos.rs` `paste_summary_uses_the_singular_for_one`; `paste.rs` plan tests. See review defect R-1: the sheet crashes today |
| B-022 | fixed | `paste.rs` `oversized_paste_yields_a_notice` |
| B-023 | rewritten-by-decision (spec changed, D-FIX-24) | unit-B `bracketed_paste_keeps_line_endings` |
| B-026 | fixed | e2e-B `bug_b_026_the_ci_spec_table_lists_every_full_stage` |
| B-028 | fixed | `just clippy` (clean, incl. the `e2e-hooks` line) |
| B-029 | fixed | `sound.rs` `sound_button_mutes_typing_and_bell` |

Counts (47 rows): fixed 41 (A-015, A-019, A-021, A-022, B-008 UI and B-021 are fixed but only nearest-covered, not
automatable), rewritten-by-decision 4 (A-018 in part, A-023, B-001, B-023), deferred 1 (B-015).

Caveat: B-021 is listed fixed, but the review found that the new paste sheet sends an unrecognised selector
(`setAllowsNonContiguousLayout:` on `NSTextView`) and will abort when it opens; see the gate report.
