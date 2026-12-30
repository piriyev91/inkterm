//! Menus (SPEC FR-MENU-1, FR-MENU-2, FR-MENU-3): the menu bar and context menu as plain data
//! and their `muda` realisation.
//!
//! The action list, the chord syntax and the default / effective keybindings are the single
//! source in [`inkterm_config::keys`]; this module only adds titles, the menu layout and the
//! muda glue ([`accelerator`], [`display_chord`], [`Shortcuts`]). Everything up to [`AppMenu`]
//! is pure data and tested headless; the `muda` objects must be created on the main thread.
//! A muda `MenuId` is the action's config name (`split_right`), `profile_window:<name>` /
//! `profile_tab:<name>` for the profile submenus, or `context:<name>` for the pointer-position
//! items of the context menu ([`ContextAction`], not bindable); [`decode`] maps it back. Menu
//! items show the effective shortcut ([`Shortcuts::shortcut`]); a key equivalent in the menu
//! bar is matched by AppKit before the key reaches the view.
//!
//! # Edit menu and the terminal view
//! Undo, Redo, Cut, Copy, Paste and Select All are muda predefined, selector-based items
//! (`undo:`, `redo:`, `cut:`, `copy:`, `paste:`, `selectAll:`), as in Terminal.app and iTerm2,
//! so native text fields (save / print panels, alerts, the search field) keep Cmd+C / V / X /
//! A / Z. Terminal windows answer `copy:`, `paste:` and `selectAll:` through
//! [`crate::responder`]; a window without a responder for a selector greys the item and leaves
//! the key to the view. Their shortcuts are AppKit's fixed Cmd+C / V / A: a user rebinding of
//! `copy` / `paste` / `select_all` works through the key dispatcher but is not shown in the
//! menu. The context menu keeps custom items (it is only popped over a terminal view and
//! needs the selection state).
//!
//! # Shortcuts in the menu: native look, one key matcher
//! Every item carries its effective chord as a native key equivalent ([`item_accelerator`]),
//! so the menu shows the system's shortcut column and follows rebinding (refreshed on a config
//! reload). `muda` builds a key equivalent from a physical [`Code`] and AppKit matches it by the
//! typed character, which is not the dispatcher's rule ([`crate::shortcuts`]: layout character or
//! US position of the key, lamp carry, key repeat, swallowed key release). So the equivalents
//! are for display and for windows that are not terminals; while a terminal window is key an
//! `NSEvent` key-down monitor ([`crate::responder`]) hands every key the dispatcher resolves to
//! the terminal view and swallows it, so AppKit's menu matching never sees it and the
//! dispatcher stays the single key matcher. Keys it does not resolve (Hide, Minimize, ...) and
//! keys in other windows (save panels, alerts) reach the menu as usual; the equivalents of
//! the window-less items ([`WINDOWLESS`]) are what makes Cmd+N work with no window open.

use std::collections::BTreeMap;
use std::fmt::{self, Write as _};

use crate::responder::EditEnabled;
pub use inkterm_config::keys::Action;
use inkterm_config::keys::{self, Binding, Chord, ChordKey, NamedKey};
use muda::accelerator::{Accelerator, Code, Modifiers};
use muda::{
    AboutMetadata, CheckMenuItem, IsMenuItem, Menu, MenuId, MenuItem, MenuItemKind,
    PredefinedMenuItem, Submenu,
};

fn char_code(c: char) -> Option<Code> {
    const LETTERS: [Code; 26] = [
        Code::KeyA,
        Code::KeyB,
        Code::KeyC,
        Code::KeyD,
        Code::KeyE,
        Code::KeyF,
        Code::KeyG,
        Code::KeyH,
        Code::KeyI,
        Code::KeyJ,
        Code::KeyK,
        Code::KeyL,
        Code::KeyM,
        Code::KeyN,
        Code::KeyO,
        Code::KeyP,
        Code::KeyQ,
        Code::KeyR,
        Code::KeyS,
        Code::KeyT,
        Code::KeyU,
        Code::KeyV,
        Code::KeyW,
        Code::KeyX,
        Code::KeyY,
        Code::KeyZ,
    ];
    const DIGITS: [Code; 10] = [
        Code::Digit0,
        Code::Digit1,
        Code::Digit2,
        Code::Digit3,
        Code::Digit4,
        Code::Digit5,
        Code::Digit6,
        Code::Digit7,
        Code::Digit8,
        Code::Digit9,
    ];
    Some(match c {
        'a'..='z' => LETTERS[(c as u8 - b'a') as usize],
        '0'..='9' => DIGITS[(c as u8 - b'0') as usize],
        '`' => Code::Backquote,
        '-' => Code::Minus,
        '=' => Code::Equal,
        '[' => Code::BracketLeft,
        ']' => Code::BracketRight,
        '\\' => Code::Backslash,
        ';' => Code::Semicolon,
        '\'' => Code::Quote,
        ',' => Code::Comma,
        '.' => Code::Period,
        '/' => Code::Slash,
        // `+` has no key of its own on a US keyboard (Shift+=), so no menu equivalent.
        _ => return None,
    })
}

fn key_code(key: ChordKey) -> Option<Code> {
    const FUNCTION: [Code; 20] = [
        Code::F1,
        Code::F2,
        Code::F3,
        Code::F4,
        Code::F5,
        Code::F6,
        Code::F7,
        Code::F8,
        Code::F9,
        Code::F10,
        Code::F11,
        Code::F12,
        Code::F13,
        Code::F14,
        Code::F15,
        Code::F16,
        Code::F17,
        Code::F18,
        Code::F19,
        Code::F20,
    ];
    match key {
        ChordKey::Char(c) => char_code(c),
        ChordKey::Named(n) => Some(match n {
            NamedKey::Enter => Code::Enter,
            NamedKey::Tab => Code::Tab,
            NamedKey::Escape => Code::Escape,
            NamedKey::Space => Code::Space,
            NamedKey::Backspace => Code::Backspace,
            NamedKey::Delete => Code::Delete,
            NamedKey::Up => Code::ArrowUp,
            NamedKey::Down => Code::ArrowDown,
            NamedKey::Left => Code::ArrowLeft,
            NamedKey::Right => Code::ArrowRight,
            NamedKey::Home => Code::Home,
            NamedKey::End => Code::End,
            NamedKey::PageUp => Code::PageUp,
            NamedKey::PageDown => Code::PageDown,
            NamedKey::Insert => Code::Insert,
            NamedKey::F(n) => *FUNCTION.get(usize::from(n).checked_sub(1)?)?,
        }),
    }
}

/// The `muda` accelerator of a chord; `None` for a key muda has no code for (`plus`,
/// punctuation outside the US layout), the chord then works only through the key dispatcher.
#[must_use]
pub fn accelerator(chord: Chord) -> Option<Accelerator> {
    let mut m = Modifiers::empty();
    for (on, bit) in [
        (chord.mods.cmd, Modifiers::META),
        (chord.mods.shift, Modifiers::SHIFT),
        (chord.mods.opt, Modifiers::ALT),
        (chord.mods.ctrl, Modifiers::CONTROL),
    ] {
        if on {
            m |= bit;
        }
    }
    Some(Accelerator::new(m, key_code(chord.key)?))
}

/// A chord in macOS notation, modifiers in the system order: `⌃⌥⇧⌘K`.
#[must_use]
#[allow(dead_code, reason = "the menu tests check chord notation")]
pub fn display_chord(chord: Chord) -> String {
    let mut out = String::new();
    for (on, sym) in [
        (chord.mods.ctrl, '⌃'),
        (chord.mods.opt, '⌥'),
        (chord.mods.shift, '⇧'),
        (chord.mods.cmd, '⌘'),
    ] {
        if on {
            out.push(sym);
        }
    }
    match chord.key {
        ChordKey::Char('+') => out.push('+'),
        ChordKey::Char(c) => out.extend(c.to_uppercase()),
        ChordKey::Named(NamedKey::F(n)) => {
            let _ = write!(out, "F{n}");
        }
        ChordKey::Named(n) => out.push_str(match n {
            NamedKey::Enter => "\u{21a9}",
            NamedKey::Tab => "\u{21e5}",
            NamedKey::Escape => "\u{238b}",
            NamedKey::Space => "\u{2423}",
            NamedKey::Backspace => "\u{232b}",
            NamedKey::Delete => "\u{2326}",
            NamedKey::Up => "\u{2191}",
            NamedKey::Down => "\u{2193}",
            NamedKey::Left => "\u{2190}",
            NamedKey::Right => "\u{2192}",
            NamedKey::Home => "\u{2196}",
            NamedKey::End => "\u{2198}",
            NamedKey::PageUp => "\u{21de}",
            NamedKey::PageDown => "\u{21df}",
            NamedKey::Insert | NamedKey::F(_) => "Ins",
        }),
    }
    out
}

