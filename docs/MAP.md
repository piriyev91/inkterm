# Inkterm - repository map

Purpose: look things up here first, then `Read` only the needed range (offset/limit); use `rg` for symbols.
Keep current: any agent that adds, renames or removes a file or a key type updates its line here.
Line counts are approximate (snapshot 2026-11-17); regenerate with `wc -l`, never trust them for ranges.

Workspace: `crates/inkterm-{app,audio,config,input,render,term}`, `shaders/`, `tests/`, `docs/`, `assets/`, `fuzz/`, `tools/esctest2` (git-ignored GPL test tool).

## Crates

### inkterm-app (binary `inkterm`: windows, tabs, panes, menus, IPC, glue)

- crates/inkterm-app/src/main.rs (144) - entry; logging, CLI, single-instance, event loop start; `main`
- crates/inkterm-app/src/app.rs (869) - application object and winit handler; `App`, `UserEvent`, `add_win`, config/menu hookup
- crates/inkterm-app/src/cli.rs (781) - command line (FR-CFG-5) plus look/measurement flags; `Options`, `Parsed`, `Tuning`, `CursorSkin`, `OnExit`
- crates/inkterm-app/src/config_bridge.rs (864) - config file -> app/render options; `apply_look`, `apply_lamp`, `lamp_overrides`, `tuning`, `expand_tilde`
- crates/inkterm-app/src/instance.rs (554) - single instance and open-request intake (FR-CFG-6/7, SEC-7); `OpenRequest`, `Origin`, `SpawnParams`
- crates/inkterm-app/src/ipc.rs (799) - Unix-socket single instance protocol; `NewWindow`, `Wire`, `Reply`, `parse_request`, `validate`
- crates/inkterm-app/src/apple_events.rs (531) - Launch Services open-document / reopen handlers; `Request`, `Target`, `State`, `deliver`
- crates/inkterm-app/src/menu.rs (1539) - menu bar and context menu as plain data, accelerators; `ContextAction`, `item_enabled`, `accelerator`, `display_chord`
- crates/inkterm-app/src/menu_glue.rs (562) - native `muda` menu install and dispatch; `MenuPick`, `Dispatch`, `Checks`, `ContextData`, `refresh`
- crates/inkterm-app/src/responder.rs (593) - AppKit responder for `copy:` / `paste:` / `selectAll:`; `EditResponder`, `Edit`, `EditEnabled`, `Installed`
- crates/inkterm-app/src/shortcuts.rs (813) - configured bindings looked up by chord; `Shortcut`, `Fixed`, `Route`, `chord_of`, `repeats`
- crates/inkterm-app/src/keys.rs (608) - winit key/mouse events -> `inkterm-input` types (FR-IN-1/2/5); `press`, `release`, `modifiers_after`
- crates/inkterm-app/src/act/mod.rs (136) - action dispatch, one exhaustive match over `keys::Action`; `run_shortcut`, `run_fixed`
- crates/inkterm-app/src/act/app.rs (121) - app actions: open settings, menu actions, context menu; `menu_action`, `run_key_action`, `show_context_menu`
- crates/inkterm-app/src/act/edit.rs (249) - copy/paste/select all, clipboard, search overlay actions; `menu_edit`, `open_search`, `copy_selection`
- crates/inkterm-app/src/act/scroll.rs (34) - scroll lines/pages/top/bottom, prompt jumps, clear scrollback; `scroll_view`, `jump_prompt`
- crates/inkterm-app/src/act/shell.rs (76) - clear buffer, export text, print; `clear_buffer`, `export_text`, `print_buffer`
- crates/inkterm-app/src/act/view.rs (150) - zoom, fullscreen, theme, lamp/cursor look switches; `toggle_lamp`, `cycle_lamp_model`, `zoom_step`
- crates/inkterm-app/src/act/workspace.rs (72) - tab, split, focus, resize, zoom, close actions; `act_workspace`
- crates/inkterm-app/src/layout/mod.rs (45) - layout module root; `min_pane_size`
- crates/inkterm-app/src/layout/geom.rs (175) - axes, directions, device-pixel rects; `Axis`, `Direction`, `PxRect`
- crates/inkterm-app/src/layout/model.rs (430) - headless window model: tabs, per-pane geometry and PTY sizes, hit test, tab bar cells, cwd inheritance, T-LAYOUT glue tests; `Model`, `Metrics`, `Relayout`, `TabHit`, `inherit_cwd`
- crates/inkterm-app/src/layout/tree.rs (562) - n-ary split tree with ratios (FR-SPL-1); `PaneId`, `Node`, `Split`, `Divider`, `DividerId`
- crates/inkterm-app/src/layout/tab.rs (514) - one tab: tree, focus, zoom, layout to rects; `TabId`, `Viewport`, `PaneRect`
- crates/inkterm-app/src/layout/window.rs (383) - windows, tabs, workspace data model; `WindowId`, `Window`, `TabBarMode`, `Frame`
- crates/inkterm-app/src/layout/session.rs (411) - session restore (FR-WIN-2); `Session`, `WindowState`, `TabState`, `NodeState`, `PaneState`, `Restored`
- crates/inkterm-app/src/layout/tests.rs (954) - layout unit tests
- crates/inkterm-app/src/win/mod.rs (747) - one window: surface, renderer, geometry, chrome state, panes; `Win`, `MapWorker`, `Bench`, `show_banner`, `replaces_notice`
- crates/inkterm-app/src/win/panes.rs (734) - parked pane slots, `with_pane` (loads a pane into the working fields), focus, new tab / split / close / select tab, relayout; `Slot`, `rid`
- crates/inkterm-app/src/win/events.rs (130) - terminal events of every pane (title, bell, child exit); `Outcome`
- crates/inkterm-app/src/win/tabbar.rs - collects the chrome layer: tab bar spec, then quick bar, search pill, banner; `chrome`, `chrome_metrics`, `px_rect` (P9)
- crates/inkterm-app/src/win/quickbar.rs - quick bar (SPEC 3.9) window state, icon state, click actions; `Overlays`, `quick_press`, `quick_hover`, `next_style` (P9)
- crates/inkterm-app/src/win/banner.rs - banner / link tip from `pane.notice` and the per-pane search pill glue (press, hover); `banner_kind`, `link_tip`, `pill_press` (P9)
- crates/inkterm-app/src/win/frame.rs (594) - frame production: snapshot -> rows, skin step, present; `update_content`, `refresh_marks`, `skin_deadline`
- crates/inkterm-app/src/win/input.rs (686) - keyboard, mouse, wheel, pointer icon, lamp carry follow; `update_link_hover`, `carry_follow`, `end_carry`
- crates/inkterm-app/src/win/config.rs (190) - live config application to a running window; `apply_options`, `apply_look_options`
- crates/inkterm-app/src/win/ime.rs (45) - input method preedit/commit; `ime_preedit_sel`, `ime_enabled`, `ime_commit`
- crates/inkterm-app/src/pane.rs (114) - per-pane state: terminal, snapshot, selection, search, mouse, links; `Pane`, `Mouse`
- crates/inkterm-app/src/convert.rs (668) - terminal snapshot -> render cell model (SPEC 5.6 Collect); `ColorPolicy`, `convert_cell`, `row_into`
- crates/inkterm-app/src/carry.rs (501) - lamp carry gesture/routing state machine (3.3.1); `CarryState`, `PressRoute`, `KeyRoute`, `Gesture`
- crates/inkterm-app/src/select.rs (99) - selection gestures, click counting, autoscroll; `Clicks`, `press`, `kind_for`
- crates/inkterm-app/src/search.rs (213) - search overlay state, match -> viewport marks; `SearchUi` (`count_text`, `pill`), `push_marks`, `push_viewport`
- crates/inkterm-app/src/paste.rs (314) - paste and drag-and-drop plan/confirmation (FR-IN-4/6, SEC-3); `Plan`, `Reason`, `Confirm`
- crates/inkterm-app/src/export.rs (285) - Export Text (FR-MENU-4); `render_text`, `buffer_rows`, `write_atomic`
- crates/inkterm-app/src/print.rs (63) - Print through the macOS print panel; `print_text`, `PrintOutcome`
- crates/inkterm-app/src/close.rs (237) - close confirmations (FR-PTY-5): programs running per scope behind `ProcTable`, one dialog text, `general.confirm_close_running`; `Scope`, `running`, `aggregate`, `decide`, `confirm`, `texts`
- crates/inkterm-app/src/session_glue.rs (514) - session save/restore glue (FR-WIN-2): debounced writer, snapshot of the windows, restored pane folder, frame clamping; `Saver`, `capture`, `load_restored`, `restore_cwd`, `clamp_frame`, `apply_frame`
- crates/inkterm-app/src/macos.rs (170) - small AppKit calls: beep, press-and-hold, confirm dialogs, open link, process name and cwd; `beep`, `confirm_paste`, `open_link`
- crates/inkterm-app/src/a11y.rs (65) - Reduce motion / Increase contrast observer; `DisplayOptions`, `Observer`
- crates/inkterm-app/src/secure_input.rs (395) - Secure Keyboard Entry (FR-IN-7, SEC-9); `Backend`, `Carbon`, `system_enabled`
- crates/inkterm-app/src/logging.rs (237) - file logging for `tracing`, `~/Library/Logs/Inkterm/`; `open_log`, `FileSubscriber`, `parse_level`
- crates/inkterm-app/proptest-regressions/ - saved proptest seeds (untracked, generated)

