//! Dock icon behaviour (D-APP-REOPEN-1): what a click on the Dock icon does when no terminal
//! window is on screen, and the Dock menu ("New Window" and the list of open windows).
//!
//! The decisions are pure ([`reopen_action`], [`dock_entries`], [`decode_tag`]) and unit-tested.
//! The AppKit glue is small: winit 0.30 owns the `NSApplication` delegate and implements neither
//! `applicationShouldHandleReopen:hasVisibleWindows:` nor `applicationDockMenu:`, so
//! [`install`] adds those two methods to winit's delegate class at run time
//! (`class_addMethod`, the delegate object itself is never replaced; docs/STACK.md, "macOS
//! glue"). Both only hand a [`Request`] to the sink of [`crate::apple_events`] (the same
//! intake and `UserEvent::Open` path as the reopen Apple Event); nothing polls and nothing
//! runs while the app is idle. The Dock menu reads a snapshot the app refreshes whenever its
//! window list or a window title changes ([`set_windows`]).

use std::ffi::CString;

use objc2::Encode as _;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
use objc2_foundation::{NSObject, NSString};

use crate::apple_events::{Request, deliver};
use crate::registry;

/// What the Dock click does, from the app's own terminal windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReopenAction {
    /// A terminal window is on screen: nothing to create (the app only comes forward).
    Nothing,
    /// No terminal window at all: restore the saved layout or open a fresh window.
    OpenWindow,
    /// Every terminal window is minimised: bring one back.
    ShowMinimised,
    /// No terminal window is shown and some are hidden (session mode): show every hidden
    /// window (FR-SS-9, D-SS-43).
    ShowHidden,
}

/// One window of the app, as far as the reopen decision cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WinInfo {
    /// The drop-down hotkey window: a pre-warmed panel that is mostly hidden, never counts.
    pub hotkey: bool,
    /// Minimised into the Dock.
    pub minimised: bool,
    /// Hidden by its red X in session mode (D-SS-41).
    pub hidden: bool,
}

/// The reopen decision (the Dock icon was clicked, or the app was launched again). The
/// hotkey window never counts as visible; a window in full screen (its own Space) is not
/// minimised and counts; the Settings window is not a terminal window and does not count.
#[must_use]
pub fn reopen_action(wins: &[WinInfo]) -> ReopenAction {
    let mut regular = wins.iter().filter(|w| !w.hotkey).peekable();
    if regular.peek().is_none() {
        return ReopenAction::OpenWindow;
    }
    let regular: Vec<&WinInfo> = regular.collect();
    if regular.iter().any(|w| !w.minimised && !w.hidden) {
        ReopenAction::Nothing
    } else if regular.iter().any(|w| w.hidden) {
        ReopenAction::ShowHidden
    } else {
        ReopenAction::ShowMinimised
    }
}

/// An open terminal window as the Dock menu lists it (never the hotkey window).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockWindow {
    /// The winit window id as `u64` (never 0).
    pub id: u64,
    /// The native window title.
    pub title: String,
    /// The key window, or the one that was key last.
    pub key: bool,
    /// Hidden by its red X in session mode (D-SS-41): listed under "Hidden Windows".
    pub hidden: bool,
}

/// What a Dock menu item stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DockChoice {
    NewWindow,
    Window(u64),
    ShowAll,
    EndSessions,
}

/// A row of the Dock menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DockEntry {
    /// An open window; `checked` marks the key one.
    Window {
        tag: i64,
        title: String,
        checked: bool,
    },
    Separator,
    NewWindow {
        tag: i64,
        title: String,
    },
    /// A disabled group title ("Hidden Windows").
    Header(String),
    /// A hidden window, indented under its header.
    Hidden {
        tag: i64,
        title: String,
    },
    /// "Show All Windows" or "Quit and End All Sessions".
    Command {
        tag: i64,
        title: String,
    },
}

/// The tag of the "New Window" item; a window's tag is its id, which is never 0.
pub(crate) const NEW_WINDOW_TAG: i64 = 0;
/// The tag of "Show All Windows" (FR-SS-9); a winit window id is a non-zero pointer-sized
/// value, never -1 or -2.
pub(crate) const SHOW_ALL_TAG: i64 = -1;
/// The tag of "Quit and End All Sessions" (D-SS-66).
pub(crate) const END_SESSIONS_TAG: i64 = -2;
/// Longest window title shown in the menu (characters).
const MAX_TITLE: usize = 48;

/// The tag of a window's item (its id, bit for bit).
pub(crate) fn tag_for(id: u64) -> i64 {
    i64::from_ne_bytes(id.to_ne_bytes())
}

