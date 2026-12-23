//! Key chords (`"cmd+shift+d"`), the action list of SPEC 6 (`inkterm --list-actions`) and the
//! default bindings.

use std::collections::BTreeMap;
use std::fmt;
use std::fmt::Write as _;

/// Modifier set of a chord.
#[allow(clippy::struct_excessive_bools, reason = "one flag per modifier key")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Mods {
    /// Command.
    pub cmd: bool,
    /// Control.
    pub ctrl: bool,
    /// Option.
    pub opt: bool,
    /// Shift.
    pub shift: bool,
}

impl Mods {
    /// No modifier held.
    #[must_use]
    pub fn is_empty(self) -> bool {
        !(self.cmd || self.ctrl || self.opt || self.shift)
    }
}

/// Non-character keys a chord can name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NamedKey {
    /// Return.
    Enter,
    /// Tab.
    Tab,
    /// Escape.
    Escape,
    /// Space bar.
    Space,
    /// Backspace (delete backward).
    Backspace,
    /// Forward delete.
    Delete,
    /// Arrow up.
    Up,
    /// Arrow down.
    Down,
    /// Arrow left.
    Left,
    /// Arrow right.
    Right,
    /// Home.
    Home,
    /// End.
    End,
    /// Page up.
    PageUp,
    /// Page down.
    PageDown,
    /// Insert / Help.
    Insert,
    /// Function key F1..F20.
    F(u8),
}

const NAMED: [(&str, NamedKey); 14] = [
    ("enter", NamedKey::Enter),
    ("tab", NamedKey::Tab),
    ("escape", NamedKey::Escape),
    ("space", NamedKey::Space),
    ("backspace", NamedKey::Backspace),
    ("delete", NamedKey::Delete),
    ("up", NamedKey::Up),
    ("down", NamedKey::Down),
    ("left", NamedKey::Left),
    ("right", NamedKey::Right),
    ("home", NamedKey::Home),
    ("end", NamedKey::End),
    ("page_up", NamedKey::PageUp),
    ("page_down", NamedKey::PageDown),
];

/// Aliases accepted when parsing (canonical names are in `NAMED`).
const NAMED_ALIASES: [(&str, NamedKey); 6] = [
    ("return", NamedKey::Enter),
    ("esc", NamedKey::Escape),
    ("pageup", NamedKey::PageUp),
    ("pagedown", NamedKey::PageDown),
    ("insert", NamedKey::Insert),
    ("help", NamedKey::Insert),
];

/// Names of punctuation keys (useful where the character itself is awkward in TOML or in a
/// `+`-separated chord). The character is canonical except for `grave` and `plus`.
const CHAR_NAMES: [(&str, char); 12] = [
    ("grave", '`'),
    ("backtick", '`'),
    ("plus", '+'),
    ("minus", '-'),
    ("equal", '='),
    ("comma", ','),
    ("period", '.'),
    ("slash", '/'),
    ("backslash", '\\'),
    ("semicolon", ';'),
    ("bracketleft", '['),
    ("bracketright", ']'),
];

/// The key of a chord.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChordKey {
    /// A character key, by the character it types without modifiers (letters lower case;
    /// the layout-independent shortcut character of the app).
    Char(char),
    /// A named key.
    Named(NamedKey),
}

/// A key with modifiers, e.g. `cmd+shift+d`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Chord {
    /// Modifiers.
    pub mods: Mods,
    /// Key.
    pub key: ChordKey,
}