### inkterm-config (schema, parse, keys, live reload)

- crates/inkterm-config/src/lib.rs (75) - crate root and default-file round-trip tests
- crates/inkterm-config/src/schema.rs (1400) - typed schema of SPEC 7, one struct per table, defaults; `Config`, `Color`, `ConfVal`, `Val`, `Kind`
- crates/inkterm-config/src/parse.rs (914) - TOML -> validated `Config` with located warnings; `load_file`, `load_or_default`, `parse`, `Loaded`, `LoadResult`
- crates/inkterm-config/src/keys.rs (580) - key chords, `Action` list (SPEC 6), default bindings; `Chord`, `Action` (L252), `default_bindings` (L363), `list_actions` (L458)
- crates/inkterm-config/src/profile.rs (134) - profiles as override sets; `Profile`, `Resolved`, `resolve`, `profile_names`
- crates/inkterm-config/src/diag.rs (209) - diagnostics with file/line/column; `Diagnostic`, `Severity`, `LineIndex`
- crates/inkterm-config/src/path.rs (103) - config file location and default-file creation; `default_config_path`, `create_default_file`
- crates/inkterm-config/src/template.rs (169) - commented default config generated from the schema; `default_config_toml`
- crates/inkterm-config/src/watch.rs (252) - watcher thread, reload 200 ms after last change; `ConfigWatcher`, `Msg`

