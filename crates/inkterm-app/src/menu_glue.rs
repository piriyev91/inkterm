//! Glue between the native menus (`menu.rs`) and the app: installing the bar, the `muda`
//! event handler that feeds the event loop, the check marks, Secure Keyboard Entry and the
//! context menu at the pointer.
//!
//! Flow of a menu choice: `muda` calls the handler (main thread, inside AppKit's menu
//! tracking) -> [`UserEvent::Menu`] through the event loop proxy -> `App::menu_pick`, which
//! runs [`dispatch`]'s answer. Keyboard shortcuts take another way (`Win::key`); the two meet in
//! `Win::run_shortcut`, so a chord and its menu item cannot differ.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

use inkterm_config::keys::{Action, Binding, Chord};
use inkterm_term::LinkTarget;
use muda::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use objc2::MainThreadMarker;
use winit::event_loop::EventLoopProxy;
use winit::window::{Window, WindowId};

use crate::app::UserEvent;
use crate::menu::{
    self, AppMenu, Command, ContextAction, ContextInfo, MenuState, ProfileTarget, Shortcuts,
    item_accelerator,
};
use crate::responder::{self, EditEnabled, KeyMonitor};
use crate::shortcuts::Bindings;
use inkterm_core::sidebar::menu::Entry as SidebarEntry;
use inkterm_macos::secure_input::{self, Carbon, SecureInput, Tracking};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2_app_kit::{NSWindowDidBecomeKeyNotification, NSWindowDidResignKeyNotification};
use objc2_foundation::{NSNotification, NSNotificationCenter};
use std::ptr::NonNull;

/// Whether the window layout (splits, panes, tabs) is wired into the windows (P3): the split
/// and tab items are enabled.
pub(crate) const LAYOUT_READY: bool = true;

/// What the context menu was popped over: kept while its tracking loop runs so the handler can
/// attach it to the item that was chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ContextData {
    /// The window that was clicked.
    pub(crate) window: WindowId,
    /// The link or path under the pointer.
    pub(crate) link: Option<LinkTarget>,
    /// The link as written (Copy Link).
    pub(crate) uri: Option<String>,
    /// The line under the pointer: picks the command for the command-output items.
    pub(crate) line: Option<inkterm_term::LineId>,
}

/// A chosen menu item (`UserEvent::Menu`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MenuPick {
    /// What was chosen.
    pub(crate) command: Command,
    /// Set when it came from the context menu.
    pub(crate) context: Option<ContextData>,
}

thread_local! {
    /// The event loop proxy, for key shortcuts that run application-level actions.
    static PROXY: RefCell<Option<EventLoopProxy<UserEvent>>> = const { RefCell::new(None) };
    /// Set by [`show_context`] around the context menu's tracking loop; read by the `muda`
    /// handler, which runs synchronously on this (the main) thread inside that loop.
    static CONTEXT: RefCell<Option<ContextData>> = const { RefCell::new(None) };
}

/// Who runs a chosen item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Dispatch {
    /// Open a window, with the named profile or the default one (New Window, New Window with
    /// Profile; New Tab with Profile until tabs exist).
    OpenWindow(Option<String>),
    /// New Tab: the target window's tab, or a window when none is open.
    NewTab,
    /// Quit: one aggregate confirmation over every window (`App::quit_all`, FR-PTY-5); a detach
    /// in session mode (D-SS-40).
    Quit,
    /// Quit and End All Sessions (D-SS-42).
    QuitEndSessions,
    /// A hidden window of the Window menu (FR-SS-9).
    ShowWindow(u64),
    /// Show All Windows.
    ShowAllWindows,
    /// Settings: the Settings window (needs no terminal window).
    Settings,
    /// Help: the guide window (needs no terminal window).
    Guide,
    /// Check for Updates: Sparkle's explicit check (needs no terminal window).
    CheckUpdates,
    /// Change Weather: every window's weather, written to the config file.
    Weather,
    /// Go to Waiting Session: the session may be in any window (FR-SP-4).
    NextWaiting,
    /// Open Config File: the file in the default editor (needs no window).
    ConfigFile,
    /// Secure Keyboard Entry: the application-wide toggle.
    SecureKeyboardEntry,
    /// An action of the target terminal window (`Win::run_shortcut`).
    Window(Action),
    /// A context-menu item on the clicked window.
    Context(ContextAction),
    /// An item of a sidebar context menu on the clicked window.
    Sidebar(inkterm_core::sidebar::menu::Cmd),
    /// Hosts and gateways (needs no terminal window).
    Host(menu::HostCommand),
}

