# Functional audit A: Settings (2026-11)

Branch `m10-night-theme`, HEAD `300847d`. Findings only; no production code was changed (see "Changes made").
Everything was run in isolation: `env_clear()` / `env -i` with a fresh `mktemp -d` HOME, XDG_CONFIG_HOME,
XDG_STATE_HOME, XDG_CACHE_HOME and TMPDIR under `/tmp`, the binary hidden (`--bench-hidden --exit-after`), an
explicit `--config`. Recorded isolation facts: an automation run (`-e`, `--bench-hidden`) creates no IPC socket and
no lock (the run's TMPDIR was empty after every run; the e2e helper `Dirs::assert_no_socket` asserts it), the log
goes to `$HOME/Library/Logs/Inkterm/inkterm.log` of the temp HOME, no global hotkey is registered (D133). The live
app, `/Applications/Inkterm.app`, `~/.config/inkterm`, `~/Library/*/Inkterm`, the defaults domain and
`$TMPDIR/inkterm-501` were never touched; no process was killed by name. One extra copy of the repo (with the A-011
line neutralised) was built in the session scratchpad with its own target dir to observe the rest of the window code.
[verified 2026-11-24: independent review of this document: all 23 findings, the coverage matrix (105 keys: every key of the `field!` registry is present, the 9 file-only keys are listed separately) and the candidate verdicts were re-checked against the code and the failing tests re-run (config crate 12 pass / 4 ignored-fail, bridge 3 pass / 16 ignored-fail, audit e2e 6 pass / 14 fail, all for the stated reasons). Corrections are marked inline; the main ones are A-011 (release verdict now MEASURED: release is safe), A-012 (a 7th key, `effects.restitution`, and a false statement about upper bounds) and a set of wrong file:line cells.]

## 0. How to run the audit tests

| What | Command | Today |
|---|---|---|
| Write chain of every row, error paths (config crate) | `cargo test --locked --offline -p inkterm-config --test audit_settings_rows` | 12 pass, 4 ignored (bugs) |
| Consumer chain: every key reaches `Options` (bridge) | `cargo test --locked --offline -p inkterm-app --bin inkterm audit_a` | 3 pass, 16 ignored (bugs) |
| Real binary, hidden: live reload, renders, selftest, ci plumbing | `cargo test --locked --offline -p inkterm-app --test audit_e2e_settings -- --ignored --test-threads=1` (or `just e2e-audit`, now present in the justfile, which runs both audit e2e files) | `audit_a_*` pass except the window check (A-011); `audit_a0NN_*` fail (bugs) |
| One bug, e.g. A-001 | `cargo test --locked --offline -p inkterm-app --test audit_e2e_settings -- --ignored audit_a001` | FAILS |
| Ignored bridge bug tests | `cargo test --locked --offline -p inkterm-app --bin inkterm audit_a -- --ignored` | 16 FAIL |
| Ignored config-crate bug tests | `cargo test --locked --offline -p inkterm-config --test audit_settings_rows -- --ignored` | 4 FAIL |

`just ci fast` stays green (observed: fmt-check PASS, clippy-fast PASS, test-unit PASS 746 passed, `just ci-meta` ok).
The new files are rustfmt (edition 2024) and clippy `-D warnings` clean; the only clippy errors left in the tree are in
area B's files (`audit_b_tests.rs:208`, `audit_e2e_features.rs:642`) and in `tests/shell_inject_e2e.rs:33,138` with
`--features e2e-hooks` (not touched by this audit).

Test name legend in the matrix: S1 = `audit_a_every_row_writes_reloads_and_defaults` (write, reload, same value,
comments kept, Default removes only that key, 105 keys: 104 keyed rows plus `paper.night_color`), S2 =
`audit_a_typed_numbers_are_clamped_to_the_schema_range_for_every_number_row`, C1 =
`audit_a_every_consumed_key_reaches_the_options`, E1 = `audit_a_every_visible_key_changes_the_render`.
Matrix column "Control" lists only what the table gives (kind, Default button, dimming switch); the control-level
behaviour (initial value for set / unset, Default button state, dimming, labels) of the real AppKit window is
covered by the existing `--settings-selftest` (31 checks, all PASS once A-011 is neutralised, observed in the scratch
copy) [verified 2026-11-24: the binary prints 35 PASS lines in this tree (`EXPECTED` in settings_e2e.rs names 31; the extra 4 are `write_reports_the_key_for_runtime_overrides`, `enabled_row_is_opaque`, `play_sample_wrote_nothing`, `section_steps_clamp`); a release binary with the debug gates lifted passes all 35, see A-011] and by `--audit-settings-selftest` (this audit, 14 checks, see section 3).

## 1. Coverage matrix

106 rows are present in this build (`rows::ROWS`, `Row::present`): 104 keyed rows plus the two buttons ("Try it",
"Open config file"); the colour row has the alternative key `paper.night_color`; 9 keys are file only
(`colors.palette`, `effects.*` physics) and listed after the table.

| # | Section | Row (label) | Key | Control / Default / dim-by | Write (S1/S2) | Consumer (file:line) | Effect observed | Live-apply verdict | Test | Result |
|---|---|---|---|---|---|---|---|---|---|---|
| 1 | General | Tab bar | `window.tab_bar` | segmented(3) | S1 PASS | none (win/mod.rs:619 hard-codes TabBarMode::Auto) | render: no change with "always" | n/a | `audit_a002_*` (ignored) | BUG A-002 |
| 2 | General | New tab opens in | `window.new_tab_cwd` | segmented(2) | S1 PASS | config_bridge.rs:222 -> win/panes.rs:200 | unit (Options); read at new-tab time | live (opts_layout) | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 3 | General | Restore windows on launch | `window.restore` | toggle | S1 PASS | config_bridge.rs:221 -> app.rs:1566 session_enabled, app.rs:528 saver.set_enabled | unit (Options) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 4 | General | Quick bar | `window.quick_bar` | toggle | S1 PASS | none (win/mod.rs:713 Overlays::default(), only Cmd+Shift+B toggles) | render: no change | n/a | `audit_a003_*` (ignored) | BUG A-003 |
| 5 | General | Copy on select | `selection.copy_on_select` | toggle | S1 PASS | config_bridge.rs:312 -> win/input.rs:651, win/config.rs:138 [verified 2026-11-24: was :139, which is `bell_audio`] | unit (Options) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 6 | General | Columns of a new window | `window.columns` | number | S1 PASS/S2 PASS | config_bridge.rs:209 -> win/mod.rs:495 (window creation) | render: window size DIFF | new windows only (label says "new window") | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 7 | General | Rows of a new window | `window.rows` | number | S1 PASS/S2 PASS | config_bridge.rs:212 -> win/mod.rs:495 | render: window size DIFF | new windows only (label says "new window") | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 8 | General | Confirm closing running programs | `general.confirm_close_running` | toggle | S1 PASS | config_bridge.rs:220 -> win/panes.rs:370,378; app.rs:298,565 | unit (Options) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 9 | General | When the shell exits | `general.on_exit` | segmented(3) | S1 PASS | config_bridge.rs:215 -> app.rs:1304 -> win/events.rs:80 | unit (Options) | live (App.opts refreshed, app.rs:482) | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 10 | General | Default profile | `general.default_profile` | popup | S1 PASS | inkterm-config/src/profile.rs:88 resolve(None); config_bridge.rs:504 options_for (resolve call :513) [verified 2026-11-24: crate path added; was :509] | unit: hotkey_section/profile tests | live for windows without an explicit profile | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 11 | General | Wheel lines per step | `scroll.multiplier` | slider 1..100 | S1 PASS/S2 PASS | none (win/input.rs:706 hard-codes y*3.0, :721/:727/:742 take(lines,1.0|3.0)) | n/a | n/a | `audit_a005_*` (ignored) | BUG A-005 |
| 12 | General | Arrow keys for the wheel in full-screen apps | `scroll.alt_screen_arrows` | toggle | S1 PASS | none (win/input.rs:714-718 passes literal true to wheel_action) | n/a | n/a | `audit_a005_*` (ignored) | BUG A-005 |
| 13 | Appearance | Theme | `appearance.theme` | segmented(2) | S1 PASS | config_bridge.rs:234 -> win/config.rs:272-285 | render DIFF | live (ignored while follow_system, see A-020) | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 14 | Appearance | Scheme | `appearance.scheme` | segmented(2) ; dim:LampTheme | S1 PASS | config_bridge.rs:tuning() :136 -> Tuning::apply_look :56 -> look.rs:985 (night), :1021-1029 (gates) [verified 2026-11-24: tuning was :135; look.rs:1059 is the `strike` line, not the scheme] | render DIFF | live (render == startup) | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 15 | Appearance | Follow system appearance | `appearance.follow_system` | toggle | S1 PASS | config_bridge.rs:238-242 -> win/config.rs:272-280 | unit (Options); render: theme row inert (A-020) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 16 | Appearance | Plain mode | `appearance.plain` | toggle | S1 PASS | config_bridge.rs:243 -> win/config.rs:290 | render DIFF | live (render == startup) | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 17 | Appearance | Paper texture | `paper.texture` | slider 0..2 | S1 PASS/S2 PASS | config_bridge.rs:tuning() :134 -> apply_look :54 [verified 2026-11-24: was :133 / :52] | render DIFF | live (render == startup) | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 18 | Appearance | Ink | `ink.style` | segmented(4) | S1 PASS | config_bridge.rs:248 -> win/config.rs:294 | render DIFF | live | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 19 | Appearance | Ink darkness | `ink.darkness` | slider 0.6..1.2 | S1 PASS/S2 PASS/A-012 | config_bridge.rs:tuning() :129 -> apply_look :51 -> look.rs:1043 [verified 2026-11-24: apply_look was :49] | render DIFF | live (== startup; startup shows A-012 banner at 0.6) | E1, `audit_a012_*` (ignored) | PASS |
| 20 | Appearance | Paper colour | `paper.color` | colour well +Default | S1 PASS | config_bridge.rs:tuning() :135 -> apply_look :55 -> look.rs:986 [verified 2026-11-24: was :136 / :988] | render DIFF | live (render == startup) | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 20 | Appearance | Paper colour | `paper.night_color` | colour well (alt key, row shows "Night paper" under the night scheme) +Default | S1 PASS | config_bridge.rs:tuning() :137 -> apply_look :57 -> look.rs:989 [verified 2026-11-24: tuning was :138] | render DIFF (night) | live | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 21 | Appearance | Vignette | `appearance.vignette` | slider 0..1 +Default | S1 PASS/S2 PASS | config_bridge.rs:244 -> win/config.rs:298 -> look.rs:1004-1011 | render DIFF | live | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 22 | Appearance | Strike animation | `ink.strike_animation` | toggle | S1 PASS | none (look.rs:1059 strike = !plain && !reduce_motion) | n/a (cannot be seen in a still) | n/a | `audit_a010_*` (ignored) | BUG A-010 |
| 23 | Appearance | Colour mode | `colors.mode` | segmented(2) | S1 PASS | config_bridge.rs:253 -> win/config.rs:142 self.mode | render DIFF | live | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 24 | Appearance | Foreground | `colors.foreground` | colour well +Default | S1 PASS | config_bridge.rs:300 color_policy -> convert.rs:43; win/config.rs:121 | render DIFF | live (render == startup) | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 25 | Appearance | Background | `colors.background` | colour well +Default | S1 PASS | none (Look.paper_colour comes from paper.color only; renderer has the API, app never calls it) | render: no change | n/a | `audit_a009_*` (ignored) | BUG A-009 |
| 26 | Appearance | Cursor | `colors.cursor` | colour well +Default | S1 PASS | none (Renderer::set_cursor_colour gpu.rs:1450 has no caller [verified 2026-11-24: was :1449 (the doc comment)] in the app) | cursor not drawn in a hidden render; code trace only | n/a | `audit_a009_*` (ignored) | BUG A-009 |
| 27 | Appearance | Selection | `colors.selection` | colour well +Default | S1 PASS | none (Renderer::set_selection_colour gpu.rs:1442 has no caller in the app) | code trace only | n/a | `audit_a009_*` (ignored) | BUG A-009 |
| 28 | Appearance | Sheet padding | `window.padding` | slider 0..100 | S1 PASS/S2 PASS | none (geometry.rs:42 PADDING_PT const, used layout/model.rs:153) | render: no change | n/a | `audit_a001_*` (ignored) | BUG A-001 |
| 29 | Appearance | Desk margin | `window.desk_margin` | slider 0..40 | S1 PASS/S2 PASS | config_bridge.rs:218 -> win/panes.rs:298, win/config.rs:140 | render DIFF | live (fixed window; startup grows the window) | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 30 | Appearance | Letters fall when the screen clears | `effects.enabled` | toggle | S1 PASS | config_bridge.rs:329 effects_of -> win/config.rs:134-135 fall_config_changed | unit (Options) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 31 | Appearance | A visitor in the dark corner | `effects.wanderer` | toggle | S1 PASS | config_bridge.rs:effects_of -> win/wanderer.rs:68,171 | unit (Options) | live (win/config.rs:136 wan_sync) | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 32 | Lamp | Lamp | `lamp.enabled` | toggle +Default | S1 PASS | config_bridge.rs:259 -> win/config.rs:286 | render DIFF | live | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 33 | Lamp | Cone width | `lamp.bottom.half_angle` | slider 20..90 ; dim:Lamp | S1 PASS/S2 PASS | config_bridge.rs:lamp_overrides :88-118 -> o.lamp_set -> win/mod.rs:593 lamp_params; unfocused_dim win/frame.rs:444 | render DIFF (flicker: not visible in a still) | live (render == startup for tilt, brightness) | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 34 | Lamp | Tilt | `lamp.bottom.tilt` | slider -30..30 ; dim:Lamp | S1 PASS/S2 PASS | config_bridge.rs:lamp_overrides :88-118 -> o.lamp_set -> win/mod.rs:593 lamp_params; unfocused_dim win/frame.rs:444 | render DIFF (flicker: not visible in a still) | live (render == startup for tilt, brightness) | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 35 | Lamp | Brightness | `lamp.brightness` | slider 0.3..1.6 ; dim:Lamp | S1 PASS/S2 PASS/A-012 | config_bridge.rs:lamp_overrides :88-118 -> o.lamp_set -> win/mod.rs:593 lamp_params; unfocused_dim win/frame.rs:444 | render DIFF (flicker: not visible in a still) | live (render == startup for tilt, brightness) | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 36 | Lamp | Light colour | `lamp.bottom.colour` | swatches ; dim:Lamp | S1 PASS | tuning() :127 -> apply_lamp :43 | render DIFF | live | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 37 | Lamp | Light on unfocused panes | `lamp.unfocused_dim` | slider 0.5..1 ; dim:Lamp | S1 PASS/S2 PASS | config_bridge.rs:lamp_overrides :88-118 -> o.lamp_set -> win/mod.rs:593 lamp_params; unfocused_dim win/frame.rs:444 | render DIFF (flicker: not visible in a still) | live (render == startup for tilt, brightness) | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 38 | Lamp | Carry the lamp with Option+click | `lamp.carry` | toggle ; dim:Lamp | S1 PASS | config_bridge.rs:262 -> win/input.rs:142 | unit (Options) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 39 | Lamp | Lamp model | `lamp.model` | segmented(2) ; dim:Lamp | S1 PASS | config_bridge.rs:265 -> base_lamp :71 | render DIFF | live | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 40 | Lamp | Carry modifier | `lamp.carry_modifier` | segmented(2) ; dim:Lamp | S1 PASS | config_bridge.rs:262 -> win/input.rs:142 | unit (Options) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 41 | Lamp | Reading light when scrolled back | `lamp.reading_mode` | toggle ; dim:Lamp | S1 PASS | tuning() :126 -> apply_lamp :40 -> win/frame.rs:331 | unit (Options) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 42 | Lamp | Corner legibility | `lamp.bottom.gates` | segmented(3) ; dim:Lamp | S1 PASS | config_bridge.rs:270 -> base_lamp :74 | render DIFF | live | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 43 | Lamp | Light floor | `lamp.bottom.floor` | slider 0..1 +Default ; dim:Lamp | S1 PASS/S2 PASS | config_bridge.rs:275 -> base_lamp :77 | render DIFF | live | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 44 | Lamp | Cone edge softness | `lamp.bottom.edge` | slider 2..30 ; dim:Lamp | S1 PASS/S2 PASS | config_bridge.rs:lamp_overrides :88-118 -> o.lamp_set -> win/mod.rs:593 lamp_params; unfocused_dim win/frame.rs:444 | render DIFF (flicker: not visible in a still) | live (render == startup for tilt, brightness) | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 45 | Lamp | Coverage | `lamp.coverage` | slider 0..1 ; dim:Lamp | S1 PASS/S2 PASS | config_bridge.rs:lamp_overrides :88-118 -> o.lamp_set -> win/mod.rs:593 lamp_params; unfocused_dim win/frame.rs:444 | render DIFF (flicker: not visible in a still) | live (render == startup for tilt, brightness) | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 46 | Lamp | Ambient | `lamp.ambient` | slider 0.05..0.6 ; dim:Lamp | S1 PASS/S2 PASS/A-012 | config_bridge.rs:lamp_overrides :88-118 -> o.lamp_set -> win/mod.rs:593 lamp_params; unfocused_dim win/frame.rs:444 | render DIFF (flicker: not visible in a still) | live (render == startup for tilt, brightness) | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 47 | Lamp | Core radius | `lamp.core_radius` | slider 0..8 ; dim:Lamp | S1 PASS/S2 PASS | config_bridge.rs:lamp_overrides | render DIFF under the fan model only (A-017: row enabled under bottom) | live | E1 `audit_a_every_visible_key_changes_the_render` | PASS (+A-017) |
| 48 | Lamp | Spill | `lamp.spill` | slider 0..0.3 ; dim:Lamp | S1 PASS/S2 PASS | config_bridge.rs:lamp_overrides :88-118 -> o.lamp_set -> win/mod.rs:593 lamp_params; unfocused_dim win/frame.rs:444 | render DIFF (flicker: not visible in a still) | live (render == startup for tilt, brightness) | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 49 | Lamp | Below ratio | `lamp.below_ratio` | slider 0.05..0.15 ; dim:Lamp | S1 PASS/S2 PASS/A-012 | config_bridge.rs:lamp_overrides | render DIFF under the fan model only (A-017: row enabled under bottom) | live | E1 `audit_a_every_visible_key_changes_the_render` | PASS (+A-017) |
| 50 | Lamp | Tail | `lamp.tail` | slider 0..1 ; dim:Lamp | S1 PASS/S2 PASS | config_bridge.rs:lamp_overrides | render DIFF under the fan model only (A-017: row enabled under bottom) | live | E1 `audit_a_every_visible_key_changes_the_render` | PASS (+A-017) |
| 51 | Lamp | Flicker | `lamp.flicker` | slider 0..0.05 ; dim:Lamp | S1 PASS/S2 PASS | config_bridge.rs:lamp_overrides :88-118 -> o.lamp_set -> win/mod.rs:593 lamp_params; unfocused_dim win/frame.rs:444 | render DIFF (flicker: not visible in a still) | live (render == startup for tilt, brightness) | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 52 | Lamp | Follow time | `lamp.follow_ms` | slider 0..400 ; dim:Lamp | S1 PASS/S2 PASS | config_bridge.rs:278 -> base_lamp :65 | unit (Options) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 53 | Lamp | Warmth | `lamp.warmth` | slider 0..1 ; dim:Lamp+Fan | S1 PASS/S2 PASS | config_bridge.rs:lamp_overrides | render DIFF under the fan model only | live | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 54 | Lamp | Drop | `lamp.drop` | slider 0..6 ; dim:Lamp+Fan | S1 PASS/S2 PASS | config_bridge.rs:lamp_overrides | render DIFF under the fan model only | live | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 55 | Lamp | Fan half angle | `lamp.half_angle` | slider 40..90 ; dim:Lamp+Fan | S1 PASS/S2 PASS | config_bridge.rs:lamp_overrides | render DIFF under the fan model only | live | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 56 | Lamp | Fan edge | `lamp.edge` | slider 2..30 ; dim:Lamp+Fan | S1 PASS/S2 PASS | config_bridge.rs:lamp_overrides | render DIFF under the fan model only | live | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 57 | Lamp | Band height | `lamp.band_height` | slider 0..3 ; dim:Lamp+Fan | S1 PASS/S2 PASS | config_bridge.rs:lamp_overrides | render DIFF under the fan model only | live | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 58 | Lamp | Glowing ink in shadow | `ink.glow_in_shadow` | toggle ; dim:Lamp+Fan | S1 PASS | tuning() :130-133 -> apply_look :52-53 -> look.rs:1047 [verified 2026-11-24: was :130-131 / :50-51] | render DIFF (fan, lamp scheme); none under night (D307) or bottom | live | E1 `audit_a_every_visible_key_changes_the_render` | PASS (+A-018) |
| 59 | Lamp | Glow hysteresis | `ink.glow_hysteresis` | slider 1..1.25 ; dim:Lamp+Fan | S1 PASS/S2 PASS | tuning() :130-133 -> apply_look :52-53 -> look.rs:1047 [verified 2026-11-24: was :130-131 / :50-51] | render DIFF (fan, lamp scheme); none under night (D307) or bottom | live | E1 `audit_a_every_visible_key_changes_the_render` | PASS (+A-018) |
| 60 | Text | Font | `font.family` | popup | S1 PASS | config_bridge.rs:192-194 -> win/mod.rs:481 (startup only) [verified 2026-11-24: was :190]; win/config.rs:194 note | n/a | RESTART only; row does not say so (A-014) | `audit_a014_font_family_row_says_it_needs_a_restart` (ignored); C1 PASS | BUG A-014 |
| 61 | Text | Size | `font.size` | slider 8..32 | S1 PASS/S2 PASS | config_bridge.rs:196 -> win/config.rs:203 | render DIFF | live (window keeps its size, grid reflows) | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 62 | Text | Line height | `font.line_height` | slider 0.8..2 | S1 PASS/S2 PASS/A-012 | none (Renderer::set_cell_spacing gpu.rs:1192 / set_ligatures :1210 have no caller in the app) | render: no change | n/a | `audit_a004_*` (ignored) | BUG A-004 |
| 63 | Text | Weight | `font.weight` | segmented(4) | S1 PASS | config_bridge.rs:201-204 -> win/config.rs:197 | render DIFF | live (render == startup for weight) | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 64 | Text | Blinking cursor | `cursor.blink` | toggle | S1 PASS | config_bridge.rs:335-341 -> win/config.rs:149-165, win/panes.rs:170 | unit (Options) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 65 | Text | Option key as Meta | `input.option_as_meta` | segmented(4) | S1 PASS | config_bridge.rs:294 -> win/input.rs:398, win/config.rs:115 [verified 2026-11-24: was :121, which is `color_policy`] | unit (Options) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 66 | Text | Letter spacing | `font.letter_spacing` | slider -2..10 | S1 PASS/S2 PASS | none (Renderer::set_cell_spacing gpu.rs:1192 / set_ligatures :1210 have no caller in the app) | render: no change | n/a | `audit_a004_*` (ignored) | BUG A-004 |
| 67 | Text | Ligatures | `font.ligatures` | toggle | S1 PASS | none (Renderer::set_cell_spacing gpu.rs:1192 / set_ligatures :1210 have no caller in the app) | render: no change | n/a | `audit_a004_*` (ignored) | BUG A-004 |
| 68 | Text | Embolden | `font.embolden` | slider 0..1 | S1 PASS/S2 PASS | config_bridge.rs:201-204 -> win/config.rs:197 | render DIFF | live (render == startup for weight) | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 69 | Text | Bold text in bright colours | `font.bold_is_bright` | toggle | S1 PASS | config_bridge.rs:300 color_policy -> convert.rs | render DIFF | live | E1 `audit_a_every_visible_key_changes_the_render` | PASS |
| 70 | Text | Cursor style | `cursor.skin` | segmented(2) | S1 PASS | config_bridge.rs:256 -> win/frame.rs:239, win/config.rs:146 | unit (Options); not visible in a hidden render (no key focus) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 71 | Text | Blink speed | `cursor.blink_interval_ms` | slider 100..5000 ; dim:Key(\"cursor.blink\") | S1 PASS/S2 PASS | config_bridge.rs:335-341 -> win/config.rs:149-165, win/panes.rs:170 | unit (Options) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 72 | Text | Stop blinking after | `cursor.blink_timeout_s` | number ; dim:Key(\"cursor.blink\") | S1 PASS/S2 PASS | config_bridge.rs:335-341 -> win/config.rs:149-165, win/panes.rs:170 | unit (Options) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 73 | Sound | Typing sounds | `sound.enabled` | toggle | S1 PASS | config_bridge.rs:315-328 -> sound.rs:125-131 SoundConfig::of -> Sounds::configure (app.rs:487) | unit (Options + sound.rs tests) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 74 | Sound | Sound pack | `sound.pack` | popup ; dim:Key(\"sound.enabled\") | S1 PASS | config_bridge.rs:315-328 -> sound.rs:125-131 SoundConfig::of -> Sounds::configure (app.rs:487) | unit (Options + sound.rs tests) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 75 | Sound | Volume | `sound.volume` | slider 0..1 ; dim:Key(\"sound.enabled\") | S1 PASS/S2 PASS | config_bridge.rs:315-328 -> sound.rs:125-131 SoundConfig::of -> Sounds::configure (app.rs:487) | unit (Options + sound.rs tests) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 76 | Sound | Mute during Secure Keyboard Entry | `sound.mute_on_secure_input` | toggle ; dim:Key(\"sound.enabled\") | S1 PASS | config_bridge.rs:315-328 -> sound.rs:125-131 SoundConfig::of -> Sounds::configure (app.rs:487) | unit (Options + sound.rs tests) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 77 | Sound | Try it | (button, writes no key) | button | n/a | n/a (sound.rs play_sample) | selftest `play_sample_uses_the_shown_pack_and_volume` / `open_config_file_button` | n/a | existing `--settings-selftest` | PASS (existing; blocked in debug by A-011) |
| 78 | Sound | Landing ticks when letters fall | `effects.sound` | toggle ; dim:Key(\"sound.enabled\") | S1 PASS | config_bridge.rs:315-328 -> sound.rs:125-131 SoundConfig::of -> Sounds::configure (app.rs:487) | unit (Options + sound.rs tests) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 79 | Sound | Bell sound | `bell.audio` | toggle | S1 PASS | config_bridge.rs:315-328 -> sound.rs:125-131 SoundConfig::of -> Sounds::configure (app.rs:487) | unit (Options + sound.rs tests) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 80 | Sound | Flash the sheet | `bell.visual` | toggle | S1 PASS | none (win/events.rs:69-73 only calls Win::bell -> audio) | n/a | n/a | `audit_a008_*` (ignored) | BUG A-008 |
| 81 | Sound | Bell strength | `bell.strength` | segmented(3) | S1 PASS | config_bridge.rs:315-328 -> sound.rs:125-131 SoundConfig::of -> Sounds::configure (app.rs:487) | unit (Options + sound.rs tests) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 82 | Hotkey | Hotkey window | `hotkey_window.enabled` | toggle | S1 PASS | app.rs:880 hotkey_settings, app.rs:911 apply_hotkey [verified 2026-11-24: was :897, which is inside `register_hotkey`] | unit (hotkey_section test); real hotkey NOT AUTOMATABLE | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 83 | Hotkey | Shortcut | `hotkey_window.key` | recorder ; dim:Key(\"hotkey_window.enabled\") | S1 PASS | app.rs:880 hotkey_settings, app.rs:911 apply_hotkey [verified 2026-11-24: was :897, which is inside `register_hotkey`] | unit (hotkey_section test); real hotkey NOT AUTOMATABLE | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 84 | Hotkey | Height | `hotkey_window.height` | slider 0.1..1 ; dim:Key(\"hotkey_window.enabled\") | S1 PASS/S2 PASS/A-012 | app.rs:880 hotkey_settings, app.rs:911 apply_hotkey [verified 2026-11-24: was :897, which is inside `register_hotkey`] | unit (hotkey_section test); real hotkey NOT AUTOMATABLE | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 85 | Hotkey | Hide when another app is active | `hotkey_window.hide_on_blur` | toggle ; dim:Key(\"hotkey_window.enabled\") | S1 PASS | app.rs:880 hotkey_settings, app.rs:911 apply_hotkey [verified 2026-11-24: was :897, which is inside `register_hotkey`] | unit (hotkey_section test); real hotkey NOT AUTOMATABLE | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 86 | Hotkey | Profile | `hotkey_window.profile` | popup ; dim:Key(\"hotkey_window.enabled\") | S1 PASS | app.rs:960 create_hotkey_win [verified 2026-11-24: was :966] (creation only; apply_hotkey app.rs:944-947 updates height/hide_on_blur only) | NOT AUTOMATABLE (needs the event loop) | creation only (A-015) | none (NOT AUTOMATABLE) | BUG A-015 |
| 87 | Advanced | Confirm multi-line paste | `paste.confirm_multiline` | toggle | S1 PASS | config_bridge.rs:305 -> act/edit.rs:175, win/config.rs:114 | unit (Options) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 88 | Advanced | Confirm paste with control characters | `paste.confirm_control_chars` | toggle | S1 PASS | config_bridge.rs:305 -> act/edit.rs:175, win/config.rs:114 | unit (Options) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 89 | Advanced | Let programs copy to the clipboard | `clipboard.osc52_write` | toggle | S1 PASS | config_bridge.rs:226-228 -> win/mod.rs:375-377 terminal_config -> win/config.rs:167 | unit (Options) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 90 | Advanced | Let programs read the clipboard | `clipboard.osc52_read` | toggle | S1 PASS | config_bridge.rs:226-228 -> win/mod.rs:375-377 terminal_config -> win/config.rs:167 | unit (Options) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 91 | Advanced | Inline images | `images.enabled` | toggle | S1 PASS | config_bridge.rs:image_config :346 -> win/mod.rs:380 | unit (images_section test) | live (terminal_config diff) | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 92 | Advanced | Scrollback | `scrollback.lines` | slider 1000..100000 | S1 PASS/S2 PASS | config_bridge.rs:223 -> win/mod.rs:374 -> win/config.rs:167 | unit (Options) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 93 | Advanced | Clipboard size limit | `clipboard.osc52_max_bytes` | number ; dim:Key(\"clipboard.osc52_write\") | S1 PASS/S2 PASS | config_bridge.rs:226-228 -> win/mod.rs:375-377 terminal_config -> win/config.rs:167 | unit (Options) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 94 | Advanced | Kitty file transfer | `images.kitty_file_transfer` | toggle ; dim:Key(\"images.enabled\") | S1 PASS | config_bridge.rs:image_config :346 -> win/mod.rs:380 | unit (images_section test) | live (terminal_config diff) | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 95 | Advanced | Image pixels | `images.max_pixels` | number ; dim:Key(\"images.enabled\") | S1 PASS/S2 PASS | config_bridge.rs:image_config :346 -> win/mod.rs:380 | unit (images_section test) | live (terminal_config diff) | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 96 | Advanced | Image dimension | `images.max_dimension` | number ; dim:Key(\"images.enabled\") | S1 PASS/S2 PASS | config_bridge.rs:image_config :346 -> win/mod.rs:380 | unit (images_section test) | live (terminal_config diff) | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 97 | Advanced | Image memory | `images.memory_limit_mb` | number ; dim:Key(\"images.enabled\") | S1 PASS/S2 PASS | config_bridge.rs:image_config :346 -> win/mod.rs:380 | unit (images_section test) | live (terminal_config diff) | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 98 | Advanced | Sixel colours | `images.sixel_color_registers` | number ; dim:Key(\"images.enabled\") | S1 PASS/S2 PASS | config_bridge.rs:image_config :346 -> win/mod.rs:380 | unit (images_section test) | live (terminal_config diff) | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 99 | Advanced | Clickable link schemes | `links.schemes` | text | S1 PASS | none (win/mod.rs:686 and win/panes.rs:177 build LinkPolicy with defaults) | n/a | n/a | `audit_a006_*` (ignored) | BUG A-006 |
| 100 | Advanced | Detect URLs in text | `links.detect_urls` | toggle | S1 PASS | none (win/mod.rs:686 and win/panes.rs:177 build LinkPolicy with defaults) | n/a | n/a | `audit_a006_*` (ignored) | BUG A-006 |
| 101 | Advanced | Word separators | `selection.word_separators` | text | S1 PASS | none (term engine.rs:188 uses the constant types.rs:782) | n/a | n/a | `audit_a007_*` (ignored) | BUG A-007 |
| 102 | Advanced | Inject shell integration | `shell_integration.inject` | toggle | S1 PASS | config_bridge.rs:332 -> win/mod.rs:339, win/panes.rs:162 | unit (Options); e2e-si covers the injection | new shells only (hint says so) | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 103 | Advanced | Prompt marks | `shell_integration.prompt_marks` | toggle | S1 PASS | config_bridge.rs:330 -> win/mod.rs:378 -> win/config.rs:167 | unit (Options) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 104 | Advanced | Notify when a command takes longer than | `shell_integration.notify_after_s` | number | S1 PASS/S2 PASS | config_bridge.rs:331 -> notify.rs:217 | unit (Options) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 105 | Advanced | Show a mark when a command finishes | `effects.result_mark` | toggle | S1 PASS | config_bridge.rs:effects_of -> win/mark.rs:174 | unit (Options) | live | C1 `audit_a_every_consumed_key_reaches_the_options` | PASS |
| 106 | Advanced | Keybindings, profiles, palette, clear-fall physics | (button, writes no key) | button | n/a | n/a (menu_glue::open_settings_file) | selftest `play_sample_uses_the_shown_pack_and_volume` / `open_config_file_button` | n/a | existing `--settings-selftest` | PASS (existing; blocked in debug by A-011) |

Rows that exist only in the model (not a Settings control): the `FILE_ONLY` entry shown as the "Keybindings,
profiles, palette, clear-fall physics" button row (row 106), `lamp.bottom.floor`'s theme default placeholder 0, the
`paper.night_color` alternative (no own row, edited by the colour row under the night scheme, D303).

### File-only keys (no row)

| Key | Consumer | Verdict |
|---|---|---|
| `colors.palette` | config_bridge.rs:301 `color_policy.palette` -> convert.rs; live (win/config.rs:121) | PASS (E1 render DIFF, `palette_reaches_the_color_policy`) |
| `effects.gravity restitution jitter friction stagger duration fade max_glyphs` | config_bridge.rs `effects_of` -> `Options.effects.params` -> win/fall.rs `fall_config_changed` (next clear) | PASS by unit (`effects_of`, in C1 via `effects.enabled` grouping; physics keys reach `Options.effects`, checked in C1) |
| `[keybindings]`, `[profiles.*]` | config_bridge.rs:`o.keybindings`, `Config::resolve` | existing tests in config_bridge.rs; not re-audited |

### Settings window level (not per row)

| Item | Verdict |
|---|---|
| Open / close, `perform_close`, one window per app | existing selftest `perform_close_closes_the_window` PASS (scratch copy) |
| Sections (7) and tabs: Sections radio group, Tab reaches the switch | existing selftest PASS (scratch copy) |
| Search field | does not exist (not in `docs/specs/settings-window.md`, no `NSSearchField` in `settings/`): the scope item is disproved |
| Profiles / overrides display | model: `audit_a_profile_override_makes_the_row_read_only_and_names_the_profile` PASS; UI: existing `profile_override_is_read_only` PASS (scratch copy) |
| Locked / diagnostics states | model: syntax error, refused (read-only 0444, unreadable 0000), wrong type (only bad key editable), out of range (clamped + warning), unknown keys kept, symlink kept, missing file created 0600: 7 `audit_a_*` tests PASS |
| Theme Daylight dimming of lamp rows, Scheme row | model `audit_a_dependent_rows_dim_with_their_switch` PASS; UI `--audit-settings-selftest` `daylight_dims_and_disables_the_scheme_row`, `daylight_without_lamp_dims_the_lamp_rows` PASS (scratch copy) |
| Scheme row + active-scheme colour row ("Paper colour" / "Night paper") | visible texts follow the scheme (PASS), writes go to `paper.night_color` (PASS), Default removes only that key (PASS); accessibility text does not follow it: A-013 |
| Swatch outline (`paint_colour_well`) | pure rule `swatch_needs_outline` unit-tested; the AppKit call panics in debug builds: A-011 |
| Reset (Default) buttons | S1 step 5 for every key with a Default button; UI `default_removes_the_key` PASS (scratch copy) |
| Window state restore (`setFrameAutosaveName`, mod.rs:221) | NOT AUTOMATABLE (needs a visible, ordered-front window and a second launch) |
| Increase Contrast / "Changed in this window" / "Overridden on the command line" notes | model `effective_value_notes` (existing) PASS; the app side that fills `Notes` is NOT AUTOMATABLE headless |

## 2. Findings

### A-001 `window.padding` has no consumer
- Severity: MED
- Area/rows/keys affected: Appearance > Window > "Sheet padding" (`window.padding`, slider 0..100 pt)
- Repro: `cd ~/Documents/inkterm && cargo test --locked --offline -p inkterm-app --test audit_e2e_settings -- --ignored audit_a001` (renders the hidden window with `[window] padding = 60` and without; compare the PNGs). Manual: `/tmp`-isolated run with `--shot-after` as in the e2e helper `render()`.
- Expected: the sheet padding follows the key (SPEC 3.2: "Sheet inner padding in points").
- Actual: the two PNGs are byte-identical (md5 `d226be63...` for default and for padding = 60). Options built from the file are equal with and without the key (`audit_a001_window_padding` in the bridge tests).
- Root cause: crates/inkterm-app/src/config_bridge.rs `effective_options` (lines 184-342) has no assignment for `c.window.padding`; `Options` (cli.rs) has no field for it; layout uses the constant `PADDING_PT = 14.0` (crates/inkterm-render/src/model/geometry.rs:42, used geometry.rs:130,176 and crates/inkterm-app/src/layout/model.rs:153 `f64::from(PADDING_PT)`). The key is parsed, clamped and shown, and nothing reads it.
- Failing test: `crates/inkterm-app/tests/audit_e2e_settings.rs::audit_a001_window_padding_changes_the_render` and `crates/inkterm-app/src/config_bridge/audit_a_tests.rs::audit_a001_window_padding`; commands: `cargo test --locked --offline -p inkterm-app --test audit_e2e_settings -- --ignored audit_a001` and `cargo test --locked --offline -p inkterm-app --bin inkterm audit_a001 -- --ignored`; both fail today.
- Design decision needed? no (the key is specified; padding is also part of `Geometry`, so the fix must keep the grid computation consistent).

### A-002 `window.tab_bar` has no consumer
- Severity: MED
- Area/rows/keys affected: General > "Tab bar" (`window.tab_bar`: auto / always / never)
- Repro: `cargo test --locked --offline -p inkterm-app --test audit_e2e_settings -- --ignored audit_a002`
- Expected: `always` shows the tab bar with one tab, `never` hides it with several.
- Actual: render with `tab_bar = "always"` equals the default render (md5 identical). Options equal.
- Root cause: crates/inkterm-app/src/win/mod.rs:619 passes the literal `TabBarMode::Auto` to the layout model (`Model::new(metrics, TabBarMode::Auto)`, layout/model.rs:117); no code maps `c.window.tab_bar` to `TabBarMode` (the enum exists, layout/window.rs:17-25) and `Options` has no field.
- Failing test: `audit_e2e_settings.rs::audit_a002_tab_bar_always_shows_the_bar`, `audit_a_tests.rs::audit_a002_window_tab_bar`; same commands pattern (`... -- --ignored audit_a002`); fail today.
- Design decision needed? no.

### A-003 `window.quick_bar` has no consumer
- Severity: MED
- Area/rows/keys affected: General > "Quick bar" (`window.quick_bar`, "Show the quick bar")
- Repro: `cargo test ... --test audit_e2e_settings -- --ignored audit_a003`
- Expected: `true` starts windows with the quick bar shown.
- Actual: no change (identical render); the quick bar appears only with Cmd+Shift+B (`toggle_quick_bar`, act/view.rs:98).
- Root cause: win/mod.rs:713 `overlays: quickbar::Overlays::default()` (quick = false); nothing reads `c.window.quick_bar`; `Options` has no field; the Settings row does not write the live state either.
- Failing test: `audit_e2e_settings.rs::audit_a003_quick_bar_true_shows_the_bar`, `audit_a_tests.rs::audit_a003_window_quick_bar`; fail today.
- Design decision needed? yes: should the key be the start state of every new window only, or should a change also toggle open windows (the Cmd+Shift+B state is per window)?

### A-004 `font.line_height`, `font.letter_spacing`, `font.ligatures` have no consumer
- Severity: MED
- Area/rows/keys affected: Text > "Line height", Type details > "Letter spacing", "Ligatures"
- Repro: `... -- --ignored audit_a004` (three tests)
- Expected: cell height, cell width and symbol-run shaping follow the keys (renderer API is documented: gpu.rs:1185-1210).
- Actual: renders with `line_height = 2.0`, `letter_spacing = 4.0`, `ligatures = true` are byte-identical to the default render; Options equal.
- Root cause: `Renderer::set_cell_spacing` (crates/inkterm-render/src/gpu.rs:1192) and `Renderer::set_ligatures` (gpu.rs:1210) exist and are tested in the render crate (`tests/t_render_config.rs`) but have no caller in crates/inkterm-app; `effective_options` copies only `font.size/weight/embolden/family` (config_bridge.rs:190-205).
- Failing test: `audit_e2e_settings.rs::audit_a004_{line_height,letter_spacing,ligatures}_*`, `audit_a_tests.rs::audit_a004_font_{line_height,letter_spacing,ligatures}`; fail today.
- Design decision needed? no.

### A-005 `scroll.multiplier` and `scroll.alt_screen_arrows` have no consumer
- Severity: MED
- Area/rows/keys affected: General > Scrolling > "Wheel lines per step", "Arrow keys for the wheel in full-screen apps"
- Repro: `cargo test --locked --offline -p inkterm-app --bin inkterm audit_a005 -- --ignored`
- Expected: a notch scrolls `scroll.multiplier` lines; in the alternate screen without mouse mode the wheel sends arrows only when `alt_screen_arrows` is on.
- Actual: both keys leave `Options` unchanged. The behaviour is fixed at 3 lines and arrows always.
- Root cause: crates/inkterm-app/src/win/input.rs:706 `LineDelta(_, y) => y * 3.0`; :714-718 `wheel_action(..., true)` (the `alt_screen_arrows` argument is the literal `true`, inkterm-input/src/mouse.rs:247-259) [verified 2026-11-24: was 247-256]; :721/:727/:742 `wheel.take(lines, 1.0|3.0)`; no `Options` field.
- Failing test: `audit_a_tests.rs::audit_a005_scroll_multiplier`, `::audit_a005_scroll_alt_screen_arrows`; fail today. Not covered by a render test (needs wheel input: NOT AUTOMATABLE headless; the nearest lower-level test is the bridge test above).
- Design decision needed? no.

### A-006 `links.schemes` and `links.detect_urls` have no consumer (security setting ignored)
- Severity: HIGH (SEC-4: a user who removes `file` or `mailto` from the allowed schemes still gets them)
- Area/rows/keys affected: Advanced > Links and selection > "Clickable link schemes", "Detect URLs in text"
- Repro: `cargo test --locked --offline -p inkterm-app --bin inkterm audit_a006 -- --ignored`
- Expected: the allowed scheme list of the file is the `LinkPolicy` of every pane; URL detection can be switched off.
- Actual: `[links] schemes = ["https"]` and `detect_urls = false` change nothing in `Options`; panes always use `LinkPolicy::default()` (http, https, mailto, file).
- Root cause: crates/inkterm-app/src/win/mod.rs:686-689 and win/panes.rs:177-180 build `inkterm_term::LinkPolicy { local_hosts, ..LinkPolicy::default() }` (schemes never set); `inkterm-term/src/types.rs:750` (`pub struct LinkPolicy`) has the `schemes` field [verified 2026-11-24: was :748, the doc comment; `LinkPolicy` has no `detect_urls` field: confirmed] and `links.rs:36` normalises it, so only the wiring from config is missing; `detect_urls` has no term-side switch at all in the app wiring.
- Failing test: `audit_a_tests.rs::audit_a006_links_schemes`, `::audit_a006_links_detect_urls`; fail today.
- Design decision needed? yes: `detect_urls` needs a place in the term API (`LinkPolicy` has no such field); and whether a live reload re-targets already shown links.

### A-007 `selection.word_separators` has no consumer
- Severity: MED
- Area/rows/keys affected: Advanced > Links and selection > "Word separators"
- Repro: `cargo test ... --bin inkterm audit_a007 -- --ignored`
- Expected: double-click selection ends at the configured characters (FR-SEL-1).
- Actual: no effect; the default constant is always used.
- Root cause: crates/inkterm-term/src/engine.rs:188 `semantic_escape_chars: crate::types::WORD_SEPARATORS.to_owned()` is set from the constant (types.rs:782); `TerminalConfig` (types.rs:604) has no separators field and the app never passes one.
- Failing test: `audit_a_tests.rs::audit_a007_selection_word_separators`; fails today.
- Design decision needed? no.

### A-008 `bell.visual` has no consumer
- Severity: MED
- Area/rows/keys affected: Sound > Bell > "Flash the sheet"
- Repro: `cargo test ... --bin inkterm audit_a008 -- --ignored`
- Expected: with the key on, a bell flashes the sheet (the look comments mention a "visual-bell pulse", look.rs:677; `reduce_motion` already switches it off).
- Actual: no effect; the key is `true` by default and nothing reads it.
- Root cause: crates/inkterm-app/src/win/events.rs:69-73 handles `TermEvent::Bell` by `Win::bell()` (win/mod.rs:874, audio only, gated by `bell_audio`); no visual pulse exists in the app or the renderer.
- Failing test: `audit_a_tests.rs::audit_a008_bell_visual`; fails today.
- Design decision needed? yes: the visual bell effect itself is unimplemented, so the fix needs a design (flash shape, duration, reduce-motion rule).

### A-009 `colors.background`, `colors.cursor`, `colors.selection` have no consumer
- Severity: MED
- Area/rows/keys affected: Appearance > Colours > "Background", "Cursor", "Selection" (each with a Default button)
- Repro: `... -- --ignored audit_a009` (bridge tests x3 and the render test for the background)
- Expected: the sheet / default cell background, the cursor and the selection highlighter use the colours (SPEC 7; renderer APIs exist and are tested).
- Actual: a render with `[colors] background = "#00FF00"` is identical to the default render; the three keys do not change `Options`. Cursor and selection are not visible in a hidden render (no key focus, no selection), so they are proven by the code trace and the Options test only.
- Root cause: `Renderer::set_selection_colour` (gpu.rs:1442) and `set_cursor_colour` (gpu.rs:1450 [verified 2026-11-24: was :1449]) have no callers in crates/inkterm-app; `Look.paper_colour` is set from `c.paper.color` only (config_bridge.rs:`tuning()` `paper_colour: c.paper.color`); `c.colors.background` is never read (the doc of `Look.paper_colour`, look.rs:663, says "`paper.color` / `colors.background`").
- Failing test: `audit_e2e_settings.rs::audit_a009_colors_background_changes_the_render`, `audit_a_tests.rs::audit_a009_colors_{background,cursor,selection}`; fail today.
- Design decision needed? yes: `colors.background` versus `paper.color` precedence when both are set, and its meaning under the night scheme (`paper.color` is deliberately ignored there, D302).

### A-010 `ink.strike_animation` has no consumer
- Severity: MED
- Area/rows/keys affected: Appearance > Paper and ink > "Strike animation"
- Repro: `cargo test ... --bin inkterm audit_a010 -- --ignored`
- Expected: `false` turns the strike animation off.
- Actual: no change in `Options`/`Look`; `EffectiveLook.strike` ignores the key.
- Root cause: crates/inkterm-render/src/model/look.rs:1059 `strike: !self.plain && !self.reduce_motion` has no input from the file; `Tuning` (cli.rs:65-86) has no field for it.
- Failing test: `audit_a_tests.rs::audit_a010_ink_strike_animation`; fails today. (The animation is not visible in a still, so no render test.)
- Design decision needed? no.

### A-011 Opening the Settings window panics in a debug build (CGColor message encoding)
- Severity: HIGH (crash of every debug run of the window and of the T-SET e2e `just e2e-settings`; release builds are not affected, inferred: objc2 verifies message encodings only under `debug_assertions`, objc2-0.6.5 `src/runtime/message_receiver.rs:294-345`, not run) [verified 2026-11-24: SEVERITY NOTE: the release inference is now MEASURED and holds (see the block at the end of this finding). The crash exists only in debug builds, so for the owner (release) the user impact is none; it stays a real defect because it breaks `just e2e-settings` / `just ci` and every debug run of the window. Reviewer would call it MED (HIGH for the dev/CI gate only); left as written for the coordinator to decide.]
- Area/rows/keys affected: the whole Settings window, in particular the colour rows (swatch outline, FR-SET-1, D304)
- Repro: `cd ~/Documents/inkterm && cargo test --locked --offline -p inkterm-app --test settings_e2e -- --ignored --test-threads=1` (existing test) or `cargo test --locked --offline -p inkterm-app --test audit_e2e_settings -- --ignored audit_a011`
- Expected: the offscreen window is built and all 31 self-test checks run.
- Actual: `thread 'main' panicked at crates/inkterm-app/src/settings/mod.rs:365:47: invalid message send to -[_NSTaggedPointerColor CGColor]: expected return to have type code '^{CGColor=}', but found '^v'`; exit status 101. With that one call neutralised (scratch copy only) the 31 existing checks all PASS and the 14 audit checks run.
- Root cause: crates/inkterm-app/src/settings/mod.rs:365 `paint_colour_well`: `let cg: *const std::ffi::c_void = msg_send![&*ink, CGColor];` declares the return type as `*const c_void` (encoding `^v`) while `-[NSColor CGColor]` returns `^{CGColor=}`; the same value is then passed to `setBorderColor:` (:366). It is reached for every colour row when the window is built (`update_row` -> `paint_colour_well`), introduced with commit 6493095 (pale-swatch outline), after which `just e2e-settings` was evidently not run. [verified 2026-11-24: `git log -S"CGColor" -- crates/inkterm-app/src/settings/mod.rs` lists exactly one commit, 6493095 (2026-11-24 10:57 +0400, "fix: apply the paper colour setting and outline pale swatches"), and the `msg_send![&*ink, CGColor]` line is in its diff; HEAD~ = 6493095^ has no CGColor in settings/mod.rs, so the earlier green `just ci` / `stage e2e-settings PASS` runs predate it. The run itself at HEAD~ was not repeated (no checkout allowed).]
  [verified 2026-11-24: RELEASE EXPERIMENT. Profile facts (Cargo.toml:92-102): `[profile.release] debug = "line-tables-only"` only; `[profile.dist]` inherits release with fat LTO, 1 codegen unit, `strip = "symbols"`, `panic = "unwind"`; neither sets `debug-assertions` or `overflow-checks`, so both are OFF (cargo default for release). objc2 0.6.5 (Cargo.lock) gates the encoding check with `#[cfg(debug_assertions)]` inside `MessageReceiver::send_message` (message_receiver.rs:422-428) and `send_super_message` (:464-470), calling `msg_send_check` (:294-309) which panics via `panic_verify` (:339-345); the `disable-encoding-assertions` feature is not involved. Because the cfg is evaluated when the objc2 crate itself is compiled, a release/dist build has no check in any dependency. The declared `*const c_void` and the real `^{CGColor=}` are both a plain pointer in x0, so the call is ABI-correct. No hook in the shipped binary opens the Settings window without a person: `--settings-selftest`, `--audit-settings-selftest`, `--render-settings` are `#[cfg(debug_assertions)]` (main.rs:97-98, settings/mod.rs:19) and the e2e-hooks feature has no Settings hook, so the only release path is Cmd+, / the menu. To measure it anyway, a COPY of the repo (scratchpad, not the repo) had only those three cfg gates lifted (main.rs:97, settings/mod.rs:19/267/273) plus an `eprintln!` probe after `setBorderColor:` that reads back `layer.borderWidth`/`borderColor`; `cargo build --release -p inkterm-app` then `env -i` + fresh HOME/XDG/TMPDIR, hidden, `--settings-selftest DIR`: exit 0, 35 PASS 0 FAIL, empty stderr apart from the probe, no panic, no abort, no ObjC exception, no stray files, TMPDIR empty (no socket). 75 `paint_colour_well` calls (every colour row, unset default and set colours, programmatic `setColor`, Default presses) all read back: rgb (234,219,208) and (232,180,90) requested width 1 -> `layer.borderWidth` 1; rgb (26,18,16) requested 0 -> 0; `borderColor` non-null every time. `--audit-settings-selftest` in the same release binary: 11 PASS and exactly the 3 known bug checks FAIL (A-013 x2, A-014); `--render-settings` wrote 34 PNGs, exit 0. VERDICT: release is SAFE (measured, not only inferred): no crash, the swatch outline IS applied. Residual uncertainty: the measured binary is a copy with debug-only hooks lifted, not the byte-identical dist binary, and a person-driven Cmd+, in a real window server session was not exercised; the code path (`update_row` -> `paint_colour_well`) is the same.]
- Failing test: existing `crates/inkterm-app/tests/settings_e2e.rs::set_offscreen_window_writes_file` (`cargo test --locked --offline -p inkterm-app --test settings_e2e -- --ignored --test-threads=1`) and new `audit_e2e_settings.rs::audit_a011_settings_window_opens_in_a_debug_build`; both fail today. [verified 2026-11-24: re-run: `set_offscreen_window_writes_file` FAILS in debug with exit 101 and the exact panic above; in `--release` the test does not exist (`#[cfg(debug_assertions)]` at settings_e2e.rs:74, `running 0 tests`), so `cargo test --release` passes vacuously.] Every window-level audit check (`audit_a_settings_window_checks_that_pass_today`, A-013, A-014 tests) is blocked behind it.
- Design decision needed? no.

### A-012 A float lower bound written or typed as its decimal text loads with a false "outside the range" warning
- Severity: MED (a warning banner appears on every window for 12 s whenever a slider reaches its minimum, and at start-up for a hand-written minimum; the warning text also shows under the row)
- Area/rows/keys affected: `ink.darkness` (0.6), `lamp.brightness` (0.3), `lamp.ambient` (0.05), `lamp.below_ratio` (0.05), `font.line_height` (0.8), `hotkey_window.height` (0.1): the slider minimum of Ink darkness, Brightness, Ambient, Below ratio, Line height, Hotkey Height [verified 2026-11-24: INCOMPLETE: a seventh key is affected at its UPPER bound, `effects.restitution` (file-only, max 0.95: f32 0.95 = 0.949999988 < 0.95). Reproduced in a release binary, live reload of `[effects] restitution = 0.95`: `warning: \`effects.restitution\` = 0.95 is outside 0..0.95; using 0.95`. Computed over every `num(min,max)` of schema.rs: exactly these 7 (6 lower, 1 upper). The test `audit_a012_slider_ranges_...` walks slider rows only, so it cannot see the file-only key; the fix test should walk every `Kind::Float` bound.]
- Repro: `cargo test --locked --offline -p inkterm-config --test audit_settings_rows -- --ignored audit_a012` (lists the six keys) or `cargo test --locked --offline -p inkterm-app --test audit_e2e_settings -- --ignored audit_a012`; manual: put `[ink]\ndarkness = 0.6` in an isolated config and look at the first row of a render (`/private/tmp/claude-501/-Users-piriyevazer-Documents-inkterm/77a605b5-a318-447a-8901-bbce2c355fda/scratchpad/shots/s_ink_darkness.png`, banner "`ink.darkness` = 0.6 is outside 0.6..1.2; using 0.6").
- Expected: a value equal to the documented minimum loads silently.
- Actual: `\`ink.darkness\` = 0.6 is outside 0.6..1.2; using 0.6` (and the analogous texts); the written file is correct and the value is applied; only the warning (and banner) is wrong. Upper bounds are not affected (their `f32` is above the decimal). [verified 2026-11-24: FALSE for `effects.restitution` (0.95): an `f32` bound that is just BELOW its decimal text trips the upper check the same way.]
- Root cause: crates/inkterm-config/src/parse.rs:395 [verified 2026-11-24: was :391] `if wide < f64::from(min) || wide > f64::from(max)` compares the file's `f64` (0.6) with the `f32` bound widened to `f64` (0.6000000238...), so any `f32` bound that is not exactly representable and sits just above its decimal text trips the check. The same test is used by the Settings window's slider extremes (`settings::stepped` writes `0.6`).
- Failing test: `crates/inkterm-config/tests/audit_settings_rows.rs::audit_a012_slider_ranges_are_reachable_values_of_the_schema` (`cargo test --locked --offline -p inkterm-config --test audit_settings_rows -- --ignored audit_a012`) and `audit_e2e_settings.rs::audit_a012_a_range_minimum_reloads_without_a_warning`; both fail today.
- Design decision needed? no.

### A-013 Accessibility label and help of the colour row do not follow the active scheme
- Severity: MED (VoiceOver announces "Paper colour" and the hint "Sheet colour of this theme.. paper.color" while the row shows "Night paper" and edits `paper.night_color`)
- Area/rows/keys affected: Appearance > "Paper colour" / "Night paper" (colour well and its Default button)
- Repro: `cargo test --locked --offline -p inkterm-app --test audit_e2e_settings -- --ignored audit_a013` (needs A-011 out of the way; reproduced in the scratch copy with `--audit-settings-selftest`: `FAIL bug_a013_colour_well_accessibility_label_follows_the_scheme: label "Paper colour"`, `FAIL ..._help_...: help "Sheet colour of this theme.. paper.color"`)
- Expected: after Scheme = Night the control's `accessibilityLabel` is "Night paper" and the help names `paper.night_color` and the night hint; the Default button's label is "Night paper: use the default".
- Actual: the labels and help set once at build time stay. The visible name, hint and key line do follow (`night_colour_row_visible_texts_follow_the_scheme` PASS).
- Root cause: crates/inkterm-app/src/settings/build.rs `build_row` (:570-668) computes `help` from the static `row.hint` + `row.key` and `build_control` calls `accessible(&w, row.label, help)` (:818) once; `Default` button label (:627-631) uses `row.label`; `mod.rs::update_row`/`set_row_texts` (:286-294) refresh only the text fields. The same function builds the help as `hint + ". " + key`, so a hint that already ends with a period gives ".." (the paper hint). There are no tooltips on any row control (observation: `setToolTip` is never called, all help is accessibility help).
- Failing test: `audit_e2e_settings.rs::audit_a013_colour_well_accessibility_label_follows_the_scheme` and `::audit_a013_colour_well_accessibility_help_follows_the_scheme` (backed by `settings/selftest/audit.rs`); fail today (for A-011 first; the scratch copy shows the real reason).
- Design decision needed? no.

### A-014 The Font row does not say that a family change needs a restart
- Severity: LOW
- Area/rows/keys affected: Text > "Font" (`font.family`)
- Repro: `... -- --ignored audit_a014` (needs A-011 fixed); manual: change the family while a terminal window is open; nothing changes.
- Expected: the Settings window says restart-only, as it does for "new shells only" (shell integration) and "of a new window" (columns, rows).
- Actual: row hint is empty; only a banner note "font family changes apply after a restart" appears in the terminal windows, not in the Settings window.
- Root cause: rows.rs `Row::new(TextSection, "", "Font", "font.family", Select(Options::Fonts))` has no `.hint`; win/config.rs:194-196 pushes the note; `TextSystem::with_chain` (win/mod.rs:481) runs at window creation only.
- Failing test: `audit_e2e_settings.rs::audit_a014_font_family_row_says_it_needs_a_restart` (check `bug_a014_font_family_row_says_it_needs_a_restart`); fails today (observed in the scratch copy: `hint ""`).
- Design decision needed? yes: hint text on the row versus implementing a live family change.

### A-015 `hotkey_window.profile` does not apply to an existing hotkey window
- Severity: MED
- Area/rows/keys affected: Hotkey window > "Profile" (`hotkey_window.profile`)
- Repro: code trace (NOT AUTOMATABLE: needs the event loop, the global hotkey and a panel). Start with the hotkey window enabled, change "Profile" in Settings; the pre-warmed hotkey window keeps its old profile until it is destroyed and re-created (close it, or toggle `enabled`).
- Expected: the doc of `ConfigState::hotkey_settings` ("Live reload replaces it with the file") and of `apply_hotkey` ("brings the registration and the hotkey window in line with `[hotkey_window]`").
- Actual: only `height` and `hide_on_blur` of the existing panel are updated.
- Root cause: crates/inkterm-app/src/app.rs:944-947 (`apply_hotkey` fn at :911, `Some(w)` branch) sets `p.height` and `p.hide_on_blur` [verified 2026-11-24: was :944-948]; the profile is read only in `create_hotkey_win` (app.rs:960-1000 [verified 2026-11-24: was :962; `options_for(Some(&settings.profile))` :968, `r.profile` :989], `options_for(Some(&settings.profile))`, `r.profile = Some(...)`).
- Failing test: none (the nearest lower-level coverage is `hotkey_section_reaches_the_hotkey_settings`, PASS); reason: `apply_hotkey` needs an `ActiveEventLoop`.
- Design decision needed? yes: recreate the panel on a profile change, or document the restart.

### A-016 The `test` and `test-unit` recipes hide the skip lines the ci driver looks for
- Severity: MED (a test that skips itself counts as PASS in the main gate)
- Area/rows/keys affected: ci (justfile `test`, `test-unit`; scripts/ci/run.sh `silent_skip_patterns`)
- Repro: `ZDOTDIR=/tmp cargo test --locked --offline -p inkterm-app --bin inkterm shell_inject_pty 2>&1 | grep -c skipped` prints 0 and the tests pass; with `-- --nocapture` the line `skipped: ZDOTDIR is set in the test environment (run with env -i)` appears. Test: `cargo test --locked --offline -p inkterm-app --test audit_e2e_settings -- --ignored audit_a016`
- Expected: the D254 patterns (`test | test-unit`: "skipped: ZDOTDIR is set...", "skipped: the login shell is X, not zsh") can match, so such a skip is FAIL `unexpected-skip`.
- Actual: libtest captures the `eprintln!` of passing tests; neither recipe uses `--nocapture`, so the pattern check for these two stages can never fire. Other early-return skips in the same two stages are invisible too (`crates/inkterm-term/tests/t_sh.rs:655,679,719` zsh/bash/fish not installed; `inkterm-app/src/lamp_pty.rs:144`, `mark_pty.rs:182-220`, `shell_inject_pty.rs:325,335`).
- Root cause: justfile lines 88-94 (`test`) and 101-102 (`test-unit`) [verified 2026-11-24: was 100-102; both lines are under edit by area B]: `cargo test ... --no-fail-fast` without `-- --nocapture`; scripts/ci/run.sh:91-108 (`silent_skip_patterns`, the `test | test-unit` arm at :102-105) relies on the lines being in the log [verified 2026-11-24: was 87-102; reproduced: `ZDOTDIR=/tmp cargo test ... shell_inject_pty | grep -c skipped` prints 0 with 10 tests passed, and 1 with `-- --nocapture`].
- Failing test: `audit_e2e_settings.rs::audit_a016_test_recipes_print_the_skip_lines`; fails today.
- Design decision needed? yes: `--nocapture` makes the whole suite's output long and interleaved with `--test-threads`; alternatively make the skipping tests fail or print through a channel the driver can see.

### A-017 Fan-only lamp rows are enabled under the bottom model
- Severity: LOW
- Area/rows/keys affected: Lamp > Fine tuning > "Core radius", "Below ratio", "Tail" (`lamp.core_radius`, `lamp.below_ratio`, `lamp.tail`)
- Repro: `cargo test --locked --offline -p inkterm-config --test audit_settings_rows -- --ignored audit_a017`; render proof: with the default (bottom) model, `core_radius = 8`, `below_ratio = 0.15`, `tail = 1.0` give byte-identical renders; with `model = "fan"` all three change the render (matrix2 run, scratchpad `/private/tmp/claude-501/-Users-piriyevazer-Documents-inkterm/77a605b5-a318-447a-8901-bbce2c355fda/scratchpad/shots/xfan_*.png`).
- Expected: rows that only shape the fan model are dimmed like the "Fan model" group (`Dep::Fan`).
- Actual: they carry `deps = [Lamp]` only, so a user drags them under the bottom model and sees nothing.
- Root cause: crates/inkterm-config/src/rows.rs rows "Core radius", "Below ratio", "Tail" `.dep(LAMP)` (should be the fan dependency per their effect; `lamp.spill`, `lamp.coverage`, `lamp.brightness`, `lamp.ambient` do act in both models).
- Failing test: `audit_settings_rows.rs::audit_a017_fan_only_lamp_rows_dim_in_the_bottom_model`; fails today.
- Design decision needed? yes: dim them, or make them act in the bottom model too.

### A-018 Rows stay enabled where the render ignores their key (Daylight, plain mode, Night)
- Severity: LOW
- Area/rows/keys affected: "Brightness" (`lamp.brightness`) and "Ambient" (`lamp.ambient`) in Daylight with the lamp on and in plain mode; "Glowing ink in shadow" / "Glow hysteresis" under the Night scheme
- Repro: `cargo test --locked --offline -p inkterm-config --test audit_settings_rows -- --ignored audit_a018`; render proof: Daylight + `lamp.enabled = true` with `brightness = 1.6` equals Daylight + lamp on without it; plain + `brightness = 1.6` equals plain; night + fan + `glow_in_shadow = false` equals night + fan (matrix runs, `/private/tmp/claude-501/-Users-piriyevazer-Documents-inkterm/77a605b5-a318-447a-8901-bbce2c355fda/scratchpad/shots`).
- Expected: dimmed rows, or an effect.
- Actual: enabled and inert. Daylight forces ambient 0.80 / brightness 0.25 (look.rs `effective`, SPEC 3.10); plain turns the lamp off; the night scheme draws no glow (look.rs:`glow` has `!night`, D307).
- Root cause: rows.rs `Dep::Lamp` (settings.rs `row_enabled`) looks at `lamp.enabled`/theme only, not at plain mode, Daylight's forced values or the scheme.
- Failing test: `audit_settings_rows.rs::audit_a018_lamp_value_rows_dim_when_the_render_ignores_them`; fails today (covers Daylight and plain; the night/glow case has no test).
- Design decision needed? yes.

### A-019 Stale docs and comments
- Severity: LOW
- Area/rows/keys affected: docs/specs/settings-window.md FR-SET-2; crates/inkterm-app/src/win/config.rs:102; crates/inkterm-app/src/config_bridge.rs:581 [verified 2026-11-24: was :582, the fn line; the sentence is on :581]
- Repro: read them.
- Expected: current.
- Actual: (1) FR-SET-2 does not list the rows "Scheme" (`appearance.scheme`), "Night paper" (`paper.night_color`) and "Inject shell integration" (`shell_integration.inject`); they are only in `docs/specs/night-scheme.md` / the row table. (2) win/config.rs:102-105: "The font family and the initial grid size need a restart (the returned note says so...)" but only the font family pushes a note (:194-196); a changed grid size produces none (the labels say "of a new window", so only the comment is stale). (3) config_bridge.rs:581-582 says "Live reload replaces it with the file" for `[hotkey_window]` (see A-015). (4) The docs call keys applied (SPEC 7 comments, `schema.rs` SECTIONS) that have no consumer (A-001..A-010).
- Root cause: documentation not updated with the code.
- Failing test: none (documentation).
- Design decision needed? no.

### A-020 The Theme row is silent while `appearance.follow_system` is on
- Severity: LOW
- Area/rows/keys affected: Appearance > "Theme" (`appearance.theme`), and the rows that depend on the file theme (Scheme row dimming, `Dep::LampTheme`, theme defaults shown for unset keys)
- Repro: `cargo test --locked --offline -p inkterm-config --test audit_settings_rows -- --ignored audit_a020`; render proof: `follow_system = true` with `theme = "daylight"` renders identically to `follow_system = true` with `theme = "lamp"` (the system appearance picks it) and differently from `daylight` alone.
- Expected: the row is dimmed or carries a note ("the system picks the theme"), and the dependent rows follow the effective theme.
- Actual: enabled, writes the key, nothing happens; Scheme row and lamp rows dim from the file's theme, not the system's.
- Root cause: win/config.rs:272-285 `apply_look_options` ignores `theme` while `new.follow_system`; the row table has no dependency on `appearance.follow_system` (rows.rs Theme row has no `.dep`), and `settings::row_enabled` (settings.rs) reads `config.appearance.theme`.
- Failing test: `audit_settings_rows.rs::audit_a020_theme_row_is_dimmed_or_noted_while_follow_system_is_on`; fails today. The effective-theme part is NOT AUTOMATABLE headless (needs the system appearance).
- Design decision needed? yes.

### A-021 `#[allow(clippy::too_many_lines)]` sits above `key_at`, not above the long function (known candidate: CONFIRMED)
- Severity: LOW
- Area/rows/keys affected: crates/inkterm-app/src/settings/mod.rs:504-513
- Repro: `sed -n 504,517p crates/inkterm-app/src/settings/mod.rs`
- Expected: the allow (reason "one arm per control type of FR-SET-2") on `update_row`.
- Actual: the attribute is stacked above the doc comment of `key_at` (a 7-line function, :510-516); `update_row` (:517-616, exactly 100 lines) has none.
- Root cause: the attribute was left behind when `key_at` was inserted above `update_row`.
- Failing test: none (lint hygiene; clippy passes today because `update_row` is at the limit).
- Design decision needed? no.

### A-022 `Segments::segment_rect` is dead code in release builds (known candidate: CONFIRMED)
- Severity: LOW
- Area/rows/keys affected: crates/inkterm-app/src/settings/widgets.rs:451
- Repro: `cargo check --release -p inkterm-app --locked --offline` prints `warning: method \`segment_rect\` is never used --> crates/inkterm-app/src/settings/widgets.rs:451:19`; debug builds and clippy do not warn.
- Expected: no warning in the release/dist build.
- Actual: the only caller is the debug-only selftest.
- Root cause: `segment_rect` is `pub(super)` and used only under `#[cfg(debug_assertions)] selftest`; it is not `#[cfg]`-gated itself.
- Failing test: none (compiler warning).
- Design decision needed? no.

### A-023 `zsh -lic ...` is not injected (known candidate: CONFIRMED, by design, undocumented)
- Severity: LOW
- Area/rows/keys affected: Advanced > Shell integration > "Inject shell integration" (hint "Zsh and bash; new shells only")
- Repro: `cargo test --locked --offline -p inkterm-term sys::tests::zsh_injection_only_for_interactive_or_login_zsh` (existing; asserts `["zsh","-il","-c","x"]` gets nothing)
- Expected: per the hint, zsh shells get the integration.
- Actual: `zsh_args_allow_injection` (crates/inkterm-term/src/sys.rs:103-108) accepts only the exact tokens `-i -l -il -li --login --interactive`; any other argument (`-c`, `-f`, a script, combined flags such as `-lic`, `-ilx`) gets no injection (deliberate: a command or `--no-rcs` zsh is a different program). A profile `command = ["zsh", "-lic", "exec zsh"]` therefore has no marks, no notifications and no result marks, and nothing tells the user.
- Root cause: sys.rs:103-108 and :114-124 `injection_for`.
- Failing test: none (existing test pins the behaviour).
- Design decision needed? yes: is `-lic`-style combined interactive flags worth recognising, or should the hint name the condition?

## 3. NOT AUTOMATABLE items

| Item | Reason | Nearest lower-level coverage |
|---|---|---|
| Real window appearance (design colours, focus ring, switch/segment drawing, swatch outline pixels) | needs a visible window / pixel compare | existing selftest checks drawn offscreen (blocked in debug by A-011); `swatch_needs_outline` unit test |
| Window frame restore (`setFrameAutosaveName`) | needs a visible window and a second launch | none |
| Real mouse / keyboard interaction (drag a slider, Tab order, key recorder with the event monitor) | AppKit events | existing selftest `sendAction` checks; `tab_reaches_the_switch`, `recorded_chord_is_written` |
| The global hotkey (`hotkey_window.*`), its panel, `hide_on_blur`, and A-015 | Carbon hotkey, non-activating panel, `--bench-hidden` registers none (D133) | `hotkey_section_reaches_the_hotkey_settings`; `just e2e-hotkey` (visible) |
| Mouse wheel behaviour (A-005) | needs wheel input into the real window | bridge tests |
| Cursor colour, selection colour (A-009), cursor skin look | hidden window has no key focus, no selection | Options tests |
| System appearance (follow_system, A-020), Increase Contrast and Reduce Motion notes | macOS settings | model tests |
| Audible output (`sound.*`, bell) | audio device | `sound.rs` unit tests, `just e2e-sound` |
| Real GPU (colour accuracy of the renders) | the hidden render is offscreen but still uses the GPU adapter; byte-compare only | E1 compares renders of the same machine |
| Strike animation (A-010) | a still cannot show an animation | Options test |

## 4. Known candidates

| Candidate | Verdict |
|---|---|
| Accessibility labels / tooltips do not follow the scheme | CONFIRMED (A-013). There are no tooltips at all (`setToolTip` never called); the accessibility help is the only hint text and is static. |
| Misplaced `#[allow(clippy::too_many_lines)]` above `key_at` | CONFIRMED (A-021) |
| `zsh -lic` not injected | CONFIRMED, by design (A-023) |
| `test` ci stage hides eprintln skip lines | CONFIRMED (A-016); demonstrated with `ZDOTDIR=/tmp` |
| Dead-code warning `segment_rect` | CONFIRMED in release builds only (A-022) |
| Stale docs | CONFIRMED (A-019) |
| "The search field" of the Settings window | DISPROVED: the window has none and no spec asks for one |
| paper.color dropped by the bridge (class example) | DISPROVED for `paper.color` and `paper.night_color` (consumed, render DIFF, live == startup); the same class of bug exists for 17 other keys (A-001..A-010) [verified 2026-11-24: 16, not 17: window.padding, tab_bar, quick_bar; font.line_height, letter_spacing, ligatures; scroll.multiplier, alt_screen_arrows; links.schemes, detect_urls; selection.word_separators; bell.visual; colors.background, cursor, selection; ink.strike_animation = `BUG_KEYS` in audit_a_tests.rs; an independent workspace-wide consumer search finds no reader of any of the 16, and every other key of the 114-entry registry has a production reader] |

## 5. Live behaviour (summary of the live runs)

Method: the isolated hidden binary is started with `inkterm.toml`, the file is replaced atomically (like the
Settings window) after 2.2 s, a screenshot is taken at 14.5 s (after the 12 s banner), and compared with a render
that starts with the new file.

| Key (edit) | Live render == start-up render |
|---|---|
| `paper.color`, `appearance.scheme = night`, `appearance.theme = daylight`, `lamp.brightness`, `lamp.bottom.tilt`, `font.weight`, `colors.foreground`, `appearance.plain`, `paper.texture` | yes (byte-identical) |
| `ink.darkness = 0.6` | differs only in the first row, where the start-up render shows the A-012 banner |
| `font.size`, `window.desk_margin` | differ in image size by design: the live change keeps the window size and reflows the grid; start-up grows the window |

Log checks (`audit_a_*` live tests, all PASS): a valid edit gives `config applied to the window` once and `config
reload banner=config reloaded rejected=false`; a malformed file gives `rejected=true` and nothing is applied; a wrong
type is rejected with a banner naming `font.size`; `size = 500` is clamped with the "outside" warning and applied;
an unknown key warns and applies. Restart-only: `font.family` (A-014), `window.columns/rows` and
`window.new_tab_cwd` for windows opened later, `shell_integration.inject` for new shells, the `effects.*` physics keys
at the next clear.

## 6. Changes made (test-only)

| File | Kind |
|---|---|
| `crates/inkterm-config/tests/audit_settings_rows.rs` | new integration test file |
| `crates/inkterm-app/tests/audit_e2e_settings.rs` | new e2e test file (all `#[ignore]`d) |
| `crates/inkterm-app/src/config_bridge/audit_a_tests.rs` | new `#[cfg(test)]` module |
| `crates/inkterm-app/src/config_bridge.rs` | +3 lines: `#[cfg(test)] mod audit_a_tests;` before `mod tests` |
| `crates/inkterm-app/src/settings/selftest/audit.rs` | new debug-only selftest module (14 checks; `--audit-settings-selftest DIR`) |
| `crates/inkterm-app/src/settings/selftest.rs` | +`mod audit;` and one `flag()` arm for `--audit-settings-selftest` (debug builds only, like the existing hooks) |

No file of `crates/*/src` other than these debug-only / `cfg(test)` additions was edited. Scratch-only (not in the
repo): `/tmp/ik_a` helper scripts and a patched copy of the repo under the session scratchpad.

Screenshots (scratchpad `/private/tmp/claude-501/-Users-piriyevazer-Documents-inkterm/77a605b5-a318-447a-8901-bbce2c355fda/scratchpad/shots`): `base.png` (default), `s_ink_darkness.png` (start-up banner, A-012),
`l3_ink.darkness_1.png` (live, banner expired), `s_*.png` / `l2_*.png` (start-up and live renders per key), and the
other `*.png` of the matrix runs.
