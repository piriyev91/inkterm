# Fix spec for the 2026-11 functional audit

Author: coordinator (Opus 5.5). Base: branch `m10-night-theme`, HEAD `300847d`, with the uncommitted audit tests.
Input: [combined audit](2026-11-functional-audit.md), [A doc](2026-11-functional-audit-A-settings.md),
[B doc](2026-11-functional-audit-B-features.md). Scope: all 47 deduplicated findings (HIGH 2, MED 21, LOW 24).

This document is written so that a Haiku agent can apply every item mechanically. All design decisions are
already taken below (section 1). If an item does not fit the code you find, STOP and report the item ID, the file,
and what does not match. Do not invent a design.

## 0. Rules for the implementer (read first)

1. Work one item at a time, in the order of section 3. Each item lists: files, the change, the tests to switch on,
   and the done check.
2. "Switch on a test" means: remove its `#[ignore = "BUG ..."]` attribute (or the `bug_` / `audit_a0NN_` skip in
   `just e2e-audit`, see item X-03) so it runs in the normal suite. A test listed for an item MUST pass after the
   item. Never weaken an assertion to make it pass. If a test asserts something this spec decides differently
   (marked "REWRITE"), rewrite only the assertion named in the item.
3. After each item run, from `~/Documents/inkterm`:
   `cargo test --locked --offline -p <crate of the item>` and `cargo clippy --workspace --all-targets --locked --offline -- -D warnings`.
   After each work package (WP) run `just ci fast`.
4. Isolation for any run of the binary: `env -i` with a fresh `mktemp -d` HOME, XDG_CONFIG_HOME, XDG_STATE_HOME,
   XDG_CACHE_HOME, TMPDIR; hidden (`--bench-hidden --exit-after`). Never touch `/Applications/Inkterm.app`,
   `~/.config/inkterm`, `$TMPDIR/inkterm-501`; never kill by name.
5. No new crate and no Cargo.lock change. Use the APIs named here.
6. Every config key that is wired by this spec must apply LIVE (on config reload, no restart) unless the item says
   "new windows only" or "new shells only". Use the existing reload path: `win/config.rs` `apply_*_options`
   compares old and new `Options` and applies the difference. Add the new `Options` fields to that comparison.
7. Docs: when an item says "doc", edit only the named lines.
8. No commits. The coordinator splits the commits.

## 1. Design decisions (D-FIX-01 .. D-FIX-25)

Mainstream defaults (Ghostty, iTerm2, Terminal.app, VS Code) unless noted. Record each as a row in
`docs/DEVIATIONS.md` only if it deviates from SPEC.md (marked "deviation" below); otherwise update the SPEC text
named in the item.