impl Chord {
    /// Parses a chord: modifiers `cmd` (`command`, `super`), `ctrl` (`control`), `opt`
    /// (`option`, `alt`), `shift`, then one key: a character (`d`, `]`, `=`), a named key
    /// (`enter`, `tab`, `escape`, `space`, `backspace`, `delete`, `up`, `down`, `left`,
    /// `right`, `home`, `end`, `page_up`, `page_down`, `insert`, `f1`..`f20`) or a
    /// punctuation name (`grave`, `plus`, `minus`, `equal`, ...). Case-insensitive.
    ///
    /// # Errors
    /// A message naming what is wrong: empty part, unknown modifier or key, repeated
    /// modifier, or a character key without a modifier (it would swallow typing).
    pub fn parse(s: &str) -> Result<Self, String> {
        let lower = s.trim().to_lowercase();
        // `None`: no separator, the whole string is the key.
        let (mods_part, key_part) = if lower == "+" {
            (None, "+")
        } else if let Some(rest) = lower.strip_suffix("++") {
            (Some(rest), "+")
        } else {
            match lower.rsplit_once('+') {
                Some((m, k)) => (Some(m), k),
                None => (None, lower.as_str()),
            }
        };
        if key_part.is_empty() {
            return Err(format!("chord {s:?} has no key"));
        }
        let mut mods = Mods::default();
        if let Some(mods_part) = mods_part {
            for part in mods_part.split('+') {
                let slot = match part {
                    "cmd" | "command" | "super" => &mut mods.cmd,
                    "ctrl" | "control" => &mut mods.ctrl,
                    "opt" | "option" | "alt" => &mut mods.opt,
                    "shift" => &mut mods.shift,
                    "" => return Err(format!("chord {s:?} has an empty part")),
                    other => {
                        return Err(format!(
                            "chord {s:?}: unknown modifier {other:?} (cmd, ctrl, opt, shift)"
                        ));
                    }
                };
                if *slot {
                    return Err(format!("chord {s:?} repeats the modifier {part:?}"));
                }
                *slot = true;
            }
        }
        let key =
            parse_key(key_part).ok_or_else(|| format!("chord {s:?}: unknown key {key_part:?}"))?;
        if mods.is_empty() && matches!(key, ChordKey::Char(_)) {
            return Err(format!(
                "chord {s:?}: a character key needs a modifier (it would replace typing)"
            ));
        }
        // D-FIX-16: Shift or Option alone still types a character with a printable key.
        let only_shift = mods.shift && !mods.cmd && !mods.ctrl && !mods.opt;
        let only_opt = mods.opt && !mods.cmd && !mods.ctrl && !mods.shift;
        if (only_shift || only_opt) && matches!(key, ChordKey::Char(_)) {
            return Err(format!(
                "`{s}`: Shift/Option alone with a printable key types a character"
            ));
        }
        Ok(Self { mods, key })
    }
}

fn parse_key(k: &str) -> Option<ChordKey> {
    if let Some((_, n)) = NAMED
        .iter()
        .chain(NAMED_ALIASES.iter())
        .find(|(name, _)| *name == k)
    {
        return Some(ChordKey::Named(*n));
    }
    if let Some((_, c)) = CHAR_NAMES.iter().find(|(name, _)| *name == k) {
        return Some(ChordKey::Char(*c));
    }
    if let Some(n) = k.strip_prefix('f').and_then(|d| d.parse::<u8>().ok())
        && (1..=20).contains(&n)
        && !k.starts_with("f0")
    {
        return Some(ChordKey::Named(NamedKey::F(n)));
    }
    let mut chars = k.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if !c.is_control() && !c.is_whitespace() => Some(ChordKey::Char(c)),
        _ => None,
    }
}

impl fmt::Display for ChordKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Char('`') => f.write_str("grave"),
            Self::Char('+') => f.write_str("plus"),
            Self::Char(c) => write!(f, "{c}"),
            Self::Named(NamedKey::F(n)) => write!(f, "f{n}"),
            Self::Named(NamedKey::Insert) => f.write_str("insert"),
            Self::Named(n) => {
                let name = NAMED
                    .iter()
                    .find(|(_, k)| *k == n)
                    .map_or("?", |(name, _)| name);
                f.write_str(name)
            }
        }
    }
}

impl fmt::Display for Chord {
    /// Canonical form: `cmd+ctrl+opt+shift+key`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (on, name) in [
            (self.mods.cmd, "cmd+"),
            (self.mods.ctrl, "ctrl+"),
            (self.mods.opt, "opt+"),
            (self.mods.shift, "shift+"),
        ] {
            if on {
                f.write_str(name)?;
            }
        }
        write!(f, "{}", self.key)
    }
}