/// Routes a menu command (pure, so the table is tested without AppKit). Every id the menus
/// can send decodes to a [`Command`] ([`menu::decode`]) and lands here.
#[must_use]
pub(crate) fn dispatch(cmd: &Command) -> Dispatch {
    match cmd {
        Command::Action(Action::NewWindow) => Dispatch::OpenWindow(None),
        Command::Action(Action::NewTab) => Dispatch::NewTab,
        Command::Action(Action::Quit) => Dispatch::Quit,
        Command::Action(Action::QuitEndSessions) => Dispatch::QuitEndSessions,
        Command::Action(Action::OpenSettings) => Dispatch::Settings,
        Command::Action(Action::Help) => Dispatch::Guide,
        Command::Action(Action::CheckForUpdates) => Dispatch::CheckUpdates,
        Command::Action(Action::CycleWeather) => Dispatch::Weather,
        Command::Action(Action::NextWaiting) => Dispatch::NextWaiting,
        Command::Action(Action::OpenConfigFile) => Dispatch::ConfigFile,
        Command::Action(Action::SecureKeyboardEntry) => Dispatch::SecureKeyboardEntry,
        // Every other configured action runs in the target window, whose `run_shortcut` is the
        // exhaustive table of actions.
        Command::Action(a) => Dispatch::Window(*a),
        Command::Context(c) => Dispatch::Context(*c),
        Command::Sidebar(c) => Dispatch::Sidebar(*c),
        Command::Host(c) => Dispatch::Host(c.clone()),
        Command::ShowWindow(id) => Dispatch::ShowWindow(*id),
        Command::ShowAllWindows => Dispatch::ShowAllWindows,
        // Tabs arrive with P3; a profile tab opens a window until then, as `Tab` requests do.
        Command::Profile(ProfileTarget::Window | ProfileTarget::Tab, name) => {
            Dispatch::OpenWindow(Some(name.clone()))
        }
    }
}

/// Open Config File (`open_config_file`, FR-CFG-3): creates the commented default file (at `config` or the default
/// location) unless it exists, then opens it in the default text editor (`open -t`; the path is
/// an argument, never parsed). Needs no window. Returns the path.
///
/// # Errors
/// No config location, or the file could not be created or opened.
pub(crate) fn open_settings_file(config: Option<&std::path::Path>) -> Result<PathBuf, String> {
    let path = config
        .map(std::path::Path::to_path_buf)
        .or_else(inkterm_config::default_config_path)
        .ok_or_else(|| "no config location (HOME is not set)".to_owned())?;
    let fail = |e: std::io::Error| format!("cannot open {}: {e}", path.display());
    let path = std::path::absolute(&path).map_err(fail)?;
    let fail = |e: std::io::Error| format!("cannot open {}: {e}", path.display());
    inkterm_config::create_default_file(&path).map_err(fail)?;
    let mut child = std::process::Command::new("/usr/bin/open")
        .arg("-t")
        .arg("--")
        .arg(&path)
        .spawn()
        .map_err(fail)?;
    // `open` returns within tens of milliseconds once the editor is asked, so a failure is
    // waited for briefly (at most `OPEN_WAIT`) and reported to the caller's notice. Waiting on
    // a thread would need an event back to the window for a case that is rare and quick.
    let deadline = std::time::Instant::now() + OPEN_WAIT;
    while std::time::Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(path),
            Ok(Some(status)) => {
                return Err(format!(
                    "cannot open {}: open exited with {status}",
                    path.display()
                ));
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(10)),
            Err(e) => return Err(fail(e)),
        }
    }
    // Slow: reap the helper without blocking the event loop.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(path)
}

/// Longest wait for `open` to report a failure.
const OPEN_WAIT: std::time::Duration = std::time::Duration::from_millis(500);

/// The check marks that follow a window's look (the rest are application-wide).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(clippy::struct_excessive_bools, reason = "one flag per check mark")]
pub(crate) struct Checks {
    /// View > Lamp.
    pub(crate) lamp: bool,
    /// View > Daylight Theme.
    pub(crate) theme: bool,
    /// View > Plain Mode.
    pub(crate) plain: bool,
    /// View > Quick Bar.
    pub(crate) quick_bar: bool,
    /// View > Show Sidebar: the sidebar is expanded in the window.
    pub(crate) sidebar: bool,
}