### inkterm-input (pure key/mouse encoders)

- crates/inkterm-input/src/lib.rs (39) - crate root
- crates/inkterm-input/src/key.rs (427) - input model types; `Modifiers`, `NamedKey`, `KeyEventKind`, `OptionAsMeta`, `Output`
- crates/inkterm-input/src/protocol.rs (134) - encoder selection; `KeyboardProtocol`, `KeyModes`, `KeyEncoder`, `KittyFlags`
- crates/inkterm-input/src/legacy.rs (233) - legacy xterm encoder; `LegacyEncoder`
- crates/inkterm-input/src/modify_other.rs (116) - modifyOtherKeys levels 1/2; `ModifyOtherKeysEncoder`
- crates/inkterm-input/src/kitty.rs (485) - kitty keyboard protocol, all 5 flags; `KittyEncoder`
- crates/inkterm-input/src/mouse.rs (279) - mouse reporting encoders and wheel routing; `MouseMode`, `MouseEncoding`, `encode_mouse`, `WheelAction`

### inkterm-term (terminal core wrapper over alacritty_terminal)

- crates/inkterm-term/src/lib.rs (39) - crate root
- crates/inkterm-term/src/terminal.rs (478) - public `Terminal` (spawn, headless, feed, snapshot, buffer_rows); `Terminal`, `Backend`
- crates/inkterm-term/src/engine.rs (1560) - per-pane engine: pre-parser -> vte -> handler -> Term; search, hyperlinks, clipboard; `Output`, `SearchError`
- crates/inkterm-term/src/preparse.rs (1177) - protocol layer above the VT core (SPEC 5.4); `PreParser`, `PreEvent`, `OscKind`, `DcsKind`
- crates/inkterm-term/src/handler.rs (981) - delegating handler around `Term`; `CoreState`, `StoredMark`, `HiddenPrimary`
- crates/inkterm-term/src/pane.rs (485) - PTY I/O thread, write queue; `WriteQueue`, `QueueFull`
- crates/inkterm-term/src/sys.rs (255) - login shell and child environment (FR-PTY-1/2, SEC-11); `login_shell`, `command`, `environment`
- crates/inkterm-term/src/snapshot.rs (101) - renderable pane copy; `Snapshot`, `row_text`
- crates/inkterm-term/src/types.rs (686) - public plain data types; `TermSize`, `Rgb`, `NamedColor`, `Color`, `CellFlags`, `Output`
- crates/inkterm-term/src/convert.rs (106) - core types -> crate plain types
- crates/inkterm-term/src/lines.rs (188) - line identity and generation counters; `LineTracker`, `RowMeta`
- crates/inkterm-term/src/logical.rs (202) - anchor conversion across reflow; `LogicalPos`, `SavedAnchors`
- crates/inkterm-term/src/modes.rs (139) - mode state the core lacks (kitty stack etc.); `ModeStore`
- crates/inkterm-term/src/links.rs (238) - link policy (SEC-4), URL detection, text sanitising (SEC-8); `check_link`, `url_pattern`, `sanitize_text`
- crates/inkterm-term/src/reports.rs (185) - fixed-data replies (XTGETTCAP, DECRQCRA), OSC payload parsers
- crates/inkterm-term/src/listener.rs (47) - core event listener and ordered output queue; `Listener`
- crates/inkterm-term/src/bin/esctest_harness.rs (258) - T-ESC harness binary (feature `esctest-harness`, never enabled by the app)
- crates/inkterm-term/src/tests/{mod,engine,line_identity,preparse_props,pty,ref_upstream}.rs (35/540/369/187/311/145) - internal tests (T-PRE, T-SEED, SEC, PTY, T-REF upstream)
- crates/inkterm-term/benches/snapshot.rs (63) - snapshot copy bench (T-BENCH)