/// What a menu item tag stands for; the inverse of [`tag_for`] and [`NEW_WINDOW_TAG`].
pub(crate) fn decode_tag(tag: i64) -> DockChoice {
    match tag {
        NEW_WINDOW_TAG => DockChoice::NewWindow,
        SHOW_ALL_TAG => DockChoice::ShowAll,
        END_SESSIONS_TAG => DockChoice::EndSessions,
        _ => DockChoice::Window(u64::from_ne_bytes(tag.to_ne_bytes())),
    }
}

/// A window title as a menu title: control characters dropped, cut at [`MAX_TITLE`]
/// characters, "Inkterm" when nothing is left.
pub(crate) fn menu_title(raw: &str) -> String {
    let clean: String = raw.chars().filter(|c| !c.is_control()).collect();
    let clean = clean.trim();
    if clean.is_empty() {
        return "Inkterm".to_owned();
    }
    if clean.chars().count() <= MAX_TITLE {
        return clean.to_owned();
    }
    let cut: String = clean.chars().take(MAX_TITLE - 1).collect();
    format!("{}\u{2026}", cut.trim_end())
}

/// The Dock menu: the shown windows (check mark on the key one); the hidden ones under a
/// "Hidden Windows" title with "Show All Windows" (FR-SS-9); a separator when there are any;
/// "New Window"; and "Quit and End All Sessions" in session mode (`end_sessions`).
pub(crate) fn dock_entries(windows: &[DockWindow], end_sessions: bool) -> Vec<DockEntry> {
    let mut out: Vec<DockEntry> = windows
        .iter()
        .filter(|w| !w.hidden)
        .map(|w| DockEntry::Window {
            tag: tag_for(w.id),
            title: menu_title(&w.title),
            checked: w.key,
        })
        .collect();
    let hidden: Vec<&DockWindow> = windows.iter().filter(|w| w.hidden).collect();
    if !hidden.is_empty() {
        if !out.is_empty() {
            out.push(DockEntry::Separator);
        }
        out.push(DockEntry::Header("Hidden Windows".to_owned()));
        out.extend(hidden.iter().map(|w| DockEntry::Hidden {
            tag: tag_for(w.id),
            title: menu_title(&w.title),
        }));
        out.push(DockEntry::Command {
            tag: SHOW_ALL_TAG,
            title: "Show All Windows".to_owned(),
        });
    }
    if !out.is_empty() {
        out.push(DockEntry::Separator);
    }
    out.push(DockEntry::NewWindow {
        tag: NEW_WINDOW_TAG,
        title: "New Window".to_owned(),
    });
    if end_sessions {
        out.push(DockEntry::Command {
            tag: END_SESSIONS_TAG,
            title: "Quit and End All Sessions".to_owned(),
        });
    }
    out
}

/// Whether the Dock menu offers "Quit and End All Sessions" (session mode).
pub fn set_end_sessions_item(on: bool) {
    registry::with(|r| r.dock_end_sessions.set(on));
}

/// Order-independent signature of what the Dock menu shows, from `(id, title revision, key,
/// hidden)` per window: no allocation, so the app can compare it on every redraw and rebuild
/// the list only when it differs.
pub fn signature(items: impl Iterator<Item = (u64, u64, bool, bool)>) -> u64 {
    use std::hash::{BuildHasher as _, BuildHasherDefault, DefaultHasher};
    let build = BuildHasherDefault::<DefaultHasher>::default();
    items.fold(0u64, |acc, item| acc.wrapping_add(build.hash_one(item)))
}

/// Replaces the windows the Dock menu lists; `true` when the list changed.
#[allow(
    clippy::must_use_candidate,
    reason = "the app refreshes the list and has no use for the answer"
)]
pub fn set_windows(list: Vec<DockWindow>) -> bool {
    registry::with(|r| {
        let mut w = r.dock_windows.borrow_mut();
        if *w == list {
            false
        } else {
            *w = list;
            true
        }
    })
}

define_class!(
    /// Target of the Dock menu items.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "InktermDockTarget"]
    pub(crate) struct Target;

    impl Target {
        #[unsafe(method(dockPick:))]
        fn dock_pick(&self, item: &NSMenuItem) {
            let request = match decode_tag(item.tag() as i64) {
                DockChoice::NewWindow => Request::NewWindow,
                DockChoice::Window(id) => Request::ShowWindow(id),
                DockChoice::ShowAll => Request::ShowAllWindows,
                DockChoice::EndSessions => Request::QuitEndSessions,
            };
            tracing::info!(target: "inkterm::dock", ?request, "dock menu pick");
            deliver(vec![request]);
        }
    }
);

