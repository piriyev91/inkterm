//! The decisions of the sidebar's keys (FR-SB-11, D286, D287), as pure functions: which
//! workspace a workspace chord selects, what Cmd+B stores, which keys the sidebar's focus mode
//! takes and what each does to the selection, and the scroll that keeps the selection in view. The
//! window glue is `win/sidebar_focus.rs`; the actions and their default chords are
//! `inkterm-config/src/keys.rs`.

use inkterm_config::keys::{Action, Mods};
use inkterm_workspace::config::{Mode, Presentation, SidebarConfig, presentation};
use inkterm_workspace::nav::{self, Dir};
use inkterm_workspace::{RowTarget, SpaceId, TabRef};
use winit::keyboard::{Key as WKey, NamedKey as WNamed};

/// A workspace chord's target: the next or previous workspace (wrapping) or a numbered one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SpaceNav {
    /// The next (`true`) or previous (`false`) workspace, with wraparound.
    Cycle(bool),
    /// Workspace 1..8; 9 is the last one.
    Number(u8),
}

/// The navigation a workspace action stands for; `None` for any other action.
#[must_use]
pub(crate) fn workspace_nav(action: Action) -> Option<SpaceNav> {
    Some(match action {
        Action::NextWorkspace => SpaceNav::Cycle(true),
        Action::PreviousWorkspace => SpaceNav::Cycle(false),
        Action::GotoWorkspace1 => SpaceNav::Number(1),
        Action::GotoWorkspace2 => SpaceNav::Number(2),
        Action::GotoWorkspace3 => SpaceNav::Number(3),
        Action::GotoWorkspace4 => SpaceNav::Number(4),
        Action::GotoWorkspace5 => SpaceNav::Number(5),
        Action::GotoWorkspace6 => SpaceNav::Number(6),
        Action::GotoWorkspace7 => SpaceNav::Number(7),
        Action::GotoWorkspace8 => SpaceNav::Number(8),
        Action::LastWorkspace => SpaceNav::Number(9),
        _ => return None,
    })
}

/// The workspace `nav` selects among `spaces` (in list order) when `active` is shown. `None` when
/// there is no such workspace or it is the shown one already (nothing to switch).
#[must_use]
pub(crate) fn space_target(spaces: &[SpaceId], active: usize, nav: SpaceNav) -> Option<SpaceId> {
    let len = spaces.len();
    let index = match nav {
        SpaceNav::Cycle(forward) => {
            nav::cycle(len, active, if forward { Dir::Next } else { Dir::Prev })
        }
        SpaceNav::Number(n) => nav::goto_number(len, n),
    }?;
    (index != active.min(len.saturating_sub(1)))
        .then(|| spaces.get(index).copied())
        .flatten()
}

/// What Cmd+B stores as the window's override (FR-SB-4): the opposite of the sidebar's state
/// without the narrow rule (a narrow window still flips the saved choice, D-SB-i). `None` when
/// nothing changes: `sidebar.mode = "never"` ignores the key.
#[must_use]
pub(crate) fn toggled_shown(
    config: &SidebarConfig,
    shown: Option<bool>,
    spaces: usize,
) -> Option<bool> {
    if config.mode == Mode::Never {
        return None;
    }
    let expanded = presentation(config, shown, spaces, false) == Presentation::Expanded;
    Some(!expanded)
}

/// A key the sidebar's focus mode takes (D287).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FocusKey {
    /// Selection up.
    Up,
    /// Selection down.
    Down,
    /// Collapse, or move to the parent.
    Left,
    /// Expand, or move to the first child.
    Right,
    /// First row.
    Home,
    /// Last row.
    End,
    /// Enter or Space: act as a click and return the focus to the terminal.
    Activate,
    /// Esc: return the focus without change.
    Leave,
    /// F2: rename.
    Rename,
    /// Cmd+Backspace: close, with the confirmation.
    Close,
    /// Cmd+Option+Up: move the workspace or tab up.
    MoveUp,
    /// Cmd+Option+Down: move the workspace or tab down.
    MoveDown,
    /// A letter or digit: jump to the next row that starts with it.
    Jump(char),
}