macro_rules! actions {
    ($($var:ident = $name:literal, $desc:literal;)+) => {
        /// App actions bindable in `[keybindings]` (SPEC 6).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Action {
            $(#[doc = $desc] $var,)+
        }

        impl Action {
            /// Every action, in the order of SPEC 6.
            pub const ALL: &'static [Action] = &[$(Action::$var),+];

            /// Config name.
            #[must_use]
            pub fn name(self) -> &'static str {
                match self { $(Self::$var => $name,)+ }
            }

            /// One-line description.
            #[must_use]
            pub fn description(self) -> &'static str {
                match self { $(Self::$var => $desc,)+ }
            }

            /// Parses a config name.
            #[must_use]
            pub fn parse(s: &str) -> Option<Self> {
                match s { $($name => Some(Self::$var),)+ _ => None }
            }
        }
    };
}

actions! {
    NewWindow = "new_window", "Open a new window";
    NewTab = "new_tab", "Open a new tab";
    ClosePane = "close_pane", "Close the pane (then the tab, then the window)";
    CloseWindow = "close_window", "Close the window";
    CloseWindowEndSessions = "close_window_end_sessions", "Close the window and end its sessions (with `session.persistent`)";
    SplitRight = "split_right", "Split the pane to the right";
    SplitDown = "split_down", "Split the pane downward";
    FocusPaneLeft = "focus_pane_left", "Focus the pane to the left";
    FocusPaneRight = "focus_pane_right", "Focus the pane to the right";
    FocusPaneUp = "focus_pane_up", "Focus the pane above";
    FocusPaneDown = "focus_pane_down", "Focus the pane below";
    NextPane = "next_pane", "Focus the next pane";
    PreviousPane = "previous_pane", "Focus the previous pane";
    ResizePaneLeft = "resize_pane_left", "Move the pane's divider left";
    ResizePaneRight = "resize_pane_right", "Move the pane's divider right";
    ResizePaneUp = "resize_pane_up", "Move the pane's divider up";
    ResizePaneDown = "resize_pane_down", "Move the pane's divider down";
    ZoomPane = "zoom_pane", "Zoom the pane (toggle)";
    EqualizePanes = "equalize_panes", "Give all panes of the tab equal size";
    NextTab = "next_tab", "Select the next tab";
    PreviousTab = "previous_tab", "Select the previous tab";
    RenameTab = "rename_tab", "Rename the current tab (inline editor; no default shortcut)";
    GotoTab1 = "goto_tab_1", "Select tab 1";
    GotoTab2 = "goto_tab_2", "Select tab 2";
    GotoTab3 = "goto_tab_3", "Select tab 3";
    GotoTab4 = "goto_tab_4", "Select tab 4";
    GotoTab5 = "goto_tab_5", "Select tab 5";
    GotoTab6 = "goto_tab_6", "Select tab 6";
    GotoTab7 = "goto_tab_7", "Select tab 7";
    GotoTab8 = "goto_tab_8", "Select tab 8";
    LastTab = "last_tab", "Select the last tab";
    ToggleSidebar = "toggle_sidebar", "Show / collapse the sidebar (this window)";
    FocusSidebar = "focus_sidebar", "Move the keyboard focus to the sidebar and back (shows it if hidden)";
    NextWaiting = "next_waiting", "Go to the session that waits for you the longest, in any window";
    NewWorkspace = "new_workspace", "Open a new workspace after the shown one";
    CloseWorkspace = "close_workspace", "Close the workspace (no default shortcut)";
    RenameWorkspace = "rename_workspace", "Rename the workspace (inline editor; no default shortcut)";
    NextWorkspace = "next_workspace", "Select the next workspace";
    PreviousWorkspace = "previous_workspace", "Select the previous workspace";
    GotoWorkspace1 = "goto_workspace_1", "Select workspace 1";
    GotoWorkspace2 = "goto_workspace_2", "Select workspace 2";
    GotoWorkspace3 = "goto_workspace_3", "Select workspace 3";
    GotoWorkspace4 = "goto_workspace_4", "Select workspace 4";
    GotoWorkspace5 = "goto_workspace_5", "Select workspace 5";
    GotoWorkspace6 = "goto_workspace_6", "Select workspace 6";
    GotoWorkspace7 = "goto_workspace_7", "Select workspace 7";
    GotoWorkspace8 = "goto_workspace_8", "Select workspace 8";
    LastWorkspace = "last_workspace", "Select the last workspace";
    Copy = "copy", "Copy the selection";
    Paste = "paste", "Paste";
    PasteEscaped = "paste_escaped", "Paste escaped, as one line";
    SelectAll = "select_all", "Select all";
    Find = "find", "Open the search bar";
    FindNext = "find_next", "Next search match";
    FindPrevious = "find_previous", "Previous search match";
    ClearBuffer = "clear_buffer", "Clear the screen and the scrollback";
    ClearScrollback = "clear_scrollback", "Clear the scrollback, keep the screen";
    ExportText = "export_text", "Export the buffer as text";
    Print = "print", "Print the buffer";
    ScrollLineUp = "scroll_line_up", "Scroll up one line";
    ScrollLineDown = "scroll_line_down", "Scroll down one line";
    ScrollPageUp = "scroll_page_up", "Scroll up one page";
    ScrollPageDown = "scroll_page_down", "Scroll down one page";
    ScrollToTop = "scroll_to_top", "Scroll to the top of the scrollback";
    ScrollToBottom = "scroll_to_bottom", "Scroll to the bottom";
    PreviousPrompt = "previous_prompt", "Jump to the previous prompt (OSC 133; else one line up)";
    NextPrompt = "next_prompt", "Jump to the next prompt (OSC 133; else one line down)";
    SelectLastOutput = "select_last_output", "Select the last command's output";
    ZoomIn = "zoom_in", "Larger font (this window)";
    ZoomOut = "zoom_out", "Smaller font (this window)";
    ZoomReset = "zoom_reset", "Configured font size (this window)";
    Fullscreen = "fullscreen", "Toggle full screen";
    OpenSettings = "open_settings", "Open the Settings window";
    OpenConfigFile = "open_config_file", "Open the config file in the default editor";
    SecureKeyboardEntry = "secure_keyboard_entry", "Secure Keyboard Entry on / off (no default chord)";
    ToggleLamp = "toggle_lamp", "Lamp on / off";
    ToggleTheme = "toggle_theme", "Theme lamp / daylight";
    NarrowLight = "narrow_light", "Narrow the lamp fan (bottom model)";
    WidenLight = "widen_light", "Widen the lamp fan (bottom model)";
    TiltLightLeft = "tilt_light_left", "Tilt the lamp fan to the left (bottom model)";
    TiltLightRight = "tilt_light_right", "Tilt the lamp fan to the right (bottom model)";
    TogglePlain = "toggle_plain", "Plain mode on / off";
    ToggleQuickBar = "toggle_quick_bar", "Quick bar on / off";
    CycleWeather = "cycle_weather", "Weather: clear, rain, snow (no default chord)";
    ToggleHotkeyWindow = "toggle_hotkey_window", "Show / hide the hotkey window (global key: `hotkey_window.key`)";
    CheckForUpdates = "check_for_updates", "Check for a new Inkterm version (no default chord)";
    Help = "help", "Open the Inkterm guide";
    Quit = "quit", "Quit Inkterm";
    QuitEndSessions = "quit_end_sessions", "Quit and end every session (with `session.persistent`)";
}