/// `applicationDockMenu:` (added to winit's delegate): the menu for the current windows.
unsafe extern "C-unwind" fn dock_menu(
    _this: *mut AnyObject,
    _cmd: Sel,
    _sender: *mut AnyObject,
) -> *mut NSMenu {
    let Some(mtm) = MainThreadMarker::new() else {
        return std::ptr::null_mut();
    };
    let target = registry::with(|r| {
        r.dock_target
            .borrow_mut()
            .get_or_insert_with(|| {
                let this = Target::alloc(mtm).set_ivars(());
                // SAFETY: `NSObject`'s `init` on a freshly allocated instance of our subclass.
                unsafe { msg_send![super(this), init] }
            })
            .clone()
    });
    let menu = NSMenu::new(mtm);
    let entries =
        registry::with(|r| dock_entries(&r.dock_windows.borrow(), r.dock_end_sessions.get()));
    for entry in entries {
        let item = match entry {
            DockEntry::Separator => NSMenuItem::separatorItem(mtm),
            DockEntry::Window {
                tag,
                title,
                checked,
            } => {
                let item = menu_item(mtm, &title, tag, &target);
                if checked {
                    // `NSControlStateValueOn`.
                    item.setState(1);
                }
                item
            }
            DockEntry::NewWindow { tag, title } | DockEntry::Command { tag, title } => {
                menu_item(mtm, &title, tag, &target)
            }
            DockEntry::Hidden { tag, title } => {
                let item = menu_item(mtm, &title, tag, &target);
                item.setIndentationLevel(1);
                item
            }
            DockEntry::Header(title) => {
                // SAFETY: a fresh item with no action: AppKit shows it disabled (a group title).
                unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        NSMenuItem::alloc(mtm),
                        &NSString::from_str(&title),
                        None,
                        &NSString::from_str(""),
                    )
                }
            }
        };
        menu.addItem(&item);
    }
    Retained::autorelease_return(menu)
}

fn menu_item(
    mtm: MainThreadMarker,
    title: &str,
    tag: i64,
    target: &Target,
) -> Retained<NSMenuItem> {
    // SAFETY: a fresh item with the title, the `dockPick:` action that `Target` implements
    // (`(NSMenuItem *)` signature) and an empty key equivalent; the target is kept alive by
    // the registry and the item only holds it weakly.
    unsafe {
        let item = NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            Some(sel!(dockPick:)),
            &NSString::from_str(""),
        );
        item.setTag(tag as isize);
        let target: &AnyObject = target.as_ref();
        item.setTarget(Some(target));
        item
    }
}

/// `applicationShouldHandleReopen:hasVisibleWindows:` (added to winit's delegate): the app
/// decides from its own windows, so AppKit's flag is ignored; `NO` keeps AppKit from acting.
unsafe extern "C-unwind" fn should_handle_reopen(
    _this: *mut AnyObject,
    _cmd: Sel,
    _app: *mut AnyObject,
    _has_visible_windows: Bool,
) -> Bool {
    tracing::info!(target: "inkterm::dock", "delegate: reopen");
    deliver(vec![Request::Reopen]);
    Bool::NO
}

/// Adds the two delegate methods to winit's delegate class. Call it on the main thread after
/// the event loop is built (winit set its delegate then) and before it runs. Returns whether
/// both were added (a class that already has one keeps it and returns `false`).
pub fn install(mtm: MainThreadMarker) -> bool {
    let app = NSApplication::sharedApplication(mtm);
    let Some(delegate) = app.delegate() else {
        tracing::warn!(target: "inkterm::dock", "dock: no application delegate");
        return false;
    };
    let object: &AnyObject = delegate.as_ref();
    let class: &AnyClass = object.class();
    let bool_enc = Bool::ENCODING.to_string();
    let types = [
        // `NSMenu *applicationDockMenu:(NSApplication *)`.
        (
            sel!(applicationDockMenu:),
            transmute_imp3(dock_menu),
            CString::new("@@:@"),
        ),
        // `BOOL applicationShouldHandleReopen:(NSApplication *) hasVisibleWindows:(BOOL)`.
        (
            sel!(applicationShouldHandleReopen:hasVisibleWindows:),
            transmute_imp4(should_handle_reopen),
            CString::new(format!("{bool_enc}@:@{bool_enc}")),
        ),
    ];
    let mut all = true;
    for (selector, imp, encoding) in types {
        let Ok(encoding) = encoding else {
            return false;
        };
        // SAFETY: `class` is winit's live delegate class; the implementations have the
        // argument and return types the type encoding states (object, selector, object [,
        // BOOL]); `class_addMethod` copies the encoding string and does not replace a method
        // the class already has.
        let added = unsafe {
            objc2::ffi::class_addMethod(
                std::ptr::from_ref(class).cast_mut(),
                selector,
                imp,
                encoding.as_ptr(),
            )
        };
        if !added.as_bool() {
            tracing::warn!(target: "inkterm::dock", ?selector, "dock: delegate method not added");
            all = false;
        }
    }
    // AppKit may cache which optional delegate methods exist when the delegate is set: set the
    // same object again so it sees the new ones. winit's delegate stays the delegate.
    app.setDelegate(Some(&delegate));
    all
}