/// Menu title of an action (exhaustive: a new config action fails to compile until it has one).
#[must_use]
#[allow(clippy::too_many_lines, reason = "one declarative table")]
pub const fn title(action: Action) -> &'static str {
    match action {
        Action::NewWindow => "New Window",
        Action::NewTab => "New Tab",
        Action::ClosePane => "Close",
        Action::CloseWindow => "Close Window",
        Action::CloseWindowEndSessions => "Close Window and End Sessions",
        Action::SplitRight => "Split Right",
        Action::SplitDown => "Split Down",
        Action::FocusPaneLeft | Action::ResizePaneLeft => "Left",
        Action::FocusPaneRight | Action::ResizePaneRight => "Right",
        Action::FocusPaneUp | Action::ResizePaneUp => "Up",
        Action::FocusPaneDown | Action::ResizePaneDown => "Down",
        Action::NextPane => "Select Next Pane",
        Action::PreviousPane => "Select Previous Pane",
        Action::ZoomPane => "Zoom Pane",
        Action::EqualizePanes => "Equalize Panes",
        Action::NextTab => "Show Next Tab",
        Action::PreviousTab => "Show Previous Tab",
        Action::RenameTab => "Rename Tab\u{2026}",
        Action::GotoTab1 => "Tab 1",
        Action::GotoTab2 => "Tab 2",
        Action::GotoTab3 => "Tab 3",
        Action::GotoTab4 => "Tab 4",
        Action::GotoTab5 => "Tab 5",
        Action::GotoTab6 => "Tab 6",
        Action::GotoTab7 => "Tab 7",
        Action::GotoTab8 => "Tab 8",
        Action::LastTab => "Last Tab",
        Action::ToggleSidebar => "Show Sidebar",
        Action::FocusSidebar => "Focus Sidebar",
        Action::NextWaiting => "Go to Waiting Session",
        Action::NewWorkspace => "New Workspace",
        Action::CloseWorkspace => "Close Workspace",
        Action::RenameWorkspace => "Rename Workspace\u{2026}",
        Action::NextWorkspace => "Show Next Workspace",
        Action::PreviousWorkspace => "Show Previous Workspace",
        Action::GotoWorkspace1 => "Workspace 1",
        Action::GotoWorkspace2 => "Workspace 2",
        Action::GotoWorkspace3 => "Workspace 3",
        Action::GotoWorkspace4 => "Workspace 4",
        Action::GotoWorkspace5 => "Workspace 5",
        Action::GotoWorkspace6 => "Workspace 6",
        Action::GotoWorkspace7 => "Workspace 7",
        Action::GotoWorkspace8 => "Workspace 8",
        Action::LastWorkspace => "Last Workspace",
        Action::Copy => "Copy",
        Action::Paste => "Paste",
        Action::PasteEscaped => "Paste Escaped",
        Action::SelectAll => "Select All",
        Action::Find => "Find\u{2026}",
        Action::FindNext => "Find Next",
        Action::FindPrevious => "Find Previous",
        Action::ClearBuffer => "Clear Buffer",
        Action::ClearScrollback => "Clear Scrollback",
        Action::ExportText => "Export Text As\u{2026}",
        Action::Print => "Print\u{2026}",
        Action::ScrollLineUp => "Scroll One Line Up",
        Action::ScrollLineDown => "Scroll One Line Down",
        Action::ScrollPageUp => "Scroll Page Up",
        Action::ScrollPageDown => "Scroll Page Down",
        Action::ScrollToTop => "Scroll to Top",
        Action::ScrollToBottom => "Scroll to Bottom",
        Action::PreviousPrompt => "Jump to Previous Prompt",
        Action::NextPrompt => "Jump to Next Prompt",
        Action::SelectLastOutput => "Select Last Command Output",
        Action::ZoomIn => "Zoom In",
        Action::ZoomOut => "Zoom Out",
        Action::ZoomReset => "Actual Size",
        Action::Fullscreen => "Toggle Full Screen",
        Action::OpenSettings => "Settings\u{2026}",
        Action::OpenConfigFile => "Open Config File",
        Action::SecureKeyboardEntry => "Secure Keyboard Entry",
        Action::ToggleLamp => "Lamp",
        Action::ToggleTheme => "Daylight Theme",
        Action::NarrowLight => "Narrow Light",
        Action::WidenLight => "Widen Light",
        Action::TiltLightLeft => "Tilt Light Left",
        Action::TiltLightRight => "Tilt Light Right",
        Action::TogglePlain => "Plain Mode",
        Action::ToggleQuickBar => "Quick Bar",
        Action::CycleWeather => "Change Weather",
        Action::ToggleHotkeyWindow => "Hotkey Window",
        Action::CheckForUpdates => "Check for Updates…",
        Action::Help => "Inkterm Guide",
        Action::Quit => "Quit Inkterm",
        Action::QuitEndSessions => "Quit and End All Sessions",
    }
}

/// Actions that are deliberately not menu items: bare Page Up / Down must not become menu key
/// equivalents (`Shift+PageUp` is handled by the key dispatcher) and the hotkey window is a
/// global key (`hotkey_window.key`).
#[allow(dead_code, reason = "the menu tests check the table against the bar")]
pub const MENU_LESS: &[Action] = &[
    Action::ScrollPageUp,
    Action::ScrollPageDown,
    Action::ToggleHotkeyWindow,
    Action::OpenConfigFile,
];

/// Actions that work with no terminal window open (the application stays open after the last
/// window closes); every other item is enabled only while a terminal window is key.
pub const WINDOWLESS: &[Action] = &[
    Action::NewWindow,
    Action::NewTab,
    Action::OpenSettings,
    Action::SecureKeyboardEntry,
    Action::CheckForUpdates,
    Action::CycleWeather,
    Action::Help,
    Action::Quit,
    Action::QuitEndSessions,
];

/// The native key equivalent of an action's menu item: its effective chord, if `muda` has a
/// code for the key.
#[must_use]
pub fn item_accelerator(shortcuts: &Shortcuts, action: Action) -> Option<Accelerator> {
    shortcuts.shortcut(action).and_then(accelerator)
}

/// What the key window is, for enabling items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyWindow {
    /// A terminal window.
    Terminal,
    /// Another window of the app (save panel, alert, ...).
    Other,
    /// The Settings window (FR-SET-1): Close and Close Window close it, the pane steppers step
    /// its sections, every other terminal action is off.
    Settings,
    /// The Games window (docs/specs/maze-game.md, D342): Close and Close Window close it, every
    /// other terminal action is off.
    Games,
    /// No key window (no window open).
    None,
}

/// Whether a bar item is enabled: [`WINDOWLESS`] items always, the rest while a terminal window
/// is key.
#[must_use]
pub fn item_enabled(action: Action, key: KeyWindow) -> bool {
    key == KeyWindow::Terminal
        || WINDOWLESS.contains(&action)
        || (key == KeyWindow::Settings && SETTINGS_ACTIONS.contains(&action))
        || (key == KeyWindow::Games && GAMES_ACTIONS.contains(&action))
}

/// What the workspace and sidebar items need of the key window (FR-SB-4, FR-SB-11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WorkspaceMenu {
    /// The key window has workspaces: false in the hotkey window (it has no sidebar and no
    /// workspace actions).
    pub available: bool,
    /// The window has two or more workspaces: switching needs somewhere to go.
    pub several: bool,
    /// The sidebar can be shown here: `sidebar.mode` is not "never" and the window is not too
    /// narrow for it.
    pub can_show: bool,
}

/// The workspace and sidebar actions: off in a window without workspace actions.
pub const WORKSPACE_ACTIONS: &[Action] = &[
    Action::ToggleSidebar,
    Action::FocusSidebar,
    Action::NewWorkspace,
    Action::CloseWorkspace,
    Action::RenameWorkspace,
    Action::NextWorkspace,
    Action::PreviousWorkspace,
    Action::GotoWorkspace1,
    Action::GotoWorkspace2,
    Action::GotoWorkspace3,
    Action::GotoWorkspace4,
    Action::GotoWorkspace5,
    Action::GotoWorkspace6,
    Action::GotoWorkspace7,
    Action::GotoWorkspace8,
    Action::LastWorkspace,
];