/// What a `[keybindings]` entry does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binding {
    /// Run the action.
    Action(Action),
    /// `"none"`: remove the default binding of this chord (the key then reaches the
    /// terminal).
    Unbind,
}

/// The default bindings of SPEC 6 as `(chord, action)` pairs. Mouse gestures (context menu,
/// lamp carry) and the global hotkey (`hotkey_window.key`) are not chords of this table.
#[must_use]
pub fn default_bindings() -> Vec<(&'static str, Action)> {
    use Action as A;
    vec![
        ("cmd+n", A::NewWindow),
        ("cmd+t", A::NewTab),
        ("cmd+w", A::ClosePane),
        ("cmd+shift+w", A::CloseWindow),
        ("cmd+opt+shift+w", A::CloseWindowEndSessions),
        ("cmd+d", A::SplitRight),
        ("cmd+shift+d", A::SplitDown),
        ("cmd+opt+left", A::FocusPaneLeft),
        ("cmd+opt+right", A::FocusPaneRight),
        ("cmd+opt+up", A::FocusPaneUp),
        ("cmd+opt+down", A::FocusPaneDown),
        ("cmd+]", A::NextPane),
        ("cmd+[", A::PreviousPane),
        ("cmd+ctrl+left", A::ResizePaneLeft),
        ("cmd+ctrl+right", A::ResizePaneRight),
        ("cmd+ctrl+up", A::ResizePaneUp),
        ("cmd+ctrl+down", A::ResizePaneDown),
        ("cmd+shift+enter", A::ZoomPane),
        ("cmd+ctrl+=", A::EqualizePanes),
        ("cmd+shift+]", A::NextTab),
        ("cmd+shift+[", A::PreviousTab),
        ("ctrl+tab", A::NextTab),
        ("ctrl+shift+tab", A::PreviousTab),
        ("cmd+1", A::GotoTab1),
        ("cmd+2", A::GotoTab2),
        ("cmd+3", A::GotoTab3),
        ("cmd+4", A::GotoTab4),
        ("cmd+5", A::GotoTab5),
        ("cmd+6", A::GotoTab6),
        ("cmd+7", A::GotoTab7),
        ("cmd+8", A::GotoTab8),
        ("cmd+9", A::LastTab),
        ("cmd+b", A::ToggleSidebar),
        ("cmd+shift+e", A::FocusSidebar),
        ("cmd+j", A::NextWaiting),
        ("cmd+shift+n", A::NewWorkspace),
        ("cmd+ctrl+]", A::NextWorkspace),
        ("cmd+ctrl+[", A::PreviousWorkspace),
        ("cmd+ctrl+1", A::GotoWorkspace1),
        ("cmd+ctrl+2", A::GotoWorkspace2),
        ("cmd+ctrl+3", A::GotoWorkspace3),
        ("cmd+ctrl+4", A::GotoWorkspace4),
        ("cmd+ctrl+5", A::GotoWorkspace5),
        ("cmd+ctrl+6", A::GotoWorkspace6),
        ("cmd+ctrl+7", A::GotoWorkspace7),
        ("cmd+ctrl+8", A::GotoWorkspace8),
        ("cmd+ctrl+9", A::LastWorkspace),
        ("cmd+c", A::Copy),
        ("cmd+v", A::Paste),
        ("cmd+opt+v", A::PasteEscaped),
        ("cmd+a", A::SelectAll),
        ("cmd+f", A::Find),
        ("cmd+g", A::FindNext),
        ("cmd+shift+g", A::FindPrevious),
        ("cmd+k", A::ClearBuffer),
        ("cmd+opt+k", A::ClearScrollback),
        ("cmd+s", A::ExportText),
        ("cmd+p", A::Print),
        ("cmd+shift+up", A::ScrollLineUp),
        ("cmd+shift+down", A::ScrollLineDown),
        ("shift+page_up", A::ScrollPageUp),
        ("shift+page_down", A::ScrollPageDown),
        ("cmd+home", A::ScrollToTop),
        ("cmd+end", A::ScrollToBottom),
        ("cmd+up", A::PreviousPrompt),
        ("cmd+down", A::NextPrompt),
        ("cmd+shift+a", A::SelectLastOutput),
        ("cmd+=", A::ZoomIn),
        ("cmd+-", A::ZoomOut),
        ("cmd+0", A::ZoomReset),
        ("cmd+ctrl+f", A::Fullscreen),
        ("cmd+,", A::OpenSettings),
        ("cmd+l", A::ToggleLamp),
        ("cmd+shift+l", A::ToggleTheme),
        ("cmd+opt+[", A::NarrowLight),
        ("cmd+opt+]", A::WidenLight),
        ("cmd+opt+,", A::TiltLightLeft),
        ("cmd+opt+.", A::TiltLightRight),
        ("cmd+shift+p", A::TogglePlain),
        ("cmd+shift+b", A::ToggleQuickBar),
        ("cmd+shift+/", A::Help),
        ("cmd+q", A::Quit),
        ("cmd+opt+q", A::QuitEndSessions),
    ]
}

