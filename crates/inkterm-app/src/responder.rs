//! Terminal windows and the menu: the Edit selectors (`copy:` / `paste:` / `selectAll:`) and the
//! key monitor that keeps the key dispatcher the only key matcher (FR-MENU-1, FR-MENU-2).
//!
//! # Edit selectors
//! The Edit menu uses AppKit's selector-based items, so native text fields (save and print
//! panels, alerts) keep Cmd+C / V / A. Every terminal window gets one [`EditResponder`] inserted
//! in its responder chain right after the window (`NSWindow.nextResponder`; winit never touches
//! it, and the winit view stays first responder), so a click on Copy / Paste / Select All in a
//! terminal window reaches the terminal. Which of the items are enabled is set by hand
//! (`menu::edit_item_enabled`; the Edit menu does not auto-enable, which would also enable the
//! custom items).
//!
//! # Key monitor: why Cmd+C never copies twice and non-US layouts match the dispatcher
//! AppKit offers a Cmd key to the main menu before the key reaches the view. A local `NSEvent`
//! key-down monitor runs before that. While a terminal window is key and its terminal view is
//! the first responder, a key the dispatcher resolves ([`Bindings::route_chord`]) is handed to
//! the view's `keyDown:` (winit, then `Win::key`: physical-key matching, lamp carry, key repeat,
//! swallowed key release) and the monitor swallows the event, so the menu's own matching never
//! runs and nothing fires twice. Any other key (Hide, Minimize, Cmd+Backquote, ...), and every key in
//! another window (a save panel's text field gets Cmd+C / V / X / A / Z from the menu as
//! usual), passes through untouched. The menu's key equivalents are therefore only a display and
//! the route for non-terminal windows.
//!
//! The monitor needs the chord of an `NSEvent`: [`chord_of_event`] mirrors
//! `keys::shortcut_char` (the layout's ASCII character, else the US character of the physical
//! key) from the characters ignoring modifiers and the virtual key code.
//!
//! `unsafe`: the objc2 class definition, the responder-chain insertion and the event monitor,
//! each with a `SAFETY` note.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use inkterm_config::keys::{Action, Chord, ChordKey, Mods, NamedKey};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSEvent, NSEventMask, NSEventModifierFlags, NSResponder, NSView, NSWindow,
};
use winit::event_loop::EventLoopProxy;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowId};

use crate::app::UserEvent;
use crate::menu::KeyWindow;
use crate::shortcuts::Bindings;

/// One of the three standard edit selectors a terminal window answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    /// `copy:`.
    Copy,
    /// `paste:`.
    Paste,
    /// `selectAll:`.
    SelectAll,
}

impl Edit {
    /// The configured action the selector stands for.
    #[must_use]
    pub const fn action(self) -> Action {
        match self {
            Self::Copy => Action::Copy,
            Self::Paste => Action::Paste,
            Self::SelectAll => Action::SelectAll,
        }
    }

    /// The chord of the menu item's fixed AppKit key equivalent.
    fn chord(self) -> &'static str {
        match self {
            Self::Copy => "cmd+c",
            Self::Paste => "cmd+v",
            Self::SelectAll => "cmd+a",
        }
    }

    #[cfg(test)]
    const ALL: [Self; 3] = [Self::Copy, Self::Paste, Self::SelectAll];
}

/// Which of the Edit items a terminal window enables: the item's key equivalent (fixed
/// Cmd+C / V / A) must still be bound to its own action, or the item steps aside and the key
/// reaches the key dispatcher with the user's binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "one flag per standard edit selector"
)]
pub struct EditEnabled {
    /// `copy:`.
    pub copy: bool,
    /// `paste:`.
    pub paste: bool,
    /// `selectAll:`.
    pub select_all: bool,
}

impl EditEnabled {
    /// From the effective key bindings.
    #[must_use]
    pub fn from_bindings(bindings: &Bindings) -> Self {
        let on =
            |e: Edit| Chord::parse(e.chord()).is_ok_and(|c| bindings.lookup(c) == Some(e.action()));
        Self {
            copy: on(Edit::Copy),
            paste: on(Edit::Paste),
            select_all: on(Edit::SelectAll),
        }
    }

    /// Whether the item for `edit` is enabled.
    #[must_use]
    #[cfg(test)]
    pub const fn get(self, edit: Edit) -> bool {
        match edit {
            Edit::Copy => self.copy,
            Edit::Paste => self.paste,
            Edit::SelectAll => self.select_all,
        }
    }
}

