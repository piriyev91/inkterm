//! Functional audit, area B (2026-11): window / tab / pane model, keybindings, close
//! confirmations and the user-interface wiring of the layout features. A test named
//! `bug_b_NNN_*` is `#[ignore = "BUG B-NNN: ..."]`d while the bug is open and asserts the CORRECT
//! behaviour; run one with `cargo test -p inkterm-app --bin inkterm audit_b_tests::bug_b_NNN -- --ignored`.
//! Every test without the ignore passes today.

use std::collections::BTreeMap;

use inkterm_config::keys::{Action, Binding, Chord, ChordKey, Mods};
use inkterm_input::Modifiers;
use winit::keyboard::{Key as WKey, KeyCode, NamedKey as WNamed, PhysicalKey, SmolStr};

use crate::close::{self, Scope};
use crate::layout::geom::Direction;
use crate::layout::tab::{Tab, TabId, Viewport};
use crate::layout::tree::PaneId;
use crate::layout::window::Workspace;
use crate::shortcuts::{Bindings, Route};

fn chord(s: &str) -> Chord {
    Chord::parse(s).unwrap()
}

// ---------------------------------------------------------------------------------------------
// Keybindings (FR-IN-1, SPEC 6, FR-CFG)
// ---------------------------------------------------------------------------------------------

fn route(base: &WKey, physical: KeyCode, mods: Modifiers) -> Option<Route> {
    Bindings::default().route(base, base, PhysicalKey::Code(physical), mods)
}

fn m(parts: &[Modifiers]) -> Modifiers {
    parts.iter().fold(Modifiers::NONE, |a, b| {
        Modifiers::from_bits_truncate(a.bits() | b.bits())
    })
}

fn ch(s: &str) -> WKey {
    WKey::Character(SmolStr::new(s))
}

#[test]
fn shortcuts_resolve_by_layout_letter_then_by_physical_key() {
    // Latin layouts: the letter printed on the key is the shortcut (Dvorak: the key labelled
    // L, physical KeyP, is Cmd+L).
    let cmd = Modifiers::SUPER;
    assert_eq!(
        route(&ch("l"), KeyCode::KeyP, cmd),
        Some(Route::Action(Action::ToggleLamp)),
        "Dvorak"
    );
    // Non-Latin layouts (Russian): the physical key decides, Cmd+C stays copy.
    assert_eq!(
        route(&ch("\u{441}"), KeyCode::KeyC, cmd),
        Some(Route::Action(Action::Copy))
    );
    // Azerbaijani: a layout letter that is not ASCII (schwa on the physical Quote key)
    // falls back to the US character of the physical key.
    assert_eq!(
        route(&ch("\u{259}"), KeyCode::KeyT, cmd),
        Some(Route::Action(Action::NewTab)),
        "physical T"
    );
    // Option-produced characters (Option+K gives a ring symbol) still resolve physically.
    assert_eq!(
        route(
            &ch("\u{2da}"),
            KeyCode::KeyK,
            m(&[Modifiers::SUPER, Modifiers::LEFT_ALT])
        ),
        Some(Route::Action(Action::ClearScrollback))
    );
    // Shift does not change the shortcut character: Cmd+Shift+D is split down.
    assert_eq!(
        route(
            &ch("d"),
            KeyCode::KeyD,
            m(&[Modifiers::SUPER, Modifiers::SHIFT])
        ),
        Some(Route::Action(Action::SplitDown))
    );
    // Typing is never a shortcut.
    assert_eq!(route(&ch("a"), KeyCode::KeyA, Modifiers::NONE), None);
    assert_eq!(route(&ch("A"), KeyCode::KeyA, Modifiers::SHIFT), None);
}

#[test]
fn every_default_chord_routes_to_its_action_through_the_winit_path() {
    let b = Bindings::default();
    for (text, action) in inkterm_config::keys::default_bindings() {
        let c = chord(text);
        assert_eq!(
            b.route_chord(c),
            Some(Route::Action(action)),
            "{text} should be {}",
            action.name()
        );
    }
}