/// Whether a workspace item is enabled for the key window's workspaces; any other action is
/// not decided here (`true`). Switching needs two workspaces.
#[must_use]
pub fn workspace_item_enabled(action: Action, state: WorkspaceMenu) -> bool {
    if !WORKSPACE_ACTIONS.contains(&action) {
        return true;
    }
    let switching = !matches!(
        action,
        Action::ToggleSidebar
            | Action::FocusSidebar
            | Action::NewWorkspace
            | Action::CloseWorkspace
            | Action::RenameWorkspace
    );
    let needs_sidebar = matches!(
        action,
        Action::ToggleSidebar | Action::FocusSidebar | Action::RenameWorkspace
    );
    state.available && (state.several || !switching) && (state.can_show || !needs_sidebar)
}

/// What the menu does while the Settings window is key: close it, and step its sections.
pub const SETTINGS_ACTIONS: &[Action] = &[
    Action::ClosePane,
    Action::CloseWindow,
    Action::NextPane,
    Action::PreviousPane,
];

/// What the menu does while the Games window is key: close it.
pub const GAMES_ACTIONS: &[Action] = &[Action::ClosePane, Action::CloseWindow];

/// Whether the Edit menu's selector item `selector` (`copy:`, `paste:`, `selectAll:`, `undo:`,
/// `redo:`, `cut:`) is enabled; `None` for any other selector. The menu is not auto-enabling
/// (that would also auto-enable the custom items), so the state is set by hand: in a terminal
/// window Copy needs a selection and Copy / Paste / Select All their chord still bound to them
/// ([`EditEnabled`]); in another window of the app the native text field decides, so the items
/// are on; Undo / Redo / Cut have no terminal meaning.
#[must_use]
pub fn edit_item_enabled(
    selector: &str,
    key: KeyWindow,
    edit: EditEnabled,
    selection: bool,
) -> Option<bool> {
    let terminal = match selector {
        "copy:" => edit.copy && selection,
        "paste:" => edit.paste,
        "selectAll:" => edit.select_all,
        "undo:" | "redo:" | "cut:" => false,
        _ => return None,
    };
    Some(match key {
        KeyWindow::Terminal => terminal,
        KeyWindow::Other | KeyWindow::Settings => true,
        KeyWindow::Games | KeyWindow::None => false,
    })
}

/// Context-menu items that depend on the click position (FR-MENU-3). Not config actions, so
/// they cannot be bound to a chord; the muda id is `context:<name>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContextAction {
    /// Open the link under the pointer.
    OpenLink,
    /// Copy the link under the pointer.
    CopyLink,
    /// Reveal the path under the pointer in Finder.
    RevealInFinder,
    /// Select the output of the command under the pointer.
    SelectCommandOutput,
    /// Copy the output of the command under the pointer.
    CopyCommandOutput,
}

impl ContextAction {
    /// Every context action.
    pub const ALL: &[Self] = &[
        Self::OpenLink,
        Self::CopyLink,
        Self::RevealInFinder,
        Self::SelectCommandOutput,
        Self::CopyCommandOutput,
    ];

    /// Name (the part of the menu id after `context:`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::OpenLink => "open_link",
            Self::CopyLink => "copy_link",
            Self::RevealInFinder => "reveal_in_finder",
            Self::SelectCommandOutput => "select_command_output",
            Self::CopyCommandOutput => "copy_command_output",
        }
    }

    /// Menu title.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::OpenLink => "Open Link",
            Self::CopyLink => "Copy Link",
            Self::RevealInFinder => "Reveal in Finder",
            Self::SelectCommandOutput => "Select Command Output",
            Self::CopyCommandOutput => "Copy Command Output",
        }
    }
}

/// The shortcut shown in the menu for each action, derived from the effective bindings of
/// [`inkterm_config::keys`] (FR-MENU-2): a chord the user bound to the action wins, then the
/// first default chord that still maps to it, then any chord that does.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Shortcuts {
    shown: BTreeMap<Action, Chord>,
}

impl Shortcuts {
    /// The shortcuts of the defaults merged with the user's `[keybindings]`.
    #[must_use]
    pub fn new(user: &BTreeMap<Chord, Binding>) -> Self {
        let effective = keys::effective_bindings(user);
        let mut shown = BTreeMap::new();
        for (chord, binding) in user {
            if let Binding::Action(a) = binding
                && effective.get(chord) == Some(a)
            {
                shown.entry(*a).or_insert(*chord);
            }
        }
        for (text, action) in keys::default_bindings() {
            if let Ok(chord) = Chord::parse(text)
                && effective.get(&chord) == Some(&action)
            {
                shown.entry(action).or_insert(chord);
            }
        }
        for (chord, action) in &effective {
            shown.entry(*action).or_insert(*chord);
        }
        Self { shown }
    }

    /// The shortcut shown for `action`.
    #[must_use]
    pub fn shortcut(&self, action: Action) -> Option<Chord> {
        self.shown.get(&action).copied()
    }
}

/// Built-in AppKit items (`muda` predefined items).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    /// About Inkterm.
    About,
    /// Services submenu.
    Services,
    /// Hide Inkterm (Cmd+H).
    Hide,
    /// Hide Others (Cmd+Opt+H).
    HideOthers,
    /// Show All.
    ShowAll,
    /// Minimize (Cmd+M).
    Minimize,
    /// Zoom (window).
    Zoom,
    /// Bring All to Front.
    BringAllToFront,
    /// Undo (`undo:`).
    Undo,
    /// Redo (`redo:`).
    Redo,
    /// Cut (`cut:`).
    Cut,
    /// Copy (`copy:`; the terminal view's [`Action::Copy`]).
    Copy,
    /// Paste (`paste:`; the terminal view's [`Action::Paste`]).
    Paste,
    /// Select All (`selectAll:`; the terminal view's [`Action::SelectAll`]).
    SelectAll,
}

impl System {
    /// The config action a selector-based item stands for, if any.
    #[must_use]
    #[allow(
        dead_code,
        reason = "the menu tests list the actions the items stand for"
    )]
    pub const fn action(self) -> Option<Action> {
        match self {
            Self::Copy => Some(Action::Copy),
            Self::Paste => Some(Action::Paste),
            Self::SelectAll => Some(Action::SelectAll),
            _ => None,
        }
    }
}

/// Which profile submenu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileTarget {
    /// New Window with Profile.
    Window,
    /// New Tab with Profile.
    Tab,
}