struct Ivars {
    proxy: EventLoopProxy<UserEvent>,
    window: WindowId,
}

define_class!(
    // SAFETY: `NSResponder` has no subclassing requirements; the class adds only the three
    // three action methods and its ivars are plain Rust values.
    #[unsafe(super(NSResponder))]
    #[thread_kind = MainThreadOnly]
    #[name = "InktermEditResponder"]
    #[ivars = Ivars]
    struct EditResponder;

    impl EditResponder {
        #[unsafe(method(copy:))]
        fn copy(&self, _sender: Option<&AnyObject>) {
            self.post(Edit::Copy);
        }

        #[unsafe(method(paste:))]
        fn paste(&self, _sender: Option<&AnyObject>) {
            self.post(Edit::Paste);
        }

        #[unsafe(method(selectAll:))]
        fn select_all(&self, _sender: Option<&AnyObject>) {
            self.post(Edit::SelectAll);
        }
    }
);

impl EditResponder {
    fn new(mtm: MainThreadMarker, ivars: Ivars) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(ivars);
        // SAFETY: `init` of the superclass, called once on the freshly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    fn post(&self, edit: Edit) {
        let iv = self.ivars();
        if iv
            .proxy
            .send_event(UserEvent::MenuEdit(iv.window, edit))
            .is_err()
        {
            tracing::warn!("edit menu: the event loop is gone");
        }
    }
}

/// A responder inserted in one window's chain. Dropping it takes it out again (the chain keeps
/// only unretained pointers, so the guard owns the responder and both neighbours).
pub struct Installed {
    responder: Retained<EditResponder>,
    window: Retained<NSWindow>,
    previous: Option<Retained<NSResponder>>,
}

impl std::fmt::Debug for Installed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Installed").finish_non_exhaustive()
    }
}

impl Drop for Installed {
    fn drop(&mut self) {
        TERMINALS.with(|t| t.borrow_mut().remove(&window_key(&self.window)));
        // SAFETY: main-thread AppKit calls (the guard is created and dropped on the main
        // thread, the event loop's). Only unlink when the window still points at our
        // responder, so a responder inserted after ours is never cut out.
        unsafe {
            let ours: *const NSResponder = &raw const **self.responder;
            let current = self.window.nextResponder();
            if current.as_deref().map(std::ptr::from_ref) == Some(ours) {
                self.window.setNextResponder(self.previous.as_deref());
            }
        }
    }
}

/// The window's content `NSView` (winit's AppKit window handle), if it has one.
pub(crate) fn ns_view(window: &Window) -> Option<std::ptr::NonNull<std::ffi::c_void>> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::AppKit(h) => Some(h.ns_view),
        _ => None,
    }
}

/// Inserts an [`EditResponder`] after `window` in its responder chain. `None` off the main
/// thread or without an AppKit window (never in the app).
#[must_use]
pub fn install(window: &Window, proxy: EventLoopProxy<UserEvent>) -> Option<Installed> {
    let mtm = MainThreadMarker::new()?;
    let view = ns_view(window)?;
    // SAFETY: winit's `ns_view` is the live content view of `window`, which the caller keeps
    // alive for this call; an unretained borrow of it is valid here.
    let view: &NSView = unsafe { view.cast::<NSView>().as_ref() };
    let ns_window = view.window()?;
    let responder = EditResponder::new(
        mtm,
        Ivars {
            proxy,
            window: window.id(),
        },
    );
    // SAFETY: main-thread responder-chain edit. `nextResponder` is unretained on both ends,
    // which `Installed` compensates for by owning the responder and the previous neighbour; the
    // chain is restored in `Drop`.
    unsafe {
        let previous = ns_window.nextResponder();
        responder.setNextResponder(previous.as_deref());
        ns_window.setNextResponder(Some(&responder));
        TERMINALS.with(|t| {
            t.borrow_mut()
                .insert(window_key(&ns_window), view_key(view))
        });
        Some(Installed {
            responder,
            window: ns_window,
            previous,
        })
    }
}