/// Runs an application-level action (new window, quit, settings, ...) for a key shortcut: the
/// key dispatcher resolved the chord to `action`, which no window can run alone. Returns
/// `false` for actions of the target window (the caller runs those). The press has gone
/// through `Win::key`, so its release is swallowed like any other shortcut's.
pub(crate) fn post_app_action(action: Action) -> bool {
    let command = Command::Action(action);
    if matches!(
        dispatch(&command),
        Dispatch::Window(_) | Dispatch::Context(_) | Dispatch::Sidebar(_)
    ) {
        return false;
    }
    PROXY.with(|p| {
        p.borrow().as_ref().is_some_and(|proxy| {
            proxy
                .send_event(UserEvent::Menu(MenuPick {
                    command,
                    context: None,
                }))
                .is_ok()
        })
    })
}

/// What the menu needs to follow the key window; shared with the key-window observers.
struct Shared {
    menu: AppMenu,
    edit: Cell<EditEnabled>,
    selection: Cell<bool>,
    /// What the key window has of workspaces (the workspace items' enabled state).
    workspace: Cell<menu::WorkspaceMenu>,
    /// The state last written to the menu items (skips identical rewrites).
    last: Cell<Option<(menu::KeyWindow, EditEnabled, bool, menu::WorkspaceMenu)>>,
}

impl Shared {
    /// Enables the items for the key window now.
    fn refresh(&self) {
        let state = (
            responder::key_window(),
            self.edit.get(),
            self.selection.get(),
            self.workspace.get(),
        );
        if self.last.replace(Some(state)) != Some(state) {
            self.menu.set_key_window(state.0, state.1, state.2, state.3);
        }
    }
}

/// Observers of the key window changing (a save panel or alert taking the keys from a
/// terminal window and back); dropping it removes them.
struct KeyObservers(Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>);

impl Drop for KeyObservers {
    fn drop(&mut self) {
        let centre = NSNotificationCenter::defaultCenter();
        for o in self.0.drain(..) {
            // SAFETY: `o` is the token `addObserverForName:...` returned on this centre.
            unsafe { centre.removeObserver(AsRef::<AnyObject>::as_ref(&*o)) };
        }
    }
}

fn observe_key_window(shared: &Rc<Shared>) -> KeyObservers {
    let centre = NSNotificationCenter::defaultCenter();
    // SAFETY: immutable `NSString` constants exported by AppKit.
    let names = unsafe {
        [
            NSWindowDidBecomeKeyNotification,
            NSWindowDidResignKeyNotification,
        ]
    };
    KeyObservers(
        names
            .into_iter()
            .map(|name| {
                let shared = Rc::clone(shared);
                let block = block2::RcBlock::new(move |_n: NonNull<NSNotification>| {
                    shared.refresh();
                });
                // SAFETY: no sender filter and no queue: the block runs synchronously on the
                // posting (main) thread and only touches the `Rc` it owns.
                unsafe {
                    centre.addObserverForName_object_queue_usingBlock(
                        Some(name),
                        None,
                        None,
                        &block,
                    )
                }
            })
            .collect(),
    )
}

/// The installed menu bar and what belongs to it. Main thread only.
pub(crate) struct MenuBar {
    shared: Rc<Shared>,
    secure: Rc<RefCell<SecureInput<Carbon>>>,
    /// Keeps the key-window observers alive.
    _tracking: Tracking,
    _key_observers: KeyObservers,
    /// The key monitor that keeps the dispatcher the only key matcher (`responder`).
    _monitor: Option<KeyMonitor>,
    /// The effective bindings the key monitor decides with.
    bindings: Rc<RefCell<Bindings>>,
    checks: Cell<Option<Checks>>,
}