impl FocusKey {
    /// Whether a key repeat fires it again.
    #[must_use]
    pub(crate) fn repeats(self) -> bool {
        matches!(
            self,
            Self::Up
                | Self::Down
                | Self::Left
                | Self::Right
                | Self::Home
                | Self::End
                | Self::MoveUp
                | Self::MoveDown
                | Self::Jump(_)
        )
    }
}

/// The focus-mode key of a press: `key` is the logical key, `mods` the chord modifiers.
#[must_use]
pub(crate) fn focus_key(key: &WKey, mods: Mods) -> Option<FocusKey> {
    let plain = mods.is_empty();
    match key {
        WKey::Named(named) => match named {
            WNamed::ArrowUp if plain => Some(FocusKey::Up),
            WNamed::ArrowDown if plain => Some(FocusKey::Down),
            WNamed::ArrowLeft if plain => Some(FocusKey::Left),
            WNamed::ArrowRight if plain => Some(FocusKey::Right),
            WNamed::Home if plain => Some(FocusKey::Home),
            WNamed::End if plain => Some(FocusKey::End),
            WNamed::Enter | WNamed::Space if plain => Some(FocusKey::Activate),
            WNamed::Escape if plain => Some(FocusKey::Leave),
            WNamed::F2 if plain => Some(FocusKey::Rename),
            WNamed::Backspace if only(mods, true, false) => Some(FocusKey::Close),
            WNamed::ArrowUp if only(mods, true, true) => Some(FocusKey::MoveUp),
            WNamed::ArrowDown if only(mods, true, true) => Some(FocusKey::MoveDown),
            _ => None,
        },
        WKey::Character(s) if !mods.cmd && !mods.ctrl && !mods.opt => {
            let mut chars = s.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if c.is_alphanumeric() => {
                    Some(FocusKey::Jump(c.to_lowercase().next().unwrap_or(c)))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Whether focus mode may continue with the sidebar drawn as `presentation`: only an expanded
/// sidebar has rows to select. A collapsed or hidden one ends it, so it cannot come back when the
/// sidebar expands again.
#[must_use]
pub(crate) fn focus_survives(presentation: Presentation) -> bool {
    presentation == Presentation::Expanded
}

/// Where the Rename Tab action edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RenameTabAt {
    /// The tab's label in the tab bar.
    Bar,
    /// The tab's row in the sidebar (the bar is hidden while the sidebar is expanded).
    Row(TabRef),
    /// Nothing to rename.
    Nothing,
}

/// The place Rename Tab edits: the shown tab's row while the sidebar is expanded (it hides the
/// tab bar, FR-SB-5), else the bar.
#[must_use]
pub(crate) fn rename_tab_at(sidebar_expanded: bool, shown: Option<TabRef>) -> RenameTabAt {
    match (sidebar_expanded, shown) {
        (true, Some(tab)) => RenameTabAt::Row(tab),
        (true, None) => RenameTabAt::Nothing,
        (false, _) => RenameTabAt::Bar,
    }
}

/// The focus-mode key of text committed by the input method (a dead-key accent, a composed
/// letter): one letter or digit is type-to-jump; anything else is dropped. Never sent to the PTY.
#[must_use]
pub(crate) fn commit_focus_key(text: &str) -> Option<FocusKey> {
    focus_key(&WKey::Character(text.into()), Mods::default())
}

/// Exactly Cmd (and Option when `opt`), no Ctrl and no Shift.
fn only(mods: Mods, cmd: bool, opt: bool) -> bool {
    mods.cmd == cmd && mods.opt == opt && !mods.ctrl && !mods.shift
}

/// Where a key press goes while the sidebar has the keyboard focus. There is no variant that
/// reaches the PTY (D287: the keys never do).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FocusRoute {
    /// The sidebar takes it.
    Focus(FocusKey),
    /// An app shortcut: the bindings run it as usual (Cmd+T, Cmd+D, ...).
    App,
    /// Nothing takes it and it is not sent to the terminal either.
    Swallow,
}

/// The route of a press in focus mode: the sidebar's keys come first (Cmd+Option+Up moves a row
/// here instead of focusing the pane above), then any bound app shortcut, else the key is dropped.
#[must_use]
pub(crate) fn route_in_focus(key: &WKey, mods: Mods, bound: bool) -> FocusRoute {
    match focus_key(key, mods) {
        Some(k) => FocusRoute::Focus(k),
        None if bound => FocusRoute::App,
        None => FocusRoute::Swallow,
    }
}

/// One selectable row of the sidebar, in list order.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NavRow {
    /// The row.
    pub(crate) target: RowTarget,
    /// 0 workspace, 1 tab, 2 pane.
    pub(crate) depth: u8,
    /// `Some(expanded)` for a row with a disclosure triangle.
    pub(crate) expanded: Option<bool>,
    /// The label the type-to-jump matches.
    pub(crate) label: String,
}

/// What a focus key does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// Nothing changes.
    Stay,
    /// The selection moves to a row.
    Select(RowTarget),
    /// A row expands or collapses.
    SetExpanded(RowTarget, bool),
    /// Show the row and return the focus to the terminal.
    Activate(RowTarget),
    /// Return the focus to the terminal.
    Leave,
    /// Rename the row.
    Rename(RowTarget),
    /// Close the row, with its confirmation.
    Close(RowTarget),
    /// Move the workspace or tab one place (`true`: down).
    Move(RowTarget, bool),
}