fn transmute_imp3(
    f: unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> *mut NSMenu,
) -> Imp {
    // SAFETY: `Imp` is the untyped form of a method implementation; it is only called through
    // the Objective-C runtime with the arguments of the registered type encoding.
    unsafe {
        std::mem::transmute::<
            unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> *mut NSMenu,
            Imp,
        >(f)
    }
}

fn transmute_imp4(
    f: unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, Bool) -> Bool,
) -> Imp {
    // SAFETY: as `transmute_imp3`.
    unsafe {
        std::mem::transmute::<
            unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, Bool) -> Bool,
            Imp,
        >(f)
    }
}

/// Makes the main-menu item titled `title` the Option alternate of the item above it (the
/// two share a key with different modifiers, AppKit's rule): "Quit and End All Sessions"
/// under Quit, "Close Window and End Sessions" under Close Window (FR-SS-9). Searched one
/// submenu level deep; returns whether the item was found. Main thread only.
#[must_use]
pub fn set_menu_alternate(title: &str) -> bool {
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return false;
    };
    let Some(bar) = NSApplication::sharedApplication(mtm).mainMenu() else {
        return false;
    };
    for top in &bar.itemArray() {
        let Some(sub) = top.submenu() else { continue };
        for item in &sub.itemArray() {
            if item.title().to_string() == title {
                item.setAlternate(true);
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const REG: WinInfo = WinInfo {
        hotkey: false,
        minimised: false,
        hidden: false,
    };
    const MIN: WinInfo = WinInfo {
        hotkey: false,
        minimised: true,
        hidden: false,
    };
    const HOT: WinInfo = WinInfo {
        hotkey: true,
        minimised: false,
        hidden: false,
    };

    const HID: WinInfo = WinInfo {
        hotkey: false,
        minimised: false,
        hidden: true,
    };

    #[test]
    fn reopen_with_only_hidden_or_minimised_windows_shows_the_hidden_ones() {
        assert_eq!(reopen_action(&[HID]), ReopenAction::ShowHidden);
        assert_eq!(reopen_action(&[HID, MIN, HOT]), ReopenAction::ShowHidden);
        assert_eq!(reopen_action(&[HID, REG]), ReopenAction::Nothing);
    }

    #[test]
    fn reopen_without_a_terminal_window_opens_one() {
        assert_eq!(reopen_action(&[]), ReopenAction::OpenWindow);
        // The pre-warmed hotkey window is not a visible window.
        assert_eq!(reopen_action(&[HOT]), ReopenAction::OpenWindow);
    }

    #[test]
    fn reopen_with_a_window_on_screen_does_nothing() {
        assert_eq!(reopen_action(&[REG]), ReopenAction::Nothing);
        assert_eq!(reopen_action(&[HOT, REG]), ReopenAction::Nothing);
        // One on screen is enough, even when others are minimised (full screen counts too:
        // it is not minimised).
        assert_eq!(reopen_action(&[MIN, REG]), ReopenAction::Nothing);
    }

    #[test]
    fn reopen_with_only_minimised_windows_shows_one() {
        assert_eq!(reopen_action(&[MIN]), ReopenAction::ShowMinimised);
        assert_eq!(reopen_action(&[HOT, MIN, MIN]), ReopenAction::ShowMinimised);
    }

    fn win(id: u64, title: &str, key: bool) -> DockWindow {
        DockWindow {
            id,
            title: title.to_owned(),
            key,
            hidden: false,
        }
    }

    #[test]
    fn dock_menu_without_windows_is_new_window_only() {
        assert_eq!(
            dock_entries(&[], false),
            vec![DockEntry::NewWindow {
                tag: NEW_WINDOW_TAG,
                title: "New Window".to_owned()
            }]
        );
    }

    #[test]
    fn dock_menu_lists_windows_checks_the_key_one_and_ends_with_new_window() {
        let entries = dock_entries(
            &[win(0x6000_dead_beef, "zsh", false), win(7, "vim", true)],
            false,
        );
        assert_eq!(entries.len(), 4);
        assert_eq!(
            entries[0],
            DockEntry::Window {
                tag: tag_for(0x6000_dead_beef),
                title: "zsh".to_owned(),
                checked: false
            }
        );
        assert!(matches!(
            &entries[1],
            DockEntry::Window { checked: true, title, .. } if title == "vim"
        ));
        assert_eq!(entries[2], DockEntry::Separator);
        assert!(matches!(&entries[3], DockEntry::NewWindow { tag: 0, .. }));
    }

    #[test]
    fn hidden_windows_are_grouped_with_show_all_and_session_mode_adds_the_ending_quit() {
        let hidden = DockWindow {
            hidden: true,
            ..win(9, "build", false)
        };
        let entries = dock_entries(&[win(7, "vim", true), hidden], true);
        assert_eq!(
            entries,
            vec![
                DockEntry::Window {
                    tag: 7,
                    title: "vim".to_owned(),
                    checked: true
                },
                DockEntry::Separator,
                DockEntry::Header("Hidden Windows".to_owned()),
                DockEntry::Hidden {
                    tag: 9,
                    title: "build".to_owned()
                },
                DockEntry::Command {
                    tag: SHOW_ALL_TAG,
                    title: "Show All Windows".to_owned()
                },
                DockEntry::Separator,
                DockEntry::NewWindow {
                    tag: NEW_WINDOW_TAG,
                    title: "New Window".to_owned()
                },
                DockEntry::Command {
                    tag: END_SESSIONS_TAG,
                    title: "Quit and End All Sessions".to_owned()
                },
            ]
        );
        assert_eq!(decode_tag(SHOW_ALL_TAG), DockChoice::ShowAll);
        assert_eq!(decode_tag(END_SESSIONS_TAG), DockChoice::EndSessions);
    }

    #[test]
    fn tags_round_trip_for_every_id_but_zero() {
        // `u64::MAX` and `u64::MAX - 1` are the two command tags (-1, -2): no window id (a
        // pointer) is ever one of them.
        for id in [1, 7, 0x6000_dead_beef, u64::MAX - 2, 1 << 63] {
            assert_eq!(decode_tag(tag_for(id)), DockChoice::Window(id));
        }
        assert_eq!(decode_tag(NEW_WINDOW_TAG), DockChoice::NewWindow);
        assert_ne!(tag_for(1), NEW_WINDOW_TAG);
    }

    #[test]
    fn menu_titles_are_clean_and_bounded() {
        assert_eq!(menu_title("  a\u{7}b\n "), "ab");
        assert_eq!(menu_title(""), "Inkterm");
        assert_eq!(menu_title("\u{1b}\u{7}"), "Inkterm");
        let long = "x".repeat(200);
        let t = menu_title(&long);
        assert_eq!(t.chars().count(), MAX_TITLE);
        assert!(t.ends_with('\u{2026}'));
    }

    #[test]
    fn signature_changes_only_with_the_menu_content() {
        let base = [(1, 0, false, false), (2, 0, true, false)];
        let sig = signature(base.into_iter());
        assert_eq!(sig, signature(base.into_iter()));
        assert_eq!(
            sig,
            signature([(2, 0, true, false), (1, 0, false, false)].into_iter()),
            "order"
        );
        assert_ne!(
            sig,
            signature([(1, 1, false, false), (2, 0, true, false)].into_iter()),
            "title"
        );
        assert_ne!(
            sig,
            signature([(1, 0, true, false), (2, 0, false, false)].into_iter()),
            "key"
        );
        assert_ne!(sig, signature([(1, 0, false, false)].into_iter()), "closed");
        assert_ne!(
            sig,
            signature([(1, 0, false, true), (2, 0, true, false)].into_iter()),
            "hidden"
        );
        assert_ne!(
            sig,
            signature(
                [
                    (1, 0, false, false),
                    (2, 0, true, false),
                    (3, 0, false, false)
                ]
                .into_iter()
            ),
            "opened"
        );
    }

    #[test]
    fn set_windows_reports_a_change_once() {
        assert!(set_windows(vec![win(1, "a", true)]));
        assert!(!set_windows(vec![win(1, "a", true)]));
        assert!(set_windows(vec![win(1, "b", true)]));
        set_windows(Vec::new());
    }
}