/// Builds the menu bar, installs it as the application's main menu and routes its events to
/// the event loop. Call after the event loop was built with the default menu off (`NSApp` exists
/// and winit does not replace the menu in `applicationDidFinishLaunching`). `None` off the
/// main thread.
pub(crate) fn install(
    proxy: EventLoopProxy<UserEvent>,
    keybindings: &BTreeMap<Chord, Binding>,
    profiles: Vec<String>,
) -> Option<MenuBar> {
    let mtm = MainThreadMarker::new()?;
    PROXY.with(|p| *p.borrow_mut() = Some(proxy.clone()));
    // Secure Keyboard Entry: the persisted state, applied while a window of ours is key (D68).
    let secure = Rc::new(RefCell::new(SecureInput::from_defaults()));
    let tracking = secure_input::track(mtm, &secure);
    let state = MenuState {
        checked: if secure.borrow().wanted() {
            vec![Action::SecureKeyboardEntry]
        } else {
            Vec::new()
        },
        profiles,
    };
    let menu = AppMenu::build(&Shortcuts::new(keybindings), &state);
    menu.install();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
        // Built-in items (Hide, Services, window list, ...) are AppKit's own.
        let Some(command) = menu::decode(&event.id.0) else {
            return;
        };
        let context = CONTEXT.with(|c| c.borrow().clone());
        if proxy
            .send_event(UserEvent::Menu(MenuPick { command, context }))
            .is_err()
        {
            tracing::warn!("menu: the event loop is gone");
        }
    })));
    let effective = Bindings::new(keybindings);
    let shared = Rc::new(Shared {
        menu,
        edit: Cell::new(EditEnabled::from_bindings(&effective)),
        selection: Cell::new(false),
        workspace: Cell::new(menu::WorkspaceMenu::default()),
        last: Cell::new(None),
    });
    let bindings = Rc::new(RefCell::new(effective));
    shared.refresh();
    let key_observers = observe_key_window(&shared);
    let monitor = responder::install_key_monitor(Rc::clone(&bindings));
    Some(MenuBar {
        shared,
        secure,
        _tracking: tracking,
        _key_observers: key_observers,
        _monitor: monitor,
        bindings,
        checks: Cell::new(None),
    })
}

impl MenuBar {
    /// A config reload: key equivalents, profile submenus, the Edit selectors and the key
    /// monitor follow the new effective bindings.
    pub(crate) fn refresh(&self, keybindings: &BTreeMap<Chord, Binding>, profiles: &[String]) {
        self.shared
            .menu
            .refresh_shortcuts(&Shortcuts::new(keybindings));
        self.shared.menu.set_profiles(profiles);
        let effective = Bindings::new(keybindings);
        self.shared.edit.set(EditEnabled::from_bindings(&effective));
        if let Ok(mut b) = self.bindings.try_borrow_mut() {
            *b = effective;
        } else {
            tracing::warn!("menu: bindings busy, the key monitor keeps the old ones");
        }
        self.shared.refresh();
    }

    /// Tells the menu whether the focused window has a selection (Copy) and what it has of
    /// workspaces, and enables the items for the key window.
    /// The Window menu's "Hidden Windows" group (FR-SS-9).
    pub(crate) fn set_hidden_windows(&self, list: &[(u64, String)]) {
        self.shared.menu.set_hidden_windows(list);
    }

    /// The Shell menu's "Connect" group.
    pub(crate) fn set_hosts(&self, list: &[(String, String)]) {
        self.shared.menu.set_hosts(list);
    }

    pub(crate) fn sync_key_window(&self, selection: bool, workspace: menu::WorkspaceMenu) {
        self.shared.selection.set(selection);
        self.shared.workspace.set(workspace);
        self.shared.refresh();
    }

    /// Sets the look-driven check marks. A click flips a `muda` check item by itself, so
    /// `force` writes them again even when they match the last state written.
    pub(crate) fn set_checks(&self, checks: Checks, force: bool) {
        if !force && self.checks.get() == Some(checks) {
            return;
        }
        self.checks.set(Some(checks));
        let menu = &self.shared.menu;
        menu.set_checked(Action::ToggleLamp, checks.lamp);
        menu.set_checked(Action::ToggleTheme, checks.theme);
        menu.set_checked(Action::TogglePlain, checks.plain);
        menu.set_checked(Action::ToggleQuickBar, checks.quick_bar);
        menu.set_checked(Action::ToggleSidebar, checks.sidebar);
        menu.set_checked(Action::SecureKeyboardEntry, self.secure.borrow().wanted());
    }

    /// Whether Secure Keyboard Entry is applied to the system right now (sounds mute on it).
    pub(crate) fn secure_applied(&self) -> bool {
        self.secure.borrow().applied()
    }