/// What `key` does with `rows` and the `selected` row. A selection that is not in the list counts
/// as the first row.
#[must_use]
pub(crate) fn step(rows: &[NavRow], selected: Option<RowTarget>, key: FocusKey) -> Step {
    if key == FocusKey::Leave {
        return Step::Leave;
    }
    if rows.is_empty() {
        return Step::Stay;
    }
    let pos = selected
        .and_then(|t| rows.iter().position(|r| r.target == t))
        .unwrap_or(0);
    let here = &rows[pos];
    let select = |i: usize| {
        if rows[i].target == here.target {
            Step::Stay
        } else {
            Step::Select(rows[i].target)
        }
    };
    match key {
        FocusKey::Leave => Step::Leave,
        FocusKey::Up => select(pos.saturating_sub(1)),
        FocusKey::Down => select((pos + 1).min(rows.len() - 1)),
        FocusKey::Home => select(0),
        FocusKey::End => select(rows.len() - 1),
        FocusKey::Left => match here.expanded {
            Some(true) => Step::SetExpanded(here.target, false),
            _ => rows[..pos]
                .iter()
                .rposition(|r| r.depth < here.depth)
                .map_or(Step::Stay, select),
        },
        FocusKey::Right => match here.expanded {
            Some(false) => Step::SetExpanded(here.target, true),
            Some(true) if rows.get(pos + 1).is_some_and(|r| r.depth > here.depth) => {
                select(pos + 1)
            }
            _ => Step::Stay,
        },
        FocusKey::Activate => Step::Activate(here.target),
        FocusKey::Rename => Step::Rename(here.target),
        FocusKey::Close => Step::Close(here.target),
        FocusKey::MoveUp | FocusKey::MoveDown => match here.target {
            RowTarget::Space(_) | RowTarget::Tab(_) => {
                Step::Move(here.target, key == FocusKey::MoveDown)
            }
            RowTarget::Pane(_) => Step::Stay,
        },
        FocusKey::Jump(c) => {
            // The next row after the selection, wrapping, whose label starts with `c`.
            let order = (pos + 1..rows.len()).chain(0..pos);
            order
                .into_iter()
                .find(|&i| {
                    rows[i]
                        .label
                        .chars()
                        .next()
                        .is_some_and(|f| f.to_lowercase().next() == Some(c))
                })
                .map_or(Step::Stay, select)
        }
    }
}