| ID | Finding | Decision |
|---|---|---|
| D-FIX-01 | A-003 | `window.quick_bar` is the quick-bar state of every window. On load it sets the state of new windows; on a live change of the key, every open window takes the new value. Cmd+Shift+B still toggles the focused window only and does not write the file. |
| D-FIX-02 | A-006 | Add `detect_urls: bool` (default `true`) to `inkterm_term::LinkPolicy`. `false` turns off implicit URL detection (hover / Cmd+click on plain text); explicit OSC 8 links stay, still filtered by `schemes`. The scheme check runs at activation time (click), so a live reload applies to links already on screen. A live reload replaces the policy of every pane. |
| D-FIX-03 | A-008 / B-012 | Visual bell per SPEC 3.9: the final brightness multiplier of the window that got BEL rises to 1.25 and returns to 1.0 over 120 ms (ease-out). Applied after the unfocused-pane dim (multiplies it). Off when `bell.visual = false` or Reduce Motion is on. Plain mode keeps it. It shares the 150 ms `BEEP_EVERY` limit with the audio bell: one rate limiter, both outputs. |
| D-FIX-04 | A-009 / B-006 | `[colors]` meaning in this renderer: `colors.background` is the fallback sheet colour of the PAPER scheme only: precedence `paper.color` > `colors.background` > theme default. Under the night scheme it is ignored for drawing (`paper.night_color` > night default), as `paper.color` already is (D302). `colors.cursor` -> `Renderer::set_cursor_colour`; `colors.selection` -> `Renderer::set_selection_colour`; unset means the existing scheme default. OSC 11 answers the effective sheet colour at the lamp centre (the colour drawn there), OSC 10 the effective default ink, OSC 12 the effective cursor colour, in both schemes. One source of truth: a new fn `effective_term_colours(&EffectiveLook, &ColourOverrides) -> TermColours` feeds both the renderer and `inkterm_term::Palette`. |
| D-FIX-05 | A-014 | Font family stays new-windows-only (no live family change in this pass). The Font row gets the hint "Applies to new windows". |
| D-FIX-06 | A-015 | Profile change of the hotkey window: the profile's look and colour options are applied live to the existing panel (same path as other windows' live apply); the profile's command / working directory apply to the next hotkey session. The row hint: "Look applies now; command applies to a new hotkey session". |
| D-FIX-07 | A-016 / B-025 | The `test` and `test-unit` recipes pass `-- --nocapture` after the existing args, so skip lines reach the log; the ci driver's `silent_skip_patterns` then works. No other change. |
| D-FIX-08 | A-017 | "Core radius", "Below ratio", "Tail" get the same dependency as the "Fan model" group rows (`Dep::Fan` in addition to `Dep::Lamp`), so they dim under the bottom model. |
| D-FIX-09 | A-018 | Lamp value rows ("Brightness", "Ambient") dim when the render ignores them: Daylight theme, or plain mode. "Glowing ink in shadow" and "Glow hysteresis" also dim under the night scheme. Add the cases to `settings::row_enabled`. |
| D-FIX-10 | A-020 | While `appearance.follow_system` is on, the Theme row is dimmed and its hint reads "Follows the system appearance". Rows that depend on the theme keep using the file theme (no system query in the Settings model). |
| D-FIX-11 | A-023 | Keep by design. The "Inject shell integration" hint becomes "Zsh and bash started as interactive or login shells; new shells only". |
| D-FIX-12 | B-001 | Keep D24 (one cell per emoji, joined by the shaper). The bug test is REWRITTEN to pin D24 and renamed `d24_zwj_sequence_keeps_one_cell_per_emoji`. |
| D-FIX-13 | B-002 | Fallback title (no OSC 0/2 title set): `<foreground process name> — <cwd basename>` (em dash with spaces). Cwd from the last OSC 7, else `proc_pidinfo` of the foreground process. Refreshed on foreground-process change, OSC 7, and focus change. The tab label uses the same text. OSC 0/2 still wins. |
| D-FIX-14 | B-005 | Never abort on size. (a) At the GPU: clamp the surface size to `device.limits().max_texture_dimension_2d` before every `surface.configure`; a configure error is logged, never unwrapped. (b) CLI: `--font-size`, `--cols`, `--rows` values whose window would exceed the limit are rejected with exit 2 and a message naming the flag and the maximum. (c) Config file: such values are clamped to the maximum with the normal "outside the range" warning. |
| D-FIX-15 | B-008 | Tab rename: double-click on a tab label opens an inline text field over the label (same widget the sidebar spec plans for SB6). Enter commits, Escape cancels, an empty value restores the automatic title. Also a menu item "Rename Tab…" in the Window menu (no shortcut) that opens the same field. |
| D-FIX-16 | B-010 | Chords made only of Shift (or only of Option) plus a printable key are invalid: the binding is ignored and the config gets a warning "`<chord>`: Shift/Option alone with a printable key types a character". |
| D-FIX-17 | B-011 | Equalise Panes while zoomed ends the zoom first, then equalises. |
| D-FIX-18 | B-014 | Bell while the app is inactive sets the Dock badge to the count of bells since deactivation; activation clears it. |
| D-FIX-19 | B-016 | `--cols` / `--rows` out of 2..1000 / 1..500 are rejected with exit 2 like the other numeric flags (no silent clamp). |
| D-FIX-20 | B-018 | Missing `--working-directory`: the shell starts in HOME, a 4 s window notice "working directory <path> not found; using <home>", and a log warning (see section 5). |
| D-FIX-21 | B-019 | `--lamp-set` rejects out-of-range values with exit 2 like the dedicated flags. The config file keeps clamp-with-warning. |
| D-FIX-22 | B-020 | Test-only shell switch: when the binary is built with the `e2e-hooks` feature and `INKTERM_TEST_SHELL=<path>` is set, the pane spawns that path directly (no `login(1)`), with the run's HOME. All e2e hook scenarios and audit e2e helpers set it to `/bin/sh`. The ci leak check also checks HOME. Release builds ignore the variable (cfg feature). |
| D-FIX-23 | B-021 | Paste confirmation sheet: the accessory view is a read-only scrollable `NSTextView` in an `NSScrollView` (max 480 x 300 pt) holding the FULL text, plus a summary line "`<n>` lines, `<m>` characters". Control characters are shown as visible escapes (`^[`, `\t` as `→`), as today. |
| D-FIX-24 | B-023 | Change the spec, not the code: FR-IN-4 now says bracketed paste sends the text unchanged (xterm, Alacritty, Ghostty). The bug test is REWRITTEN to assert unchanged LF / CRLF inside brackets and renamed `bracketed_paste_keeps_line_endings`. |
| D-FIX-25 | B-029 | The quick-bar "sound" button is a master mute: off sets both typing sounds and the bell sound off for the session; on restores both to the config values. Its state shows "on" if either is on. It does not write the file. |

## 2. Shared helpers (do these first, used by several items)

### H-1 Live-apply plumbing for new `Options` fields
- File: `crates/inkterm-app/src/cli.rs` (`Options`, ~line 215) and `crates/inkterm-app/src/config_bridge.rs`
  `effective_options` (lines ~184-342).
- For every new field added by the items below: add it to `Options` with the default equal to the schema default,
  set it in `effective_options` from the config key, and add it to the old/new comparison in `win/config.rs`
  (`apply_look_options` for look fields, `apply_*` for others) so a change calls the item's apply function.
- The bridge test `audit_a_every_consumed_key_reaches_the_options` and the per-key `audit_a0NN_*` bridge tests are
  the check.

## 3. Work packages and items

Order: WP-1 (crash and CI blockers) -> WP-2 (Settings wiring) -> WP-3 (Settings UI rules) -> WP-4 (protocol,
PTY, security) -> WP-5 (CLI) -> WP-6 (tabs, bell, paste, misc) -> WP-7 (docs).

### WP-1 Blockers

**A-011 Settings window panics in debug (CGColor encoding)**
- File: `crates/inkterm-app/src/settings/mod.rs:365` `paint_colour_well`.
- Change: declare a pointer type with the right Objective-C encoding and use it for the return of `CGColor` and the
  argument of `setBorderColor:`:
  ```rust
  #[repr(transparent)]
  #[derive(Clone, Copy)]
  struct CgColorRef(*const std::ffi::c_void);
  // SAFETY: a CGColorRef is a pointer to the opaque struct CGColor.
  unsafe impl objc2::Encode for CgColorRef {
      const ENCODING: objc2::Encoding =
          objc2::Encoding::Pointer(&objc2::Encoding::Struct("CGColor", &[]));
  }
  unsafe impl objc2::RefEncode for CgColorRef {
      const ENCODING_REF: objc2::Encoding = objc2::Encoding::Pointer(&<Self as objc2::Encode>::ENCODING);
  }
  ```
  then `let cg: CgColorRef = msg_send![&*ink, CGColor];` and `let () = msg_send![&*layer, setBorderColor: cg];`.
  Put the type at module level next to `paint_colour_well`.