### inkterm-render (wgpu/Metal renderer, lamp and ink model) - in flux (P2)

File list below is a snapshot; another agent is doing multi-pane work here (window.rs, content.rs, gpu.rs, skin.rs) and it may not compile.

- crates/inkterm-render/src/lib.rs (24) - crate root
- crates/inkterm-render/src/gpu.rs (2142) - wgpu renderer: pass A (washes + ink instances), pass B (post-process), chrome; `Gpu`, `RenderError`, `Strikes`, `Renderer::render_scene` (`FrameTiming.panes_dropped`)
- crates/inkterm-render/src/chrome.rs (~800) - chrome elements as `Chrome` items plus pure layout and hit testing: `tab_bar`/`TabBarSpec`, `search_pill`/`pill_layout`/`PillButton`/`SearchPill`, `quick_bar`/`quick_layout`/`QuickButton`/`QuickState`, `banner`, `tip`, `Metrics`, colour constants
- crates/inkterm-render/src/window.rs (137) - window-level scene: N pane sheets under one lamp plus chrome; `PaneFrame` (with per-pane `dim`), `SceneParams`, `Chrome`, `ChromeItem`
- crates/inkterm-render/src/content.rs (1428) - pass A content on the CPU, per-row instance lists; `RowInstances`, `Mark`, `MarkKind`, `Layer`, `Preedit`
- crates/inkterm-render/src/skin.rs (1229) - time-dependent skin per pane: lamp follow, crossfade, strikes; `Skin`, `PaneFocus` (window lamp, focus crossfade, `dim`), `LampTarget`, `MapJob`
- crates/inkterm-render/src/text.rs (1037) - font loading, cosmic-text shaping with fallback, rasterisation; `FontFamily`, `GlyphBitmap`, `PlacedGlyph`, `FontWeight`
- crates/inkterm-render/src/atlas.rs (404) - glyph atlas shelf allocation; `Atlas`, `GlyphKey`, `AtlasEntry`
- crates/inkterm-render/src/boxdraw.rs (814) - procedural box/block glyphs (SPEC 3.5); `is_procedural`, `Canvas`
- crates/inkterm-render/src/grid.rs (157) - render-side cell model; `GridCell`, `GridRow`, `GridCursor`, `CursorStyle`
- crates/inkterm-render/src/scene.rs (132) - screen description used by tests/prototype; `Screen`, `Cell`, `Cursor`, `CursorShape`
- crates/inkterm-render/src/fxhash.rs (67) - Fx hasher; `FxHasher`
- crates/inkterm-render/src/model/mod.rs (13) - CPU look model root
- crates/inkterm-render/src/model/lamp.rs (855) - lamp light field on the CPU (mirrors `shaders/pass_b.wgsl`); `LampPose`, `LightState`
- crates/inkterm-render/src/model/look.rs (1023) - look settings and effective values; `Theme`, `LampModel`, `BottomGates`, `ThemeKind`
- crates/inkterm-render/src/model/geometry.rs (323) - window/sheet/grid geometry in device pixels (3.2); `Geometry`, `LayoutOpts`, `Rect`
- crates/inkterm-render/src/model/ink.rs (415) - ink state with hysteresis, contrast; `InkLuma`, `Thresholds`
- crates/inkterm-render/src/model/contrast.rs (147) - T-CONTRAST gate evaluation; `GateReport`, `evaluate`
- crates/inkterm-render/src/model/palette.rs (210) - colour mapping (3.6), OKLab tone map; `ColorMode`, `TermColor`, `MappedColors`
- crates/inkterm-render/src/model/color.rs (142) - linear-light colour math, WCAG contrast; `Rgb`, `contrast`, `luminance`
- crates/inkterm-render/src/model/blink.rs (390) - cursor blink state machine (3.8); `CursorBlink`, `BlinkConfig`
- crates/inkterm-render/src/model/seed.rs (47) - stable per-glyph ink seed; `cell_seed`
- crates/inkterm-render/examples/proto/{main,window,state,headless,sample,fonts}.rs (208/441/292/240/293/76) - M0 look prototype (`just proto`)