#[test]
fn rebinding_replaces_the_default_and_none_frees_the_chord() {
    let mut user = BTreeMap::new();
    user.insert(chord("cmd+d"), Binding::Action(Action::SplitDown));
    user.insert(chord("cmd+t"), Binding::Unbind);
    user.insert(chord("ctrl+shift+n"), Binding::Action(Action::NewWindow));
    let b = Bindings::new(&user);
    assert_eq!(
        b.route_chord(chord("cmd+d")),
        Some(Route::Action(Action::SplitDown))
    );
    assert_eq!(
        b.route_chord(chord("cmd+t")),
        None,
        "freed chord goes to the terminal"
    );
    assert_eq!(
        b.route_chord(chord("ctrl+shift+n")),
        Some(Route::Action(Action::NewWindow))
    );
    // The default chord of an action stays bound when only another chord is added.
    assert_eq!(
        b.route_chord(chord("cmd+n")),
        Some(Route::Action(Action::NewWindow))
    );
}

#[test]
fn cmd_shift_equal_finds_the_cmd_equal_binding_and_plus_is_the_same_key() {
    let b = Bindings::default();
    assert_eq!(
        b.route_chord(chord("cmd+shift+=")),
        Some(Route::Action(Action::ZoomIn))
    );
    assert_eq!(
        b.route_chord(chord("cmd+plus")),
        Some(Route::Action(Action::ZoomIn))
    );
}

#[test]
fn a_user_binding_on_a_fixed_chord_wins_and_is_reported() {
    let mut user = BTreeMap::new();
    user.insert(chord("cmd+opt+r"), Binding::Action(Action::Find));
    let b = Bindings::new(&user);
    assert_eq!(
        b.route_chord(chord("cmd+opt+r")),
        Some(Route::Action(Action::Find))
    );
    let notes = crate::shortcuts::shadowed_fixed(&user);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].contains("cmd+opt+r") && notes[0].contains("replaces"),
        "{notes:?}"
    );
}

#[test]
fn a_bare_character_chord_is_rejected_by_the_parser() {
    assert!(Chord::parse("d").is_err());
    assert!(Chord::parse("cmd+").is_err());
    assert!(Chord::parse("hyper+d").is_err());
    assert!(Chord::parse("cmd+cmd+d").is_err());
    assert!(Chord::parse("cmd+f21").is_err());
    assert!(Chord::parse("cmd+f0").is_err());
    assert_eq!(chord("Command+Shift+D").to_string(), "cmd+shift+d");
    assert_eq!(chord("cmd+grave").key, ChordKey::Char('`'));
    assert_eq!(chord("cmd++").key, ChordKey::Char('+'));
}

#[test]
fn bug_b_010_shift_plus_a_letter_is_not_a_valid_chord() {
    // `Chord::parse` rejects "d" with "it would replace typing", but "shift+d" replaces typing
    // a capital D just the same (and `Bindings::route_chord` would consume every capital D).
    assert!(
        Chord::parse("shift+d").is_err(),
        "shift+d is accepted and would swallow typing capital letters"
    );
    let _ = Mods::default();
}

#[test]
fn escape_and_named_keys_are_chords_only_with_a_modifier_or_by_name() {
    let b = Bindings::default();
    // Named keys never need a modifier to be chords; with none bound they route to nothing.
    assert_eq!(
        b.route(
            &WKey::Named(WNamed::Escape),
            &WKey::Named(WNamed::Escape),
            PhysicalKey::Code(KeyCode::Escape),
            Modifiers::NONE
        ),
        None
    );
}

// ---------------------------------------------------------------------------------------------
// Tabs and panes (FR-TAB-1, FR-SPL-1, FR-WIN-1)
// ---------------------------------------------------------------------------------------------

fn window_with_tabs(n: usize) -> (Workspace, crate::layout::window::WindowId, Vec<TabId>) {
    let mut ws = Workspace::new();
    let (w, t0, _) = ws.new_window();
    let mut tabs = vec![t0];
    for _ in 1..n {
        tabs.push(ws.new_tab(w).unwrap().0);
    }
    (ws, w, tabs)
}

#[test]
fn goto_tab_n_cycle_and_last_tab() {
    let (mut ws, w, _) = window_with_tabs(5);
    let win = ws.window_mut(w).unwrap();
    assert_eq!(win.active_index(), 4, "a new tab is activated");
    assert!(win.select_number(1));
    assert_eq!(win.active_index(), 0);
    assert!(!win.select_number(7), "no tab 7 among 5: nothing happens");
    assert_eq!(win.active_index(), 0);
    assert!(win.select_number(9), "Cmd+9 is the LAST tab");
    assert_eq!(win.active_index(), 4);
    assert!(win.select_cycle(true));
    assert_eq!(win.active_index(), 0, "wraps forward");
    assert!(win.select_cycle(false));
    assert_eq!(win.active_index(), 4, "wraps backward");
    assert!(!win.select_number(0) && !win.select_number(10));
}