/// The index a one-place move lands on in a list of `len`, or `None` at the end of the list.
#[must_use]
pub(crate) fn move_index(len: usize, index: usize, down: bool) -> Option<usize> {
    if down {
        (index + 1 < len).then_some(index + 1)
    } else {
        index.checked_sub(1)
    }
}

/// The scroll offset that shows the row `[row_y, row_y + row_h)` (unscrolled content
/// coordinates) inside the rows area `[top, bottom)`: unchanged when it is in view already.
#[must_use]
pub(crate) fn reveal_scroll(scroll: f64, row_y: f64, row_h: f64, top: f64, bottom: f64) -> f64 {
    let y = row_y - scroll;
    if y < top {
        (row_y - top).max(0.0)
    } else if y + row_h > bottom {
        (row_y + row_h - bottom).max(0.0)
    } else {
        scroll
    }
}

#[cfg(test)]
#[allow(
    clippy::float_cmp,
    reason = "the inputs are exact binary fractions, so the results compare exactly"
)]
mod tests {
    use super::*;
    use inkterm_workspace::config::Collapse;
    use inkterm_workspace::{PaneRef, SpaceId, TabRef};

    fn space(n: u64) -> SpaceId {
        SpaceId::new(n)
    }

    fn tab(n: u64) -> RowTarget {
        RowTarget::Tab(TabRef::new(n))
    }

    fn cfg(mode: Mode) -> SidebarConfig {
        SidebarConfig {
            mode,
            collapsed: Collapse::Strip,
            ..SidebarConfig::default()
        }
    }

    const NONE: Mods = Mods {
        cmd: false,
        ctrl: false,
        opt: false,
        shift: false,
    };
    const CMD: Mods = Mods { cmd: true, ..NONE };
    const SHIFT: Mods = Mods {
        shift: true,
        ..NONE
    };
    const CMD_OPT: Mods = Mods {
        cmd: true,
        opt: true,
        ..NONE
    };

    #[test]
    fn workspace_actions_map_to_a_navigation_and_nothing_else_does() {
        for a in Action::ALL {
            let want = matches!(
                a,
                Action::NextWorkspace
                    | Action::PreviousWorkspace
                    | Action::LastWorkspace
                    | Action::GotoWorkspace1
                    | Action::GotoWorkspace2
                    | Action::GotoWorkspace3
                    | Action::GotoWorkspace4
                    | Action::GotoWorkspace5
                    | Action::GotoWorkspace6
                    | Action::GotoWorkspace7
                    | Action::GotoWorkspace8
            );
            assert_eq!(workspace_nav(*a).is_some(), want, "{}", a.name());
        }
        assert_eq!(
            workspace_nav(Action::GotoWorkspace3),
            Some(SpaceNav::Number(3))
        );
        assert_eq!(
            workspace_nav(Action::LastWorkspace),
            Some(SpaceNav::Number(9))
        );
    }

    #[test]
    fn a_workspace_chord_selects_the_target_and_wraps() {
        let ids = [space(1), space(2), space(3)];
        assert_eq!(space_target(&ids, 0, SpaceNav::Cycle(true)), Some(space(2)));
        assert_eq!(space_target(&ids, 2, SpaceNav::Cycle(true)), Some(space(1)));
        assert_eq!(
            space_target(&ids, 0, SpaceNav::Cycle(false)),
            Some(space(3))
        );
        assert_eq!(space_target(&ids, 0, SpaceNav::Number(3)), Some(space(3)));
        // 9 is the last one, however many there are.
        assert_eq!(space_target(&ids, 0, SpaceNav::Number(9)), Some(space(3)));
        // A number past the list, the shown one and a lone workspace switch nothing.
        assert_eq!(space_target(&ids, 0, SpaceNav::Number(4)), None);
        assert_eq!(space_target(&ids, 1, SpaceNav::Number(2)), None);
        assert_eq!(space_target(&ids[..1], 0, SpaceNav::Cycle(true)), None);
        assert_eq!(space_target(&[], 0, SpaceNav::Number(9)), None);
    }