### inkterm-audio

- crates/inkterm-audio/src/lib.rs (7) - placeholder for sound bank and mixer (SPEC 4.10, M5)

## Shaders, build, assets

- shaders/pass_a.wgsl (137) - pass A: washes (A1) and ink glyphs (A2) into offscreen linear target
- shaders/pass_b.wgsl (446) - pass B: paper, washes, lamp (`lamp_f_bottom`, `lamp_f`), tone, dither; mirrors `model/lamp.rs`
- shaders/chrome.wgsl (64) - chrome layer: rounded rects and text of tab bar / search pill (`vs_chrome`, `fs_chrome`)
- justfile - recipes: `check` (fmt-check clippy test esc deny), `fmt-check`, `clippy`, `test`, `esc`, `vttest`, `esc-lists`, `deny`, `audit`, `setup`
  - run/bundle: `run`, `bundle` (target/release/Inkterm.app), `icon`
  - shots/bench: `shots`, `shots-m1`, `shots-m2`, `shots-m2-proposals`, `proto`, `bench-cat`, `bench-proto`
- assets/macos/Info.plist, Inkterm.icns, icon.svg - app bundle metadata and icon (`just bundle`, `just icon`)
- assets/ASSETS.md - licences and sources of bundled fonts; assets/fonts/ - bundled font files
- clippy.toml, rustfmt.toml, deny.toml, Cargo.toml (workspace lints), Cargo.lock
- tests/tools/: throughput.sh; m1/ (boxdraw, colors, shell, vttest-s2-sgr); m2/ (fonts, guide, perf, reading, shell, vim); bottom/ (compare.sh, delta_e.py, mock9.sh, sample.py) - screenshot/measure helpers
- fuzz/README.md - fuzzing notes (no targets yet)