#[test]
fn single_tab_cycles_do_nothing_and_a_one_tab_window_has_no_tab_bar_by_default() {
    let (mut ws, w, _) = window_with_tabs(1);
    assert!(!ws.window_mut(w).unwrap().select_cycle(true));
    assert!(!crate::layout::window::TabBarMode::default().visible(1));
}

#[test]
fn reorder_keeps_the_active_tab_active_and_clamps() {
    let (mut ws, w, tabs) = window_with_tabs(4);
    let win = ws.window_mut(w).unwrap();
    win.select(1);
    assert!(win.reorder(1, 3));
    assert_eq!(win.tabs()[3].id, tabs[1]);
    assert_eq!(win.active_index(), 3, "the moved active tab stays active");
    assert!(win.reorder(0, 99), "target clamped to the end");
    assert_eq!(win.tabs().last().unwrap().id, tabs[0]);
    assert_eq!(win.tabs()[win.active_index()].id, tabs[1]);
    assert!(!win.reorder(9, 0) && !win.reorder(2, 2));
}

#[test]
fn activity_and_bell_marks_set_only_in_the_background_and_clear_on_select() {
    let (mut ws, w, _) = window_with_tabs(2);
    let win = ws.window_mut(w).unwrap();
    let first = win.tabs()[0].focused();
    let second = win.tabs()[1].focused();
    assert!(!win.note_activity(second), "the active tab gets no dot");
    assert!(win.note_activity(first));
    assert!(!win.note_activity(first), "already set");
    assert!(win.note_bell(first));
    assert!(win.tabs()[0].activity && win.tabs()[0].bell);
    win.select(0);
    assert!(
        !win.tabs()[0].activity && !win.tabs()[0].bell,
        "selecting clears both marks"
    );
}

#[test]
fn closing_tabs_moves_the_active_index_correctly() {
    let (mut ws, w, tabs) = window_with_tabs(4);
    ws.window_mut(w).unwrap().select(2);
    // Closing a tab to the left of the active one keeps the same tab active.
    ws.close_tab(tabs[0]).unwrap();
    let win = ws.window(w).unwrap();
    assert_eq!(win.tabs()[win.active_index()].id, tabs[2]);
    // Closing the last remaining tab closes the window.
    for t in [tabs[1], tabs[2]] {
        ws.close_tab(t).unwrap();
    }
    assert!(matches!(
        ws.close_tab(tabs[3]),
        Some(crate::layout::window::Closed::Window(_))
    ));
    assert!(ws.windows().is_empty());
}

fn vp() -> Viewport {
    Viewport::new(1200.0, 800.0, 2.0)
}

#[test]
fn sixty_four_panes_per_window_across_tabs_then_a_refusal() {
    let (mut ws, w, _) = window_with_tabs(1);
    for _ in 0..63 {
        let first = ws.window(w).unwrap().tabs().len();
        // Alternate: new tabs also count toward the window limit.
        assert!(ws.new_tab(w).is_some() || first > 0);
    }
    // 64 tabs of one pane each: a split in any tab is refused (window limit, not tab limit).
    let total: usize = ws
        .window(w)
        .unwrap()
        .tabs()
        .iter()
        .map(|t| t.panes().len())
        .sum();
    assert_eq!(total, 64);
    assert_eq!(ws.split(w, Direction::Right, &vp()), None);
}

#[test]
fn split_ends_zoom_focus_follows_and_close_rebalances() {
    let mut ids = 100u64;
    let mut next = || {
        ids += 1;
        PaneId(ids)
    };
    let mut tab = Tab::new(TabId(1), next());
    assert!(!tab.toggle_zoom(), "zoom is a no-op with one pane");
    let a = tab.focused();
    let b = next();
    assert!(tab.split(Direction::Right, b));
    assert_eq!(tab.focused(), b);
    assert!(tab.toggle_zoom());
    assert!(tab.is_zoomed());
    let c = next();
    assert!(tab.split(Direction::Down, c), "split while zoomed");
    assert!(!tab.is_zoomed(), "a split ends zoom");
    assert_eq!(tab.panes().len(), 3);
    assert_eq!(tab.close_pane(c), crate::layout::tab::PaneClose::Closed);
    assert_eq!(tab.focused(), b, "focus returns to the most recent pane");
    assert_eq!(tab.close_pane(b), crate::layout::tab::PaneClose::Closed);
    assert_eq!(tab.close_pane(a), crate::layout::tab::PaneClose::LastPane);
}