/// One menu entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// A command.
    Item {
        /// What it does.
        action: Action,
        /// Title instead of [`Action::title`].
        title: Option<&'static str>,
        /// Enabled.
        enabled: bool,
    },
    /// A command with a check mark (toggles).
    Check(Action),
    /// A pointer-position item of the context menu.
    Context(ContextAction),
    /// A built-in item.
    System(System),
    /// The profile submenu, filled from the profile names.
    Profiles(ProfileTarget),
    /// The "Hidden Windows" submenu (session mode, FR-SS-9), filled from the hidden windows.
    HiddenWindows,
    /// The "Connect" submenu, filled from the hosts (`docs/specs/hosts.md`).
    Hosts,
    /// A command for hosts and gateways with its title.
    Host(HostCommand, &'static str),
    /// A submenu.
    Submenu(&'static str, Vec<Entry>),
    /// A separator.
    Separator,
}

fn item(action: Action) -> Entry {
    Entry::Item {
        action,
        title: None,
        enabled: true,
    }
}

/// The menu bar of FR-MENU-1: (title, entries) per top-level menu.
#[must_use]
#[allow(clippy::too_many_lines, reason = "one declarative table")]
pub fn menu_bar() -> Vec<(&'static str, Vec<Entry>)> {
    use Action as A;
    use Entry::{Check, Separator, Submenu, System as Sys};
    vec![
        (
            "Inkterm",
            vec![
                Sys(System::About),
                item(A::CheckForUpdates),
                Separator,
                item(A::OpenSettings),
                Check(A::SecureKeyboardEntry),
                Separator,
                Sys(System::Services),
                Separator,
                Sys(System::Hide),
                Sys(System::HideOthers),
                Sys(System::ShowAll),
                Separator,
                item(A::Quit),
                item(A::QuitEndSessions),
            ],
        ),
        (
            "Shell",
            vec![
                item(A::NewWindow),
                item(A::NewTab),
                item(A::NewWorkspace),
                Entry::Profiles(ProfileTarget::Window),
                Entry::Profiles(ProfileTarget::Tab),
                Separator,
                Entry::Hosts,
                Entry::Host(HostCommand::NewHost, "New Host..."),
                Entry::Host(HostCommand::NewGateway, "New Gateway..."),
                Entry::Host(HostCommand::NewLogin, "New Login..."),
                Separator,
                item(A::SplitRight),
                item(A::SplitDown),
                Separator,
                item(A::ExportText),
                item(A::Print),
                Separator,
                item(A::ClosePane),
                item(A::CloseWindow),
                item(A::CloseWindowEndSessions),
            ],
        ),
        (
            "Edit",
            vec![
                Sys(System::Undo),
                Sys(System::Redo),
                Separator,
                Sys(System::Cut),
                Sys(System::Copy),
                Sys(System::Paste),
                item(A::PasteEscaped),
                Sys(System::SelectAll),
                item(A::SelectLastOutput),
                Separator,
                item(A::Find),
                item(A::FindNext),
                item(A::FindPrevious),
                Separator,
                item(A::ClearBuffer),
                item(A::ClearScrollback),
            ],
        ),
        (
            "View",
            vec![
                Check(A::ToggleTheme),
                Check(A::TogglePlain),
                Check(A::ToggleLamp),
                Check(A::ToggleQuickBar),
                item(A::CycleWeather),
                Check(A::ToggleSidebar),
                item(A::FocusSidebar),
                item(A::NextWaiting),
                Separator,
                item(A::NarrowLight),
                item(A::WidenLight),
                item(A::TiltLightLeft),
                item(A::TiltLightRight),
                Separator,
                item(A::ZoomIn),
                item(A::ZoomOut),
                item(A::ZoomReset),
                Separator,
                item(A::PreviousPrompt),
                item(A::NextPrompt),
                item(A::ScrollLineUp),
                item(A::ScrollLineDown),
                item(A::ScrollToTop),
                item(A::ScrollToBottom),
                Separator,
                item(A::Fullscreen),
            ],
        ),
        (
            "Window",
            vec![
                Sys(System::Minimize),
                Sys(System::Zoom),
                Separator,
                item(A::NextTab),
                item(A::PreviousTab),
                item(A::RenameTab),
                Submenu(
                    "Select Tab",
                    vec![
                        item(A::GotoTab1),
                        item(A::GotoTab2),
                        item(A::GotoTab3),
                        item(A::GotoTab4),
                        item(A::GotoTab5),
                        item(A::GotoTab6),
                        item(A::GotoTab7),
                        item(A::GotoTab8),
                        item(A::LastTab),
                    ],
                ),
                Separator,
                item(A::NextWorkspace),
                item(A::PreviousWorkspace),
                item(A::RenameWorkspace),
                Submenu(
                    "Select Workspace",
                    vec![
                        item(A::GotoWorkspace1),
                        item(A::GotoWorkspace2),
                        item(A::GotoWorkspace3),
                        item(A::GotoWorkspace4),
                        item(A::GotoWorkspace5),
                        item(A::GotoWorkspace6),
                        item(A::GotoWorkspace7),
                        item(A::GotoWorkspace8),
                        item(A::LastWorkspace),
                    ],
                ),
                item(A::CloseWorkspace),
                Separator,
                item(A::NextPane),
                item(A::PreviousPane),
                Submenu(
                    "Focus Pane",
                    vec![
                        item(A::FocusPaneLeft),
                        item(A::FocusPaneRight),
                        item(A::FocusPaneUp),
                        item(A::FocusPaneDown),
                    ],
                ),
                Submenu(
                    "Resize Pane",
                    vec![
                        item(A::ResizePaneLeft),
                        item(A::ResizePaneRight),
                        item(A::ResizePaneUp),
                        item(A::ResizePaneDown),
                    ],
                ),
                item(A::ZoomPane),
                item(A::EqualizePanes),
                Separator,
                Entry::HiddenWindows,
                Separator,
                Sys(System::BringAllToFront),
            ],
        ),
        ("Help", vec![item(A::Help)]),
    ]
}

/// What is under the pointer for the context menu (FR-MENU-3).
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent facts about the click position"
)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ContextInfo {
    /// A selection exists (Copy enabled).
    pub selection: bool,
    /// The click is on a link (OSC 8 or detected URL).
    pub link: bool,
    /// The click is on a detected local path.
    pub path: bool,
    /// The click is on a command (prompt, input or output) with a known output range.
    pub command_output: bool,
}

/// The context menu of FR-MENU-3.
#[must_use]
pub fn context_entries(info: ContextInfo) -> Vec<Entry> {
    use Action as A;
    let mut v = vec![
        Entry::Item {
            action: A::Copy,
            title: None,
            enabled: info.selection,
        },
        item(A::Paste),
        item(A::SelectAll),
    ];
    if info.link || info.path || info.command_output {
        v.push(Entry::Separator);
    }
    if info.link {
        v.extend([
            Entry::Context(ContextAction::OpenLink),
            Entry::Context(ContextAction::CopyLink),
        ]);
    }
    if info.path {
        v.push(Entry::Context(ContextAction::RevealInFinder));
    }
    if info.command_output {
        v.extend([
            Entry::Context(ContextAction::SelectCommandOutput),
            Entry::Context(ContextAction::CopyCommandOutput),
        ]);
    }
    v.extend([
        Entry::Separator,
        item(A::SplitRight),
        item(A::SplitDown),
        Entry::Separator,
        item(A::ClearBuffer),
        Entry::Item {
            action: A::ExportText,
            title: Some("Export Text\u{2026}"),
            enabled: true,
        },
        Entry::Separator,
        Entry::Item {
            action: A::ClosePane,
            title: Some("Close Pane"),
            enabled: true,
        },
    ]);
    v
}

/// What a menu activation asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// An action.
    Action(Action),
    /// A context-menu item.
    Context(ContextAction),
    /// New window or tab with the named profile.
    Profile(ProfileTarget, String),
    /// An item of a sidebar context menu (FR-SB-8).
    Sidebar(inkterm_core::sidebar::menu::Cmd),
    /// A hidden window of the "Hidden Windows" submenu (winit window id as `u64`).
    ShowWindow(u64),
    /// "Show All Windows" of that submenu.
    ShowAllWindows,
    /// Hosts and gateways.
    Host(HostCommand),
}

/// What a menu item does with a host, a gateway or a login, by its id in `hosts.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostCommand {
    /// Connects, or goes to the open pane of the host.
    Connect(String),
    /// Connects in one more tab.
    Another(String),
    /// Opens the form of a host.
    EditHost(String),
    /// Opens the form of a new host.
    NewHost,
    /// Opens the form of a gateway.
    EditGateway(String),
    /// Opens the form of a new gateway.
    NewGateway,
    /// Opens the form of a login.
    EditLogin(String),
    /// Opens the form of a new login.
    NewLogin,
    /// Sends a saved password (the name of its item) again after a refusal.
    Release(String),
}

impl HostCommand {
    fn menu_id(&self) -> String {
        let (verb, id) = match self {
            Self::Connect(i) => ("connect", i.as_str()),
            Self::Another(i) => ("another", i.as_str()),
            Self::EditHost(i) => ("edit_host", i.as_str()),
            Self::NewHost => ("new_host", ""),
            Self::EditGateway(i) => ("edit_gateway", i.as_str()),
            Self::NewGateway => ("new_gateway", ""),
            Self::EditLogin(i) => ("edit_login", i.as_str()),
            Self::NewLogin => ("new_login", ""),
            Self::Release(i) => ("release", i.as_str()),
        };
        format!("{HOST}{verb}:{id}")
    }

    fn decode(s: &str) -> Option<Self> {
        let (verb, id) = s.split_once(':')?;
        let some = |f: fn(String) -> Self| (!id.is_empty()).then(|| f(id.to_owned()));
        match verb {
            "connect" => some(Self::Connect),
            "another" => some(Self::Another),
            "edit_host" => some(Self::EditHost),
            "edit_gateway" => some(Self::EditGateway),
            "edit_login" => some(Self::EditLogin),
            "release" => some(Self::Release),
            "new_host" => id.is_empty().then_some(Self::NewHost),
            "new_gateway" => id.is_empty().then_some(Self::NewGateway),
            "new_login" => id.is_empty().then_some(Self::NewLogin),
            _ => None,
        }
    }
}

const HOST: &str = "host:";

const PROFILE_WINDOW: &str = "profile_window:";
const SHOW_WINDOW: &str = "show_window:";
const SHOW_ALL_WINDOWS: &str = "show_all_windows";
const PROFILE_TAB: &str = "profile_tab:";
const CONTEXT: &str = "context:";