- Tests on: existing `settings_e2e::set_offscreen_window_writes_file`; `audit_e2e_settings::audit_a011_settings_window_opens_in_a_debug_build`.
- Done: both pass in a debug build; `--settings-selftest` prints 35 PASS.

**B-028 `just clippy` fails with `e2e-hooks`**
- File: `crates/inkterm-app/tests/shell_inject_e2e.rs:33` and `:138`.
- Change: move the inner `fn` / `const` / `use` items that clippy flags (`items_after_statements`) to the top of
  their enclosing function body, before the first statement. No logic change.
- Done: `cargo clippy -p inkterm-app --all-targets --features e2e-hooks --locked --offline -- -D warnings` is clean.

**A-016 / B-025 skip lines hidden (D-FIX-07)**
- File: `justfile` lines 88-94 (`test`) and 101-102 (`test-unit`).
- Change: append ` -- --nocapture` to each `cargo test` command line of these two recipes (after any existing
  `--` args, merge into the same `--` group).
- Tests on: `audit_e2e_settings::audit_a016_test_recipes_print_the_skip_lines`.
- Done: (1) `ZDOTDIR=/tmp just test-unit 2>&1 | grep -c skipped` >= 1; (2) `audit_a016_*` passes; (3) `just ci fast`
  PASS with ZDOTDIR unset. (The ci driver runs stages under `env -i`, so an outer ZDOTDIR never reaches them.)

**A-022 / B-027 `segment_rect` dead in release**
- File: `crates/inkterm-app/src/settings/widgets.rs:451`.
- Change: add `#[cfg(debug_assertions)]` on the `segment_rect` method.
- Done: `cargo check --release -p inkterm-app --locked --offline` prints no warning.

**A-021 misplaced allow**
- File: `crates/inkterm-app/src/settings/mod.rs:504-517`.
- Change: move `#[allow(clippy::too_many_lines, reason = "...")]` from above `key_at`'s doc comment to directly
  above `fn update_row` (keep the reason text).
- Done: clippy clean.

### WP-2 Settings keys with no consumer

**A-012 false "outside the range" at f32 bounds**
- File: `crates/inkterm-config/src/parse.rs:395`.
- Change: compare in `f32` space: `let v = wide as f32; if v < min || v > max { warn + clamp }`. Keep the clamp of
  the stored value as today. Extend the test so it walks every `Kind::Float` bound of `schema.rs` (also file-only
  keys such as `effects.restitution`).
- Tests on: `audit_settings_rows::audit_a012_slider_ranges_are_reachable_values_of_the_schema`;
  `audit_e2e_settings::audit_a012_a_range_minimum_reloads_without_a_warning`.

**A-001 `window.padding`**
- Files: `crates/inkterm-render/src/model/geometry.rs:42` (`PADDING_PT`), uses at geometry.rs:130,176;
  `crates/inkterm-app/src/layout/model.rs:153`; `cli.rs` `Options`; `config_bridge.rs`.
- Change: keep `PADDING_PT` as the default constant. Add a `padding_pt: f32` field to the geometry input
  (the struct that geometry.rs:130/176 read from; pass it where `Geometry` is built) and replace the two uses of the
  constant by the field. In `layout/model.rs:153` use the same field (`f64::from(metrics.padding_pt)`). Add
  `Options.padding_pt` (H-1) from `c.window.padding`; on a live change, rebuild the geometry of each window
  (same call that a font-size change uses in `win/config.rs:203`) so the grid reflows inside the unchanged window.
- Tests on: `audit_e2e_settings::audit_a001_window_padding_changes_the_render`; bridge `audit_a001_window_padding`.

**A-002 `window.tab_bar`**
- Files: `crates/inkterm-app/src/win/mod.rs:619`; `layout/window.rs:17-25` (`TabBarMode`); `layout/model.rs:117`.
- Change: add `Options.tab_bar: TabBarMode` (H-1) mapped from `c.window.tab_bar` ("auto"/"always"/"never").
  Pass `opts.tab_bar` instead of the literal `TabBarMode::Auto` at win/mod.rs:619. On a live change, set the mode on
  each window's model (add `Model::set_tab_bar_mode(mode)` if none exists: store it and mark layout dirty) and
  request a redraw.
- Tests on: `audit_e2e_settings::audit_a002_tab_bar_always_shows_the_bar`; bridge `audit_a002_window_tab_bar`.

**A-003 `window.quick_bar` (D-FIX-01)**
- Files: `win/mod.rs:713` (`Overlays::default()`); `win/quickbar.rs`.
- Change: `Options.quick_bar: bool` (H-1). At window creation use `Overlays { quick: opts.quick_bar, ..Default::default() }`.
  On a live change of the key (old != new), set `overlays.quick = new` in every open window and redraw.
- Tests on: `audit_e2e_settings::audit_a003_quick_bar_true_shows_the_bar`; bridge `audit_a003_window_quick_bar`.

**A-004 `font.line_height`, `font.letter_spacing`, `font.ligatures`**
- Files: `config_bridge.rs` (~190-205); `win/config.rs` (font apply ~197-203); `inkterm-render/src/gpu.rs:1192`
  `set_cell_spacing`, `:1210` `set_ligatures`.
- Change: `Options.line_height: f32`, `Options.letter_spacing: f32`, `Options.ligatures: bool` (H-1). Call
  `renderer.set_cell_spacing(line_height, letter_spacing)` and `renderer.set_ligatures(ligatures)` (use the exact
  signatures in gpu.rs) at window creation right after the font is set, and in the live font-apply path whenever any
  of the three changed; then recompute the grid like a font-size change.