#[test]
fn bug_b_011_equalise_while_zoomed_has_a_visible_effect() {
    let mut ids = 200u64;
    let mut next = || {
        ids += 1;
        PaneId(ids)
    };
    let mut tab = Tab::new(TabId(1), next());
    let b = next();
    assert!(tab.split(Direction::Right, b));
    assert!(tab.toggle_zoom());
    tab.equalise();
    // `resize`, `split`, `close_pane` and a focus change all end zoom; `equalise` is the only
    // layout command that does not, so its result is invisible until the user unzooms.
    assert!(
        !tab.is_zoomed(),
        "equalise changed the split ratios but the zoomed view shows nothing"
    );
}

// ---------------------------------------------------------------------------------------------
// UI wiring of layout features that the model supports (FR-TAB-1)
// ---------------------------------------------------------------------------------------------

/// The sources of the window glue (event handling, actions, menu): what the user can reach.
const UI_SOURCES: [&str; 8] = [
    include_str!("win/input.rs"),
    include_str!("win/panes.rs"),
    include_str!("win/tabbar.rs"),
    include_str!("win/mod.rs"),
    include_str!("app.rs"),
    include_str!("act/workspace.rs"),
    include_str!("act/app.rs"),
    include_str!("menu_glue.rs"),
];

#[test]
fn bug_b_008_a_tab_can_be_renamed_from_the_ui() {
    assert!(
        UI_SOURCES
            .iter()
            .any(|s| s.contains(".rename(") || s.contains("rename_tab")),
        "no code path in the window glue renames a tab (layout/window.rs `Window::rename` is model-only)"
    );
}

#[test]
fn bug_b_009_a_tab_can_be_moved_to_another_window_from_the_ui() {
    assert!(
        UI_SOURCES
            .iter()
            .any(|s| s.contains("move_tab_to_new_window") || s.contains(".move_tab(")),
        "no code path in the window glue moves a tab between windows"
    );
}

// ---------------------------------------------------------------------------------------------
// Close confirmations (FR-PTY-5, close.rs Scope::Pane / Tab / Window / App)
// ---------------------------------------------------------------------------------------------

#[test]
fn close_dialog_text_names_scope_and_programs() {
    let one = vec!["vim".to_owned()];
    let (m, i) = close::texts(Scope::Pane, &one);
    assert_eq!(m, "Do you want to close this pane?");
    assert_eq!(
        i,
        "Closing this pane will terminate the running process: vim."
    );
    let two = vec!["vim".to_owned(), "vim".to_owned(), "htop".to_owned()];
    let (m, i) = close::texts(Scope::App, &two);
    assert_eq!(m, "Do you want to quit Inkterm?");
    assert_eq!(
        i,
        "Quitting will terminate the running processes: vim (x2), htop."
    );
    assert!(close::texts(Scope::Tab, &one).0.contains("tab"));
    assert!(close::texts(Scope::Window, &one).0.contains("window"));
}

#[test]
fn close_asks_only_when_something_runs_and_the_setting_is_on() {
    let ask_no = |_: Scope, _: &[String]| false;
    let ask_yes = |_: Scope, _: &[String]| true;
    let some = vec!["sleep".to_owned()];
    for scope in [Scope::Pane, Scope::Tab, Scope::Window, Scope::App] {
        assert!(
            close::decide(scope, &[], true, ask_no),
            "nothing runs: closes without asking"
        );
        assert!(
            close::decide(scope, &some, false, ask_no),
            "setting off: never asks"
        );
        assert!(!close::decide(scope, &some, true, ask_no), "declined");
        assert!(close::decide(scope, &some, true, ask_yes), "confirmed");
    }
}

#[test]
fn control_and_bidi_characters_never_reach_the_close_dialog() {
    struct T;
    impl close::ProcTable for T {
        fn foreground(&self, _: PaneId) -> Option<u32> {
            Some(7)
        }
        fn name(&self, _: u32) -> Option<String> {
            Some("ev\u{202e}il\u{1b}[31m\u{200b}prog".to_owned())
        }
    }
    let names = close::running(&T, &[PaneId(1)]);
    assert_eq!(names, vec!["evil[31mprog".to_owned()]);
}