/// The default bindings merged with the user's `[keybindings]` (user entries replace the
/// default of the same chord; `"none"` removes it).
#[must_use]
pub fn effective_bindings(user: &BTreeMap<Chord, Binding>) -> BTreeMap<Chord, Action> {
    let mut out: BTreeMap<Chord, Action> = default_bindings()
        .into_iter()
        .filter_map(|(c, a)| Chord::parse(c).ok().map(|c| (c, a)))
        .collect();
    for (chord, binding) in user {
        match binding {
            Binding::Action(a) => {
                out.insert(*chord, *a);
            }
            Binding::Unbind => {
                out.remove(chord);
            }
        }
    }
    out
}

/// The text of `inkterm --list-actions`: one action per line with its default chords.
#[must_use]
pub fn list_actions() -> String {
    let defaults = default_bindings();
    let width = Action::ALL
        .iter()
        .map(|a| a.name().len())
        .max()
        .unwrap_or(0);
    let mut out = String::new();
    for a in Action::ALL {
        let chords: Vec<String> = defaults
            .iter()
            .filter(|(_, d)| d == a)
            .filter_map(|(c, _)| Chord::parse(c).ok().map(|c| c.to_string()))
            .collect();
        let chords = if chords.is_empty() {
            String::from("-")
        } else {
            chords.join(", ")
        };
        let _ = writeln!(
            out,
            "{:width$}  {}  ({})",
            a.name(),
            a.description(),
            chords
        );
    }
    let _ = writeln!(
        out,
        "{:width$}  Remove the default binding of the chord",
        "none"
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(s: &str) -> Chord {
        Chord::parse(s).unwrap()
    }

    #[test]
    fn parses_and_canonicalises() {
        assert_eq!(c("cmd+shift+d").to_string(), "cmd+shift+d");
        assert_eq!(c("Shift+Command+D"), c("cmd+shift+d"));
        assert_eq!(c("ctrl+grave").to_string(), "ctrl+grave");
        assert_eq!(c("ctrl+`"), c("ctrl+grave"));
        assert_eq!(c("cmd++").key, ChordKey::Char('+'));
        assert_eq!(c("cmd+plus"), c("cmd++"));
        assert_eq!(c("cmd+="), c("cmd+equal"));
        assert_eq!(c("alt+left").to_string(), "opt+left");
        assert_eq!(c("option+Cmd+LEFT").to_string(), "cmd+opt+left");
        assert_eq!(c("cmd+f12").key, ChordKey::Named(NamedKey::F(12)));
        assert_eq!(c("shift+pageup").to_string(), "shift+page_up");
        assert_eq!(c("escape").mods, Mods::default());
    }

    #[test]
    fn rejects_bad_chords() {
        for bad in [
            "",
            "cmd+",
            "+cmd",
            "cmd++d",
            "hyper+d",
            "cmd+cmd+d",
            "d",
            "cmd+f21",
            "cmd+f0",
            "cmd+ab",
            "cmd+shift",
            "shift+d",
            "option+k",
        ] {
            assert!(Chord::parse(bad).is_err(), "{bad:?} accepted");
        }
    }

    #[test]
    fn defaults_parse_and_are_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for (chord, _) in default_bindings() {
            let parsed = c(chord);
            assert_eq!(parsed.to_string(), chord, "default chords are canonical");
            assert!(seen.insert(parsed), "duplicate default {chord}");
        }
        // Every action has a default chord except the global hotkey (its key is
        // `hotkey_window.key`), Secure Keyboard Entry (a menu toggle, bound by choice) and
        // Open Config File (no default chord, D160), Rename Tab and the workspace Close / Rename
        // (menu items only, FR-SB-11).
        for a in Action::ALL {
            let bound = default_bindings().iter().any(|(_, d)| d == a);
            let unbound = matches!(
                a,
                Action::ToggleHotkeyWindow
                    | Action::SecureKeyboardEntry
                    | Action::OpenConfigFile
                    | Action::RenameTab
                    | Action::CloseWorkspace
                    | Action::RenameWorkspace
                    | Action::CheckForUpdates
                    | Action::CycleWeather
            );
            assert_eq!(bound, !unbound, "{}", a.name());
            assert_eq!(Action::parse(a.name()), Some(*a));
        }
    }

    #[test]
    fn light_actions_have_their_chords() {
        let eff = effective_bindings(&BTreeMap::new());
        assert_eq!(eff.get(&c("cmd+opt+[")), Some(&Action::NarrowLight));
        assert_eq!(eff.get(&c("cmd+opt+]")), Some(&Action::WidenLight));
        assert_eq!(eff.get(&c("cmd+opt+,")), Some(&Action::TiltLightLeft));
        assert_eq!(eff.get(&c("cmd+opt+.")), Some(&Action::TiltLightRight));
        // No default chord is shadowed by another one.
        assert_eq!(eff.len(), default_bindings().len());
    }

    #[test]
    fn workspace_actions_have_the_spec_chords() {
        // FR-SB-11 / D286: the chords the spec lists, and nothing else for these actions.
        let eff = effective_bindings(&BTreeMap::new());
        let want = [
            ("cmd+b", Action::ToggleSidebar),
            ("cmd+shift+e", Action::FocusSidebar),
            ("cmd+j", Action::NextWaiting),
            ("cmd+shift+n", Action::NewWorkspace),
            ("cmd+ctrl+]", Action::NextWorkspace),
            ("cmd+ctrl+[", Action::PreviousWorkspace),
            ("cmd+ctrl+1", Action::GotoWorkspace1),
            ("cmd+ctrl+2", Action::GotoWorkspace2),
            ("cmd+ctrl+3", Action::GotoWorkspace3),
            ("cmd+ctrl+4", Action::GotoWorkspace4),
            ("cmd+ctrl+5", Action::GotoWorkspace5),
            ("cmd+ctrl+6", Action::GotoWorkspace6),
            ("cmd+ctrl+7", Action::GotoWorkspace7),
            ("cmd+ctrl+8", Action::GotoWorkspace8),
            ("cmd+ctrl+9", Action::LastWorkspace),
        ];
        for (chord, action) in want {
            assert_eq!(eff.get(&c(chord)), Some(&action), "{chord}");
            let all: Vec<_> = default_bindings()
                .into_iter()
                .filter(|(_, a)| *a == action)
                .collect();
            assert_eq!(all.len(), 1, "{} has exactly one default", action.name());
        }
        // Close and Rename are bindable but ship without a chord.
        for a in [Action::CloseWorkspace, Action::RenameWorkspace] {
            assert!(default_bindings().iter().all(|(_, d)| *d != a));
        }
        // No new chord shadows or is shadowed by an older default (the table is a map).
        assert_eq!(eff.len(), default_bindings().len());
        // Every new action name round-trips through the config parser.
        for name in [
            "toggle_sidebar",
            "focus_sidebar",
            "next_waiting",
            "new_workspace",
            "close_workspace",
            "rename_workspace",
            "next_workspace",
            "previous_workspace",
            "goto_workspace_1",
            "goto_workspace_8",
            "last_workspace",
        ] {
            assert_eq!(Action::parse(name).map(Action::name), Some(name));
        }
    }

    #[test]
    fn no_default_uses_a_macos_reserved_cmd_ctrl_chord() {
        // Cmd+Ctrl+F (full screen is this app's own, bound on purpose), Q (lock screen), Space
        // (character viewer) and D (dictionary look-up) belong to macOS. Full screen is the one
        // reserved chord Inkterm binds (the system's own full-screen chord); nothing else may.
        for (text, action) in default_bindings() {
            let chord = c(text);
            if chord.mods.cmd && chord.mods.ctrl {
                let reserved = matches!(
                    chord.key,
                    ChordKey::Char('q' | 'd') | ChordKey::Named(NamedKey::Space)
                ) || (chord.key == ChordKey::Char('f')
                    && action != Action::Fullscreen);
                assert!(
                    !reserved,
                    "{text} ({}) is a macOS-reserved chord",
                    action.name()
                );
            }
        }
        // The workspace chords stay on the D286 keys, and Close / Rename stay unbound.
        let eff = effective_bindings(&BTreeMap::new());
        assert_eq!(eff.get(&c("cmd+ctrl+]")), Some(&Action::NextWorkspace));
        assert!(
            default_bindings()
                .iter()
                .all(|(_, a)| !matches!(a, Action::CloseWorkspace | Action::RenameWorkspace))
        );
    }

    #[test]
    fn user_bindings_replace_and_remove() {
        let mut user = BTreeMap::new();
        user.insert(c("cmd+d"), Binding::Action(Action::SplitDown));
        user.insert(c("cmd+k"), Binding::Unbind);
        let eff = effective_bindings(&user);
        assert_eq!(eff.get(&c("cmd+d")), Some(&Action::SplitDown));
        assert_eq!(eff.get(&c("cmd+k")), None);
        assert_eq!(eff.get(&c("cmd+t")), Some(&Action::NewTab));
    }

    #[test]
    fn list_actions_snapshot() {
        insta::assert_snapshot!(list_actions());
    }
}