- Tests on: `audit_e2e_settings::audit_a004_*` (3); bridge `audit_a004_font_*` (3).

**A-005 `scroll.multiplier`, `scroll.alt_screen_arrows`**
- File: `crates/inkterm-app/src/win/input.rs:706`, `:714-718`, `:721`, `:727`, `:742`.
- Change: `Options.scroll_multiplier: f32`, `Options.alt_screen_arrows: bool` (H-1). Line 706: `y * self.opts.scroll_multiplier`.
  Lines 714-718: pass `self.opts.alt_screen_arrows` instead of `true`. Lines 721/727/742: replace the literal `3.0`
  with `self.opts.scroll_multiplier` (keep the `1.0` pixel-delta factor). Use the field path that `Win` uses for its
  options today.
- Tests on: bridge `audit_a005_scroll_multiplier`, `audit_a005_scroll_alt_screen_arrows`.

**A-006 `links.schemes`, `links.detect_urls` (HIGH, D-FIX-02)**
- Files: `crates/inkterm-term/src/types.rs:750` (`LinkPolicy`); `crates/inkterm-term/src/links.rs:36`; implicit URL
  detection site in the term crate (grep `fn detect` / `url` in `links.rs`); `win/mod.rs:686-689`;
  `win/panes.rs:177-180`.
- Change:
  1. Add `pub detect_urls: bool` to `LinkPolicy`, default `true` in its `Default`.
  2. Where plain-text URLs are detected (hover / Cmd+click), return no link when `!policy.detect_urls`. OSC 8 links
     are unaffected by this flag.
  3. Make sure the scheme allowlist check happens when a link is ACTIVATED (click), using the pane's current
     policy. If it is only checked at detection time, add the check at activation too.
  4. `Options.link_schemes: Vec<String>` and `Options.detect_urls: bool` (H-1) from `c.links.schemes` /
     `c.links.detect_urls`. At win/mod.rs:686 and panes.rs:177 build
     `LinkPolicy { local_hosts, schemes: opts.link_schemes.clone(), detect_urls: opts.detect_urls, ..LinkPolicy::default() }`
     (normalisation stays in links.rs).
  5. Live change: replace the policy on every pane (add `Pane::set_link_policy` if none exists).
- Tests on: bridge `audit_a006_links_schemes`, `audit_a006_links_detect_urls`. Add one term-crate unit test:
  `detect_urls_false_finds_no_plain_url_but_keeps_osc8`, and one: `activation_rejects_a_scheme_removed_after_detection`.

**A-007 `selection.word_separators`**
- Files: `crates/inkterm-term/src/types.rs:604` (`TerminalConfig`), `:782` (`WORD_SEPARATORS`);
  `crates/inkterm-term/src/engine.rs:188`; `win/mod.rs` terminal_config (~374-380).
- Change: add `pub word_separators: String` to `TerminalConfig`, default `WORD_SEPARATORS.to_owned()`. engine.rs:188
  uses `config.word_separators.clone()`. On a config update (the existing `TerminalConfig` diff path,
  `win/config.rs:167`), set the engine's `semantic_escape_chars` to the new value. Map from `c.selection.word_separators`
  in `config_bridge.rs` where the other `TerminalConfig` fields are set.
- Tests on: bridge `audit_a007_selection_word_separators`.

**A-009 / B-006 colours (D-FIX-04)**
- Files: `config_bridge.rs` `tuning()` / `color_policy` (~300-304); `inkterm-render/src/gpu.rs:1442`
  `set_selection_colour`, `:1450` `set_cursor_colour`; `win/mod.rs:900` `sync_palette`; `convert.rs:15-26`
  (`ColorPolicy`); `Look.paper_colour` doc at look.rs:663.
- Change:
  1. Paper scheme sheet colour: in `tuning()`, `paper_colour: c.paper.color.or(c.colors.background)`. Night scheme
     unchanged (`paper.night_color`).
  2. `Options.cursor_colour: Option<u32>`, `Options.selection_colour: Option<u32>` (H-1). At window creation and on
     change call `renderer.set_cursor_colour(..)` / `renderer.set_selection_colour(..)` with the value, or with the
     scheme default when `None` (use whatever the renderer uses today as default; if the setter takes a non-Option,
     pass the default colour constant that the renderer currently uses).
  3. Add `background: [u8;3]`, `cursor: [u8;3]` to `ColorPolicy` (or to the struct `sync_palette` sends to
     `inkterm_term::Palette`): background = the effective sheet colour at the lamp centre from `EffectiveLook`
     (same value the shader uses for lit paper), cursor = the effective cursor colour from step 2. `sync_palette`
     passes them so OSC 11 / 12 answer them. Call `sync_palette` after any look or colour change.
  4. Fix the doc of `Look.paper_colour` (look.rs:663) to "`paper.color`, else `colors.background` (paper scheme)".
- Tests on: `audit_e2e_settings::audit_a009_colors_background_changes_the_render`; bridge `audit_a009_colors_*` (3);
  `audit_e2e_features::bug_b_006_osc_11_and_12_answer_the_configured_background_and_cursor`.

**A-010 `ink.strike_animation`**
- Files: `cli.rs:65-86` (`Tuning`); `config_bridge.rs` `tuning()` / `apply_look`; `inkterm-render/src/model/look.rs:1059`.
- Change: add `strike_animation: bool` to `Tuning` (from `c.ink.strike_animation`) and to `Look` (default `true`);
  `apply_look` copies it; look.rs:1059 becomes `strike: self.strike_animation && !self.plain && !self.reduce_motion`.