    /// Secure Keyboard Entry: flips the state, persists it and shows it. The system switch
    /// follows only while a window of ours is key.
    pub(crate) fn toggle_secure(&self) {
        let on = self.secure.borrow_mut().toggle();
        secure_input::persist(on);
        self.shared
            .menu
            .set_checked(Action::SecureKeyboardEntry, on);
        tracing::info!(on, "secure keyboard entry");
    }
}

/// Pops the context menu over `window` at the pointer (`x`, `y` in logical points from the
/// view's top-left). Returns when the menu is dismissed; a chosen item arrives as
/// [`UserEvent::Menu`] with `data` attached. Works with the lamp carried: nothing here looks at
/// the carry state (SPEC 3.3.1 d).
pub(crate) fn show_context(
    window: &Window,
    shortcuts: &Shortcuts,
    info: ContextInfo,
    data: ContextData,
    (x, y): (f64, f64),
) {
    let Some(view) = responder::ns_view(window) else {
        return;
    };
    if MainThreadMarker::new().is_none() {
        return;
    }
    let menu = menu::build_context(shortcuts, info, LAYOUT_READY);
    CONTEXT.with(|c| *c.borrow_mut() = Some(data));
    // SAFETY: `view` is the live content view of `window` (borrowed for this call) and we are
    // on the main thread (checked above).
    unsafe { menu::show_context(&menu, view.as_ptr().cast_const(), x, y) };
    CONTEXT.with(|c| *c.borrow_mut() = None);
}

/// Appends the sidebar's `items` to a `muda` menu or submenu through `append`.
fn sidebar_menu_append(
    append: &dyn Fn(&dyn muda::IsMenuItem) -> muda::Result<()>,
    items: &[SidebarEntry],
    shortcuts: &Shortcuts,
) {
    for entry in items {
        let result = match entry {
            SidebarEntry::Item {
                cmd,
                title,
                enabled,
                shortcut,
            } => append(&MenuItem::with_id(
                MenuId::new(inkterm_core::sidebar::menu::menu_id(cmd)),
                title,
                *enabled,
                shortcut.and_then(|a| item_accelerator(shortcuts, a)),
            )),
            SidebarEntry::Submenu {
                title,
                enabled,
                items,
            } => {
                let sub = Submenu::new(*title, *enabled);
                sidebar_menu_append(&|i| sub.append(i), items, shortcuts);
                append(&sub)
            }
            SidebarEntry::Separator => append(&PredefinedMenuItem::separator()),
        };
        if let Err(e) = result {
            tracing::warn!(target: "inkterm::sidebar_menu", "sidebar menu: {e}");
        }
    }
}

/// Builds the `muda` menu of the sidebar's `items` (main thread only).
#[must_use]
fn sidebar_menu_native(shortcuts: &Shortcuts, items: &[SidebarEntry]) -> Menu {
    let menu = Menu::new();
    sidebar_menu_append(&|i| menu.append(i), items, shortcuts);
    menu
}

/// Pops the sidebar's context menu `items` over `window` at (`x`, `y`) logical points. Returns
/// when the menu is dismissed; a chosen item arrives as [`UserEvent::Menu`] with `data` (only
/// the window) attached. `false` when no menu could be shown (no view, not the main thread).
pub(crate) fn show_sidebar_context(
    window: &Window,
    shortcuts: &Shortcuts,
    items: &[SidebarEntry],
    data: ContextData,
    (x, y): (f64, f64),
) -> bool {
    let Some(view) = responder::ns_view(window) else {
        return false;
    };
    if MainThreadMarker::new().is_none() {
        return false;
    }
    let menu = sidebar_menu_native(shortcuts, items);
    CONTEXT.with(|c| *c.borrow_mut() = Some(data));
    // SAFETY: `view` is the live content view of `window` (borrowed for this call) and we are
    // on the main thread (checked above).
    unsafe { menu::show_context(&menu, view.as_ptr().cast_const(), x, y) };
    CONTEXT.with(|c| *c.borrow_mut() = None);
    true
}