    #[test]
    fn cmd_b_flips_the_saved_choice_in_every_mode() {
        // Auto: hidden with one workspace, a strip with two; Cmd+B expands, then collapses.
        let auto = cfg(Mode::Auto);
        assert_eq!(toggled_shown(&auto, None, 1), Some(true));
        assert_eq!(toggled_shown(&auto, Some(true), 1), Some(false));
        assert_eq!(toggled_shown(&auto, None, 2), Some(false));
        assert_eq!(toggled_shown(&auto, Some(false), 2), Some(true));
        // Always: expanded until collapsed.
        let always = cfg(Mode::Always);
        assert_eq!(toggled_shown(&always, None, 1), Some(false));
        assert_eq!(toggled_shown(&always, Some(false), 1), Some(true));
        // Never ignores the key (D-SB-i).
        let never = cfg(Mode::Never);
        assert_eq!(toggled_shown(&never, None, 3), None);
        assert_eq!(toggled_shown(&never, Some(true), 3), None);
    }

    #[test]
    fn cmd_b_pressed_twice_returns_to_the_start() {
        for mode in [Mode::Auto, Mode::Always] {
            for spaces in [1, 2, 5] {
                let config = cfg(mode);
                let first = toggled_shown(&config, None, spaces);
                let second = toggled_shown(&config, first, spaces);
                let start = presentation(&config, None, spaces, false);
                assert_ne!(
                    presentation(&config, first, spaces, false),
                    start,
                    "{mode:?} {spaces}: the first press changes the look"
                );
                assert_eq!(
                    presentation(&config, second, spaces, false),
                    start,
                    "{mode:?} {spaces}: the second press restores it"
                );
            }
        }
    }

    #[test]
    fn a_narrow_window_still_flips_the_saved_choice() {
        // The drawn strip of a narrow window does not hide the saved state from the toggle.
        let auto = cfg(Mode::Always);
        assert_eq!(presentation(&auto, None, 1, true), Presentation::Strip);
        assert_eq!(toggled_shown(&auto, None, 1), Some(false));
    }

    #[test]
    fn the_focus_keys_of_the_spec() {
        let k = |key: WNamed, mods| focus_key(&WKey::Named(key), mods);
        assert_eq!(k(WNamed::ArrowUp, NONE), Some(FocusKey::Up));
        assert_eq!(k(WNamed::ArrowDown, NONE), Some(FocusKey::Down));
        assert_eq!(k(WNamed::ArrowLeft, NONE), Some(FocusKey::Left));
        assert_eq!(k(WNamed::ArrowRight, NONE), Some(FocusKey::Right));
        assert_eq!(k(WNamed::Home, NONE), Some(FocusKey::Home));
        assert_eq!(k(WNamed::End, NONE), Some(FocusKey::End));
        assert_eq!(k(WNamed::Enter, NONE), Some(FocusKey::Activate));
        assert_eq!(k(WNamed::Space, NONE), Some(FocusKey::Activate));
        assert_eq!(k(WNamed::Escape, NONE), Some(FocusKey::Leave));
        assert_eq!(k(WNamed::F2, NONE), Some(FocusKey::Rename));
        assert_eq!(k(WNamed::Backspace, CMD), Some(FocusKey::Close));
        assert_eq!(k(WNamed::ArrowUp, CMD_OPT), Some(FocusKey::MoveUp));
        assert_eq!(k(WNamed::ArrowDown, CMD_OPT), Some(FocusKey::MoveDown));
        // A plain Backspace or a modified arrow is not the sidebar's.
        assert_eq!(k(WNamed::Backspace, NONE), None);
        assert_eq!(k(WNamed::ArrowUp, CMD), None);
        assert_eq!(k(WNamed::ArrowUp, SHIFT), None);
        assert_eq!(k(WNamed::Tab, NONE), None);
    }