- Tests on: bridge `audit_a010_ink_strike_animation`.

**A-008 / B-012 visual bell (D-FIX-03)**
- Files: `win/events.rs:69-73`; `win/mod.rs:873` `Win::bell`; `cli.rs:215,217`; the per-frame brightness
  multiplier in `win/frame.rs` (where `unfocused_dim` is applied, ~444); `look.rs:677` (mentions the pulse).
- Change:
  1. `Options.bell_visual: bool` (H-1) from `c.bell.visual`.
  2. In `Win::bell`: after the existing `BEEP_EVERY` (150 ms) check passes, if `opts.bell_visual && !reduce_motion`,
     set `self.bell_pulse_start = Some(Instant::now())` and request redraws for 120 ms. The audio branch stays as is
     under the same check.
  3. In frame.rs where the brightness multiplier is built: `let t = elapsed_ms / 120.0; if t < 1.0 { mult *= 1.0 + 0.25 * (1.0 - t).powi(2) } else { self.bell_pulse_start = None }`.
     Apply after `unfocused_dim`.
  4. Idle rule: no redraw when `bell_pulse_start` is `None` (keep zero idle frames).
- Tests on: bridge `audit_a008_bell_visual`; `audit_b_tests::bug_b_012_a_bell_can_flash_the_sheet`.

### WP-3 Settings UI rules

**A-013 accessibility follows the scheme**
- Files: `crates/inkterm-app/src/settings/build.rs` `build_row` (:570-668), `accessible(..)` call (:818), Default
  label (:627-631); `settings/mod.rs` `update_row` / `set_row_texts` (:286-294).
- Change: factor the help text into `fn row_help(row, scheme) -> String` that joins hint and key with `". "` and
  does not add a period when the hint already ends with one (fixes ".."). In `set_row_texts` (called on scheme
  change) also set the control's `accessibilityLabel` to the shown label, `accessibilityHelp` to `row_help` with the
  active key, and the Default button's label to `"<shown label>: use the default"`.
- Tests on: `audit_e2e_settings::audit_a013_*` (2).

**A-014 Font row hint (D-FIX-05)**
- File: `crates/inkterm-config/src/rows.rs` Font row.
- Change: add `.hint("Applies to new windows")`.
- Tests on: `audit_e2e_settings::audit_a014_font_family_row_says_it_needs_a_restart` (REWRITE its expected text to
  "Applies to new windows" if it expects another string).

**A-015 hotkey profile (D-FIX-06)**
- File: `crates/inkterm-app/src/app.rs:944-947` (`apply_hotkey`, `Some(w)` branch); rows.rs hotkey Profile row.
- Change: in the `Some(w)` branch, when the profile name changed, resolve the new profile's options with
  `options_for(Some(&settings.profile))` and apply them to the panel window through the same live-apply function the
  config reload uses for normal windows (look, colours, font size); store the new profile name on the panel. Do not
  respawn the shell. Row hint: "Look applies now; command applies to a new hotkey session".
- Tests: none automatable; add a unit test on the pure part if you extract "options to apply for a profile change"
  into a function: `hotkey_profile_change_yields_the_new_profile_look`.

**A-017 fan-only rows (D-FIX-08)**
- File: `crates/inkterm-config/src/rows.rs` rows "Core radius", "Below ratio", "Tail".
- Change: give them the same dependency list as the "Fan model" group rows (e.g. `.dep(LAMP).dep(FAN)`, copy the
  exact form used by "Warmth").
- Tests on: `audit_settings_rows::audit_a017_fan_only_lamp_rows_dim_in_the_bottom_model`.

**A-018 inert rows dim (D-FIX-09)**
- File: `crates/inkterm-config/src/settings.rs` `row_enabled`; rows.rs.
- Change: add a dependency kind (or extend `Dep::Lamp`) so "Brightness" and "Ambient" are disabled when
  `appearance.theme == daylight` or `appearance.plain == true`; "Glowing ink in shadow" and "Glow hysteresis" also
  disabled when `appearance.scheme == night`. Add a test for the night/glow case:
  `night_scheme_dims_the_glow_rows`.
- Tests on: `audit_settings_rows::audit_a018_lamp_value_rows_dim_when_the_render_ignores_them`.

**A-020 Theme row under follow_system (D-FIX-10)**
- Files: rows.rs Theme row; settings.rs `row_enabled`; the hint rendering.
- Change: the Theme row depends on `appearance.follow_system == false` (disabled when true). When disabled for this
  reason, its hint shows "Follows the system appearance".
- Tests on: `audit_settings_rows::audit_a020_theme_row_is_dimmed_or_noted_while_follow_system_is_on`.

**A-023 shell-integration hint (D-FIX-11)**
- File: rows.rs "Inject shell integration".
- Change: hint "Zsh and bash started as interactive or login shells; new shells only". No code change in sys.rs.

### WP-4 Protocol, PTY, security

**B-007 child inherits fds 6-9 (SEC-11)**
- Files: `crates/inkterm-term/src/terminal.rs:83` (`tty::new`), `crates/inkterm-term/src/sys.rs:155` (command build).
- Change: in the child before exec, close every descriptor above 2. If the spawn uses `std::process::Command`, add
  `unsafe { cmd.pre_exec(|| { close_from(3); Ok(()) }) }` with
  `fn close_from(lo: i32) { let max = unsafe { libc::getdtablesize() }; for fd in lo..max { unsafe { libc::close(fd); } } }`
  (async-signal-safe: only `close`). If the spawn is done by the alacritty_terminal `tty` code, set `FD_CLOEXEC` on
  every fd >= 3 in the parent right before `tty::new` instead, by iterating `/dev/fd` entries with
  `libc::fcntl(fd, F_SETFD, FD_CLOEXEC)`; skip the PTY master fd the spawn needs. Report which path you used.