## Tests

- crates/inkterm-render/tests/t_gold.rs (595) - T-GOLD: scenes rendered headless through Metal vs `tests/golden/*.png` (27); update with `INKTERM_UPDATE_GOLDEN=1`
- crates/inkterm-render/tests/t_contrast.rs (1018) - T-CONTRAST: G1/G2 gates per cell from the model, all looks, cursor sweeps
- crates/inkterm-render/tests/model_vs_render.rs (272) - rendered paper luminance vs CPU model at cell centres
- crates/inkterm-render/tests/t_multipane.rs - multi-pane scene: split goldens, 2x2 contrast, focus crossfade and dim, chrome, 4-pane frame time; chrome goldens `tabbar_paper`, `search_pill`, `banner` (P9)
- crates/inkterm-render/tests/t_render_config.rs - config render APIs: paper/cursor/selection colour, spacing, ligatures, preedit
- crates/inkterm-render/tests/t_lamp_shape.rs (256) - bottom lamp cone shape (3.3.2), CPU model only
- crates/inkterm-config/tests/t_cfg.rs (211) - T-CFG: profiles, last-good config, live reload
- crates/inkterm-input/tests/t_key.rs (665) - legacy xterm keys, every key x modifier x mode
- crates/inkterm-input/tests/t_key_kitty.rs (1254) - kitty protocol, all flags
- crates/inkterm-input/tests/t_key_mok.rs (392) - modifyOtherKeys 1/2
- crates/inkterm-input/tests/t_mouse.rs (466) - mouse modes x encodings x events x modifiers
- crates/inkterm-term/tests/t_ref.rs (171) - T-REF own fixtures (`tests/ref/ours/*.bin`)
- crates/inkterm-term/tests/t_sec.rs (179) - T-SEC items for the core (SEC-1/2/4/6/8)
- crates/inkterm-term/tests/m3_protocols.rs (536) - OSC 52, OSC 8, URL detection through the public API
- crates/inkterm-term/tests/buffer_rows.rs (38) - `Terminal::buffer_rows` under one lock
- crates/inkterm-term/tests/feature_guard.rs (27) - `esctest-harness` feature never enabled by other crates
- crates/inkterm-term/tests/vttest.rs (122) - vttest sections 1, 2, 8 driven automatically (skips without vttest)
- tests/golden/*.png (27) - golden images: default, default_2x, style_*, daylight, plain*, ref_preset, increase_contrast, colors_*, boxdraw, wide_emoji,
  reading_mode, cursor_*, fan_*, bottom_*, carried*
- tests/esctest/known-good.txt, known-fail.txt - T-ESC lists (`just esc`, `just esc-lists`); tests/README.md - test data overview

## Docs

- SPEC.md (2016) - the specification; section index below
- docs/STACK.md (1450) - crate/API verification, versions, licences, measured lamp/contrast facts, mock match
- docs/TESTING.md (311) - suites per SPEC 10, how to run, what each covers (T-GOLD, T-LAMP, ...)
- docs/DEVIATIONS.md (115) - numbered deviations from the SPEC (D1..), status pending/approved
- docs/PARITY.md (212) - baseline behaviour parity audit vs other terminals (SEL-, KEY-, BEL- ids)
- docs/PERF.md (216) - performance measurements per milestone against SPEC 9
- docs/m0, m1, m2, m4, reference/ - screenshots and comparison images (docs/reference is partly git-ignored)

## SPEC index

Live line numbers: `rg -n '^#{2,3} ' SPEC.md` (then `Read` with offset/limit).

| Section | Topic |
|---|---|
| 1 / 1.1 / 1.2 / 1.3 | Goal, decisions already made (do not reopen), non-goals |
| 2 | Glossary |
| 3.1 / 3.2 | Visual reference; scene and layout |
| 3.3 | Lamp model (fan); 3.3.1 carry and binding conflicts; 3.3.2 bottom lamp model (default); 3.3.3 fixture |
| 3.4 / 3.5 / 3.6 / 3.7 | Paper; ink model (glyph pass); colour mapping; typography |
| 3.8 / 3.9 / 3.10 / 3.11 | Cursor; chrome; themes; animation and accessibility |
| 4.1 / 4.2 / 4.3 | Process and PTY; terminal emulation; input |
| 4.4 / 4.5 / 4.6 | Selection, clipboard, search, links; windows, tabs, splits; profiles and configuration |
| 4.7 / 4.8 / 4.9 / 4.10 / 4.11 | Shell integration; image protocols; hotkey window; sounds; menus and standard behaviour |
| 5.1 / 5.2 | Stack; workspace layout |
| 5.3 / 5.4 / 5.5 | Terminal core wrapper; pre-parser; threading model |
| 5.6 / 5.7 / 5.8 | Render pipeline (Collect, pass A, pass B); data flow; app bundle |
| 6 | Default keybindings (macOS) |
| 7 | Configuration schema |
| 8 | Security requirements (SEC-n) |
| 9 | Performance budgets |
| 10 | Test plan (T-GOLD, T-CONTRAST, T-KEY, T-ESC, T-REF, T-SEC, ...) |
| 11 | Milestones: M0 look prototype, M1 core on screen, M2 skin, M3 interaction and protocols, M4 app shell, M5 extras, M6 hardening |
| 12 | Risks and mitigations |
| 13 | Rules for the builder |
| 14 | Open questions for the owner |

## Common lookups

- Actions and default keybindings: crates/inkterm-config/src/keys.rs (`Action` enum, `default_bindings`, `list_actions`); user-facing list: `inkterm --list-actions`; SPEC 6.
- Action dispatch: crates/inkterm-app/src/act/ (mod.rs exhaustive match, then app/edit/scroll/shell/view/workspace); chord lookup in shortcuts.rs.
- Menus: menu.rs (data, accelerators, enabled state), menu_glue.rs (native install, dispatch, checks), responder.rs (Edit selectors).
- Config wiring: config schema in inkterm-config/src/schema.rs, load in parse.rs, live reload in watch.rs; app side config_bridge.rs, win/config.rs, cli.rs (flag overrides).
- IPC / open requests: instance.rs (intake, `OpenRequest`), ipc.rs (socket protocol), apple_events.rs (Launch Services); SPEC FR-CFG-6/7, SEC-7.
- Lamp model: render model/lamp.rs (CPU) and shaders/pass_b.wgsl (GPU) must stay in step; look settings in model/look.rs; skin motion in skin.rs; carry in app carry.rs.
- Goldens: crates/inkterm-render/tests/t_gold.rs and tests/golden/; update with `INKTERM_UPDATE_GOLDEN=1 cargo test -p inkterm-render --test t_gold`, review every changed PNG.
- Build and checks: `just check` (offline gate), `just bundle` (Inkterm.app), `just shots` / `shots-m2` (screenshots), `just run`; details in docs/TESTING.md.
- Terminal protocol work: inkterm-term preparse.rs (consumed sequences), engine.rs (processing, replies), handler.rs; SPEC 5.3/5.4.
