# Inkterm - repository map

Purpose: look things up here first, then `Read` only the needed range (offset/limit); use `rg` for symbols.
Keep current: any agent that adds, renames or removes a file or a key type updates its line here.
Line counts are approximate (snapshot 2026-11-17); regenerate with `wc -l`, never trust them for ranges.
Integration tests moved to `tests/it/<file>.rs` in refactor step 1; older documents cite `tests/<file>.rs`.
The app's start-up code moved from `crates/inkterm-app/src/main.rs` to `src/lib.rs` (`run`) in refactor step 2; older documents cite `main.rs`.

## Development process

1. Spec first: implementation agents implement `SPEC.md` only and report gaps; Opus decides each gap and writes it into SPEC with a D-number (`docs/DEVIATIONS.md`) before any code (SPEC 13, rule 13).
2. Definition of done per WP: SPEC acceptance met; unit and integration tests plus at least one test through the real OS path (real Carbon, NSWindow, PTY), never a self-test that bypasses it; `clippy -D warnings`, `fmt` and `cargo deny` pass; Opus reviews the diff against SPEC; visible changes get a render compared with the mock.
3. Owner test steps: start from a clean state (quit any running Inkterm; the app is single-instance), give one copy-paste command, state the expected result and how to read the log, and dry-run the steps first.
4. A runnable demo build is always kept; every owner-found regression gets a test.
5. Check crate APIs with Context7, not from memory.

Workspace: `crates/inkterm-{app,audio,config,input,render,term}`, `shaders/`, `tests/`, `docs/`, `assets/`, `fuzz/`, `tools/esctest2` (git-ignored GPL test tool).

## Crates

### inkterm-app (library `inkterm` + thin binary `inkterm`: windows, tabs, panes, menus, IPC, glue)