    #[test]
    fn typing_a_letter_jumps_on_every_layout() {
        let ch = |s: &str, mods| focus_key(&WKey::Character(s.into()), mods);
        assert_eq!(ch("a", NONE), Some(FocusKey::Jump('a')));
        assert_eq!(ch("A", SHIFT), Some(FocusKey::Jump('a')));
        assert_eq!(ch("7", NONE), Some(FocusKey::Jump('7')));
        // Azerbaijani, Turkish-Q and Russian letters jump by the typed character.
        assert_eq!(ch("\u{259}", NONE), Some(FocusKey::Jump('\u{259}')));
        assert_eq!(ch("\u{131}", NONE), Some(FocusKey::Jump('\u{131}')));
        assert_eq!(ch("\u{11f}", NONE), Some(FocusKey::Jump('\u{11f}')));
        assert_eq!(ch("\u{444}", NONE), Some(FocusKey::Jump('\u{444}')));
        assert_eq!(ch("\u{424}", SHIFT), Some(FocusKey::Jump('\u{444}')));
        // Cmd, Option and Control chords and punctuation are not type-to-jump.
        assert_eq!(ch("a", CMD), None);
        assert_eq!(ch("a", Mods { opt: true, ..NONE }), None);
        assert_eq!(ch("a", Mods { ctrl: true, ..NONE }), None);
        assert_eq!(ch("-", NONE), None);
    }

    #[test]
    fn focus_mode_ends_with_the_expanded_sidebar() {
        assert!(focus_survives(Presentation::Expanded));
        assert!(!focus_survives(Presentation::Strip));
        assert!(!focus_survives(Presentation::Hidden));
        // Every path that changes the sidebar re-checks it, and a swallowed focus key leaves a
        // carried lamp alone.
        let glue = include_str!("win/sidebar_glue.rs");
        let at = glue.find("pub(crate) fn sidebar_changed").unwrap();
        assert!(glue[at..at + 600].contains("sidebar_focus_validate("));
        let input = include_str!("win/input.rs");
        let at = input.find("// shortcuts are classified below.").unwrap();
        assert!(input[at..at + 250].contains("carry.held()"));
        assert!(input[at..at + 250].contains("!self.sidebar_focus_active()"));
    }

    #[test]
    fn rename_tab_edits_the_row_while_the_sidebar_hides_the_bar() {
        let t = TabRef::new(4);
        assert_eq!(rename_tab_at(true, Some(t)), RenameTabAt::Row(t));
        assert_eq!(rename_tab_at(true, None), RenameTabAt::Nothing);
        assert_eq!(rename_tab_at(false, Some(t)), RenameTabAt::Bar);
        assert_eq!(rename_tab_at(false, None), RenameTabAt::Bar);
    }

    #[test]
    fn committed_ime_text_is_a_jump_or_dropped() {
        assert_eq!(commit_focus_key("\u{e9}"), Some(FocusKey::Jump('\u{e9}')));
        assert_eq!(commit_focus_key("\u{444}"), Some(FocusKey::Jump('\u{444}')));
        // Multi-character commits, punctuation and empty text are dropped.
        assert_eq!(commit_focus_key("ab"), None);
        assert_eq!(commit_focus_key("\u{3053}\u{3093}"), None);
        assert_eq!(commit_focus_key("`"), None);
        assert_eq!(commit_focus_key(""), None);
    }

    #[test]
    fn the_ime_entry_points_are_gated_by_focus_mode() {
        // `ime_commit` and `ime_preedit_sel` are the only ways composed text reaches the PTY
        // (the key handler sends nothing in focus mode): both must test the focus first.
        let src = include_str!("win/ime.rs");
        for name in ["fn ime_preedit_sel(", "fn ime_commit("] {
            let at = src.find(name).expect(name);
            let body = &src[at..at + 600];
            assert!(
                body.contains("sidebar_focus_active()"),
                "{name} is not gated by the sidebar's focus mode"
            );
        }
    }