- Tests on: `audit_e2e_features::bug_b_007_child_inherits_no_descriptor_beyond_stdio`.

**B-003 config errors not logged**
- File: `config_bridge.rs:470-473` (also :535, :362, reload :570).
- Change: where `notes()` are logged, also log every error/diagnostic of the load result with the same logger at
  `warn` level, one line each, at start-up and on reload.
- Tests on: `audit_e2e_features::bug_b_003_config_errors_are_written_to_the_log`.

**B-004 log dir / rotated log modes (SEC-10)**
- File: `crates/inkterm-app/src/logging.rs:74` `open_log`.
- Change: after creating or finding the log dir, always `set_permissions(dir, 0o700)`. For rotation: set the new
  file's mode to `0o600` BEFORE `rename`, and set `0o600` on the rotated file after rename too.
- Tests on: `audit_e2e_features::bug_b_004_existing_log_dir_and_rotated_file_are_made_private`.

**B-022 oversized paste dropped silently**
- Files: `win/input.rs:252-254`; the banner/notice API used for config warnings.
- Change: when the paste write is refused (over 16 MiB), show the window notice "Paste not sent: larger than 16 MiB"
  for 4 s.
- Test: add a unit test on the decision fn if extractable: `oversized_paste_yields_a_notice`.

**B-023 bracketed paste line endings (D-FIX-24)**
- Files: `docs/specs/` or `SPEC.md` FR-IN-4 text; `crates/inkterm-app/src/audit_b_tests.rs::bug_b_023_*`.
- Change: spec text: "Inside bracketed paste the text is sent unchanged". REWRITE the test to assert LF and CRLF are
  kept inside the brackets; rename it `bracketed_paste_keeps_line_endings`. No code change.

**B-001 emoji cluster (D-FIX-12)**
- File: `crates/inkterm-term/tests/audit_b_protocols.rs::bug_b_001_*`.
- Change: REWRITE to assert the D24 behaviour (one cell per emoji); rename `d24_zwj_sequence_keeps_one_cell_per_emoji`;
  remove the ignore.

### WP-5 CLI

**B-005 abort at large sizes (HIGH, D-FIX-14)**
- Files: `win/mod.rs:494-569`, `win/frame.rs:720` (`surface.configure`); `inkterm-render/src/gpu.rs:140` (limits);
  `cli.rs` flag validation; config validation for `font.size`, `window.columns`, `window.rows`.
- Change:
  1. Add `fn clamp_surface(w: u32, h: u32, max: u32) -> (u32, u32)` (each side `min(max)`, at least 1). Use it on
     every `surface.configure` call with `device.limits().max_texture_dimension_2d`. Any configure error path that
     unwraps or panics becomes `log::warn!` and skips the frame. No panic may cross the `extern "C"` redraw callback:
     wrap the redraw body in `std::panic::catch_unwind` if it is called from an `extern "C"` fn, log the panic, and
     continue.
  2. CLI: after parsing `--font-size`, `--cols`, `--rows`, compute the window pixel size with the same metric code
     the window uses (`cols * cell_w + 2*padding`, etc.; reuse the function, do not duplicate). If either side exceeds
     8192 px at the main screen's backing scale (use 2.0 if unknown), exit 2 with
     `inkterm: --font-size <v> with <cols>x<rows> needs a <W>x<H> px window; the maximum is 8192 px per side`.
  3. Config file: the same check clamps `window.columns` / `window.rows` down to fit, with the normal warning.
- Tests on: `audit_e2e_features::bug_b_005_documented_maximum_font_size_and_grid_start_without_aborting` (REWRITE if
  needed: the documented maximum must either start without abort or exit 2 with the message, never 134).

**B-016 `--cols` / `--rows` silent clamp (D-FIX-19)**
- File: `cli.rs:786-787`.
- Change: replace `.clamp(2, 1000)` / `.clamp(1, 500)` with the same range check + exit 2 message the other numeric
  flags use (copy the pattern of the nearest numeric flag in cli.rs).
- Tests on: `audit_e2e_features::bug_b_016_*`.

**B-017 `--font-file`**
- Files: `cli.rs:774`; `win/mod.rs:476-479`.
- Change: at parse time check the path exists and is a readable file whose font can be loaded by the same loader
  win/mod.rs uses; else exit 2 with `inkterm: --font-file <path>: <reason>`.
- Tests on: `audit_e2e_features::bug_b_017_missing_font_file_is_a_usage_error`.

**B-018 `--working-directory` missing (D-FIX-20)**
- File: `crates/inkterm-app/src/instance.rs:158-165` `resolve_cwd`.
- Change: return the fallback plus a `Option<String>` notice; the pane writes the notice line (dim SGR 2, then reset,
  then CRLF) into its own display before the shell output (use the same injection path as the "[process exited]"
  text).
- Tests on: `audit_e2e_features::bug_b_018_*` (REWRITE expected text to the D-FIX-20 line if different).

**B-019 `--lamp-set` clamps (D-FIX-21)**
- Files: `cli.rs:571-583`; `inkterm-render/src/model/look.rs:413` `LampParams::set`.
- Change: in cli.rs, before calling `LampParams::set`, check the value against the same range the dedicated flag
  uses; out of range -> exit 2 with the dedicated flag's message format. `LampParams::set` itself stays (config uses it).
- Tests on: `audit_e2e_features::bug_b_019_*`.

### WP-6 Tabs, bell, paste, title, misc