/// Pops the context menu of a host or a gateway: `items` are the command, the title and whether it
/// is enabled; `None` is a separator. A chosen item arrives as [`UserEvent::Menu`].
pub(crate) fn show_host_context(
    window: &Window,
    items: &[Option<(menu::HostCommand, &'static str, bool)>],
    data: ContextData,
    (x, y): (f64, f64),
) {
    let Some(view) = responder::ns_view(window) else {
        return;
    };
    if MainThreadMarker::new().is_none() {
        return;
    }
    let menu = muda::Menu::new();
    for item in items {
        let added = match item {
            Some((cmd, title, enabled)) => {
                let id = menu::menu_id(&Command::Host(cmd.clone()));
                menu.append(&MenuItem::with_id(MenuId::new(id), title, *enabled, None))
            }
            None => menu.append(&PredefinedMenuItem::separator()),
        };
        if let Err(e) = added {
            tracing::warn!("hosts menu: {e}");
        }
    }
    CONTEXT.with(|c| *c.borrow_mut() = Some(data));
    // SAFETY: `view` is the live content view of `window` (borrowed for this call) and we are
    // on the main thread (checked above).
    unsafe { menu::show_context(&menu, view.as_ptr().cast_const(), x, y) };
    CONTEXT.with(|c| *c.borrow_mut() = None);
}

/// Whether a mouse press is a context-menu click: a right press, or a Ctrl press (AppKit
/// reports a Ctrl-click as a left press with Ctrl held) without Cmd (Cmd-click follows links,
/// FR-LNK-1). Whether the application owns the mouse is [`Win::context_menu_wanted`]'s call.
#[must_use]
pub(crate) fn context_click(right: bool, ctrl: bool, cmd: bool) -> bool {
    right || (ctrl && !cmd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::{Entry, menu_bar};
    use std::collections::HashSet;

    /// Every menu id the bar and the context menu can send.
    fn all_ids() -> Vec<String> {
        fn walk(entries: &[Entry], out: &mut Vec<String>) {
            for e in entries {
                match e {
                    Entry::Item { action, .. } | Entry::Check(action) => {
                        out.push(menu::menu_id(&Command::Action(*action)));
                    }
                    Entry::Context(c) => out.push(menu::menu_id(&Command::Context(*c))),
                    Entry::Profiles(t) => {
                        out.push(menu::menu_id(&Command::Profile(*t, "work".into())));
                    }
                    Entry::HiddenWindows => {
                        out.push(menu::menu_id(&Command::ShowWindow(7)));
                        out.push(menu::menu_id(&Command::ShowAllWindows));
                    }
                    Entry::Hosts => {
                        use menu::HostCommand as H;
                        let id = || "db-01".to_owned();
                        for c in [
                            H::Connect(id()),
                            H::Another(id()),
                            H::EditHost(id()),
                            H::EditGateway(id()),
                            H::EditLogin(id()),
                            H::Release(id()),
                        ] {
                            out.push(menu::menu_id(&Command::Host(c)));
                        }
                    }
                    Entry::Host(c, _) => out.push(menu::menu_id(&Command::Host(c.clone()))),
                    Entry::Submenu(_, children) => walk(children, out),
                    Entry::System(_) | Entry::Separator => {}
                }
            }
        }
        let mut out = Vec::new();
        for (_, entries) in menu_bar() {
            walk(&entries, &mut out);
        }
        for selection in [false, true] {
            for (link, path, command_output) in [(false, false, false), (true, true, true)] {
                walk(
                    &menu::context_menu_entries(
                        ContextInfo {
                            selection,
                            link,
                            path,
                            command_output,
                        },
                        true,
                    ),
                    &mut out,
                );
            }
        }
        out
    }

    #[test]
    fn t_menu_every_item_dispatches() {
        let ids = all_ids();
        assert!(
            ids.len() > 60,
            "the walk found the whole bar: {}",
            ids.len()
        );
        for id in &ids {
            let cmd = menu::decode(id).unwrap_or_else(|| panic!("{id}: no command"));
            // The id round-trips and the command has a route.
            assert_eq!(&menu::menu_id(&cmd), id);
            match dispatch(&cmd) {
                Dispatch::Window(a) => assert_eq!(cmd, Command::Action(a)),
                Dispatch::Context(c) => assert_eq!(cmd, Command::Context(c)),
                Dispatch::Sidebar(c) => assert_eq!(cmd, Command::Sidebar(c)),
                Dispatch::OpenWindow(p) => match &cmd {
                    Command::Action(Action::NewWindow) => assert_eq!(p, None),
                    Command::Profile(_, n) => assert_eq!(p.as_deref(), Some(n.as_str())),
                    other => panic!("{other:?} opens a window?"),
                },
                Dispatch::NewTab => assert_eq!(cmd, Command::Action(Action::NewTab)),
                Dispatch::Quit => assert_eq!(cmd, Command::Action(Action::Quit)),
                Dispatch::QuitEndSessions => {
                    assert_eq!(cmd, Command::Action(Action::QuitEndSessions));
                }
                Dispatch::Host(c) => assert_eq!(cmd, Command::Host(c)),
                Dispatch::ShowWindow(id) => assert_eq!(cmd, Command::ShowWindow(id)),
                Dispatch::ShowAllWindows => assert_eq!(cmd, Command::ShowAllWindows),
                Dispatch::Settings => assert_eq!(cmd, Command::Action(Action::OpenSettings)),
                Dispatch::Guide => assert_eq!(cmd, Command::Action(Action::Help)),
                Dispatch::CheckUpdates => {
                    assert_eq!(cmd, Command::Action(Action::CheckForUpdates));
                }
                Dispatch::Weather => assert_eq!(cmd, Command::Action(Action::CycleWeather)),
                Dispatch::NextWaiting => assert_eq!(cmd, Command::Action(Action::NextWaiting)),
                Dispatch::ConfigFile => assert_eq!(cmd, Command::Action(Action::OpenConfigFile)),
                Dispatch::SecureKeyboardEntry => {
                    assert_eq!(cmd, Command::Action(Action::SecureKeyboardEntry));
                }
            }
        }
        // Every configured action that has a menu item is among the ids, and the three
        // selector items of the Edit menu stand for actions that dispatch too.
        let seen: HashSet<&String> = ids.iter().collect();
        for &a in Action::ALL {
            if menu::MENU_LESS.contains(&a)
                || matches!(a, Action::Copy | Action::Paste | Action::SelectAll)
            {
                continue;
            }
            assert!(
                seen.contains(&a.name().to_owned()),
                "{} has no item",
                a.name()
            );
        }
        for e in [
            responder::Edit::Copy,
            responder::Edit::Paste,
            responder::Edit::SelectAll,
        ] {
            assert_eq!(
                dispatch(&Command::Action(e.action())),
                Dispatch::Window(e.action())
            );
        }
        // Context ids that are not configured actions never decode to one.
        for c in ContextAction::ALL {
            assert!(matches!(
                menu::decode(&menu::menu_id(&Command::Context(*c))),
                Some(Command::Context(_))
            ));
        }
    }

    #[test]
    fn context_menu_disables_layout_items_until_the_layout_is_wired() {
        let enabled = |layout: bool, name: &str| {
            menu::context_menu_entries(ContextInfo::default(), layout)
                .into_iter()
                .find_map(|e| match e {
                    Entry::Item {
                        action, enabled, ..
                    } if action.name() == name => Some(enabled),
                    _ => None,
                })
        };
        for name in ["split_right", "split_down", "close_pane"] {
            assert_eq!(enabled(false, name), Some(false), "{name}");
            assert_eq!(enabled(true, name), Some(true), "{name}");
        }
        assert_eq!(enabled(false, "paste"), Some(true));
        assert_eq!(enabled(false, "clear_buffer"), Some(true));
    }

    #[test]
    fn ctrl_click_opens_the_context_menu_unless_cmd_is_held() {
        assert!(context_click(true, false, false), "right click");
        assert!(context_click(false, true, false), "ctrl+left click");
        assert!(
            !context_click(false, true, true),
            "cmd+ctrl is a link click"
        );
        assert!(!context_click(false, false, false), "plain click");
        assert!(!context_click(false, false, true), "cmd click");
    }

    #[test]
    fn set_menu_and_actions_settings_and_config_file_have_their_own_routes() {
        let route = |a| dispatch(&Command::Action(a));
        // Cmd+, and the quick bar's icon open the window; the file has its own action.
        assert_eq!(route(Action::OpenSettings), Dispatch::Settings);
        assert_eq!(route(Action::OpenConfigFile), Dispatch::ConfigFile);
        // Both are application-level: a key press posts them to the event loop.
        assert_ne!(
            route(Action::OpenSettings),
            Dispatch::Window(Action::OpenSettings)
        );
    }
}