    #[test]
    fn focus_mode_keys_never_reach_the_pty() {
        // Every key is the sidebar's, an app shortcut or dropped: the route type has no
        // "terminal" outcome, and an unbound key is swallowed, never passed on.
        let keys: Vec<(WKey, Mods)> = vec![
            (WKey::Named(WNamed::ArrowUp), NONE),
            (WKey::Named(WNamed::ArrowLeft), CMD),
            (WKey::Named(WNamed::Backspace), CMD),
            (WKey::Named(WNamed::Backspace), NONE),
            (WKey::Named(WNamed::Tab), NONE),
            (WKey::Named(WNamed::Enter), SHIFT),
            (WKey::Named(WNamed::F5), NONE),
            (WKey::Character("x".into()), NONE),
            (WKey::Character("x".into()), CMD),
            (WKey::Character("-".into()), NONE),
            (WKey::Character("\u{444}".into()), NONE),
        ];
        for (key, mods) in keys {
            match route_in_focus(&key, mods, false) {
                FocusRoute::Focus(_) | FocusRoute::Swallow => {}
                FocusRoute::App => panic!("{key:?} {mods:?}: an unbound key must not pass on"),
            }
        }
    }

    #[test]
    fn app_shortcuts_still_work_in_focus_mode() {
        // Cmd+T, Cmd+D ...: bound, not a focus key, so the bindings run them.
        let t = WKey::Character("t".into());
        assert_eq!(route_in_focus(&t, CMD, true), FocusRoute::App);
        let d = WKey::Character("d".into());
        assert_eq!(route_in_focus(&d, CMD, true), FocusRoute::App);
        // Ctrl+Tab (next tab) and Shift+PageUp (scroll) are bound without Cmd.
        let tab = WKey::Named(WNamed::Tab);
        let ctrl = Mods { ctrl: true, ..NONE };
        assert_eq!(route_in_focus(&tab, ctrl, true), FocusRoute::App);
        // The sidebar's own chord wins over the pane-focus binding of the same keys.
        let up = WKey::Named(WNamed::ArrowUp);
        assert_eq!(
            route_in_focus(&up, CMD_OPT, true),
            FocusRoute::Focus(FocusKey::MoveUp)
        );
        // A bound plain key (a user rebinding of F5) still runs.
        let f5 = WKey::Named(WNamed::F5);
        assert_eq!(route_in_focus(&f5, NONE, true), FocusRoute::App);
    }

    fn rows() -> Vec<NavRow> {
        let row = |target, depth, expanded, label: &str| NavRow {
            target,
            depth,
            expanded,
            label: label.to_owned(),
        };
        vec![
            row(RowTarget::Space(space(1)), 0, Some(true), "api"),
            row(tab(1), 1, Some(true), "build"),
            row(RowTarget::Pane(PaneRef::new(1)), 2, None, "cargo"),
            row(RowTarget::Pane(PaneRef::new(2)), 2, None, "tests"),
            row(tab(2), 1, None, "shell"),
            row(RowTarget::Space(space(2)), 0, Some(false), "Docs"),
        ]
    }

    #[test]
    fn up_down_home_end_move_the_selection_and_stop_at_the_ends() {
        let r = rows();
        let at = |i: usize| Some(r[i].target);
        assert_eq!(step(&r, at(1), FocusKey::Down), Step::Select(r[2].target));
        assert_eq!(step(&r, at(1), FocusKey::Up), Step::Select(r[0].target));
        assert_eq!(step(&r, at(0), FocusKey::Up), Step::Stay);
        assert_eq!(step(&r, at(5), FocusKey::Down), Step::Stay);
        assert_eq!(step(&r, at(3), FocusKey::Home), Step::Select(r[0].target));
        assert_eq!(step(&r, at(3), FocusKey::End), Step::Select(r[5].target));
        // No selection yet counts as the first row.
        assert_eq!(step(&r, None, FocusKey::Down), Step::Select(r[1].target));
        assert_eq!(step(&[], None, FocusKey::Down), Step::Stay);
    }