- crates/inkterm-app/src/lib.rs (242) - library root: the module list and `run` (logging, CLI, config load, single-instance, event loop start)
- crates/inkterm-app/src/main.rs (7) - binary entry: only `inkterm::run()` (`arch_rules` R-M1)
- crates/inkterm-app/src/app.rs (1696) - application object and winit handler; `App`, `UserEvent`, `add_win`, config/menu hookup; the event loop's wake-up is the earliest deadline of every source, `Win::mark_deadline` included
- crates/inkterm-app/src/cli.rs (944) - command line (FR-CFG-5) plus look/measurement flags; flags that set a config key go to `Options.layer` (`inkterm_config::cli`); `Options` (incl. `Options.images`, set from the config file only), `Parsed`, `Tuning`, `CursorSkin`, `OnExit`
- crates/inkterm-app/src/config_bridge.rs (957) - resolved config (file, profile, command-line layer) -> app/render options; `derive_options`, `apply_look`, `apply_lamp`, `lamp_overrides`, `tuning`, `expand_tilde`, `image_config` (`[images]` -> `ImageConfig`)
- crates/inkterm-app/src/config_bridge/precedence_tests.rs - precedence of the options through the real path (defaults < file < profile < command line): `CASES`, `fingerprint` (names every `Options` field), the golden matrix `precedence.golden` (captured, never typed; `docs/specs/refactor-step4.md` 4.3)
- crates/inkterm-app/src/hotkey.rs (761) - global hotkey of the hotkey window (FR-HK-2); `hotkeys_for` (chord -> physical keys, ISO 0x0A + ANSI 0x32, media refused), `plan`, `Registry`, `selftest` hook
- crates/inkterm-app/src/hotkey_panel.rs (1233) - hotkey window panel (FR-HK-1/3): winit NSWindow -> non-activating NSPanel class swap, display-link slide, geometry/easing (pure), `impl Win` hotkey show/hide/blur
- crates/inkterm-app/src/instance.rs (554) - single instance and open-request intake (FR-CFG-6/7, SEC-7); `OpenRequest`, `Origin`, `SpawnParams`
- crates/inkterm-app/src/ipc.rs (799) - Unix-socket single instance protocol; `NewWindow`, `Wire`, `Reply`, `parse_request`, `validate`
- crates/inkterm-app/src/notify.rs (391) - command-finished notification (FR-SH-2, D94): pure `decide` policy (threshold, attended, bundled, permission), UNUserNotificationCenter post with first-use permission, Dock bounce + banner fallback; `impl Win::command_finished`
- crates/inkterm-app/src/menu.rs (1546) - menu bar and context menu as plain data, accelerators; `ContextAction`, `item_enabled`, `accelerator`, `display_chord`
- crates/inkterm-app/src/menu_glue.rs (568) - native `muda` menu install and dispatch; `MenuPick`, `Dispatch`, `Checks`, `ContextData`, `refresh`
- crates/inkterm-app/src/responder.rs (593) - AppKit responder for `copy:` / `paste:` / `selectAll:`; `EditResponder`, `Edit`, `EditEnabled`, `Installed`
- crates/inkterm-app/src/shortcuts.rs (813) - configured bindings looked up by chord; `Shortcut`, `Fixed`, `Route`, `chord_of`, `repeats`
- crates/inkterm-app/src/keys.rs (608) - winit key/mouse events -> `inkterm-input` types (FR-IN-1/2/5); `press`, `release`, `modifiers_after`
- crates/inkterm-app/src/act/mod.rs (139) - action dispatch, one exhaustive match over `keys::Action`; `run_shortcut`, `run_fixed`
- crates/inkterm-app/src/settings/mod.rs - the Settings window (SPEC 4.13, D154..D163): `SettingsWindow` (new, show, refresh, perform_close, step_section), `Deps` (path, reload sink, wrote, open_config, play_sample, suspend_hotkey, confirm_kitty), `Inner` (control handlers: `row_changed`, `drag` with 100 ms coalescing, `commit`, shortcut recorder with a window-scoped local `NSEvent` monitor), `is_settings_window`, `kitty_alert` / `kitty_sheet`, `color_hex` (sRGB)
- crates/inkterm-app/src/settings/build.rs - the views from `inkterm_config::rows::ROWS`: `Ui`, `RowUi`, `Controls`, sidebar, banner, footer, fixed-size layout, Courier Prime from the bundled data (`mono_font`)
- crates/inkterm-app/src/settings/classes.rs - `define_class!`: `Target` (one action target), `DrawnButton` (sidebar item, colour chip; `accessibilitySelected`), `FlippedView`
- crates/inkterm-app/src/settings/logic.rs - no AppKit: `palette` + contrast, `Coalescer` (100 ms), `record` / `chord_key` (shortcut recorder rules), `Recording` (hotkey suspend/restore once)
- crates/inkterm-app/src/settings/selftest.rs - debug-only `--settings-selftest DIR` (real offscreen `NSWindow`, `sendAction`) and `--render-settings DIR` (PNG per section at 1x and 2x, error banners, kitty sheet); nothing is shown
- crates/inkterm-app/tests/it/settings_e2e.rs - runs the self-test binary on a temp config, `set_no_webkit`
- crates/inkterm-app/src/act/app.rs (127) - app actions: `open_settings` (posts the app-level request), `open_config_file`, menu actions, context menu; `menu_action`, `run_key_action`, `show_context_menu`
- crates/inkterm-app/src/act/edit.rs (245) - copy/paste/select all, clipboard, search overlay actions; `menu_edit`, `open_search`, `copy_selection`
- crates/inkterm-app/src/act/scroll.rs (34) - scroll lines/pages/top/bottom, prompt jumps, clear scrollback; `scroll_view`, `jump_prompt`
- crates/inkterm-app/src/act/shell.rs (296) - clear buffer, export text, print; select / copy command output (FR-SH-2, ends located by line id); `clear_buffer`, `export_text`, `print_buffer`, `select_output_at`, `copy_output_at`
- crates/inkterm-app/src/act/view.rs (157) - zoom, fullscreen, theme, lamp/cursor look switches; `toggle_lamp`, `cycle_lamp_model`, `zoom_step`
- crates/inkterm-app/src/act/workspace.rs (72) - tab, split, focus, resize, zoom, close actions; `act_workspace`
- crates/inkterm-app/src/layout/mod.rs (64) - layout module root; `min_pane_size`
- crates/inkterm-app/src/layout/geom.rs (175) - axes, directions, device-pixel rects; `Axis`, `Direction`, `PxRect`
- crates/inkterm-app/src/layout/model.rs (638) - headless window model: the tab store keyed by `TabId` (order and shown tab come from the window's `inkterm_workspace::Sidebar`), per-pane geometry and PTY sizes, hit test, tab bar cells, cwd inheritance, T-LAYOUT glue tests; `Model`, `Metrics`, `Relayout`, `TabHit`, `inherit_cwd`
- crates/inkterm-app/src/layout/space.rs (2319) - every operation that changes a window's tabs, through the sidebar first (spaces, tab moves, pane moves, restore); `TabNav`, `PaneDrop`, `PaneMoved`, `Replaced`, `sidebar_from_tabs`
- crates/inkterm-app/src/layout/tree.rs (562) - n-ary split tree with ratios (FR-SPL-1); `PaneId`, `Node`, `Split`, `Divider`, `DividerId`
- crates/inkterm-app/src/layout/tab.rs (514) - one tab: tree, focus, zoom, layout to rects; `TabId`, `Viewport`, `PaneRect`
- crates/inkterm-app/src/layout/window.rs (161) - window-level values: ids, tab bar mode, saved frame, tab cycling and numbering, the tabs of a restored window; `WindowId`, `StoredWindow`, `TabBarMode`, `Frame`
- crates/inkterm-app/src/layout/session.rs (552) - session restore (FR-WIN-2); `Session`, `WindowState`, `TabState`, `NodeState`, `PaneState`, `Restored`
- crates/inkterm-app/src/layout/tests.rs (956) - layout unit tests
- crates/inkterm-app/src/layout/trace_tests.rs (584) - T-R6-TRACE: a recorded pseudo-random run of the tab model of two windows, compared with `tests/data/r6/trace.txt`
- crates/inkterm-app/src/layout/session_file_tests.rs (418) - T-R6-FILE: recorded session files (`tests/data/r6/session-*.json`), what restoring them gives and what the next save writes
- crates/inkterm-app/src/win/mod.rs (923) - one window: surface, renderer, geometry, chrome state, panes; `Win` (incl. `gfx: MarkGfx`, `mark_frames`), `MapWorker`, `Bench`, `show_banner`, `replaces_notice`
- crates/inkterm-app/src/win/acquire.rs - drawable-acquire statistics of `--bench-cat` (refactor step 9): `Acquire` (`note`, `line`: the `bench-acquire:` report line with the calls of `Surface::get_current_texture`, their summed wait, p50, p99, the longest wait and the stalls), `STALL_US` (a wait of 4 ms or more is a stall)
- crates/inkterm-app/src/win/panes.rs (742) - the per-pane store `Panes` (one `Slot` per `PaneId`, one of them active), focus, new tab / split / close / select tab, relayout; `Panes`, `Slot`, `rid`
- crates/inkterm-app/src/win/pace.rs - frame pacing of an on-screen window (refactor step 9): the pure rule `step` (`Step::Draw` / `Step::Wait`: a request at least one refresh interval after the start of the last frame is drawn at once, an earlier one waits for the display link) and `Pacer` (the window's `inkterm_macos::display_link::DisplayLink`, `request`, `tick`, `drawn`, `waiting`, `counts`); used by `Win::pace_wait`, `Win::frame_tick` (`UserEvent::FrameTick`) in `win/frame.rs`
- crates/inkterm-app/src/win/events.rs (131) - terminal events of one pane of a window (title, bell, child exit, command finished); `Outcome`
- crates/inkterm-app/src/win/tabbar.rs - collects the chrome layer: tab bar spec, then quick bar, search pill, banner, weather; `chrome`, `chrome_metrics`, `px_rect` (P9)
- crates/inkterm-app/src/win/game.rs - the lamp game in a window (D339): Start, Letter blast and Break buttons while carried, `step_game` (offer, pause, beam to the renderer), `game_start`, `game_exit`, `game_place`, `game_mouse`, `game_moved`, `game_deadline`, `game_chrome` (balloons, bullets, confetti, disc-chain gun, score line, banner, game over); demo hook `INKTERM_GAME_E2E` (cargo feature `e2e-hooks`)
- crates/inkterm-app/src/win/blast.rs - the letter blast in a window (docs/specs/letter-blast.md, D404..D408): `cells_near` (which letters a click hits), `blast_start`, `blast_exit`, `blast_mouse`, `blast_moved`, `blast_fire`, `blast_ground` (the floor on the snow), `blast_frame`, `blast_changed` (after an output), `blast_drop` (home at once), `blast_chrome` (ring, blasts, title line); `games_leave` ends either game
- crates/inkterm-app/src/win/glass.rs - Break in a window (docs/specs/break-glass.md, D410..D414): `GlassWin` (`playing`, `broken`), `glass_start`, `glass_exit` (Esc), `glass_drop` (whole at once), `glass_deadline`, `glass_frame`, `glass_chrome` (the help pill after `ChromeItem::Over`)
- crates/inkterm-app/src/win/games_button.rs - the Games pill at the right end of the title strip / tab bar (docs/specs/maze-game.md, D340): `pill_rect_pt`, `games_hover_at`, `games_press` (posts `UserEvent::OpenGames`), `games_chrome`; `PILL_ROOM_PT` kept free by `tab_cells`
- crates/inkterm-app/src/win/weather.rs - the weather (`effects.weather`, docs/specs/weather.md): `Sky` (rain drops, splash spray, ripples, snow flakes; the snow layer: `packed` under `fresh`, a landed flake adds its full volume (`deposit`) and lies as a `Grain`, `settle` compacts fresh into packed (`TAU_S`, `KEEP`), 45.5 pt surface cap over 43 pt packed, each column less the layer's `relief` (`press`, `surface_max`, `packed_max`, D335, D336), thaw when the snow stops; Father Frost as a body (`meet`, `imprint`: the snow gives way under his silhouette, his prints as per-column dents, `puff` of his landing, flakes `resting` on him, `keep_out`); the snow plow as a blower and a body (`send_plow`, `drive` with inertia, `stop_for` him, heap, `blow` out of the chute as `Jet`s, snow cap, `plow_blocks` for the scheduler, `plow_chrome`; 116 x 84 pt, blade 48 pt); `step`, `chrome`, `depth` (without prints), `stand_lift` (the unlit corner's rise), `lies`, `sow`; D328, D329, D331, D332, D335), the round weather button (`button_rect`, `button_chrome`) and the clear button below it (`clear_rect`, `clear_hit`, `clear_chrome`, `sky_button`; D326), `Win::set_weather`, `Win::weather_press`, `Win::weather_hover_at`, `Win::clear_shown`, demo hook `INKTERM_SNOW_E2E` (`Win::snow_e2e` from `App::add_win_with`, sets the application's weather too, `snow_e2e_start`, frame report `e2e_finish`; cargo feature `e2e-hooks`; D334); unit tests incl. the `Stage` harness (the real `WandererDriver` on a `Sky`)
- crates/inkterm-app/src/win/weather/shots.rs - test only: `snow_captures` (env `INKTERM_SNOW_CAPTURES=<dir>`), offscreen captures of the real `Sky` with Father Frost from the real driver and the plow (grains on the half-grown and the full layer, his footing without snow, the landing with the puff, prints, flakes on him, the plow mid-drive and stopped before him, night and daylight, the full layer also on paper and as whole-width strips; contact sheets of the landing and of the plow meeting him; rain after the snow)
- crates/inkterm-app/src/win/quickbar.rs - quick bar (SPEC 3.9) window state, icon state, click actions; `Overlays`, `quick_press`, `quick_hover`, `next_style` (P9)
- crates/inkterm-app/src/win/banner.rs - banner / link tip from `pane.notice` and the per-pane search pill glue (press, hover); `banner_kind`, `link_tip`, `pill_press` (P9)
- crates/inkterm-app/src/win/frame.rs (902) - frame production: snapshot -> rows, skin step, present; `update_content`, `update_lamp` (applies `pane::lamp_plan` per visible pane, D245), `refresh_marks` (search and link marks, not the result mark), `refresh_images`, `skin_deadline` (gated by `gated_deadline`: none while occluded, a `DRAWABLE_RETRY` 250 ms retry without a drawable, D337; the weather's tick `weather_tick`, D333), `redraw` (calls `Win::mark_frame`; a mark frame keeps the frame gate open)
- crates/inkterm-app/src/win/fall.rs - clear-fall glue of the window (FR-FX-3/4/6/7/9): `fall_sync` (per-pane `fall_wanted`/`max_glyphs`, drawn-pane gate), `fall_apply` (snapshots -> triggers, `t0` = frame time), `fall_frame` (step, renderer items, land ticks, `Step`), `set_occluded`, `fall_config_changed`, `fall_motion_changed`
- crates/inkterm-app/src/win/fall_e2e.rs - debug-only hook `INKTERM_FALL_E2E` (arms the pane, reports start/end/frames to stderr) for `tests/it/fall_e2e.rs`
- crates/inkterm-app/src/fall.rs - clear-fall driver without AppKit/winit/wgpu: `FallDriver` (apply, step, set_config, set_reduced, set_pane, end_pane, end_all), `MotionPolicy` seam, `PaneGeo`, `SoundGates`, `Step`; landing-tick gates (30/s, user-caused only); unit tests T-FALL app halves
- crates/inkterm-app/src/wanderer.rs - driver of the dark corner's visitors (Father Frost and the eight of docs/specs/visitors.md; `choose`, `anybody`, `aim` / `hunt` / `call_off` for the hunter) without AppKit/winit/wgpu (FR-WAN-4/5/8, D187/D188, D319, D330): `WandererDriver` (set_switches, tick, frame(now, ctx, `Anchor`, ground), fade, end_now, deadline, `set_weather` / `body` -> `Body` (his way span, his `Outline`, his ground line, lying) for the weather; owns the `Scheduler`, the appearance's cached `Santa` and its `Raster`), `local_month` (the clock read for his season, `localtime_r`), `Ctx` (end-at-once vs fade scene keys), `Out`, `Switches`; unit tests `wan_lifecycle_*`, `wan_idle_after_end`, `wan_off_season_skips_without_frames`, `wan_frame_follows_the_anchor`, `wan_floor_stands_on_the_snow_and_eases`, `wan_is_a_body_the_weather_meets`
- crates/inkterm-app/src/volley.rs - which letters the hunter shoots at, without the window (FR-VIS-10): `pick` (letters and digits alone on the paper, three per shot, in `hunt::zone`), `Volley`, `Letter`, `State`; unit tests `volley_*`
- crates/inkterm-app/src/mark.rs - result-mark logic without AppKit/winit/wgpu (M9 WP1a, timeline rewritten in WP1e; FR-MARK-1/2/6/7, D197/D198/D239/D240): `classify` (status -> `MarkKind`), the timeline (`TOTAL` 2.0 s, `FPS` 30 frame slots, `FADE` 0.3 s smoothstep, `alpha_at`; Reduce Motion `REDUCED_TOTAL` 1.0 s: final pose 0.7 s plus the 0.3 s fade), `Gate`, `Started` (`No`, `Start`, `Pending`), `MarkDriver` (per pane: `finished` (debounce `DEBOUNCE` 0.25 s: inside the window the latest `D` waits as `Pending`, a same-kind one too), `tick` (starts the pending restart at the window end), `set_gate`, `end_now`, `active`, `deadline` (`None` when idle), `needs_frame`, `frame_drawn` (the last frame removes the box), `state`); unit tests `mark_classify`, `mark_debounce`, `mark_lifecycle`, `deadline_follows_the_frame_slots`, `reduce_motion_applies_to_the_next_mark`
- crates/inkterm-app/src/mark_pty.rs - test only, `mark_pty_real`: real PTY + real engine + `MarkDriver` on a fake clock (zsh, /bin/bash, Homebrew bash >= 4.4 and fish when installed)
- crates/inkterm-app/src/win/mark.rs - result-mark glue and drawing of the window (M9 WP1e): `MarkGfx` (one `lottie::Flattener` plus a per-pane geometry cache, `Cached`), `Win::mark_time`, `mark_layout` (`PaneBand` from the pane geometry; in the title-strip case the AppKit title is an estimate, `chars x 7.5 pt + 16 pt` centred, `y` 4..24 pt, and the traffic lights 0..78 pt, as obstacles), `mark_finished` (feeds the pane's driver from `CommandFinished`), `mark_sync` (gates end a mark at once), `mark_deadline` (the next 30 fps slot or debounce end; `None` when idle), `mark_frame` (flattens the due clip frames, at most `MARK_SLOTS` = 7 figures to `Renderer::set_figures`, draws the removal frame), `admit_mark` (the slot cap: a mark beyond it ends at once, one warning per window); debug-only hook `INKTERM_MARK_E2E` (module `mark_e2e`, cargo feature `e2e-hooks`) for `tests/it/mark_e2e.rs` and `tests/it/mark_cpu.rs`
- crates/inkterm-app/src/actor.rs - AI status actor logic without AppKit/winit/wgpu (docs/specs/ai-motion.md section 2, D348..D354): `Picker` (random without repeat, pins), `Driver` (report, step, close, deadline, view), `Ground` (placement, blank rule, smallest pane)
- crates/inkterm-app/src/win/actor.rs - actor glue of the window: `ActorGfx`, `actor_config`, `actor_status` (OSC 7501), `actor_child_exited`, `actor_frame` (gates, 4 slots per window, pixels), `actor_deadline`, `actor_in` (keeps the wanderer away); hook `INKTERM_ACTOR_E2E`
- crates/inkterm-app/src/win/wanderer.rs - visitor glue of the window: sources (key status, occlusion, hotkey window, season, input/output stamps), `wan_conditions` (unlit check at the lamp pose of the moment, raised by `Sky::stand_lift` on snow, `plow_until` from `Sky::plow_blocks`), `wan_tick`, `wan_frame` (sheet anchor right/bottom/top, his ground from `Sky::depth`, rasterise + `Renderer::set_wanderer`, then `Sky::meet` with his body), `wan_deadline` (into `App::next_deadline`), debug hook `INKTERM_WANDERER_E2E` (its value names the visitor)
- crates/inkterm-app/src/win/volley.rs - the hunter's letters in the window (FR-VIS-10, D392, D395..D398): `pick_letters`, `letters_step` (cells blanked, glyphs handed to the fall layer, their floor on the snow), `letters_home` (every way it ends), `letters_changed` (called by `update_content`), `hand_fall` (one list with the clears of `win/fall.rs`)
- crates/inkterm-app/tests/it/snow_e2e.rs - real binary hidden with `INKTERM_SNOW_E2E=4` (cargo feature `e2e-hooks`), nothing else animating: the weather alone renders at least 20 frames a second (D333; ignored; `just e2e-snow`)
- crates/inkterm-app/tests/it/wanderer_e2e.rs - real binary hidden, forced due (cargo feature `e2e-hooks`): ~24 fps for 13.1 s (315 frames), 0 frames after; the same for the raccoon and the ninja (ignored; `just e2e-wanderer`)
- crates/inkterm-app/src/lamp_pty.rs - test only (`#[cfg(test)]`), T-LAMP `lamp_pty_real` (D245): real PTY running `/bin/sh` through the real engine, the lamp classifier (`pane::lamp_stamp`, `skin::cursor_transition`) at each quiet point
- crates/inkterm-app/src/win/lamp_e2e.rs - debug-only lamp follow hook `INKTERM_LAMP_E2E` (`basic`, `hidden` scenarios): reports non-slide lamp moves to stderr, drives pane and tab switches; not compiled into release builds
- crates/inkterm-app/tests/it/lamp_e2e.rs (242) - T-LAMP real binary hidden (D245): `enter_slides_clear_and_pane_switch_crossfade`, `hidden_tab_output_then_switch_does_not_sweep` (ignored; `just e2e-lamp`)
- crates/inkterm-app/tests/it/wanderer_cpu.rs - T-BENCH `wan_cpu`: release binary hidden with the hook minus a no-hook baseline, 5 rounds, median of user+sys CPU over the 13.1 s appearance vs the D192 budgets (12% over the appearance, 1.5% over 60 s hard) (ignored; `just bench-wanderer [visitor]`)
- crates/inkterm-app/tests/it/mark_e2e.rs - T-MARK `mark_idle`: real binary hidden (cargo feature `e2e-hooks`, hook `INKTERM_MARK_E2E`), a shell prints OSC 133 `D;0` then `D;1`: each mark about 2.0 s with 40..61 drawn frames, at most the removal frame after the last end (ignored; `just e2e-mark`)
- crates/inkterm-app/tests/it/mark_cpu.rs - T-BENCH `mark_cost` (FR-MARK-9, D241): release binary hidden with one OK mark minus a no-mark baseline, 5 rounds, median of user+sys CPU against 150 ms (ignored; `just bench-mark`)
- crates/inkterm-app/tests/it/actor_e2e.rs - T-ACT: real binary hidden, a shell reports states with OSC 7501: episodes in order, a pin, the switch, no frame after the last end (ignored; `just e2e-actor`)
- crates/inkterm-app/tests/it/actor_cpu.rs - T-BENCH `actor_cpu`: release binary hidden, CPU while a clip loops minus a baseline, step median <= 0.50 ms (ignored; `just bench-actor`)
- crates/inkterm-app/tests/it/hook_guard.rs - a default build has no trace of the e2e hook strings, wanderer, snow (`INKTERM_SNOW_E2E`), mark (`INKTERM_MARK_E2E`) and sidebar (`INKTERM_SIDEBAR_E2E`, `INKTERM_SIDEBAR_E2E_SPAN`, `script:bench64`) (`just test`; `just wanderer-hook-guard` for release)
- crates/inkterm-app/tests/it/lib_api.rs - the library `inkterm` is reachable from the integration tests (`inkterm::run` named, never called)
- docs/specs/sidebar-program-status.md (D359..D366) - a program's state in the sidebar and Cmd+J: `inkterm-workspace/src/status.rs` (`ProgramState`, `Mark`), `sidebar.rs` (`Attention`, the pill), test `t_sb_program`; drawing in `inkterm-render/src/chrome_sidebar.rs` (`program_mark`); app side `win/actor.rs` (`sidebar_state`), `win/sidebar_glue.rs` (motion steps), `win/remote_glue.rs` (`want_mirror`), `app.rs` (`go_to_waiting`)
- docs/specs/lamp-points.md (D367..D370) - the lamp leans to the session that waits: `crates/inkterm-app/src/point.rs` (`Point`, window-free motion), `src/win/point.rs` (`Pointing`, `step_point`, `point_deadline`, `point_beam`), `Sidebar::longest_waiting`, `lamp::Beam`
- docs/specs/ready-themes.md (D371..D382) - the ready-made themes: `crates/inkterm-render/src/model/ready.rs` (`ReadyTheme`, `Effect`), `ready_table.rs` (`READY`), pictures in `picture.rs` and `inkterm-app/src/win/picture.rs`, `Look::background` (`Background`, `Shade`), the text mask in `content.rs`, `palette.rs` (`Inks`), `Look::ready`, `light_rgb` in `shaders/lamp_common.wgsl`, effects in `shaders/pass_b.wgsl`; render test `ready_themes_draw_and_their_effects_are_sparse` in `tests/it/t_gold.rs`
- docs/specs/visitors.md (D383..D398) - the visitors of the dark corner: `crates/inkterm-render/src/visitor.rs` (`Visitor`, `Frame`, `draws`, `outline`), `visitor/kit.rs` (pen, paths, letters), `visitor/figures/*.rs` (one per figure), `visitor/hunt.rs` (the hunter's shots and where each letter is, pure), tests `visitor/tests.rs` (vectors of the mock-up in `tests/data/visitors.json`) and `tests/it/t_visitor.rs` (goldens, `just bench-visitors`), `[visitors]` in `schema.rs`; who comes is decided in `crates/inkterm-app/src/wanderer.rs` (`WandererDriver::choose`), which letters the hunter shoots in `crates/inkterm-app/src/volley.rs`.
- docs/specs/letter-blast.md (D404..D408) - the letter blast, the second game of the carried lamp: `crates/inkterm-app/src/blast.rs`, `win/blast.rs`, both pills in `game.rs` (`offer_rects`); test `window_e2e::hidden_a_letter_blast_drops_letters_and_escape_sends_them_home`.
- docs/specs/break-glass.md (D410..D414) - Break, the third choice of the carried lamp: `crates/inkterm-app/src/glass.rs`, `win/glass.rs`, `crates/inkterm-render/src/glass.rs`, `shaders/glass.wgsl`; tests `glass::tests`, `t_glass`, `window_e2e::hidden_a_broken_window_comes_to_rest_and_escape_repairs_it`.
- docs/specs/sidebar-side.md (D460..D462) - the sidebar at the left or the right window edge: `Side` (`inkterm-workspace/src/config.rs`), `SidebarView::move_right` (`view.rs`), `Viewport::sidebar_side` and `Model::sidebar_insets_pt` (`inkterm-app/src/layout/`), `SidebarSpec::right` (`inkterm-render/src/chrome_sidebar.rs`)
- docs/specs/hosts.md (D415..D458) - hosts and gateways: one-click `ssh` through jump and PAM servers, one saved login, the commands behind them typed, codes and passwords asked in a window; passwords in the Keychain behind the helper `inkterm-askpass`: `inkterm-config/src/hosts.rs` (`hosts.toml`: `Hosts`, `Login`, `Gateway`, `Step`, `Next`, `Host`, edits that keep comments), `inkterm-core/src/hosts/` (`connect.rs` the way as a `Plan`, generated config and `item_head`, `auto.rs` the typed part `Auto` with `auto/tests.rs`, `ask.rs` what a question wants, `list.rs` groups and search, `panel.rs` rows and keys), `inkterm-render/src/chrome_sidebar/hosts.rs` (drawing), `inkterm-app/src/hosts/` (`mod.rs` `Hub`, `HostEvent`; `folder.rs` connect folder, marks and holds; `helper.rs` calls to the helper; `run.rs` a connection until its host is reached; `form.rs` the forms' rules with `form/tests.rs`), `src/app/{hosts,host_form,host_ask}.rs`, `src/settings/host_form.rs` (`FormWindow`), `src/win/{hosts,host_auto,hosts_panel}.rs`; test `tests/it/hosts_e2e.rs` (`just e2e-hosts`)
- crates/inkterm-app/src/win/sidebar_e2e.rs - `e2e-hooks` only: the gallery hook `INKTERM_SIDEBAR_E2E=rows|hover` (scripted two-workspace model for the render check) and the scripted scenarios `script:status|status2|idle|move|cpu|bench64` (steps after the first output through the real action dispatch / PTY, `sidebar e2e: ...` lines on stderr: rows, counters of a span, the tab move); called from `win/frame.rs`
- crates/inkterm-app/src/sidebar_pty.rs - test only, T-SB-PTY `sidebar_pty_real`: real PTY + real engine feeding `inkterm_workspace::Sidebar` (zsh, /bin/bash, Homebrew bash >= 4.4 and fish when installed; marks on and off)
- crates/inkterm-app/src/sidebar_record_tests.rs - test only, T-R7-REC (refactor step 7): recordings of the sidebar's focus-mode key routes (from `winit` keys, through `win::sidebar_focus::focus_route`), of the name a committed rename stores and of the row double-click rule, compared with `tests/data/r7/*.txt`
- crates/inkterm-app/tests/it/sidebar_e2e.rs - T-SB-E2E: real binary hidden with the sidebar hook: statuses and elapsed from real zsh PTYs, two and three workspaces, idle 0 frames shown / no view built hidden, a child keeps its pid across a tab move to another window (ignored; `just e2e-sidebar`)
- crates/inkterm-app/src/win/wake_e2e.rs - `e2e-hooks` only: the wake probe `INKTERM_WAKE_E2E=two-windows` (refactor step 3): opens a second window, types an echo loop into the first window's shell and counts per window for 5 s the pane wakeups it was served (`Win::on_pane_wakeup`), its `RedrawRequested` events and its frames; `wake e2e: ...` lines on stderr; driven by `App::wake_poll`
- crates/inkterm-app/src/win/window_e2e.rs - `e2e-hooks` only: the real-window probe `INKTERM_WINDOW_E2E=<scenario>` (bugfix-1 section 4): a script of actions, typed bytes and AppKit mouse / key events against the first window, one `window e2e:` report line per report step; `Probe`, `Step`, `Spot`, `Key`, `session_run`; delivery through the application queue (window on screen) or straight to the content view and first responder (hidden)
- crates/inkterm-app/src/win/key_e2e.rs - `e2e-hooks` only: the key-mark probe `INKTERM_KEY_E2E=split` (refactor step 3): splits the first window, gives its first pane the focus again, types one `a` with `keyDown:` / `keyUp:` on the content view from an `NSTimer` (the step 0 latency harness path), counts the snapshot marks `App::window_event` gives each pane (`note_mark`) and prints `key e2e: focused_marks=<n> other_marks=<n>` on stderr; driven by `App::key_poll`
- crates/inkterm-app/tests/it/wake_e2e.rs - T-WAKE: real binary hidden with the wake hook, two windows, an echo loop in one window's real `/bin/sh`: the busy window is served at least 20 wakeups; the idle window is served 0; T-KEY: a real key (`keyDown:` on the content view, hook `INKTERM_KEY_E2E=split`) in a window with two panes marks only the focused pane (ignored; `just e2e-wake`)
- crates/inkterm-app/tests/it/window_e2e.rs - T-WIN: real binary with the window hook; `hidden_*` (hidden window) and `visible_*` (window on an unlocked screen, `CI_VISIBLE=1`) regression tests of bugfix-1; `just e2e-window`
- crates/inkterm-app/tests/it/sidebar_cpu.rs - T-BENCH `sb_cpu`, `sb_mem`, `sb_mem64`: release binary hidden, sidebar shown vs hidden CPU / frames / footprint, 64 panes per window (ignored; `just bench-sidebar`)
- crates/inkterm-app/tests/it/fall_e2e.rs - real binary hidden (`--bench-hidden`), real PTY `clear`: a fall ran, ended in ~2.6 s, 0 frames after (ignored; `just e2e-fall`)
- crates/inkterm-app/src/win/input.rs (996) - keyboard, mouse, wheel, pointer icon, lamp carry follow and eased return; `update_link_hover`, `carry_follow`, `return_lamp` (calls `Pane::lamp_returned`, D245), `end_carry`
- crates/inkterm-app/src/win/config.rs (193) - live config application to a running window; `apply_options`, `apply_look_options`; `runtime_overrides` / `clear_runtime_override` (Cmd+L and lamp-step overrides vs the file, FR-SET-4)
- crates/inkterm-app/src/win/ime.rs (551) - input method preedit/commit; `ime_preedit_sel`, `ime_enabled`, `ime_commit`
- crates/inkterm-app/src/pane.rs (309) - per-pane state: terminal, snapshot, selection, search, mouse, links, reusable `images` Vec of `RenderImage` (filled by `convert::images_into`), result-mark driver, lamp follow state `lamp_track` (last `CursorStamp`) and `lamp_reset` (set on show, focus and reflow); `Pane` (`lamp_returned`: the eased carry return stores its stamp and drops a pending reset), `Mouse`, `lamp_stamp` (snapshot + row -> `CursorStamp`), `LampPlan` (`Idle`, `Wait`, `Place`, `Remember`, `Move`) and the pure per-frame decision `lamp_plan` (SPEC 3.3, D245); `lamp_tests` module (reset with a hidden cursor, carry return clearing a reset, out-of-view and reveal cases)
- crates/inkterm-app/src/convert.rs (962) - terminal snapshot -> render cell model (SPEC 5.6 Collect); `ColorPolicy`, `convert_cell`, `row_into`; `images_into(snap, cell, out)` (snapshot placements -> `RenderImage`, WP9; explicit spans re-measured with the live cell size, D97)
- crates/inkterm-app/src/image_e2e.rs (396) - WP9 end-to-end image tests through a real PTY: kitty, sixel, scrolled image, disabled images, memory limit
- crates/inkterm-app/src/game.rs - the lamp game's simulation (docs/specs/lamp-game.md, D339), window-free: `Game` (`Phase` Off/Offer/Play/Over, `step`, `aim_at`, `beam`, `needs_frames`, `button_at`), balloons, bullets, confetti, `speed_factor`, `spawn_gap`, `level_of`, `offer_rects`, `again_rect`; unit tests
- crates/inkterm-app/src/blast.rs - the letter blast's motion (docs/specs/letter-blast.md), window-free: `Blast` (`fire`, `hold_step`, `step`, `exit`, `follow`), `Letter`, `Ground` (the floor per 5 pt column), `Boom`; unit tests
- crates/inkterm-app/src/glass.rs - the broken window's cracks and motion (docs/specs/break-glass.md), window-free: `Pane` (`new`, `step`, `repair`, `moving`, `done`, `front`, `poses`, `dust`, `mesh`), `cut`, `Body` (rigid pieces: `fly`, `settle`, `lie_down`, `shatter`), `Splinter`; unit tests, `cost` (release)
- crates/inkterm-app/src/maze.rs - the maze game's logic (docs/specs/maze-game.md, D340), window-free: `size_of`, `exit_light`, `map_shown`, `Maze` (seeded DFS carving, `wall`, `texels`, `exit`), `Play` (`step`, `look`, timer, exit), `Held`, `Progress` (`games.json`, `load` clamps, `save` via `write_atomic`), `clock`; unit tests
- crates/inkterm-app/src/games_win.rs - the Games window (D340-D342): own winit window, `Gpu`, surface and display link; screens Levels / Play / Done, pause on blur or hide, keys and drag, overlay layout and painting, `shot`, `progress_path`, `shot_path`; demo hook `INKTERM_MAZE_E2E=<level>[:<yaw>]` (cargo feature `e2e-hooks`)
- crates/inkterm-app/src/carry.rs (501) - lamp carry gesture/routing state machine (3.3.1); `CarryState`, `PressRoute`, `KeyRoute`, `Gesture`
- crates/inkterm-app/src/select.rs (99) - selection gestures, click counting, autoscroll; `Clicks`, `press`, `kind_for`
- crates/inkterm-app/src/search.rs (235) - search overlay state, match -> viewport marks; `SearchUi` (`count_text`, `pill`), `push_marks`, `push_viewport`
- crates/inkterm-app/src/paste.rs (314) - paste and drag-and-drop plan/confirmation (FR-IN-4/6, SEC-3); `Plan`, `Reason`, `Confirm`
- crates/inkterm-app/src/export.rs (290) - Export Text (FR-MENU-4); `render_text`, `buffer_rows`, `write_atomic`
- crates/inkterm-app/src/print.rs (63) - Print through the macOS print panel; `print_text`, `PrintOutcome`
- crates/inkterm-app/src/close.rs (319) - close confirmations (FR-PTY-5): programs running per scope behind `ProcTable`, one dialog text, `general.confirm_close_running`; `Scope`, `running`, `aggregate`, `decide`, `confirm`, `texts`
- crates/inkterm-app/src/session_glue.rs (514) - session save/restore glue (FR-WIN-2): debounced writer, snapshot of the windows, restored pane folder, frame clamping; `Saver`, `capture`, `load_restored`, `restore_cwd`, `clamp_frame`, `apply_frame`
- crates/inkterm-app/src/mux_link.rs (929) - the GUI's link to the session server (`docs/specs/session-server.md`): mode choice, connect on a thread, `Model.Get` sorting into attach / ended / cold rows, cold resume (D-SS-86), lost-server recovery (D-SS-5), the older-server prompt and restart (D-SS-88); `Link`, `Outcome`, `Plan`, `ModelState`, `choose`, `spawn_terminal`, `end_all_sessions`, `freeze`
- crates/inkterm-app/src/win/remote_glue.rs (198) - server pane events in a window: status, exit, the resume notice; `notice_text`
- crates/inkterm-app/src/claude_hooks.rs (931) - Enable / Remove Claude resume (D-SS-63, D-SS-87): span-keeping edit of `~/.claude/settings.json`, backup, the `inkterm-note` shim copy, the launch refresh; `State`, `enable`, `remove`, `settings_action`, `refresh_installed_shim`
- crates/inkterm-app/src/links.rs - opens a checked link (SEC-4) with `/usr/bin/open`, no AppKit call: `OPEN_PROGRAM`, `open_link_args`, `open_link` (in `macos.rs` until refactor step 8)
- crates/inkterm-app/src/a11y.rs (80) - Reduce motion / Increase contrast observer; `DisplayOptions`, `Observer`, `SystemMotion` (the production `MotionPolicy` of the letter fall)
- crates/inkterm-app/src/sound.rs (488) - sound wiring (FR-SND): `Sounds` (one lazily created engine per app, `configure` on start/reload, `set_secure` mute, `key`, `bell`), `Player` trait (fake in tests), `SoundConfig`, `kind_for_key` (user key -> `SoundKind`: Cmd/Ctrl/nav/F-keys silent); fed by `win/input.rs` (user key presses) and `Win::bell`
- crates/inkterm-app/src/logging.rs (237) - file logging for `tracing`, `~/Library/Logs/Inkterm/`; `open_log`, `FileSubscriber`, `parse_level`
- crates/inkterm-app/proptest-regressions/ - saved proptest seeds (untracked, generated)

### inkterm-core (app core without I/O: pure decisions, tested headless; refactor step 7)

- crates/inkterm-core/src/lib.rs - crate root; `#![forbid(unsafe_code)]`; the dependency rules are `arch_rules` R-F2 and R-7 in `inkterm-app`
- crates/inkterm-core/src/sidebar/mod.rs - the sidebar's decisions: the four modules below
- crates/inkterm-core/src/sidebar/drop.rs - where a dragged sidebar row lands (FR-SB-10, D283): `locate`, `resolve`, `Dragged`, `DropTarget`, `Located`, `Site` (was `inkterm-app/src/layout/sidebar_drop.rs`)
- crates/inkterm-core/src/sidebar/keys.rs - the sidebar's keys (FR-SB-11, D286, D287): workspace chords, Cmd+B, the focus mode (`Logical`, `Named`, `focus_key`, `route_in_focus`, `commit_focus_key`, `step`, `NavRow`, `FocusKey`, `FocusRoute`), `reveal_scroll` (was `inkterm-app/src/sidebar_keys.rs`)
- crates/inkterm-core/src/sidebar/menu.rs - the sidebar's context menus as plain data (FR-SB-8, D284): `Verb`, `Cmd`, `Facts`, `facts_for`, `Entry`, `entries`, `menu_id`, `decode`; the `muda` menu is built in `inkterm-app/src/menu_glue.rs` (`sidebar_menu_native`) (was `inkterm-app/src/sidebar_menu.rs`)
- crates/inkterm-core/src/sidebar/rename.rs - the inline rename of a sidebar row (FR-SB-9, D-SB-w): `label_rect`, `reveal_scroll`, `committed_name`, `Open`, `Now`, `Cancel`, `cancel_reason`, `commit_applies`, `is_row_double`, `DOUBLE_CLICK` (was `inkterm-app/src/sidebar_rename.rs`)

### inkterm-macos (macOS platform glue: AppKit and Objective-C calls with their `unsafe` code; refactor step 8)

- crates/inkterm-macos/src/lib.rs - crate root; the dependency rules are `arch_rules` R-F3 in `inkterm-app`
- crates/inkterm-macos/src/apple_events.rs - Launch Services entry points: open-document, reopen, get-URL and quit Apple Events, the Finder services; `Request`, `Target`, `QuitHook`, `install`, `folder_requests`, `deliver` (was `inkterm-app/src/apple_events.rs`)
- crates/inkterm-macos/src/display_link.rs - display-link shim (refactor step 9): `DisplayLink` (the `CADisplayLink` of an `NSWindow`, macOS 14; created stopped, `set_running`, `interval`, `in_live_resize`; each tick calls a closure on the main thread), `interval_of`, `FALLBACK_INTERVAL`
- crates/inkterm-macos/src/dock.rs - Dock icon click and Dock menu (D-APP-REOPEN-1): `reopen_action`, `WinInfo`, `DockWindow`, `set_windows`, `signature`, `install` (adds two methods to winit's delegate class) (was `inkterm-app/src/dock.rs`)
- crates/inkterm-macos/src/macos.rs - small AppKit and process calls: beep, press-and-hold, confirm dialogs, the Dock badge, process name and cwd; `beep`, `confirm_paste`, `paste_sheet`, `process_name` (was `inkterm-app/src/macos.rs`)
- crates/inkterm-macos/src/registry.rs - private: the one main-thread registry, the state AppKit callbacks reach, one slot per former `thread_local!` static of `apple_events.rs` and `dock.rs`; `Registry`, `with` (was `inkterm-app/src/registry.rs`)
- crates/inkterm-macos/src/secure_input.rs - Secure Keyboard Entry (FR-IN-7, SEC-9); `Backend`, `Carbon`, `SecureInput`, `track`, `system_enabled` (was `inkterm-app/src/secure_input.rs`)
- crates/inkterm-macos/src/titlebar.rs - the title-bar band of a window with content under a transparent title bar (bugfix-1 section 8): `claim_presses` (the content view answers NO to `mouseDownCanMoveWindow`), `drag` (the system window drag from the current left press), `DoubleClickAction`, `action_from`, `double_click_action` (`AppleActionOnDoubleClick`), `run`, `double_click_interval`, `set_title_shown`, `title_shown`

### inkterm-config (schema, parse, keys, live reload)

- crates/inkterm-config/src/lib.rs (82) - crate root and default-file round-trip tests
- crates/inkterm-config/src/schema.rs (1400) - typed schema of SPEC 7, one struct per table, defaults; `Config`, `Color`, `ConfVal`, `Val`, `Kind`
- crates/inkterm-config/src/parse.rs (914) - TOML -> validated `Config` with located warnings; `load_file`, `load_or_default`, `parse`, `Loaded`, `LoadResult`
- crates/inkterm-config/src/keys.rs (580) - key chords, `Action` list (SPEC 6), default bindings; `Chord`, `Action` (L252), `default_bindings` (L363), `list_actions` (L458)
- crates/inkterm-config/src/profile.rs (134) - profiles as override sets; `Profile`, `Resolved`, `resolve`, `profile_names`
- crates/inkterm-config/src/cli.rs - the command line as the last layer of the settings table: `FLAGS` (flag -> key, how the value is read), `Take`, `Flag`, `CliLayer` (`take`, `pins`, `keys`, `apply`), `Config::resolve_layered`
- crates/inkterm-config/src/diag.rs (209) - diagnostics with file/line/column; `Diagnostic`, `Severity`, `LineIndex`
- crates/inkterm-config/src/path.rs (103) - config file location and default-file creation; `default_config_path`, `create_default_file`
- crates/inkterm-config/src/template.rs (169) - commented default config generated from the schema; `default_config_toml`
- crates/inkterm-config/src/watch.rs (290) - watcher thread, reload 200 ms after last change; `ConfigWatcher` (`note_written` / `note()` -> `WatchNote`: the Settings window's own write is skipped), `Msg`
- crates/inkterm-config/src/edit.rs - format-preserving edits of config text with `toml_edit` (FR-SET-3, D156): `set_key` (existing value spliced over its span; new key in the table's own form: header, inline, dotted; missing table appended as `[a.b]`), `remove_key` (own line only, doc comment stays), `has_key`, `value_text`; `EditError`
- crates/inkterm-config/src/rows.rs - the Settings row table (FR-SET-2, D155): `ROWS` (key, label, hint, control, dims-with), `Section`, `Control`, `Slider`, `Dep`, `FILE_ONLY`, `rows_of`, `row_for`; the window and test `set_every_key_is_placed` read this one table
- crates/inkterm-config/src/store.rs - safe write of the config file (FR-SET-3, D157): `check` (read-only, uchg/schg, non-regular, >1 MiB, nlink>1, foreign owner), `probe`, `resolve` (symlinks), `save` (re-read, temp file 0600 `O_EXCL` in the target's directory, fsync, `fstat` re-check x3, rename, dir fsync), `restore`; `Change`, `Refusal`, `SaveError`, `Hooks` (test injection), `Policy` (uid is a parameter: no unsafe)
- crates/inkterm-config/src/settings.rs - the Settings model without AppKit (FR-SET-3..5): `Settings` (`apply` = one change to file and reload sink, `refresh`, `revert`, `row` -> `RowView`, `editable`), `Snapshot`, `Access` (Open / Refused / Syntax / Schema), `Banner`, `Notes` + `effective_note`, `typed_number`, `stepped`, `validate_schemes`, `hex_srgb`, `theme_default`

### inkterm-input (pure key/mouse encoders)

- crates/inkterm-input/src/lib.rs (39) - crate root
- crates/inkterm-input/src/key.rs (427) - input model types; `Modifiers`, `NamedKey`, `KeyEventKind`, `OptionAsMeta`, `Output`
- crates/inkterm-input/src/protocol.rs (134) - encoder selection; `KeyboardProtocol`, `KeyModes`, `KeyEncoder`, `KittyFlags`
- crates/inkterm-input/src/legacy.rs (233) - legacy xterm encoder; `LegacyEncoder`
- crates/inkterm-input/src/modify_other.rs (116) - modifyOtherKeys levels 1/2; `ModifyOtherKeysEncoder`
- crates/inkterm-input/src/kitty.rs (485) - kitty keyboard protocol, all 5 flags; `KittyEncoder`
- crates/inkterm-input/src/mouse.rs (279) - mouse reporting encoders and wheel routing; `MouseMode`, `MouseEncoding`, `encode_mouse`, `WheelAction`

### inkterm-term (terminal core wrapper over alacritty_terminal)

- crates/inkterm-term/src/lib.rs (41) - crate root
- crates/inkterm-term/src/images/mod.rs (110) - image layer root (pure, WP3); `resolve_crop`, `resolve_span`
- crates/inkterm-term/src/images/limits.rs (110) - `[images]` limits and error type; `ImageLimits`, `ImageError`
- crates/inkterm-term/src/images/kitty.rs (787) - kitty graphics parser, chunks, zlib cap, SEC-5 file media, replies; `Assembler`, `Command`, `Control`, `Reply`, `DeleteTarget`
- crates/inkterm-term/src/images/iterm.rs (304) - OSC 1337 File/MultipartFile streaming parser; `Assembler`, `FileStream`, `FileArgs`, `Dim`
- crates/inkterm-term/src/images/sixel.rs (395) - own sixel decoder (registers, HLS/RGB, raster attrs, aspect); `SixelDecoder`
- crates/inkterm-term/src/images/decode.rs (388) - PNG/JPEG/GIF/WebP/BMP decode under header limits, base64 stream, 2-thread pool with 2 s timeout; `decode_encoded`, `DecodePool`
- crates/inkterm-term/src/images/store.rs (448) - per-pane images + placements (line id + column), LRU, delete ops; `ImageStore`, `Placement`, `DeleteSpec`
- crates/inkterm-term/src/image_engine.rs (1075) - images in the engine (WP7): `ImageState` (store, parsers, decode pool, ordered command queue, erase/evict hooks, snapshot views) and `impl Apply` glue for kitty APC, sixel and OSC 1337 events (cursor rules, replies)
- crates/inkterm-term/src/terminal.rs (521) - public `Terminal` (spawn, headless, feed, snapshot, buffer_rows); `Terminal`, `Backend`
- crates/inkterm-term/src/engine.rs (1820) - per-pane engine: pre-parser -> vte -> handler -> Term; search, hyperlinks, clipboard; OSC 133 marks (`prompt_mark`, `command_output`, `snapshot_prompt_rows`), `CommandFinished` timing; `Output`, `SearchError`
- crates/inkterm-term/src/preparse.rs (1390) - protocol layer above the VT core (SPEC 5.4); `PreParser`, `PreEvent`, `OscKind`, `DcsKind`
- crates/inkterm-term/src/status.rs - OSC 7501 program status rev 0.4 (docs/specs/ai-motion.md section 1, D344..D347): `parse`, `StatusStore` (256 records, shown order, end of a command, replay), `QUERY_REPLY`
- crates/inkterm-term/src/handler.rs (~1440) - delegating handler around `Term`; `CoreState` (incl. `erase_serial`, wrapping count of ED 2 and RIS, D245), `StoredMark`, `HiddenPrimary`
- crates/inkterm-term/src/pane.rs (497) - PTY I/O thread, write queue; `WriteQueue`, `QueueFull`
- crates/inkterm-term/src/sys.rs (255) - login shell and child environment (FR-PTY-1/2, SEC-11); `login_shell`, `command`, `environment`
- crates/inkterm-term/src/snapshot.rs (~115) - renderable pane copy; `Snapshot` (incl. `erase_serial`, D245), `row_text`
- crates/inkterm-term/src/types.rs (792) - public plain data types; `TermSize`, `Rgb`, `NamedColor`, `Color`, `CellFlags`, `Output`
- crates/inkterm-term/src/convert.rs (106) - core types -> crate plain types
- crates/inkterm-term/src/lines.rs (188) - line identity and generation counters; `LineTracker`, `RowMeta`
- crates/inkterm-term/src/logical.rs (202) - anchor conversion across reflow; `LogicalPos`, `SavedAnchors`
- crates/inkterm-term/src/modes.rs (141) - mode state the core lacks (kitty stack etc.); `ModeStore`
- crates/inkterm-term/src/links.rs (238) - link policy (SEC-4), URL detection, text sanitising (SEC-8); `check_link`, `url_pattern`, `sanitize_text`
- crates/inkterm-term/src/reports.rs (222) - fixed-data replies (XTGETTCAP, DECRQCRA), OSC payload parsers; `parse_file_url`, `parse_cwd_url` (OSC 7 local-host rule, FR-SH-3)
- crates/inkterm-term/src/listener.rs (47) - core event listener and ordered output queue; `Listener`
- crates/inkterm-term/src/bin/esctest_harness.rs (258) - T-ESC harness binary (feature `esctest-harness`, never enabled by the app)
- crates/inkterm-term/src/tests/{mod,engine,line_identity,preparse_props,pty,ref_upstream}.rs (35/551/369/283/311/145) - internal tests (T-PRE, T-SEED, SEC, PTY, T-REF upstream)
- crates/inkterm-term/benches/snapshot.rs (63) - snapshot copy bench (T-BENCH)

### inkterm-render (wgpu/Metal renderer, lamp and ink model) - in flux (P2)

File list below is a snapshot; another agent is doing multi-pane work here (window.rs, content.rs, gpu.rs, skin.rs) and it may not compile.

- crates/inkterm-render/src/lib.rs (27) - crate root
- crates/inkterm-render/src/fall.rs (841) - pure clear-fall physics (FR-FX-5/8/9, D149/D150/D152): `Fall` (add_trigger, advance, freeze, end_all, end_pane, resize, is_idle), `Trigger`, `GlyphIn`, `Params`, `Frame`, `Instance`, `Impact`, SplitMix64 `seed_for`
- crates/inkterm-render/src/wanderer.rs (2484) - Father Frost figure, motion, simulation, footing and unlit check, pure (FR-WAN-1..3, D316..D320, D330): `in_season`, `Anchor` (sheet right/bottom/top; the floor is the bottom), `Fall`/`fall_pose`, `Keys` (Hermite ground keys, `ik`/`legs`), `Walk` (planted feet), `Motion`, `Santa` (cached 120 Hz spring + seeded flakes; `frame(n) -> Figure` with `Shape`s (`bounds`, exact `low`), `Seg`, `Mat`, `box_pt`, `lift`, `lying`), `ground_table` (the lift that rests his lowest point on the floor), `frame`, `frame_at`/`frame_time` (24 fps, 315 frames), `standing_box`, `unlit_ok` (6x6 grid), `snow_sink` / `snow_floor` / `on_snow` (`PRINT_BOOT` 3.5 pt, `PRINT_BODY` 5 pt), `Figure::{ground_span, body_span, way_span}`, `landing_span`, `Sole`, `Contact`, `Figure::contact`; tests `wan_*` incl. `wan_pose_port` against tests/data/santa_poses.json
- crates/inkterm-render/src/wanderer/sched.rs - wanderer/visitor scheduler, pure state machine on a fake-able clock (FR-WAN-4, D187, D195, D399): `Scheduler` (new, set_interval, arm, disarm, resume, due_at, note_input, note_output, deadline, poll, finished), `Conditions` (incl. `season`, `app_until`, `plow_until`), `Action`, `Skip` (incl. `OffSeason`, `Plow`), `State`; interval `visitors.interval_s` (5..600 s, default 45) as the pause after each appearance/skip and as the app-wide start-to-start minimum (`Conditions.app_until`: deferred to its end, same 60 s limit), hard skip, soft defer by 3 s up to 60 s, the snow plow in his landing place (`Conditions.plow_until`: deferred until it has passed, same limit)
- crates/inkterm-render/src/wanderer/raster.rs (455) - CPU rasteriser of the wanderer (FR-WAN-6, D190, D316): `Raster` (tiny-skia fills and round strokes under full transforms, shapes clipped to the box, linear premultiplied full-colour bitmap, dirty rectangles, no glow; `render`, `render_outlined`), `Outline` (his top and bottom row per pixel column, alpha >= 128, without his own particles: what the weather collides with), `box_origin_px`, `box_size_px`, `srgb_to_linear`
- crates/inkterm-render/src/fall_gpu.rs - falling-glyph layer, CPU side (FR-FX-4): `FallGlyph` (registered once per glyph, quads from the shared glyph cache via `content::fall_quads`), `FallItem` (per frame), `FallState` (templates, per-pane instance words, atlas LRU touch, rebuild on epoch change); `Renderer::{fall_register, set_fall, fall_release, fall_live, take_fall_dropped, glyph_rebuilds}`
- crates/inkterm-render/src/glass.rs - the broken window on the GPU (docs/specs/break-glass.md): `Frame`, `Mesh`, `Pose`, `Dust`, `room_colours` (walls and light from the look), `Glass` (`target`: the window as a texture with mips; `draw`: shadow map, pieces, room, splinters, 4x MSAA); `Renderer::set_glass`; tests `tests/it/t_glass.rs`
- crates/inkterm-render/src/gpu.rs (2913) - wgpu renderer: pass A (washes + ink instances), pass B (post-process), chrome; `Gpu`, `RenderError`, `Strikes`, `Renderer::render_scene` (`FrameTiming.panes_dropped`), `Renderer::{set_wanderer, wanderer_release, wanderer_live}` (region 0 of the figure atlas, CPU upload), `Renderer::{set_figures, figure_atlas, figures, time_stroke_passes, stroke_gpu_ns}` (M9), `Post.fig` entries from `Figures::prepare` in `render_scene` before pass B
- crates/inkterm-render/src/lottie.rs - the Lottie layer (M9 WP1d, FR-LOT-1/9, D216, D242, D248): `Clip` (velato `Composition`: `parse`, `frame_at` = `min(t x fr, op - 1)`, `last_frame`, `seconds`), `mark_ok` / `mark_fail` (embedded `MARK_OK_JSON` / `MARK_FAIL_JSON`, parsed once), `Flattener` (the flattening `velato::RenderSink`: `flatten` -> `Frame { geometry: FigureGeometry, anomalies }`, kurbo flatten at 0.15 px, strokes as round capsules, fills as non-zero `FanBuilder` fans, top-level clip ignored), `ColourMode` (`Own` sRGB to linear, `Tones` grey tiers), `Place` (composition units to region px, `fit`), `Anomalies`, `Traced`, `Bounds` + `measure_bounds` (recorded visible and drawing bounds, `k`), `geometry_hash`, `srgb_to_linear`, `luminance`, `tone_linear`
- crates/inkterm-render/src/stroke.rs (~2050) - GPU stroke and fill layer and figure atlas (M9 WP1b/WP1c, FR-MARK-5, D201, D230, D238, D247, D248): `Seg` (24 B capsule), `Paint` (linear RGB + opacity, `premultiplied`), `Draw` (`Fill` fan points + paint: two draws, stencil then cover; `Stroke` capsules + paint: one source-over instanced draw), `Counts` (instances, fan vertices, draws; `fits`), `slot_caps` (per-region caps: region 0 4096/4096/384, mark slots 292/585/64), `count_all`, `FanBuilder` (non-zero fan vertices for compound paths), `PARAM_SLOTS` / `PARAM_BUFFER_BYTES` (fixed 896 x 256 B = 224 KiB parameter buffer, allocated once), `FigBox` (64 B, twin of `struct FigBox` in pass_b.wgsl), `AtlasLayout`, `Atlas`, `Job`, `StrokeLayer` (persistent 6144-segment instance buffer and 8192-vertex fan buffer, now used by fills, one `write_buffer` per buffer spanning the used slots; 4x MSAA + Depth24PlusStencil8 scratch; pipelines `pipe_cov` (wanderer `Max` runs), `pipe_over` (source-over capsules), `pipe_fan` (stencil fan, masks 0x7F), `pipe_cover` (fill cover), plus `pipe_blur` and `pipe_combine`; `encode`, `enable_timing`), `set_cap_assert` (tests turn the cap debug assertion off), `FigureGeometry`, `FigureDraw`, `Figures` (per-window atlas, slots, stale-slot clearing, `set_wanderer`, `set_figures`, `prepare`); unit tests `atlas_layout_at_2x`, `caps_and_ranges`, `params_match_wgsl`, `slot_ranges_match_d238`, `draw_counts_and_paint`, `fan_builder_compound_paths`, `figbox_matches_wgsl`
- crates/inkterm-render/src/mark.rs (~240) - result-mark placement, pure (FR-MARK-3, D237; the artwork is a Lottie clip; the contrast and artboard helpers were removed in WP1e): `ClipBounds` (`k`), `recorded_bounds` (from the embedded `tests/data/lottie_bounds.json`), `PaneBand` (sheet, grid top, strip, obstacles, search), `layout` (band >= 18 pt inside the band, 12..18 pt below the ink, none below 12 pt, none when the box does not fit the sheet sideways; strip band unless the box hits an obstacle), `MarkLayout` (`box_rect`), `d_min_pt`, `clip`, `scrollbar_track`
- crates/inkterm-render/src/actor.rs - the 62 Noto clips of the AI status actor (D357): `CLIPS`, `clips_of`, `Clip` (decode to premultiplied linear RGBA8, `frame_at`, `scaled`); drawn through `stroke::ActorDraw` and `Renderer::set_actors` (D358)
- crates/inkterm-render/src/maze.rs - the maze's GPU side (D341): `MazeGpu` (scene pass at a quality scale, blit pass with mini map, veil and overlay), `MazeFrame`, `Quality` (frame-interval steps with a backed-off climb), `scene_size`
- crates/inkterm-render/src/maze_overlay.rs - the Games window's CPU overlay painter (D342): `Painter` (rounded panels, rings, monospace text through `TextSystem`, premultiplied RGBA), `Px`, `Rgba`, `Size`
- crates/inkterm-render/src/images.rs (695) - inline images: `RenderImage` (viewport-positioned placement), texture cache keyed by (pane, id, generation) with per-frame upload budget and eviction, `quad` layout, image pipeline
- crates/inkterm-render/src/chrome.rs (801) - chrome elements as `Chrome` items plus pure layout and hit testing: `tab_bar`/`TabBarSpec`, `search_pill`/`pill_layout`/`PillButton`/`SearchPill`, `quick_bar`/`quick_layout`/`QuickButton`/`QuickState`, `banner`, `tip`, `Metrics`, colour constants
- crates/inkterm-render/src/window.rs (149) - window-level scene: N pane sheets under one lamp plus chrome; `PaneFrame` (with per-pane `dim`), `SceneParams`, `Chrome`, `ChromeItem`, `GutterMark` (prompt gutter mark)
- crates/inkterm-render/src/content.rs (1546) - pass A content on the CPU, per-row instance lists; `RowInstances`, `Mark`, `MarkKind`, `Layer`, `Preedit`; per-pane `Content::set_images` / `set_prompt_marks` (gutter bar as ink instance)
- crates/inkterm-render/src/skin.rs (~1490) - time-dependent skin per pane: lamp follow, crossfade, strikes; `Skin` (`place_cursor`), `PaneFocus` (window lamp, focus crossfade, `dim`), `LampTarget`, `MapJob`, `Transition` (incl. `Crossfade` for far jumps, `Sweep`), `CursorStamp`, `cursor_transition` (slide or crossfade, SPEC 3.3, D245)
- crates/inkterm-render/src/text.rs (1037) - font loading, cosmic-text shaping with fallback, rasterisation; `FontFamily`, `GlyphBitmap`, `PlacedGlyph`, `FontWeight`
- crates/inkterm-render/src/atlas.rs (404) - glyph atlas shelf allocation; `Atlas`, `GlyphKey`, `AtlasEntry`
- crates/inkterm-render/src/boxdraw.rs (814) - procedural box/block glyphs (SPEC 3.5); `is_procedural`, `Canvas`
- crates/inkterm-render/src/grid.rs (157) - render-side cell model; `GridCell`, `GridRow`, `GridCursor`, `CursorStyle`
- crates/inkterm-render/src/scene.rs (132) - screen description used by tests/prototype; `Screen`, `Cell`, `Cursor`, `CursorShape`
- crates/inkterm-render/src/fxhash.rs (67) - Fx hasher; `FxHasher`
- crates/inkterm-render/src/model/mod.rs (13) - CPU look model root
- crates/inkterm-render/src/model/lamp.rs (922) - lamp light field on the CPU (mirrors `shaders/pass_b.wgsl`); `LampPose`, `LightState`
- crates/inkterm-render/src/model/look.rs (1023) - look settings and effective values; `Theme`, `LampModel`, `BottomGates`, `ThemeKind`
- crates/inkterm-render/src/model/geometry.rs (323) - window/sheet/grid geometry in device pixels (3.2); `Geometry`, `LayoutOpts`, `Rect`
- crates/inkterm-render/src/model/ink.rs (415) - ink state with hysteresis, contrast; `InkLuma`, `Thresholds`
- crates/inkterm-render/src/model/contrast.rs (147) - T-CONTRAST gate evaluation; `GateReport`, `evaluate`
- crates/inkterm-render/src/model/palette.rs (210) - colour mapping (3.6), OKLab tone map; `ColorMode`, `TermColor`, `MappedColors`
- crates/inkterm-render/src/model/ready.rs - the ready-made themes; `ReadyTheme`, `Effect`
- crates/inkterm-render/src/model/ready_table.rs - their colours; `READY`
- crates/inkterm-render/src/picture.rs - the picture of a theme: decode, blur, soft copy, textures; `Picture`, `PictureTex`
- crates/inkterm-app/src/win/picture.rs - reads the picture when the theme or the blur changes; `sync`
- crates/inkterm-render/src/model/color.rs (142) - linear-light colour math, WCAG contrast; `Rgb`, `contrast`, `luminance`
- crates/inkterm-render/src/model/blink.rs (390) - cursor blink state machine (3.8); `CursorBlink`, `BlinkConfig`
- crates/inkterm-render/src/model/seed.rs (47) - stable per-glyph ink seed; `cell_seed`
- crates/inkterm-render/examples/proto/{main,window,state,headless,sample,fonts}.rs (208/441/292/240/293/76) - M0 look prototype (`just proto`)

### inkterm-askpass (the password helper of hosts and gateways; ships with unchanged bytes, FR-HOST-8)

- crates/inkterm-askpass/src/run.rs - the program: a question of `ssh`, or a command of the app (`set`, `has`, `delete`, `allow`, `touch`)
- crates/inkterm-askpass/src/prompt.rs - who answers a question; `decide`, `Answer`, `NOT_THE_PASSWORD`
- crates/inkterm-askpass/src/ticket.rs - one answer for each hop, marks and holds; `Connection`, `Ticket`
- crates/inkterm-askpass/src/item.rs - the content of a Keychain item and whom it is for; `Item`, `is_for`, name forms
- crates/inkterm-askpass/src/{keychain,touch,tty,parent,secret}.rs - Keychain, Touch ID, the pane's terminal, the asking `ssh`, wiped bytes
- crates/inkterm-askpass/tests/it/helper.rs - T-HOST with the real `ssh` and `sshd -i` over a pipe (`just askpass-test`, `askpass-touch`)

### inkterm-mux (session server `inkterm-mux` and its client library; no GUI crate, AC-1.5)

- crates/inkterm-mux/src/server.rs (1820) - the server: accept loop, handshake (`answer_hello`), control requests, pane events, agent notes (D-SS-36..52) and resume (D-SS-86), state writes, shutdown and freeze; `start`, `Handle`, `Config`, `StopReason`, `set_test_proto` (debug builds)
- crates/inkterm-mux/src/pane.rs (810) - one server pane: PTY, engine, data subscribers, the agent note with its deferred clear (D-SS-44), held input while a resume waits (D-SS-86)
- crates/inkterm-mux/src/client.rs (612) - the GUI's transport: `Endpoint`, `connect` (start on demand, D-SS-57 budget), `handshake`, `ConnectError` (incl. `OldServer`, D-SS-88), `ControlClient`, `send_once`, `stop_old_server`, `sibling_exe`
- crates/inkterm-mux/src/remote.rs (675) - remote panes for the GUI: data connections, mirror engine, resize and resync (D-SS-69, D-SS-79); `Remote`, `RemotePane`, `spawn_keyed`
- crates/inkterm-mux/src/model.rs (546) - the state document: `file_bytes`, `parse_file`, agent rows overlaid by key (`Overlay`, `AgentRow`, `agents_of`)
- crates/inkterm-mux/src/agent.rs (248) - agent table, the `inkterm-note` shim (D-SS-49), hook input, id and folder checks, `resume_line`
- crates/inkterm-mux/src/state.rs (210), dir.rs (271), sys.rs (413), env.rs (132), log.rs (56), run.rs (130) - state paths and the `.bak` rule, the private directory and lock, libc calls (peer uid / pid, signals), the allow-listed environment, `mux.log`, `run_main`
- crates/inkterm-mux/benches/ss_resize.rs (215) - T-BENCH `ss_resize` (`just bench-ss-resize`, `just bench-session`)
- crates/inkterm-mux/tests/it/ - T-SS-PROTO / REAL / SEC / AGENT / COMPAT integration tests; `fixtures/proto1-*.jsonl` are the recorded protocol-1 transcripts (AC-8.1)

### inkterm-mux-proto (wire protocol, serde only)

- crates/inkterm-mux-proto/src/control.rs (500) - control messages (`Control`, `PaneEventKind` with `Notice` and `Other`, `ErrCode`, `Resume`), `decode_control`
- crates/inkterm-mux-proto/src/frame.rs (293), data.rs (204), version.rs (100), secret.rs (59) - frame codec and caps, data frames, `PROTO_MIN` / `PROTO_MAX` and `negotiate`, `Redacted`

### inkterm-audio

- crates/inkterm-audio/src/lib.rs (643) - `Audio` front end (non-blocking `play` / `play_with(kind, repeat)`, `play_land(impact)`, `key_down(code, class, repeat)` / `key_tap(class)` / `key_up(code)` / `clear_pressed`, `play_sample(pack, volume)`, `set_pack`, lazy open on a worker thread, 30 s idle close, `preopen`, volume, mute, bell strength), worker loop with the 32-entry pressed table and the scheduled sample phrase; `Audio`, `MAX_PRESSED`, `UP_GAIN`, `LAND_LEVEL`
- crates/inkterm-audio/src/bank.rs (568) - embedded WAV bank (typewriter families and `mech_*` classes), xorshift `Rng`, no-repeat `Chooser` per `Slot` with +-4% pitch and +-2 dB gain, 12/s `RateLimiter` (auto-repeat downs only); `Bank`, `Slot`, `slot_for`, `SoundKind` (`Mech`, `Land`), `MechClass`, `Pack`, `Chooser`, `Variation`
- crates/inkterm-audio/src/mixer.rs (334) - `VoiceMixer` (8 voices; a down or bell steals the oldest up or land voice first, ups and landing ticks never steal, at most 2 land voices; latency probe) and the `Output` / `Backend` traits tests fake; `Voice`, `VoiceClass`, `MAX_VOICES`, `MAX_LAND_VOICES`
- crates/inkterm-audio/src/device.rs (142) - rodio output (`playback` feature only, 256-frame buffer, falls back to 512 then default); `DeviceOutput`, `DeviceBackend`
- crates/inkterm-audio/src/synth.rs (437) - deterministic sound generators (typewriter bank, bells, `Land` paper tick) and the committed-files check; `Family`, `render`, `all_files`, `mismatches`
- crates/inkterm-audio/src/wav.rs (179) - own mono 16-bit PCM WAV reader/writer; `encode`, `decode`, `Wav`
- crates/inkterm-audio/src/trim.rs - tooling behind `trim-sounds`: cut-list parser (`parse_cuts`, `pitch` / `gain_db`), `trim_one` / `render_cuts` (expander, gated tail cut, resample, 5 ms fade, per-class -3 dBFS normalisation, caps and 768 KiB budget), stroke detection, features (spectral centroid, decay) and `propose` (D173, D176)
- crates/inkterm-audio/src/dsp.rs (170) - offline DSP for `trim-sounds` (D176): windowed-sinc `resample` (pitch), downward `expand`er (1:4, 1 ms attack, 15 ms release, 1 ms look-ahead), `noise_floor_db`
- crates/inkterm-audio/src/demo.rs (230) - offline listening demo through the real bank, chooser and mixer (`sentence`, `classes`, `render`, `limit`, `files`); no device
- crates/inkterm-audio/src/bin/gen_sounds.rs (53) - `gen-sounds` writes `assets/sounds/*.wav`, `--check` compares decoded samples within 1 LSB
- crates/inkterm-audio/src/bin/trim_sounds.rs (118) - `trim-sounds --demo <dir>` renders the listening demo; `--propose --source <wav>` writes a proposed cut list; `--source <wav> --cuts <toml> --out <dir>` writes `mech_*.wav` (driven by `tools/sounds/import-mechanical.sh`)
- crates/inkterm-audio/tests/it/engine.rs (337) - engine against a fake output (lazy open, idle close, non-blocking, 12/s repeat limit, mute, volume, strength) and the `#[ignore]` real-device latency tests (typewriter and mechanical)
- crates/inkterm-audio/tests/it/mech.rs (438) - mechanical-pack engine tests with a fake output: key-up pairing, up gain, repeat-only rate limit, landing ticks per pack, live pack switch, sample phrase
- crates/inkterm-audio/tests/it/mech_assets.rs (442) - `mech_*.wav` format, size budget, onset, embedding and provenance (own SHA-256, ASSETS.md rows, licences, NOTICE)
- tools/sounds/import-mechanical.sh (79) - hash-checked, temp-dir-only import of the S1 recording (`afconvert`) and cut run; prints the ASSETS.md rows (note: `/tools/` is git-ignored, see the WP3a report)
- tools/sounds/mechanical-cuts.toml (82) - checked-in cut list (all five classes; derived classes with `pitch` / `gain_db`, D176)
- assets/sounds/*.wav (87 files: 37 synthesised incl. `land_0..4`, 50 recorded `mech_*`) - sound bank, provenance in `assets/ASSETS.md`

## Shaders, build, assets

- shaders/pass_a.wgsl - pass A: washes (A1) and ink glyphs (A2) into offscreen linear target (ink model in ink_common.wgsl)
- shaders/ink_common.wgsl - ink model shared by pass A and the fall (flags, `Globals`, hash noise, `ink_jitter`, `ink_alpha`); prepended to both modules at build time
- shaders/maze.wgsl - the emerald maze (D341, D343: map +z up): DDA ray tracing through the maze texture, marble walls with gold veins, reflective floor, exit area light with soft shadows, AO, one bounce, fog; `fs_blit` / `fs_blit_srgb` scale it onto the window with the mini map, veil and overlay
- shaders/fall.wgsl - falling glyphs (FR-FX-4): pass B after the content composite, before the chrome; appended to `ink_common.wgsl` + `pass_b.wgsl`; dark ink only, no dither, scissored per pane sheet; alpha fitted so the encoded blend equals the linear one
- shaders/glass.wgsl - the broken window (FR-BG-4..6): pieces (`fs_piece`: page, crack lines, green edges), the room (`fs_room`), splinters (`fs_dust`), shadow map lookup `lit`; shaders/glass_mip.wgsl - the smaller copies of the window texture
- shaders/pass_b.wgsl (528) - pass B: paper, washes, lamp (`lamp_f_bottom`, `lamp_f`), figure composite (`@binding(6) figure_tex`, `Post.fig: array<FigBox, 8>` + `fig_count`, wanderer and later figures in index order; `paper*(1 - t.a*c.a) + c.rgb*t.rgb*c.a` between the lit paper and the ink), tone, dither; mirrors `model/lamp.rs`
- shaders/stroke.wgsl (~155) - stroke and fill layer passes (FR-MARK-5): `Params` (7 x `vec4<f32>`: region, work, blur, glow, colour, bbox, fan; one dynamic-offset slot per pass or draw), `vs_cov` with `fs_cov` (capsule SDF, premultiplied white for `Max` runs) and `fs_over` (per-draw premultiplied colour, source-over), `vs_fan`/`fs_none` (stencil fan, no colour write), `vs_box`/`fs_fill` (fill cover box), `vs_full`/`fs_blur` (one separable box pass), `fs_combine` (`a + g * blur * (1 - a)` into the atlas region)
- shaders/image.wgsl (56) - image layer of pass A: textured quads (sRGB premultiplied decode) into the window-sized image target, lit in pass B
- shaders/chrome.wgsl (66) - chrome layer: rounded rects and text of tab bar / search pill (`vs_chrome`, `fs_chrome`)
- justfile - recipes: `ci` (D250: `just ci [profile] [stage...]`, driver scripts/ci/run.sh), `ci-meta`, `ci-selftest`, `clippy-fast`, `test-unit`, `install-hooks`, `uninstall-hooks`, `check` (fmt-check clippy test esc deny), `check-release` (D232: `check`, then scripts/release-guard.sh), `fmt-check`, `clippy`, `test`, `esc`, `vttest`, `esc-lists`, `deny`, `audit`, `setup`; `e2e-lamp` (T-LAMP real-binary lamp tests, `--test it lamp_e2e:: -- --ignored --test-threads=1`)
  - run/bundle: `run`, `bundle` (target/release/Inkterm.app; copies `assets/shell-integration/` to `Contents/Resources/shell-integration/`), `icon`
  - shots/bench: `shots`, `shots-m1`, `shots-m2`, `shots-m2-proposals`, `proto`, `bench-cat`, `bench-proto`
  - result mark (M9 WP1e, D208): `e2e-mark` (T-MARK `mark_idle`, `--features e2e-hooks --test it mark_e2e::`), `bench-mark` (T-BENCH `mark_cost`, release, `--test it mark_cpu::`); both are `just ci` `full` stages
  - workspace sidebar (M10 WP-SB10, D-SB-at): `e2e-sidebar` (T-SB-E2E, `--features e2e-hooks --test it sidebar_e2e::`), `bench-sidebar` (T-BENCH `sb_cpu` / `sb_mem` / `sb_mem64`, release, `--test it sidebar_cpu::`); both are `just ci` `full` stages (`scripts/ci/run.sh`: `FULL_STAGES`, `stage_timeout` 600 s / 1500 s, `stage_needs_gui`, `stage_kind`)
- assets/macos/Info.plist, Inkterm.icns, icon.svg - app bundle metadata and icon (`just bundle`, `just icon`)
- AGENTS.md - entry point for whoever continues the work: current state, rules, checks, recipes; keep its state section current
- assets/ASSETS.md - licences, sources and SHA-256 of every asset (fonts, icon, sounds); assets/fonts/ - bundled font files (compiled into the binary)
- assets/motion/*.webp (62 files, 10 MB) - AI status animations, made by scripts/noto-motion.py from scripts/noto-motion.tsv; group list in docs/specs/ai-motion-catalog.md
- assets/themes/*.webp (29 files, 2.1 MB) - pictures of the ready-made themes, bundled at `Contents/Resources/themes/`; made by assets/themes-src/build.py from assets/themes-src/scenes.js
- assets/shell-integration/inkterm.{zsh,bash,fish} - shell integration scripts (OSC 133 A/B/C/D, OSC 7), active only when `TERM_PROGRAM=Inkterm`, once per shell; bundled at `Contents/Resources/shell-integration/` (FR-SH-4, `cli.rs` `scripts_dir`)
- clippy.toml, rustfmt.toml, deny.toml, Cargo.toml (workspace lints), Cargo.lock
- tests/tools/m5/images.sh (137) - image acceptance helper: `test` (headless), `scene`, `png`, `shot`
- tests/tools/: throughput.sh; m1/ (boxdraw, colors, shell, vttest-s2-sgr); m2/ (fonts, guide, perf, reading, shell, vim); bottom/ (compare.sh, delta_e.py, mock9.sh, sample.py) - screenshot/measure helpers
- fuzz/README.md - fuzzing notes (no targets yet)

## Tests

- crates/inkterm-render/tests/it/t_gold.rs (862) - T-GOLD: scenes rendered headless through Metal vs `tests/golden/*.png` (27 + `image_{kitty,sixel,scrolled,clipped,selection,z_above}`, `prompt_marks`); update with `INKTERM_UPDATE_GOLDEN=1`
- crates/inkterm-render/tests/it/t_contrast.rs (1018) - T-CONTRAST: G1/G2 gates per cell from the model, all looks, cursor sweeps
- crates/inkterm-render/tests/it/model_vs_render.rs (389) - rendered paper luminance vs CPU model at cell centres; image pixel = source * lit(p)
- crates/inkterm-render/tests/it/t_images.rs (100) - image cache: upload budget, generation keys, eviction (GPU)
- crates/inkterm-render/tests/it/t_multipane.rs - multi-pane scene (incl. `image_is_clipped_by_the_split`, golden `image_split_clipped`): split goldens, 2x2 contrast, focus crossfade and dim, chrome, 4-pane frame time; chrome goldens `tabbar_paper`, `search_pill`, `banner` (P9); `mark_split_tabbar` (two marks under the tab bar, M9 WP1e)
- crates/inkterm-render/tests/it/t_fall.rs - T-GOLD `fall_render_mid_frame` (goldens `fall_mid_frame`, `fall_t0`, `fall_split`; t = 0 frame against the frame before the clear); `fall_captures` (env `INKTERM_FALL_CAPTURES=<dir>`), `fall_frame_cost` (env `INKTERM_FALL_BENCH=1`, release)
- crates/inkterm-render/tests/it/t_wanderer.rs - T-GOLD `wan_goldens` (fall/lying/dusting/walking), `wan_goldens_below_ink`, `wan_split_is_clipped_to_the_sheet` (fall in, leave), `wan_box_contains_every_frame`, `wan_bitmap_is_full_colour`, `wan_dirty_rect_matches_full_render`, `wan_cost` (release <= 1.0 ms), `wan_captures` (env `INKTERM_WAN_CAPTURES=<dir>`: 12 moments, contact sheets)
- crates/inkterm-render/tests/it/t_mark.rs - T-MARK pure: `mark_layout` (proptest, 512 cases, incl. the title strip with short and long titles), `mark_layout_defaults`, `mark_layout_with_real_geometry`, `mark_contrast` (the D236 table; the ink-state half holds by construction)
- crates/inkterm-render/tests/it/t_lottie.rs - T-LOT / T-MARK of the Lottie layer: `lottie_features`, `lottie_sink_rules`, `lottie_tones`, `lottie_counts`, `mark_clips`, `lottie_normalise`, `mark_fail_bake`, `assets_notice`, T-GOLD `lottie_marks` (tests/golden/lottie_marks.png); `INKTERM_RECORD=1` rewrites the recorded data
- crates/inkterm-render/tests/data/lottie_bounds.json, lottie_frames.json - recorded visible and drawing bounds (`k`) and the geometry counts and hashes of both mark clips at the fixed frames (32 pt box, scale 2)
- scripts/release-guard.sh - the checks of `just check-release` (D232): no `TODO(owner)`, a NOTICE entry per shipped Lottie file, `assets/lottie-src/` not tracked; takes a root directory for the tests
- crates/inkterm-render/tests/it/t_stroke.rs (~2060) - stroke and fill layer: `stroke_layer` unit tests (capsule AA, max blend, glow extent, atlas placement), `stroke_slot_cache_and_passes`, `stroke_composite_uses_the_atlas_colour`, `stroke_wanderer_region_and_figures_coexist`, fill tests (`fill_rect_is_exact`, `fill_is_non_zero`, `fill_compound_has_no_stray_triangles`, `fill_clears_the_stencil`, `fill_edge_is_four_level_msaa`, `source_over_stroke_and_fill_order`, `fill_regions_use_their_own_buffer_ranges`, `fill_caps_are_per_region`, `fill_param_buffer_is_fixed_for_384_plus_64_draws`, `fill_glow_with_draws_is_rejected`, `fill_counts_for_the_lottie_sink`), `stroke_cap_overflow_keeps_the_previous_frame`, T-GOLD `stroke_figure` and `fill_figure` (tests/golden/stroke_figure.png, fill_figure.png), T-GOLD `mark_ok_mid`, `mark_fail_mid`, `mark_ok_end`, `mark_lit` (M9 WP1e), ignored `stroke_gpu`, `mark_gpu`, `mark_cpu` (T-BENCH; `just bench-stroke-gpu`)
- crates/inkterm-render/tests/it/t_render_config.rs - config render APIs: paper/cursor/selection colour, spacing, ligatures, preedit
- crates/inkterm-render/tests/it/t_lamp_shape.rs (256) - bottom lamp cone shape (3.3.2), CPU model only
- crates/inkterm-render/tests/data/santa_poses.json - Father Frost reference poses from the prototype (fall, ground keys with IK, hand, walk; with the prototype sha256), generated by `scripts/santa-vectors.mjs`
- scripts/santa-vectors.mjs (102) - Node generator of those poses: checks the prototype sha256, evaluates only its pure motion functions (`ik/legs/fallPose/build/sample/foot/walkPose/hand`) in `node:vm`, `Math.random` throws; run as `env -i PATH=... node scripts/santa-vectors.mjs <prototype.html> <out.json>`
- scripts/ci/run.sh - the `just ci` driver (D250..D254): profiles `full` / `fast` (and `fixtures` for T-CI), stage table and timeouts, `env -i` isolation per stage, process-group timeouts, run lock, `last.txt`, retention, SKIP rules; `--list <profile>` and `--excluded` for ci-meta
- scripts/test-run.sh - runner of `just test-unit`: cargo-nextest 0.9.152 (pin checked) or the cargo test fallback; first output line `test-runner: ... runner=<key>` (refactor step 1, D-R1-11)
- .config/nextest.toml - nextest profiles `default` (interactive) and `ci` (scripts), minimum version 0.9.152 (refactor step 1, D-R1-12)
- scripts/ci/meta.sh - `just ci-meta`: recipe coverage, workflow pins, hooks, temp-dir allow list (`CI_META_ROOT` for the fixture tests)
- scripts/ci/selftest.sh - `just ci-selftest` (T-CI, D260): driver, lock, retention, interrupt, size caps, hooks in a scratch repository, ci-meta fixtures
- scripts/ci/temp-dir-allow.txt - the non-test `temp_dir()` calls ci-meta accepts, with reasons (D257)
- scripts/ci/fixtures/ - T-CI fixture stages (`fixture-*.sh`) and `last.golden`
- scripts/hooks/pre-commit, scripts/hooks/pre-push - versioned git hooks (D255); activated by `just install-hooks` (`core.hooksPath`)
- crates/inkterm-config/tests/it/t_cfg.rs (211) - T-CFG: profiles, last-good config, live reload
- crates/inkterm-input/tests/it/t_key.rs (665) - legacy xterm keys, every key x modifier x mode
- crates/inkterm-input/tests/it/t_key_kitty.rs (1254) - kitty protocol, all flags
- crates/inkterm-input/tests/it/t_key_mok.rs (392) - modifyOtherKeys 1/2
- crates/inkterm-input/tests/it/t_mouse.rs (466) - mouse modes x encodings x events x modifiers
- crates/inkterm-term/tests/it/t_ref.rs (171) - T-REF own fixtures (`tests/ref/ours/*.bin`)
- crates/inkterm-term/tests/it/t_sec.rs (179) - T-SEC items for the core (SEC-1/2/4/6/8)
- crates/inkterm-term/tests/it/m3_protocols.rs (536) - OSC 52, OSC 8, URL detection through the public API
- crates/inkterm-term/tests/it/buffer_rows.rs (38) - `Terminal::buffer_rows` under one lock
- crates/inkterm-term/tests/it/feature_guard.rs (27) - `esctest-harness` feature never enabled by other crates
- crates/inkterm-term/tests/it/t_img.rs (835) - T-IMG engine wiring: kitty/iTerm2/sixel placement and cursor rules, replies, delete, erase, scroll, alt screen, reflow, memory eviction, disabled path, proptest placements never outlive their cells
- crates/inkterm-term/tests/it/t_img_core.rs (1549) - image core: kitty/iTerm2/sixel parsers, limits, zlib bomb, LRU, file-transfer refusal, proptest
- crates/inkterm-term/tests/it/t_sh.rs (668) - shell integration: OSC 133/7 streams -> marks, jump, `command_output`, `CommandFinished`, cwd host rule, `prompt_marks=false`, reflow; PTY runs of the zsh/bash/fish scripts (skipped when the shell is missing)
- crates/inkterm-term/tests/it/vttest.rs (122) - vttest sections 1, 2, 8 driven automatically (skips without vttest)
- tests/golden/*.png (57; incl. `fall_*`, `wan_*`, `stroke_figure`, `fill_figure`, `lottie_marks`, `mark_*`) - golden images: default, default_2x, style_*, daylight, plain*, ref_preset, increase_contrast, colors_*, boxdraw, wide_emoji,
  reading_mode, cursor_*, fan_*, bottom_*, carried*, split_*, tabbar_paper, search_pill, banner, image_*, prompt_marks, wan_*, stroke_figure, fill_figure (the coloured fill figure of `t_stroke.rs`), lottie_marks, mark_ok_mid, mark_fail_mid, mark_ok_end, mark_lit, mark_split_tabbar (M9 WP1e)
- tests/esctest/known-good.txt, known-fail.txt - T-ESC lists (`just esc`, `just esc-lists`); tests/README.md - test data overview

## Docs

- SPEC.md (2178) - the specification; section index below
- docs/STACK.md (1514) - crate/API verification, versions, licences, measured lamp/contrast facts, mock match
- docs/GUIDE.md - the user guide, linked at the top of `README.md`: gestures, games, visitors, shortcuts, configuration, shell integration (a new gesture or shortcut gets its row here, not in the README)
- docs/TESTING.md (375) - suites per SPEC 10, how to run, what each covers (T-GOLD, T-LAMP, ..., M5: hotkey, sounds, T-IMG, T-SH, manual checks)
- docs/DEVIATIONS.md (148) - numbered deviations from the SPEC (D1..D99), status pending/approved
- docs/PARITY.md (212) - baseline behaviour parity audit vs other terminals (SEL-, KEY-, BEL- ids)
- docs/PERF.md (250) - performance measurements per milestone against SPEC 9 (M5: sound latency, image memory outside the RSS budget)
- docs/m0, m1, m2, m4, reference/ - screenshots and comparison images (docs/reference is partly git-ignored)
- docs/m5/images.md (63) - owner's image checklist (`icat`, `imgcat`, `img2sixel`, scroll / clip / resize, live config)
- docs/m5/hotkey.md - manual checklist of the hotkey window (fullscreen Space, focus, slide timing)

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
- Config wiring: config schema in inkterm-config/src/schema.rs, load in parse.rs, live reload in watch.rs; app side config_bridge.rs, win/config.rs, cli.rs (app-only flags); the command line as a layer of the settings table in inkterm-config/src/cli.rs.
- Settings window: model and file writes in inkterm-config (rows.rs table, settings.rs model, store.rs atomic write, edit.rs `toml_edit`); AppKit window in inkterm-app/src/settings/; app glue in app.rs (`open_settings_window`, `refresh_settings`, `UserEvent::SettingsWrote` / `SettingsRecording`), config_bridge.rs (`reload_sink`, `command_line_keys`), win/config.rs (`runtime_overrides`, `clear_runtime_override`); SPEC 4.13.
- IPC / open requests: instance.rs (intake, `OpenRequest`), ipc.rs (socket protocol), apple_events.rs (Launch Services); SPEC FR-CFG-6/7, SEC-7.
- Lamp model: render model/lamp.rs (CPU) and shaders/pass_b.wgsl (GPU) must stay in step; look settings in model/look.rs; skin motion in skin.rs; carry in app carry.rs.
- Goldens: crates/inkterm-render/tests/it/t_gold.rs and tests/golden/; update with `INKTERM_UPDATE_GOLDEN=1 cargo test -p inkterm-render --test it t_gold::`, review every changed PNG.
- Build and checks: `just check` (offline gate), `just bundle` (Inkterm.app), `just shots` / `shots-m2` (screenshots), `just run`; details in docs/TESTING.md.
- Terminal protocol work: inkterm-term preparse.rs (consumed sequences), engine.rs (processing, replies), handler.rs; SPEC 5.3/5.4.