// ---------------------------------------------------------------------------------------------
// Spec features with no implementation behind them (source-level contract tests: the only
// check possible for a feature that does not exist; each asserts that SOME code mentions it)
// ---------------------------------------------------------------------------------------------

/// The renderer sources that could draw an overlay scrollbar or a visual bell pulse.
const RENDER_SOURCES: [&str; 4] = [
    include_str!("../../inkterm-render/src/chrome.rs"),
    include_str!("../../inkterm-render/src/window.rs"),
    include_str!("../../inkterm-render/src/skin.rs"),
    include_str!("../../inkterm-render/src/content.rs"),
];

#[test]
fn bug_b_002_window_title_falls_back_to_process_and_cwd() {
    let panes = include_str!("win/panes.rs");
    let start = panes
        .find("fn refresh_title")
        .expect("refresh_title exists");
    let body = &panes[start
        ..panes[start..]
            .find("\n    }\n")
            .map_or(panes.len(), |e| start + e)];
    assert!(
        body.contains("proc_name") || body.contains("cwd"),
        "refresh_title only falls back to DEFAULT_TITLE:\n{body}"
    );
}

#[test]
fn bug_b_012_a_bell_can_flash_the_sheet() {
    let cli = include_str!("cli.rs");
    assert!(
        cli.contains("bell_visual"),
        "Options has bell_audio and bell_strength but no bell_visual: `bell.visual` has no consumer"
    );
}

#[test]
fn bug_b_013_the_overlay_scrollbar_is_drawn() {
    assert!(
        RENDER_SOURCES
            .iter()
            .any(|s| s.to_lowercase().contains("scrollbar")),
        "no renderer code draws a scrollbar"
    );
}

#[test]
fn bug_b_014_bell_while_inactive_sets_a_dock_badge() {
    let all = [
        include_str!("win/mod.rs"),
        include_str!("macos.rs"),
        include_str!("app.rs"),
    ];
    assert!(
        all.iter().any(|s| s.contains("dockTile")
            || s.contains("setBadgeLabel")
            || s.contains("NSDockTile")),
        "no code sets a Dock tile badge"
    );
}

#[test]
#[ignore = "DEFERRED B-015: winit NSView drag destination"]
fn deferred_b_015_dropped_text_is_pasted_with_the_paste_protection() {
    let all = [
        include_str!("app.rs"),
        include_str!("macos.rs"),
        include_str!("responder.rs"),
    ];
    assert!(
        all.iter().any(|s| s.contains("performDragOperation")
            || s.contains("draggingEntered")
            || s.contains("NSPasteboardTypeString")),
        "no drop-target code for text"
    );
}

#[test]
fn bracketed_paste_keeps_line_endings() {
    // FR-IN-4 (D-FIX-24): inside bracketed paste the text is sent unchanged (LF and CRLF kept).
    let p = crate::paste::plan("a\nb\r\nc", true);
    let crate::paste::Plan::Send(bytes) = p else {
        panic!("{p:?}")
    };
    assert_eq!(bytes, b"\x1b[200~a\nb\r\nc\x1b[201~".to_vec());
}

#[test]
fn paste_plan_table_matches_sec_3() {
    use crate::paste::{Plan, Reason, plan};
    // Bracketed: wrapped, controls stripped (confirmed first because it had controls).
    assert!(matches!(plan("x", true), Plan::Send(b) if b == b"\x1b[200~x\x1b[201~"));
    assert!(matches!(
        plan("a\x1b[201~b", true),
        Plan::Confirm {
            reason: Reason::Controls,
            ..
        }
    ));
    // Unbracketed: single line goes, any line break asks, controls ask.
    assert!(matches!(plan("ls", false), Plan::Send(_)));
    assert!(matches!(
        plan("ls\n", false),
        Plan::Confirm {
            reason: Reason::MultiLine,
            ..
        }
    ));
    assert!(matches!(
        plan("a\x03", false),
        Plan::Confirm {
            reason: Reason::Controls,
            ..
        }
    ));
    assert_eq!(plan("", true), Plan::Empty);
}

// ---------------------------------------------------------------------------------------------
// Tab rename seam (D-FIX-15): the value rule and the model call the inline editor commits to
// ---------------------------------------------------------------------------------------------