thread_local! {
    /// Terminal windows (`NSWindow` address) and their terminal view (`NSView` address): the
    /// windows the key monitor acts in.
    static TERMINALS: RefCell<HashMap<usize, usize>> = RefCell::new(HashMap::new());
    /// The Games window (`NSWindow` address), while it is open.
    static GAMES: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// Registers the Games window (`None`: it closed), for [`key_window`].
pub(crate) fn set_games_window(window: Option<&winit::window::Window>) {
    let key = window
        .and_then(crate::hotkey_panel::ns_window)
        .map(|w| window_key(&w));
    GAMES.with(|g| g.set(key));
}

fn window_key(w: &NSWindow) -> usize {
    std::ptr::from_ref(w) as usize
}

fn view_key(v: &NSView) -> usize {
    std::ptr::from_ref(v) as usize
}

/// What the application's key window is (main thread).
#[must_use]
pub fn key_window() -> KeyWindow {
    let Some(mtm) = MainThreadMarker::new() else {
        return KeyWindow::None;
    };
    match NSApplication::sharedApplication(mtm).keyWindow() {
        None => KeyWindow::None,
        Some(w) if TERMINALS.with(|t| t.borrow().contains_key(&window_key(&w))) => {
            KeyWindow::Terminal
        }
        Some(w)
            if crate::settings::is_settings_window(&w)
                || crate::settings::host_form::is_host_form(&w) =>
        {
            KeyWindow::Settings
        }
        Some(w) if GAMES.with(std::cell::Cell::get) == Some(window_key(&w)) => KeyWindow::Games,
        Some(_) => KeyWindow::Other,
    }
}

/// The US character and named key of a macOS virtual key code (ANSI keyboard positions).
pub(crate) fn key_for_code(code: u16) -> Option<ChordKey> {
    use NamedKey as N;
    let named = |n| Some(ChordKey::Named(n));
    let ch = |c| Some(ChordKey::Char(c));
    match code {
        36 | 76 => named(N::Enter),
        48 => named(N::Tab),
        49 => named(N::Space),
        51 => named(N::Backspace),
        53 => named(N::Escape),
        117 => named(N::Delete),
        114 => named(N::Insert),
        115 => named(N::Home),
        119 => named(N::End),
        116 => named(N::PageUp),
        121 => named(N::PageDown),
        123 => named(N::Left),
        124 => named(N::Right),
        125 => named(N::Down),
        126 => named(N::Up),
        122 => named(N::F(1)),
        120 => named(N::F(2)),
        99 => named(N::F(3)),
        118 => named(N::F(4)),
        96 => named(N::F(5)),
        97 => named(N::F(6)),
        98 => named(N::F(7)),
        100 => named(N::F(8)),
        101 => named(N::F(9)),
        109 => named(N::F(10)),
        103 => named(N::F(11)),
        111 => named(N::F(12)),
        105 => named(N::F(13)),
        107 => named(N::F(14)),
        113 => named(N::F(15)),
        106 => named(N::F(16)),
        64 => named(N::F(17)),
        79 => named(N::F(18)),
        80 => named(N::F(19)),
        90 => named(N::F(20)),
        0 => ch('a'),
        11 => ch('b'),
        8 => ch('c'),
        2 => ch('d'),
        14 => ch('e'),
        3 => ch('f'),
        5 => ch('g'),
        4 => ch('h'),
        34 => ch('i'),
        38 => ch('j'),
        40 => ch('k'),
        37 => ch('l'),
        46 => ch('m'),
        45 => ch('n'),
        31 => ch('o'),
        35 => ch('p'),
        12 => ch('q'),
        15 => ch('r'),
        1 => ch('s'),
        17 => ch('t'),
        32 => ch('u'),
        9 => ch('v'),
        13 => ch('w'),
        7 => ch('x'),
        16 => ch('y'),
        6 => ch('z'),
        29 => ch('0'),
        18 => ch('1'),
        19 => ch('2'),
        20 => ch('3'),
        21 => ch('4'),
        23 => ch('5'),
        22 => ch('6'),
        26 => ch('7'),
        28 => ch('8'),
        25 => ch('9'),
        50 => ch('`'),
        27 => ch('-'),
        24 => ch('='),
        33 => ch('['),
        30 => ch(']'),
        42 => ch('\\'),
        41 => ch(';'),
        39 => ch('\''),
        43 => ch(','),
        47 => ch('.'),
        44 => ch('/'),
        _ => None,
    }
}

/// The chord of a key-down: a named key by its virtual key code, otherwise the layout's
/// unmodified ASCII character (`chars_ignoring_modifiers`), else the US character of the
/// physical key (non-Latin layouts, Option-produced characters), as `keys::shortcut_char` does
/// for winit keys.
#[must_use]
pub fn chord_of_event(chars_ignoring_modifiers: &str, key_code: u16, mods: Mods) -> Option<Chord> {
    let physical = key_for_code(key_code)?;
    let key = match physical {
        ChordKey::Named(_) => physical,
        ChordKey::Char(_) => {
            let mut it = chars_ignoring_modifiers.chars();
            match (it.next(), it.next()) {
                (Some(c), None) if c.is_ascii_graphic() => ChordKey::Char(c.to_ascii_lowercase()),
                _ => physical,
            }
        }
    };
    Some(Chord { mods, key })
}

/// The monitor's decision: the dispatcher resolves this key, so the terminal view gets it and
/// AppKit's menu matching never runs.
#[must_use]
pub fn routes_to_dispatcher(
    chars_ignoring_modifiers: &str,
    key_code: u16,
    mods: Mods,
    bindings: &Bindings,
) -> bool {
    chord_of_event(chars_ignoring_modifiers, key_code, mods)
        .is_some_and(|c| bindings.route_chord(c).is_some())
}

fn mods_of(flags: NSEventModifierFlags) -> Mods {
    Mods {
        cmd: flags.contains(NSEventModifierFlags::Command),
        ctrl: flags.contains(NSEventModifierFlags::Control),
        opt: flags.contains(NSEventModifierFlags::Option),
        shift: flags.contains(NSEventModifierFlags::Shift),
    }
}

/// The installed key monitor; dropping it removes the monitor.
pub struct KeyMonitor {
    token: Retained<AnyObject>,
}

impl std::fmt::Debug for KeyMonitor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyMonitor").finish_non_exhaustive()
    }
}