**B-002 fallback title (D-FIX-13)**
- Files: `win/panes.rs:243` `refresh_title`; `win/mod.rs:63` `DEFAULT_TITLE`; `win/tabbar.rs:25`.
- Change: fallback = `format!("{} — {}", process_name, cwd_basename)`; if the cwd is unknown use the process name
  alone; if the process is unknown use `DEFAULT_TITLE`. Process name: the foreground process of the PTY (the code
  already used for the tab label / confirm-close). Cwd: last OSC 7 path of the pane, else `proc_pidinfo` cwd of that
  process (existing helper used by FR-PTY-6). Call `refresh_title` on OSC 7, foreground change (the existing poll),
  and focus change. tabbar.rs:25 uses the same function's result.
- Tests on: `audit_b_tests::bug_b_002_window_title_falls_back_to_process_and_cwd`.

**B-008 tab rename (D-FIX-15)**
- Files: `win/input.rs:909` (mouse handling, add a double-click arm on a tab label hit); `layout/window.rs:189`
  `Window::rename`; `layout/tab.rs:246`; menu builder (grep `"Window"` menu in `menu_glue` / `macos.rs`).
- Change: on double-click on a tab label, or on menu "Rename Tab…", open an inline edit field over the label
  (an `NSTextField` placed at the label rect, single line, current title selected). Enter -> `Window::rename(tab, text)`
  (empty text -> clear the custom title so the automatic one returns); Escape or focus loss without Enter -> cancel.
  The field is removed after commit/cancel.
- Tests on: `audit_b_tests::bug_b_008_a_tab_can_be_renamed_from_the_ui` (it may test the model-level entry point
  you add, e.g. `Win::begin_tab_rename` / `commit_tab_rename`; make those functions the testable seam).

**B-009 drag a tab out**
- Files: `win/input.rs:804-809` (tab drag); `layout/window.rs:358` `move_tab`, `:384` `move_tab_to_new_window`.
- Change: when a tab drag is released outside the window's frame: if over another Inkterm window's tab bar, call
  `move_tab` into that window at the drop index; else `move_tab_to_new_window` with the new window placed at the drop
  point. Inside the bar: reorder as today.
- Tests on: `audit_b_tests::bug_b_009_a_tab_can_be_moved_to_another_window_from_the_ui` (seam: a fn
  `tab_drop_target(window_frames, point) -> DropTarget`).

**B-010 shift-only chords (D-FIX-16)**
- File: `crates/inkterm-config/src/keys.rs:179`.
- Change: a chord whose modifiers are exactly {Shift} or exactly {Option} and whose key is printable is rejected with
  the D-FIX-16 warning; the binding is skipped.
- Tests on: `audit_b_tests::bug_b_010_shift_plus_a_letter_is_not_a_valid_chord`.

**B-011 equalise while zoomed (D-FIX-17)**
- File: `layout/tab.rs:453` `Tab::equalise`.
- Change: first line: `if self.zoomed.is_some() { self.zoomed = None; }` (use the actual field), then equalise.
- Tests on: `audit_b_tests::bug_b_011_equalise_while_zoomed_has_a_visible_effect`.

**B-013 overlay scrollbar**
- Files: `inkterm-render/src/mark.rs:218` `scrollbar_track`; the frame build where marks are drawn.
- Change: per SPEC 3.9: draw `scrollbar_track` for a pane when its display offset > 0 or it scrolled within the last
  1000 ms; fade out over 300 ms after that. Request redraws only while visible or fading (zero idle frames otherwise).
- Tests on: `audit_b_tests::bug_b_013_the_overlay_scrollbar_is_drawn`.

**B-014 Dock badge (D-FIX-18)**
- File: `win/mod.rs:881-884` `Win::bell`; app activation handler.
- Change: when the app is inactive, increment a counter and set `NSApp.dockTile.badgeLabel` to it; on app
  activation set it to nil and reset the counter.
- Tests on: `audit_b_tests::bug_b_014_bell_while_inactive_sets_a_dock_badge` (seam: a pure `BellBadge` struct with
  `on_bell(active) -> Option<String>` and `on_activate()`).

**B-015 dropped text**
- File: `app.rs:1467-1470`.
- Change: accept dropped strings (winit gives only files; if winit cannot deliver text drops, register the view for
  `NSPasteboardTypeString` in the existing NSView glue and route the string). Send it through the same paste path as
  Cmd+V (paste protection, bracketed paste).
- Tests on: `audit_b_tests::bug_b_015_dropped_text_is_pasted_with_the_paste_protection` (seam: the routing fn).
  If the AppKit part needs a design you cannot derive, STOP and report.

**B-021 paste sheet full text (D-FIX-23)**
- File: `crates/inkterm-app/src/macos.rs:84-110` `confirm_paste`.
- Change: drop the `MAX_LINES` / `MAX_CHARS` truncation for display. Accessory view = `NSScrollView` (480 x 300 pt,
  vertical scroller) containing a non-editable, selectable `NSTextView` with the full escaped text, and above it an
  `NSTextField` label "`<n>` lines, `<m>` characters". Keep the buttons and the default button as today.
- Tests: none automatable; keep the existing pure escape tests green.

**B-029 quick-bar sound (D-FIX-25)**
- File: `win/quickbar.rs:105-112`, `quick_state` (:62).
- Change: the button sets a session `sound_muted: bool` on the app; when muted, both typing sounds and the bell sound
  are silenced (check it where each is played); state "on" = not muted and (sound.enabled or bell.audio). No file write.
- Test: unit test on `quick_state`: `sound_button_mutes_typing_and_bell`.

**B-020 test-only shell (D-FIX-22)**
- Files: `crates/inkterm-term/src/sys.rs:155-196` `command` / `account()`; e2e helpers (`Dirs` in
  `crates/inkterm-app/tests/*`); `scripts/ci/run.sh` `execute` leak check.