/// The muda menu id of a command.
#[must_use]
pub fn menu_id(cmd: &Command) -> String {
    match cmd {
        Command::Action(a) => a.name().to_owned(),
        Command::Context(c) => format!("{CONTEXT}{}", c.name()),
        Command::Sidebar(c) => inkterm_core::sidebar::menu::menu_id(c),
        Command::Profile(ProfileTarget::Window, n) => format!("{PROFILE_WINDOW}{n}"),
        Command::Profile(ProfileTarget::Tab, n) => format!("{PROFILE_TAB}{n}"),
        Command::ShowWindow(id) => format!("{SHOW_WINDOW}{id}"),
        Command::ShowAllWindows => SHOW_ALL_WINDOWS.to_owned(),
        Command::Host(c) => c.menu_id(),
    }
}

/// The command of a `muda::MenuEvent` id; `None` for built-in items.
#[must_use]
pub fn decode(id: &str) -> Option<Command> {
    if let Some(cmd) = inkterm_core::sidebar::menu::decode(id) {
        return Some(Command::Sidebar(cmd));
    }
    if let Some(n) = id.strip_prefix(PROFILE_WINDOW) {
        return Some(Command::Profile(ProfileTarget::Window, n.to_owned()));
    }
    if let Some(n) = id.strip_prefix(PROFILE_TAB) {
        return Some(Command::Profile(ProfileTarget::Tab, n.to_owned()));
    }
    if let Some(n) = id.strip_prefix(SHOW_WINDOW) {
        return n.parse().ok().map(Command::ShowWindow);
    }
    if id == SHOW_ALL_WINDOWS {
        return Some(Command::ShowAllWindows);
    }
    if let Some(n) = id.strip_prefix(HOST) {
        return HostCommand::decode(n).map(Command::Host);
    }
    if let Some(n) = id.strip_prefix(CONTEXT) {
        return ContextAction::ALL
            .iter()
            .find(|c| c.name() == n)
            .map(|&c| Command::Context(c));
    }
    Action::parse(id).map(Command::Action)
}

/// State shown by check marks and profile submenus.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MenuState {
    /// Checked actions (`secure_keyboard_entry`, `toggle_lamp`, ...).
    pub checked: Vec<Action>,
    /// Profile names, in config order.
    pub profiles: Vec<String>,
}

/// The realised menu bar (main thread only).
pub struct AppMenu {
    /// The bar; [`Menu::init_for_nsapp`] installs it (build winit's event loop with
    /// `with_default_menu(false)`).
    pub menu: Menu,
    items: Vec<(Action, Option<&'static str>, MenuItem)>,
    checks: Vec<(Action, CheckMenuItem)>,
    profiles: Vec<Submenu>,
    hidden_windows: Option<Submenu>,
    hosts: Option<Submenu>,
    window_menu: Option<Submenu>,
    help_menu: Option<Submenu>,
    edit_menu: Option<Submenu>,
}

impl fmt::Debug for AppMenu {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppMenu").finish_non_exhaustive()
    }
}

/// Collects the muda objects while building.
#[derive(Default)]
struct Built {
    items: Vec<(Action, Option<&'static str>, MenuItem)>,
    checks: Vec<(Action, CheckMenuItem)>,
    profiles: Vec<Submenu>,
    hidden_windows: Option<Submenu>,
    hosts: Option<Submenu>,
}

fn system_item(s: System) -> PredefinedMenuItem {
    match s {
        System::About => PredefinedMenuItem::about(
            Some("About Inkterm"),
            Some(AboutMetadata {
                name: Some("Inkterm".into()),
                version: Some(env!("CARGO_PKG_VERSION").into()),
                ..AboutMetadata::default()
            }),
        ),
        System::Services => PredefinedMenuItem::services(None),
        System::Hide => PredefinedMenuItem::hide(Some("Hide Inkterm")),
        System::HideOthers => PredefinedMenuItem::hide_others(None),
        System::ShowAll => PredefinedMenuItem::show_all(None),
        System::Minimize => PredefinedMenuItem::minimize(None),
        System::Zoom => PredefinedMenuItem::maximize(Some("Zoom")),
        System::BringAllToFront => PredefinedMenuItem::bring_all_to_front(None),
        System::Undo => PredefinedMenuItem::undo(None),
        System::Redo => PredefinedMenuItem::redo(None),
        System::Cut => PredefinedMenuItem::cut(None),
        System::Copy => PredefinedMenuItem::copy(None),
        System::Paste => PredefinedMenuItem::paste(None),
        System::SelectAll => PredefinedMenuItem::select_all(None),
    }
}

/// Appends `entries` through `append` (a `Menu` or `Submenu`).
fn fill(
    append: &dyn Fn(&dyn IsMenuItem) -> muda::Result<()>,
    entries: &[Entry],
    shortcuts: &Shortcuts,
    state: &MenuState,
    built: &mut Built,
) {
    for entry in entries {
        let result = match entry {
            Entry::Item {
                action,
                title,
                enabled,
            } => {
                let it = MenuItem::with_id(
                    action.name(),
                    title.unwrap_or(self::title(*action)),
                    *enabled,
                    item_accelerator(shortcuts, *action),
                );
                let r = append(&it);
                built.items.push((*action, *title, it));
                r
            }
            Entry::Check(action) => {
                let it = CheckMenuItem::with_id(
                    action.name(),
                    self::title(*action),
                    true,
                    state.checked.contains(action),
                    item_accelerator(shortcuts, *action),
                );
                let r = append(&it);
                built.checks.push((*action, it));
                r
            }
            Entry::Context(c) => {
                let it = MenuItem::with_id(
                    MenuId::new(menu_id(&Command::Context(*c))),
                    c.title(),
                    true,
                    None,
                );
                append(&it)
            }
            Entry::System(s) => append(&system_item(*s)),
            Entry::Separator => append(&PredefinedMenuItem::separator()),
            Entry::Profiles(target) => {
                let title = match target {
                    ProfileTarget::Window => "New Window with Profile",
                    ProfileTarget::Tab => "New Tab with Profile",
                };
                let sub = Submenu::new(title, !state.profiles.is_empty());
                fill_profiles(&sub, *target, &state.profiles);
                built.profiles.push(sub.clone());
                append(&sub)
            }
            Entry::HiddenWindows => {
                let sub = Submenu::new("Hidden Windows", false);
                built.hidden_windows = Some(sub.clone());
                append(&sub)
            }
            Entry::Hosts => {
                let sub = Submenu::new("Connect", false);
                built.hosts = Some(sub.clone());
                append(&sub)
            }
            Entry::Host(cmd, title) => {
                let id = menu_id(&Command::Host(cmd.clone()));
                append(&MenuItem::with_id(MenuId::new(id), title, true, None))
            }
            Entry::Submenu(title, children) => {
                let sub = Submenu::new(*title, true);
                fill(&|i| sub.append(i), children, shortcuts, state, built);
                append(&sub)
            }
        };
        if let Err(e) = result {
            tracing::warn!("menu: {e}");
        }
    }
}

/// Fills a profile submenu with one item per profile name.
fn fill_profiles(sub: &Submenu, target: ProfileTarget, names: &[String]) {
    for name in names {
        let id = menu_id(&Command::Profile(target, name.clone()));
        let it = MenuItem::with_id(MenuId::new(id), name, true, None);
        if let Err(e) = sub.append(&it) {
            tracing::warn!("menu: {e}");
        }
    }
}

impl AppMenu {
    /// Builds the menu bar. Main thread only (muda panics elsewhere).
    #[must_use]
    pub fn build(shortcuts: &Shortcuts, state: &MenuState) -> Self {
        let menu = Menu::new();
        let mut built = Built::default();
        let mut window_menu = None;
        let mut help_menu = None;
        let mut edit_menu = None;
        for (title, entries) in menu_bar() {
            let sub = Submenu::new(title, true);
            fill(&|i| sub.append(i), &entries, shortcuts, state, &mut built);
            if let Err(e) = menu.append(&sub) {
                tracing::warn!("menu: {e}");
            }
            match title {
                "Window" => window_menu = Some(sub),
                "Help" => help_menu = Some(sub),
                "Edit" => edit_menu = Some(sub),
                _ => {}
            }
        }
        Self {
            menu,
            items: built.items,
            checks: built.checks,
            profiles: built.profiles,
            hidden_windows: built.hidden_windows,
            hosts: built.hosts,
            window_menu,
            help_menu,
            edit_menu,
        }
    }

    /// Installs the bar as the application's main menu, the Window menu (window list) and
    /// the Help menu (search field).
    pub fn install(&self) {
        self.menu.init_for_nsapp();
        // `muda` has no alternate items: the ending Quit becomes the Option alternate of Quit
        // once the bar is AppKit's (D-SS-66).
        if !inkterm_macos::dock::set_menu_alternate(title(Action::CloseWindowEndSessions)) {
            tracing::warn!("menu: the Close Window alternate was not found");
        }
        if inkterm_macos::dock::set_menu_alternate(title(Action::QuitEndSessions)) {
            tracing::info!("menu: the ending Quit is the Option alternate of Quit");
        } else {
            tracing::warn!("menu: the Quit alternate was not found");
        }
        if let Some(w) = &self.window_menu {
            w.set_as_windows_menu_for_nsapp();
        }
        if let Some(h) = &self.help_menu {
            h.set_as_help_menu_for_nsapp();
        }
    }