impl Drop for KeyMonitor {
    fn drop(&mut self) {
        // SAFETY: `token` is what `addLocalMonitor...` returned.
        unsafe { NSEvent::removeMonitor(&self.token) };
    }
}

/// Installs the local key-down monitor described in the module documentation. `bindings` is
/// the effective bindings, replaced on a config reload. Main thread only.
#[must_use]
pub fn install_key_monitor(bindings: Rc<RefCell<Bindings>>) -> Option<KeyMonitor> {
    let mtm = MainThreadMarker::new()?;
    let block = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit passes a valid key-down event for the duration of the call.
        let ev = unsafe { event.as_ref() };
        if let Some(view) = terminal_view_for(ev, mtm)
            // Modifier-free like winit's `key_without_modifiers` (Shift would give `}` for `]`).
            && let Some(chars) = ev.charactersByApplyingModifiers(NSEventModifierFlags::empty())
            && let Ok(b) = bindings.try_borrow()
            && routes_to_dispatcher(
                &chars.to_string(),
                ev.keyCode(),
                mods_of(ev.modifierFlags()),
                &b,
            )
        {
            // Straight into the terminal view (winit -> `Win::key`); the event is swallowed.
            view.keyDown(ev);
            return std::ptr::null_mut();
        }
        event.as_ptr()
    });
    // SAFETY: the block returns the event or null, as the monitor contract requires, and only
    // touches main-thread state (local monitors run on the main thread).
    let token = unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &block)
    }?;
    Some(KeyMonitor { token })
}