    #[test]
    fn left_collapses_or_goes_to_the_parent_right_expands_or_goes_to_the_child() {
        let r = rows();
        let at = |i: usize| Some(r[i].target);
        // Left on an expanded row collapses it; on a leaf it goes to the parent.
        assert_eq!(
            step(&r, at(0), FocusKey::Left),
            Step::SetExpanded(r[0].target, false)
        );
        assert_eq!(step(&r, at(3), FocusKey::Left), Step::Select(r[1].target));
        assert_eq!(step(&r, at(4), FocusKey::Left), Step::Select(r[0].target));
        // A top-level collapsed row has no parent.
        assert_eq!(step(&r, at(5), FocusKey::Left), Step::Stay);
        // Right on a collapsed row expands it; on an expanded one it goes to the first child.
        assert_eq!(
            step(&r, at(5), FocusKey::Right),
            Step::SetExpanded(r[5].target, true)
        );
        assert_eq!(step(&r, at(0), FocusKey::Right), Step::Select(r[1].target));
        assert_eq!(step(&r, at(1), FocusKey::Right), Step::Select(r[2].target));
        // A leaf has nothing to expand.
        assert_eq!(step(&r, at(4), FocusKey::Right), Step::Stay);
    }

    #[test]
    fn enter_escape_f2_close_and_move_name_the_selected_row() {
        let r = rows();
        let at = |i: usize| Some(r[i].target);
        assert_eq!(
            step(&r, at(4), FocusKey::Activate),
            Step::Activate(r[4].target)
        );
        assert_eq!(step(&r, at(4), FocusKey::Leave), Step::Leave);
        assert_eq!(step(&[], None, FocusKey::Leave), Step::Leave);
        assert_eq!(step(&r, at(4), FocusKey::Rename), Step::Rename(r[4].target));
        assert_eq!(step(&r, at(4), FocusKey::Close), Step::Close(r[4].target));
        assert_eq!(
            step(&r, at(0), FocusKey::MoveDown),
            Step::Move(r[0].target, true)
        );
        assert_eq!(
            step(&r, at(4), FocusKey::MoveUp),
            Step::Move(r[4].target, false)
        );
        // A pane row is not reordered by keys.
        assert_eq!(step(&r, at(2), FocusKey::MoveUp), Step::Stay);
    }

    #[test]
    fn type_to_jump_goes_to_the_next_row_with_that_letter_and_wraps() {
        let r = rows();
        let at = |i: usize| Some(r[i].target);
        // "s" finds "shell" after the selection; "d" finds "Docs" case-insensitively.
        assert_eq!(
            step(&r, at(0), FocusKey::Jump('s')),
            Step::Select(r[4].target)
        );
        assert_eq!(
            step(&r, at(0), FocusKey::Jump('d')),
            Step::Select(r[5].target)
        );
        // From the last row it wraps to the first match from the top.
        assert_eq!(
            step(&r, at(5), FocusKey::Jump('a')),
            Step::Select(r[0].target)
        );
        // The only match being the selection, or none at all, stays.
        assert_eq!(step(&r, at(5), FocusKey::Jump('d')), Step::Stay);
        assert_eq!(step(&r, at(0), FocusKey::Jump('z')), Step::Stay);
    }

    #[test]
    fn a_move_stops_at_the_ends_of_the_list() {
        assert_eq!(move_index(3, 0, false), None);
        assert_eq!(move_index(3, 0, true), Some(1));
        assert_eq!(move_index(3, 2, true), None);
        assert_eq!(move_index(3, 2, false), Some(1));
        assert_eq!(move_index(1, 0, true), None);
        assert_eq!(move_index(0, 0, true), None);
    }

    #[test]
    fn the_selection_scrolls_into_view_only_when_it_is_out() {
        // Rows area 40..200; a 22 pt row.
        assert_eq!(reveal_scroll(0.0, 60.0, 22.0, 40.0, 200.0), 0.0);
        // Below the area: its bottom edge lands on the bottom.
        assert_eq!(reveal_scroll(0.0, 300.0, 22.0, 40.0, 200.0), 122.0);
        // Above the area after a scroll: its top lands on the top.
        assert_eq!(reveal_scroll(200.0, 100.0, 22.0, 40.0, 200.0), 60.0);
        // Never negative.
        assert_eq!(reveal_scroll(30.0, 40.0, 22.0, 40.0, 200.0), 0.0);
    }
}