    /// Sets a check mark.
    pub fn set_checked(&self, action: Action, checked: bool) {
        for (a, it) in &self.checks {
            if *a == action {
                it.set_checked(checked);
            }
        }
    }

    /// Updates every key equivalent after a config reload (FR-MENU-2).
    pub fn refresh_shortcuts(&self, shortcuts: &Shortcuts) {
        let items = self
            .items
            .iter()
            .map(|(a, _, it)| (*a, it.set_accelerator(item_accelerator(shortcuts, *a))));
        let checks = self
            .checks
            .iter()
            .map(|(a, it)| (*a, it.set_accelerator(item_accelerator(shortcuts, *a))));
        for (a, r) in items.chain(checks) {
            if let Err(e) = r {
                tracing::warn!("menu {}: {e}", a.name());
            }
        }
    }

    /// Replaces the items of the "Hidden Windows" submenu: one per hidden window
    /// (`(id, title)`), then "Show All Windows"; disabled when there is none (FR-SS-9).
    pub fn set_hidden_windows(&self, list: &[(u64, String)]) {
        let Some(sub) = &self.hidden_windows else {
            return;
        };
        for old in sub.items() {
            let removed = match &old {
                MenuItemKind::MenuItem(i) => sub.remove(i),
                MenuItemKind::Predefined(i) => sub.remove(i),
                _ => Ok(()),
            };
            if let Err(e) = removed {
                tracing::warn!("menu: {e}");
            }
        }
        for (id, title) in list {
            let it = MenuItem::with_id(
                MenuId::new(menu_id(&Command::ShowWindow(*id))),
                title,
                true,
                None,
            );
            if let Err(e) = sub.append(&it) {
                tracing::warn!("menu: {e}");
            }
        }
        if !list.is_empty() {
            let all = MenuItem::with_id(
                MenuId::new(menu_id(&Command::ShowAllWindows)),
                "Show All Windows",
                true,
                None,
            );
            if let Err(e) = sub
                .append(&PredefinedMenuItem::separator())
                .and_then(|()| sub.append(&all))
            {
                tracing::warn!("menu: {e}");
            }
        }
        sub.set_enabled(!list.is_empty());
    }

    /// Replaces the items of the "Connect" submenu: one per host (`(id, title)`).
    pub fn set_hosts(&self, list: &[(String, String)]) {
        let Some(sub) = &self.hosts else {
            return;
        };
        for old in sub.items().iter().filter_map(MenuItemKind::as_menuitem) {
            if let Err(e) = sub.remove(old) {
                tracing::warn!("menu: {e}");
            }
        }
        for (id, title) in list {
            let id = menu_id(&Command::Host(HostCommand::Connect(id.clone())));
            // muda reads `&` as a mnemonic mark.
            let title = title.replace('&', "&&");
            if let Err(e) = sub.append(&MenuItem::with_id(MenuId::new(id), title, true, None)) {
                tracing::warn!("menu: {e}");
            }
        }
        sub.set_enabled(!list.is_empty());
    }

    /// Replaces the items of the two profile submenus.
    pub fn set_profiles(&self, names: &[String]) {
        let targets = [ProfileTarget::Window, ProfileTarget::Tab];
        for (sub, target) in self.profiles.iter().zip(targets) {
            // The profile submenus hold plain items only.
            for old in sub.items().iter().filter_map(MenuItemKind::as_menuitem) {
                if let Err(e) = sub.remove(old) {
                    tracing::warn!("menu: {e}");
                }
            }
            fill_profiles(sub, target, names);
            sub.set_enabled(!names.is_empty());
        }
    }