/// The terminal view when `ev` is aimed at a terminal window whose terminal view is the first
/// responder (so never a panel's text field, nor the window while a sheet owns the keys).
fn terminal_view_for(ev: &NSEvent, mtm: MainThreadMarker) -> Option<Retained<NSResponder>> {
    let window = ev.window(mtm)?;
    let view = TERMINALS.with(|t| t.borrow().get(&window_key(&window)).copied())?;
    let first = window.firstResponder()?;
    (Retained::as_ptr(&first) as usize == view).then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    use inkterm_config::keys::Binding;

    fn user(entries: &[(&str, Binding)]) -> BTreeMap<Chord, Binding> {
        entries
            .iter()
            .map(|(c, b)| (Chord::parse(c).unwrap(), *b))
            .collect()
    }

    #[test]
    fn defaults_enable_all_three_items() {
        let e = EditEnabled::from_bindings(&Bindings::default());
        assert!(e.copy && e.paste && e.select_all);
    }

    #[test]
    fn a_rebound_chord_disables_its_item_so_the_key_reaches_the_dispatcher() {
        let b = Bindings::new(&user(&[
            ("cmd+c", Binding::Action(Action::ToggleLamp)),
            ("cmd+a", Binding::Unbind),
        ]));
        let e = EditEnabled::from_bindings(&b);
        assert!(!e.get(Edit::Copy), "cmd+c now toggles the lamp");
        assert!(!e.get(Edit::SelectAll), "cmd+a is unbound");
        assert!(e.get(Edit::Paste));
        // Copy on another chord does not re-enable the fixed Cmd+C item.
        let b = Bindings::new(&user(&[
            ("cmd+c", Binding::Unbind),
            ("cmd+shift+c", Binding::Action(Action::Copy)),
        ]));
        assert!(!EditEnabled::from_bindings(&b).copy);
    }

    #[test]
    fn selectors_map_to_their_actions() {
        for e in Edit::ALL {
            assert_eq!(
                Chord::parse(e.chord()).ok().map(|_| e.action()),
                Some(e.action())
            );
        }
    }

    fn info(chars: &str, keycode: u16, c: &str) -> Option<Chord> {
        let mods = Chord::parse(c).unwrap().mods;
        chord_of_event(chars, keycode, mods)
    }

    #[test]
    fn events_resolve_to_the_dispatcher_chords() {
        // US: Cmd+C (kVK_ANSI_C = 8).
        assert_eq!(info("c", 8, "cmd+x"), Chord::parse("cmd+c").ok());
        // AZERTY: the key labelled A sits at the US Q position (12) and types "a".
        assert_eq!(info("a", 12, "cmd+x"), Chord::parse("cmd+a").ok());
        // Russian: the layout character is not ASCII, the US position decides.
        assert_eq!(info("\u{444}", 0, "cmd+x"), Chord::parse("cmd+a").ok());
        // Shifted chords use the unshifted character (the monitor asks for it modifier-free).
        for (code, us, azerty, ru, want) in [
            (30, "]", "$", "\u{44a}", ("]", "$", "]")),
            (33, "[", "^", "\u{445}", ("[", "^", "[")),
            (44, "/", ":", ".", ("/", ":", ".")),
            (24, "=", "=", "=", ("=", "=", "=")),
        ] {
            for (chars, want) in [(us, want.0), (azerty, want.1), (ru, want.2)] {
                let c = want.chars().next().unwrap();
                let expected = Chord::parse(&format!("cmd+shift+{c}")).ok();
                assert_eq!(info(chars, code, "cmd+shift+x"), expected, "{code} {chars}");
            }
        }
        // Option-produced characters fall back to the physical key too.
        assert_eq!(
            info("\u{b5}", 46, "cmd+opt+x"),
            Chord::parse("cmd+opt+m").ok()
        );
        // Named keys by key code.
        assert_eq!(info("\u{f700}", 126, "cmd+x"), Chord::parse("cmd+up").ok());
        assert_eq!(info("\t", 48, "ctrl+x"), Chord::parse("ctrl+tab").ok());
        assert_eq!(info("\u{f704}", 122, "cmd+x"), Chord::parse("cmd+f1").ok());
    }

    #[test]
    fn t_monitor_routing_decision() {
        let b = Bindings::default();
        let go = |chars, code, c| {
            let mods = Chord::parse(c).unwrap().mods;
            routes_to_dispatcher(chars, code, mods, &b)
        };
        // Bound chords go to the terminal view (the menu never sees them).
        assert!(go("c", 8, "cmd+x"), "copy");
        assert!(go("v", 9, "cmd+x"), "paste");
        assert!(go("n", 45, "cmd+x"), "new window");
        assert!(go("q", 12, "cmd+x"), "quit");
        assert!(go("a", 12, "cmd+x"), "AZERTY select all");
        assert!(go("\u{444}", 0, "cmd+x"), "Russian select all");
        // Chords the dispatcher does not know pass through to the menu (Hide, Minimize,
        // Cmd+`) or to the view's normal path (plain typing).
        assert!(!go("h", 4, "cmd+x"), "hide");
        assert!(!go("m", 46, "cmd+x"), "minimize");
        assert!(!go("`", 50, "cmd+x"), "cmd+`");
        // Shift alone and Option alone type a character: never a shortcut (D-FIX-16). The mods are
        // built directly; the chord parser rejects such chords as bindings.
        let shift_only = inkterm_config::keys::Mods {
            shift: true,
            ..Default::default()
        };
        assert!(
            !routes_to_dispatcher("a", 0, shift_only, &b),
            "shift typing"
        );
        let opt_only = inkterm_config::keys::Mods {
            opt: true,
            ..Default::default()
        };
        assert!(!routes_to_dispatcher("a", 0, opt_only, &b), "option typing");
        // A user rebinding moves the decision.
        let mut user = std::collections::BTreeMap::new();
        user.insert(
            Chord::parse("cmd+h").unwrap(),
            Binding::Action(Action::ToggleLamp),
        );
        let b2 = Bindings::new(&user);
        let mods = Chord::parse("cmd+x").unwrap().mods;
        assert!(routes_to_dispatcher("h", 4, mods, &b2));
    }
}