- Change: under `#[cfg(feature = "e2e-hooks")]` (feature lives in inkterm-app; pass a `test_shell: Option<PathBuf>`
  from the app into the term spawn config, read from `INKTERM_TEST_SHELL` only when the feature is on), spawn that
  path directly with the current HOME instead of `login(1)`. All e2e `Dirs` helpers set `INKTERM_TEST_SHELL=/bin/sh`.
  run.sh leak check: also assert the run's HOME is the temp HOME.
- Done: an e2e run creates no file in the real home; `grep -r "$HOME" target/ci/<run>` finds none.

### WP-7 Docs and CI

**A-019 / B-024 / B-026 docs**
- Files and edits:
  - `docs/specs/settings-window.md` FR-SET-2: add rows "Scheme" (`appearance.scheme`), "Night paper"
    (`paper.night_color`), "Inject shell integration" (`shell_integration.inject`).
  - `win/config.rs:102-105`: comment says only the font family needs a restart; grid size applies to new windows.
  - `config_bridge.rs:581`: "Live reload applies the height, hide-on-blur and the profile's look; the command applies
    to a new hotkey session."
  - `docs/PARITY.md` WIN-3/4, BEL-2, SCR-9: mark implemented (title fallback, bell, scrollbar) after WP-6.
  - `docs/DEVIATIONS.md:58`, `docs/SECURITY-AUDIT.md:309`: update to match B-007 / B-004 fixes.
  - `cli.rs` USAGE lines 403, 415, 482: describe the new reject behaviour (D-FIX-14/19/21).
  - `SPEC.md:2051`: FR-IN-4 per D-FIX-24.
  - `docs/TESTING.md:15-18`: mention `INKTERM_TEST_SHELL` (D-FIX-22) and `-- --nocapture` (D-FIX-07).
  - `docs/specs/ci.md` stage table: add the missing `e2e-si` row (B-026), copying the column format of `e2e-audit`.
- Tests on: `audit_e2e_features::bug_b_026_the_ci_spec_table_lists_every_full_stage`.

**X-03 audit recipe**
- File: `justfile` `e2e-audit`.
- Change: remove `--skip bug_ --skip audit_a0` once all items are done, so every audit test runs in `just ci`.

## 4. Final gate

1. `cargo test --locked --offline --workspace -- --include-ignored` except tests that are documented NOT AUTOMATABLE
   or need `CI_VISIBLE=1`: all pass.
2. `just ci` (full) green; `just clippy` (all features) green; release build has no warnings.
3. A list, per finding ID: fixed / rewritten-by-decision / not automatable (with the test that covers the nearest
   part). Send it to the coordinator.

## 5. Amendments during implementation (coordinator)

- A-016 done check: see the item (ci stages run under `env -i`).
- A-009 / B-006: OSC 11 answers the scheme's UNLIT sheet colour (`paper.color` > `colors.background` > theme paper
  albedo; night: `paper.night_color` > night paper). No lamp falloff maths. Replaces "at the lamp centre" in D-FIX-04.
- A-004: `font.ligatures` stays wired; the bundled Courier Prime has no ligature features, so its test asserts the
  value reaches `set_ligatures` (no pixel diff). Row hint: "Needs a font with ligatures".
- A-005: alt-screen arrows = `round(scroll.multiplier)` per notch (min 1); mouse reports stay one per notch;
  scrollback = `y * scroll.multiplier`. Defaults unchanged when the schema default is 3.
- A-001: `Geometry::window_for_grid_with` also uses `padding_pt`.
- B-005: (b)/(c) run inside window creation once cell metrics exist; CLI -> stderr + exit 2 before the window
  shows; config -> clamp + warning via notes/banner. `catch_unwind` dropped (no extern "C" draw path in the app);
  the test also covers 2x the documented maximum.
- B-017: readable regular file at parse time; if the existing font database can load it at parse time, an empty face
  list exits 2 ("not a font"); else a load-time warning.
- B-018: shell starts in HOME, 4 s window notice "working directory <path> not found; using <home>", plus a log
  warning (no line injected into the pane). Replaces the D-FIX-20 pane line.
- A-018: REWRITE approved for the Brightness / Ambient assertions only in `audit_a_dependent_rows_dim_with_their_switch`
  and selftest `lamp_switch_turns_the_lamp_rows_on_in_daylight` (dimmed in Daylight and plain); other lamp rows stay
  live in Daylight with the lamp on.
- A-015: hotkey windows never run a profile command (`create_hotkey_win` forces `command = None`); hint is
  "Look applies now".
- B-002: title refresh on OSC 133 C / D, OSC 7, focus and title reset; a 1 s foreground poll only for the focused pane
  of an active window that has seen no OSC 133. Redraw only when the title changed.
- B-020: done through the command override (`INKTERM_TEST_SHELL`) without a new `PtyOptions` field.
- B-008: new `Action::RenameTab` ("Rename Tab…", Window menu, no shortcut); NSTextField editor with a delegate that
  posts `UserEvent::TabRenameEnd { commit, text }`; a debug-only offscreen selftest covers the editor.
- B-009: `UserEvent::TabDragReleased { tab, screen_point }` routed by App through `tab_drop_target`.
- B-015: DEFERRED (winit's NSView cannot become a text drag destination without runtime method injection). Seam
  and test kept, ignored as "DEFERRED B-015"; DEVIATIONS row; dropped files still paste their paths.
- B-009: DEFERRED to the sidebar work package that builds the live slot-transfer API (panes between workspaces);
  that WP also closes B-009.
- B-008: the headless editor selftest is not possible (NSTextField needs a window server); verified in the test .app.
- Deferral IDs `D-FIX-DEFER-B015`, `D-FIX-DEFER-B009` are placeholders until D267+ merge.