    /// Enables the items for the key window ([`item_enabled`], [`edit_item_enabled`],
    /// [`workspace_item_enabled`]).
    pub fn set_key_window(
        &self,
        key: KeyWindow,
        edit: EditEnabled,
        selection: bool,
        workspace: WorkspaceMenu,
    ) {
        for (a, _, it) in &self.items {
            it.set_enabled(item_enabled(*a, key) && workspace_item_enabled(*a, workspace));
        }
        for (a, it) in &self.checks {
            it.set_enabled(item_enabled(*a, key) && workspace_item_enabled(*a, workspace));
        }
        if let Some(e) = &self.edit_menu {
            use muda::ContextMenu as _;
            // SAFETY: `ns_menu` is the live `NSMenu` of the Edit submenu, owned by `e` (which
            // `self` keeps); it is only borrowed for this call, on the main thread.
            let ns_menu: &objc2_app_kit::NSMenu = unsafe { &*e.ns_menu().cast() };
            for item in ns_menu.itemArray() {
                let Some(sel) = item.action() else {
                    continue;
                };
                if let Some(on) =
                    edit_item_enabled(sel.name().to_str().unwrap_or(""), key, edit, selection)
                {
                    item.setEnabled(on);
                }
            }
        }
    }
}

/// Context-menu actions that need the window layout (splits, panes): shown disabled until the
/// layout is wired into the windows (P3), see `menu_glue::LAYOUT_READY`.
pub const LAYOUT_ACTIONS: &[Action] = &[Action::SplitRight, Action::SplitDown, Action::ClosePane];

/// The context menu entries of `info`, with the [`LAYOUT_ACTIONS`] disabled unless
/// `layout_ready`.
#[must_use]
pub fn context_menu_entries(info: ContextInfo, layout_ready: bool) -> Vec<Entry> {
    context_entries(info)
        .into_iter()
        .map(|e| match e {
            Entry::Item {
                action,
                title,
                enabled,
            } => Entry::Item {
                action,
                title,
                enabled: enabled && (layout_ready || !LAYOUT_ACTIONS.contains(&action)),
            },
            other => other,
        })
        .collect()
}

/// Builds the context menu for `info` (main thread only).
#[must_use]
pub fn build_context(shortcuts: &Shortcuts, info: ContextInfo, layout_ready: bool) -> Menu {
    let menu = Menu::new();
    let mut built = Built::default();
    fill(
        &|i| menu.append(i),
        &context_menu_entries(info, layout_ready),
        shortcuts,
        &MenuState::default(),
        &mut built,
    );
    menu
}

/// Pops `menu` up at `(x, y)` (logical points from the view's top-left).
///
/// # Safety
/// `ns_view` must be the window's live `NSView` (winit's `AppKitWindowHandle::ns_view`,
/// passed as a raw pointer because winit links objc2 0.5 and this crate 0.6), on the main
/// thread.
pub unsafe fn show_context(menu: &Menu, ns_view: *const std::ffi::c_void, x: f64, y: f64) {
    use muda::ContextMenu as _;
    let pos = muda::dpi::Position::Logical(muda::dpi::LogicalPosition::new(x, y));
    // SAFETY: the caller guarantees a live `NSView` on the main thread; muda only sends it
    // `window`, coordinate conversion and `popUpMenuPositioningItem:` messages.
    unsafe {
        menu.show_context_menu_for_nsview(ns_view, Some(pos));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn chord(s: &str) -> Chord {
        Chord::parse(s).unwrap()
    }

    /// Every action an entry list contains (recursively), including the config actions the
    /// selector-based items stand for.
    fn actions_in(entries: &[Entry], out: &mut Vec<Action>) {
        for e in entries {
            match e {
                Entry::Item { action, .. } | Entry::Check(action) => out.push(*action),
                Entry::System(s) => out.extend(s.action()),
                Entry::Submenu(_, children) => actions_in(children, out),
                _ => {}
            }
        }
    }

    fn bar_actions() -> Vec<Action> {
        let mut v = Vec::new();
        for (_, entries) in menu_bar() {
            actions_in(&entries, &mut v);
        }
        v
    }

    #[test]
    fn every_config_action_is_in_the_bar_or_menu_less_and_vice_versa() {
        let in_bar: HashSet<Action> = bar_actions().into_iter().collect();
        for &a in Action::ALL {
            let menu_less = MENU_LESS.contains(&a);
            assert_ne!(
                in_bar.contains(&a),
                menu_less,
                "{}: must be in exactly one of the menu bar and MENU_LESS",
                a.name()
            );
            assert!(!title(a).is_empty());
        }
        // `MENU_LESS` and the bar hold nothing but config actions (the type guarantees it);
        // an action appears at most once in the bar (one menu id per action).
        let all = bar_actions();
        assert_eq!(all.iter().collect::<HashSet<_>>().len(), all.len());
        // Context-only items are not config actions and cannot shadow one.
        for c in ContextAction::ALL {
            assert_eq!(Action::parse(c.name()), None, "{}", c.name());
        }
    }

    #[test]
    fn menu_bar_has_the_fr_menu_1_items() {
        use Action as A;
        let bar = menu_bar();
        let titles: Vec<&str> = bar.iter().map(|(t, _)| *t).collect();
        assert_eq!(
            titles,
            ["Inkterm", "Shell", "Edit", "View", "Window", "Help"]
        );
        let find =
            |menu: &str| -> Vec<Entry> { bar.iter().find(|(t, _)| *t == menu).unwrap().1.clone() };
        let has = |menu: &str, want: &[Entry]| {
            let entries = find(menu);
            for w in want {
                assert!(entries.contains(w), "{menu} lacks {w:?}");
            }
        };
        has(
            "Inkterm",
            &[
                Entry::System(System::About),
                item(A::OpenSettings),
                Entry::Check(A::SecureKeyboardEntry),
                Entry::System(System::Hide),
                item(A::Quit),
            ],
        );
        has(
            "Shell",
            &[
                item(A::NewWindow),
                item(A::NewTab),
                Entry::Profiles(ProfileTarget::Window),
                Entry::Profiles(ProfileTarget::Tab),
                item(A::SplitRight),
                item(A::SplitDown),
                item(A::ExportText),
                item(A::Print),
                item(A::ClosePane),
            ],
        );
        has(
            "Edit",
            &[
                Entry::System(System::Undo),
                Entry::System(System::Redo),
                Entry::System(System::Cut),
                Entry::System(System::Copy),
                Entry::System(System::Paste),
                item(A::PasteEscaped),
                Entry::System(System::SelectAll),
                item(A::Find),
                item(A::ClearBuffer),
                item(A::ClearScrollback),
            ],
        );
        has(
            "View",
            &[
                Entry::Check(A::ToggleTheme),
                Entry::Check(A::TogglePlain),
                Entry::Check(A::ToggleLamp),
                Entry::Check(A::ToggleQuickBar),
                item(A::NarrowLight),
                item(A::WidenLight),
                item(A::TiltLightLeft),
                item(A::TiltLightRight),
                item(A::ZoomIn),
                item(A::ZoomOut),
                item(A::ZoomReset),
                item(A::Fullscreen),
                item(A::PreviousPrompt),
                item(A::NextPrompt),
                item(A::ScrollLineUp),
                item(A::ScrollLineDown),
            ],
        );
        has(
            "Window",
            &[
                Entry::System(System::Minimize),
                Entry::System(System::Zoom),
                item(A::NextTab),
                item(A::PreviousTab),
                item(A::NextPane),
                item(A::PreviousPane),
                Entry::System(System::BringAllToFront),
            ],
        );
        has("Help", &[item(A::Help)]);
    }

    #[test]
    fn workspace_items_follow_the_key_windows_workspaces() {
        let on = |a, available, several| {
            let can_show = true;
            workspace_item_enabled(
                a,
                WorkspaceMenu {
                    available,
                    several,
                    can_show,
                },
            )
        };
        for a in WORKSPACE_ACTIONS {
            // The hotkey window has none of them.
            assert!(!on(*a, false, true), "{}", a.name());
        }
        // One workspace: New / Close / Rename / sidebar items work, switching has nowhere to go.
        for a in [
            Action::ToggleSidebar,
            Action::FocusSidebar,
            Action::NewWorkspace,
            Action::CloseWorkspace,
            Action::RenameWorkspace,
        ] {
            assert!(on(a, true, false), "{}", a.name());
        }
        for a in [
            Action::NextWorkspace,
            Action::PreviousWorkspace,
            Action::GotoWorkspace1,
            Action::LastWorkspace,
        ] {
            assert!(!on(a, true, false), "{}", a.name());
            assert!(on(a, true, true), "{}", a.name());
        }
        // Other actions are not decided here.
        assert!(on(Action::NewTab, false, false));
        // A window that cannot show the sidebar (mode never, too narrow) disables the items
        // that need it and keeps the rest.
        let cannot = WorkspaceMenu {
            available: true,
            several: true,
            can_show: false,
        };
        for a in [
            Action::ToggleSidebar,
            Action::FocusSidebar,
            Action::RenameWorkspace,
        ] {
            assert!(!workspace_item_enabled(a, cannot), "{}", a.name());
        }
        for a in [
            Action::NewWorkspace,
            Action::CloseWorkspace,
            Action::NextWorkspace,
            Action::LastWorkspace,
        ] {
            assert!(workspace_item_enabled(a, cannot), "{}", a.name());
        }
    }

    #[test]
    fn the_workspace_actions_are_all_in_the_bar() {
        let in_bar: HashSet<Action> = bar_actions().into_iter().collect();
        for a in WORKSPACE_ACTIONS {
            assert!(in_bar.contains(a), "{} has no menu item", a.name());
        }
        // Show Sidebar is a check item (FR-SB-11); the rest are plain items.
        let bar = menu_bar();
        let view = &bar.iter().find(|(t, _)| *t == "View").unwrap().1;
        assert!(view.contains(&Entry::Check(Action::ToggleSidebar)));
    }

    #[test]
    fn every_cmd_chord_of_the_defaults_is_in_the_menu_bar() {
        // A Cmd chord works and is visible only through a menu item; Ctrl+Tab and bare
        // PageUp / PageDown are alternates handled by the key dispatcher.
        let in_bar: HashSet<Action> = bar_actions().into_iter().collect();
        let shortcuts = Shortcuts::new(&BTreeMap::new());
        for (text, a) in keys::default_bindings() {
            if chord(text).mods.cmd {
                assert!(
                    in_bar.contains(&a),
                    "{} ({text}) has no menu item",
                    a.name()
                );
                assert_eq!(
                    shortcuts.shortcut(a),
                    Some(chord(text)),
                    "{} shows another chord",
                    a.name()
                );
            }
        }
        assert_eq!(
            display_chord(shortcuts.shortcut(Action::NextTab).unwrap()),
            "\u{21e7}\u{2318}]"
        );
        assert_eq!(
            shortcuts.shortcut(Action::NarrowLight),
            Some(chord("cmd+opt+["))
        );
    }

    #[test]
    fn user_bindings_change_the_shown_shortcut() {
        let mut user = BTreeMap::new();
        user.insert(chord("cmd+e"), Binding::Action(Action::SplitRight));
        user.insert(chord("cmd+t"), Binding::Action(Action::SplitDown));
        user.insert(chord("cmd+k"), Binding::Unbind);
        let s = Shortcuts::new(&user);
        // The user's chord is shown; the default (cmd+d) still works in the dispatcher.
        assert_eq!(s.shortcut(Action::SplitRight), Some(chord("cmd+e")));
        // A chord moved to another action leaves its old action.
        assert_eq!(s.shortcut(Action::NewTab), None);
        assert_eq!(s.shortcut(Action::SplitDown), Some(chord("cmd+t")));
        // Unbound.
        assert_eq!(s.shortcut(Action::ClearBuffer), None);
        // Untouched.
        assert_eq!(s.shortcut(Action::Quit), Some(chord("cmd+q")));
    }

    #[test]
    fn chords_display_and_convert() {
        assert_eq!(display_chord(chord("Cmd+Shift+D")), "\u{21e7}\u{2318}D");
        assert_eq!(
            display_chord(chord("cmd+opt+left")),
            "\u{2325}\u{2318}\u{2190}"
        );
        assert_eq!(
            display_chord(chord("command+option+control+shift+z")),
            "\u{2303}\u{2325}\u{21e7}\u{2318}Z"
        );
        assert_eq!(display_chord(chord("cmd+space")), "\u{2318}\u{2423}");
        assert_eq!(display_chord(chord("cmd+f5")), "\u{2318}F5");
        // Every default chord has an accelerator with the same modifiers.
        for (text, _) in keys::default_bindings() {
            let c = chord(text);
            let a = accelerator(c).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(
                a.modifiers().contains(Modifiers::META),
                c.mods.cmd,
                "{text}"
            );
            assert_eq!(a.modifiers().contains(Modifiers::ALT), c.mods.opt, "{text}");
        }
        let a = accelerator(chord("cmd+shift+]")).unwrap();
        assert_eq!(a.key(), Code::BracketRight);
        assert_eq!(a.modifiers(), Modifiers::META | Modifiers::SHIFT);
        // Keys the old menu parser refused now convert like the config's.
        for (text, code) in [
            ("cmd+space", Code::Space),
            ("cmd+backspace", Code::Backspace),
            ("cmd+delete", Code::Delete),
            ("cmd+insert", Code::Insert),
            ("cmd+f13", Code::F13),
            ("cmd+f20", Code::F20),
        ] {
            assert_eq!(accelerator(chord(text)).unwrap().key(), code, "{text}");
        }
        assert!(accelerator(chord("cmd+plus")).is_none());
    }

    #[test]
    fn names_and_menu_ids_round_trip() {
        for &a in Action::ALL {
            assert_eq!(
                decode(&menu_id(&Command::Action(a))),
                Some(Command::Action(a))
            );
        }
        for &c in ContextAction::ALL {
            assert_eq!(
                decode(&menu_id(&Command::Context(c))),
                Some(Command::Context(c))
            );
        }
        let p = Command::Profile(ProfileTarget::Tab, "ssh: prod".into());
        assert_eq!(decode(&menu_id(&p)), Some(p));
        assert_eq!(
            decode("profile_window:"),
            Some(Command::Profile(ProfileTarget::Window, String::new()))
        );
        assert_eq!(decode("not_an_action"), None);
        assert_eq!(decode("context:nope"), None);
    }

    #[test]
    fn context_menu_follows_fr_menu_3() {
        fn names(info: ContextInfo) -> Vec<&'static str> {
            let mut v = Vec::new();
            for e in context_entries(info) {
                match e {
                    Entry::Item { action, .. } => v.push(action.name()),
                    Entry::Context(c) => v.push(c.name()),
                    _ => {}
                }
            }
            v
        }
        let plain = names(ContextInfo::default());
        assert_eq!(
            plain,
            [
                "copy",
                "paste",
                "select_all",
                "split_right",
                "split_down",
                "clear_buffer",
                "export_text",
                "close_pane"
            ]
        );
        // Copy is disabled without a selection.
        assert_eq!(
            context_entries(ContextInfo::default())[0],
            Entry::Item {
                action: Action::Copy,
                title: None,
                enabled: false
            }
        );
        let full = names(ContextInfo {
            selection: true,
            link: true,
            path: true,
            command_output: true,
        });
        for want in [
            "open_link",
            "copy_link",
            "reveal_in_finder",
            "select_command_output",
            "copy_command_output",
        ] {
            assert!(full.contains(&want), "{want}");
        }
        assert_eq!(full.len(), plain.len() + 5);
    }

    #[test]
    fn t_menu_shortcut_equals_effective_binding() {
        use crate::shortcuts::Bindings;
        let mut user = BTreeMap::new();
        user.insert(chord("cmd+e"), Binding::Action(Action::SplitRight));
        user.insert(chord("cmd+k"), Binding::Unbind);
        user.insert(chord("cmd+shift+n"), Binding::Action(Action::NewWindow));
        for user in [BTreeMap::new(), user] {
            let shortcuts = Shortcuts::new(&user);
            let bindings = Bindings::new(&user);
            for &a in Action::ALL {
                let shown = shortcuts.shortcut(a);
                if let Some(c) = shown {
                    // What the menu shows is what the key dispatcher runs.
                    assert_eq!(bindings.lookup(c), Some(a), "{} shows {c:?}", a.name());
                }
                // Every item carries the shown chord as its native key equivalent.
                assert_eq!(
                    item_accelerator(&shortcuts, a),
                    shown.and_then(accelerator),
                    "{}",
                    a.name()
                );
            }
        }
    }

    #[test]
    fn t_menu_rebinding_refreshes_titles() {
        let before = Shortcuts::new(&BTreeMap::new());
        assert_eq!(
            item_accelerator(&before, Action::SplitRight),
            accelerator(chord("cmd+d"))
        );
        let mut user = BTreeMap::new();
        user.insert(chord("cmd+e"), Binding::Action(Action::SplitRight));
        user.insert(chord("cmd+n"), Binding::Unbind);
        user.insert(chord("cmd+shift+n"), Binding::Action(Action::NewWindow));
        user.insert(chord("cmd+k"), Binding::Unbind);
        let after = Shortcuts::new(&user);
        assert_eq!(
            item_accelerator(&after, Action::SplitRight),
            accelerator(chord("cmd+e"))
        );
        assert_eq!(
            item_accelerator(&after, Action::NewWindow),
            accelerator(chord("cmd+shift+n"))
        );
        // An unbound action shows nothing.
        assert_eq!(item_accelerator(&after, Action::ClearBuffer), None);
        // The shown text is the chord in system notation.
        assert_eq!(display_chord(chord("cmd+e")), "\u{2318}E");
    }

    #[test]
    fn items_follow_the_key_window() {
        use KeyWindow::{None as NoWin, Other, Terminal};
        // Zero windows or a panel key: only the window-less items; Find, Clear Buffer, Paste
        // Escaped and the look toggles are off.
        for key in [NoWin, Other] {
            for &a in Action::ALL {
                assert_eq!(
                    item_enabled(a, key),
                    WINDOWLESS.contains(&a),
                    "{}",
                    a.name()
                );
            }
        }
        for a in [
            Action::Find,
            Action::FindNext,
            Action::FindPrevious,
            Action::ClearBuffer,
            Action::ClearScrollback,
            Action::PasteEscaped,
            Action::SelectLastOutput,
            Action::ToggleLamp,
            Action::TogglePlain,
            Action::ToggleTheme,
        ] {
            assert!(item_enabled(a, Terminal), "{}", a.name());
            assert!(
                !item_enabled(a, NoWin) && !item_enabled(a, Other),
                "{}",
                a.name()
            );
        }
        // The quick bar is a window feature: enabled while a terminal window is key.
        assert!(item_enabled(Action::ToggleQuickBar, Terminal));
        assert!(!item_enabled(Action::ToggleQuickBar, KeyWindow::None));
        // The secure-input check stays on without a window.
        assert!(item_enabled(Action::SecureKeyboardEntry, NoWin));
    }

    #[test]
    fn set_menu_and_actions_settings_window_closes_and_steps_sections() {
        // With the Settings window key: Close and Close Window (Cmd+W) and the pane steppers
        // (Cmd+[ / Cmd+]) are on; no other terminal action is.
        for &a in Action::ALL {
            let on = WINDOWLESS.contains(&a) || SETTINGS_ACTIONS.contains(&a);
            assert_eq!(item_enabled(a, KeyWindow::Settings), on, "{}", a.name());
        }
        for a in [
            Action::ClosePane,
            Action::CloseWindow,
            Action::NextPane,
            Action::PreviousPane,
        ] {
            assert!(item_enabled(a, KeyWindow::Settings), "{}", a.name());
            assert!(!item_enabled(a, KeyWindow::Other), "{}", a.name());
        }
        assert!(!item_enabled(Action::Paste, KeyWindow::Settings));
        assert!(!item_enabled(Action::ToggleLamp, KeyWindow::Settings));
        // The window's own text fields keep Copy / Paste / Select All.
        let all = EditEnabled {
            copy: true,
            paste: true,
            select_all: true,
        };
        assert_eq!(
            edit_item_enabled("paste:", KeyWindow::Settings, all, false),
            Some(true)
        );
    }

    #[test]
    fn edit_selectors_follow_key_window_selection_and_bindings() {
        use KeyWindow::{None as NoWin, Other, Terminal};
        let all = EditEnabled {
            copy: true,
            paste: true,
            select_all: true,
        };
        let f = |s, k, e, sel| edit_item_enabled(s, k, e, sel);
        // Terminal: Copy needs a selection.
        assert_eq!(f("copy:", Terminal, all, false), Some(false));
        assert_eq!(f("copy:", Terminal, all, true), Some(true));
        assert_eq!(f("paste:", Terminal, all, false), Some(true));
        // A rebound chord disables its item.
        let rebound = EditEnabled { copy: false, ..all };
        assert_eq!(f("copy:", Terminal, rebound, true), Some(false));
        // Undo / Redo / Cut mean nothing to a terminal.
        for s in ["undo:", "redo:", "cut:"] {
            assert_eq!(f(s, Terminal, all, true), Some(false));
            assert_eq!(f(s, Other, all, true), Some(true));
            assert_eq!(f(s, NoWin, all, true), Some(false));
        }
        // A panel's text field decides for itself; no window, nothing.
        assert_eq!(f("copy:", Other, rebound, false), Some(true));
        assert_eq!(f("paste:", NoWin, all, true), Some(false));
        assert_eq!(f("customAction:", Terminal, all, true), None);
    }
}