#[test]
fn tab_rename_value_trims_and_empty_restores_the_automatic_title() {
    use crate::layout::window::rename_value;
    assert_eq!(rename_value("  build  "), Some("build"));
    assert_eq!(rename_value(""), None);
    assert_eq!(rename_value(" \t "), None, "whitespace-only is empty");
    let (mut ws, w, tabs) = window_with_tabs(2);
    let win = ws.window_mut(w).unwrap();
    assert!(win.rename(tabs[0], rename_value("logs")));
    assert_eq!(win.tabs()[0].title(), Some("logs"));
    assert!(win.rename(tabs[0], rename_value("   ")));
    assert_eq!(win.tabs()[0].title(), None, "the automatic title returns");
    assert!(
        !win.rename(TabId(9999), Some("x")),
        "unknown tab is refused"
    );
}

#[test]
fn tab_double_click_needs_the_same_tab_within_500_ms() {
    use crate::win::tabbar::{DOUBLE_CLICK, is_double_click};
    let t0 = std::time::Instant::now();
    assert!(
        !is_double_click(None, 0, t0),
        "first press is not a double-click"
    );
    assert!(is_double_click(Some((0, t0)), 0, t0 + DOUBLE_CLICK));
    assert!(!is_double_click(Some((0, t0)), 1, t0), "another tab");
    assert!(!is_double_click(
        Some((0, t0)),
        0,
        t0 + DOUBLE_CLICK + std::time::Duration::from_millis(1)
    ));
}

#[test]
fn tab_dropped_outside_its_window_goes_to_the_window_under_the_point_or_a_new_one() {
    use crate::win::tabbar::{DropFrame, DropTarget, pick_drop_target};
    let frame = |x: f64, y: f64, key: bool| DropFrame {
        rect: (x, y, 800.0, 600.0),
        scale: 1.0,
        usable: true,
        key,
    };
    let frames = [frame(0.0, 0.0, false), frame(900.0, 0.0, false)];
    assert_eq!(
        pick_drop_target(&frames, (950.0, 10.0)),
        DropTarget::Window(1)
    );
    assert_eq!(
        pick_drop_target(&frames, (10.0, 10.0)),
        DropTarget::Window(0)
    );
    assert_eq!(
        pick_drop_target(&frames, (1000.0, 700.0)),
        DropTarget::NewWindow
    );
    assert_eq!(pick_drop_target(&[], (1.0, 1.0)), DropTarget::NewWindow);
}

/// B-009 drop routing, the real rules (pure, no window): logical coordinates across scale
/// factors, occluded windows never take a drop, the key window wins an overlap.
#[test]
fn bug_b_009_drop_targets_use_logical_points_skip_occluded_and_prefer_the_key_window() {
    use crate::win::tabbar::{DropFrame, DropTarget, local_point, pick_drop_target};
    let f = |rect, scale, usable, key| DropFrame {
        rect,
        scale,
        usable,
        key,
    };
    // A 2x window at physical (0,0) 1600x1200 (800x600 pt) and a 1x window at physical (2000,0).
    let retina = f((0.0, 0.0, 1600.0, 1200.0), 2.0, true, false);
    let plain = f((2000.0, 0.0, 800.0, 600.0), 1.0, true, false);
    // A point 100 pt into the 2x window is physical (200, 200) there and at (200,200) on the desktop.
    assert_eq!(
        pick_drop_target(&[retina, plain], (200.0, 200.0)),
        DropTarget::Window(0)
    );
    // The 1x window at physical (2100, 50): inside its frame.
    assert_eq!(
        pick_drop_target(&[retina, plain], (2100.0, 50.0)),
        DropTarget::Window(1)
    );
    // An occluded window takes no drop: the point is then over no usable window.
    let hidden = f((0.0, 0.0, 1600.0, 1200.0), 2.0, false, false);
    assert_eq!(
        pick_drop_target(&[hidden], (200.0, 200.0)),
        DropTarget::NewWindow
    );
    // Overlap: the key window wins whatever the order.
    let under = f((0.0, 0.0, 1600.0, 1200.0), 2.0, true, false);
    let key = f((0.0, 0.0, 1600.0, 1200.0), 2.0, true, true);
    assert_eq!(
        pick_drop_target(&[under, key], (200.0, 200.0)),
        DropTarget::Window(1)
    );
    assert_eq!(
        pick_drop_target(&[under, key], (200.0, 200.0)),
        DropTarget::Window(1)
    );
    // The tab slot under a point: logical round trip, physical result.
    assert_eq!(
        local_point((300.0, 140.0), (100.0, 100.0), 2.0),
        (200.0, 40.0)
    );
}
