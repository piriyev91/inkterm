//! Secure Keyboard Entry (SPEC FR-IN-7, SEC-9): `EnableSecureEventInput` /
//! `DisableSecureEventInput` from `HIToolbox` (Carbon), the state shown in the Inkterm menu and
//! persisted in the user defaults.
//!
//! The system call is reference-counted per process and blocks other processes (event taps,
//! keyloggers, also accessibility tools) from seeing keystrokes system-wide. So, like
//! Terminal.app and iTerm2, the wanted state applies only while one of our windows is key
//! (MR-1, D-BF2-1): [`SecureInput::set_window_key`] enables it when a window of ours becomes
//! key and disables it when that window resigns (which also happens when another application
//! becomes active). The calls are kept balanced (at most one enable outstanding), and dropping
//! the controller releases it.
//!
//! "Key" is a window's, not the application's: [`track`] drives it from
//! `NSWindowDidBecomeKeyNotification` / `NSWindowDidResignKeyNotification` and reads
//! `NSApp.keyWindow`, so every window counts, the hotkey `NSPanel` and an alert of ours
//! included, and moving between two of our windows keeps the switch on.

use std::cell::RefCell;
use std::fmt;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2_app_kit::{
    NSApplication, NSWindowDidBecomeKeyNotification, NSWindowDidResignKeyNotification,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSString, NSUserDefaults};

/// User defaults key of the persisted menu state.
pub const DEFAULTS_KEY: &str = "SecureKeyboardEntry";

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn EnableSecureEventInput() -> i32;
    fn DisableSecureEventInput() -> i32;
    fn IsSecureEventInputEnabled() -> u8;
}

/// Whether secure event input is on in this login session (any process may have turned it
/// on, e.g. a password field). It can hide key events from other processes, so it is logged
/// with every enable and disable here and with the hotkey start-up.
#[must_use]
pub fn system_enabled() -> bool {
    // SAFETY: a HIToolbox query without arguments; callable from any thread.
    unsafe { IsSecureEventInputEnabled() != 0 }
}

/// The system switch, behind a trait so the balance logic is tested without changing the
/// login session's state.
pub trait Backend {
    /// One `EnableSecureEventInput`.
    fn enable(&mut self);
    /// One `DisableSecureEventInput`.
    fn disable(&mut self);
}

/// The real `HIToolbox` calls.
#[derive(Debug, Default)]
pub struct Carbon;

impl Backend for Carbon {
    fn enable(&mut self) {
        // SAFETY: HIToolbox call without arguments; balanced by `SecureInput` (one disable per
        // enable).
        let status = unsafe { EnableSecureEventInput() };
        if status != 0 {
            tracing::warn!(
                target: "inkterm::secure_input",
                status,
                "EnableSecureEventInput failed"
            );
        }
        tracing::info!(
            target: "inkterm::secure_input",
            secure_event_input = system_enabled(),
            "secure keyboard entry enabled"
        );
    }

    fn disable(&mut self) {
        // SAFETY: as above; only called while our enable is outstanding.
        let status = unsafe { DisableSecureEventInput() };
        if status != 0 {
            tracing::warn!(
                target: "inkterm::secure_input",
                status,
                "DisableSecureEventInput failed"
            );
        }
        tracing::info!(
            target: "inkterm::secure_input",
            secure_event_input = system_enabled(),
            "secure keyboard entry disabled"
        );
    }
}

/// The menu toggle and its effect.
#[derive(Debug)]
pub struct SecureInput<B: Backend = Carbon> {
    backend: B,
    /// The menu's check mark (persisted).
    wanted: bool,
    /// One of our windows is key ([`SecureInput::set_window_key`]).
    key_window: bool,
    /// Our enable is outstanding.
    applied: bool,
    /// Reads the key window from the system. [`SecureInput::set_wanted`] and
    /// [`SecureInput::toggle`] re-read it, so a notification that could not be applied (see
    /// [`track`]) never leaves a stale `key_window`.
    probe: Option<fn() -> bool>,
}

/// Whether one of our windows is key now (`NSApp.keyWindow`); `false` while the application is
/// inactive.
fn key_window(mtm: MainThreadMarker) -> bool {
    NSApplication::sharedApplication(mtm).keyWindow().is_some()
}

/// [`key_window`] read from this thread; `false` off the main thread.
fn key_window_present() -> bool {
    MainThreadMarker::new().is_some_and(key_window)
}

/// Whether the system switch belongs on (MR-1): the user wants it and one of our windows is
/// key. A window that is not key sends Inkterm no keys, so it needs no protection.
#[must_use]
fn decide(wanted: bool, any_window_key: bool) -> bool {
    wanted && any_window_key
}

impl SecureInput<Carbon> {
    /// The controller with the persisted state; nothing is applied until a window is key.
    #[must_use]
    pub fn from_defaults() -> Self {
        Self::with_backend(Carbon, load_persisted()).with_key_probe(key_window_present)
    }
}

impl<B: Backend> SecureInput<B> {
    /// A controller over `backend` with the menu state `wanted`, no window key.
    pub fn with_backend(backend: B, wanted: bool) -> Self {
        Self {
            backend,
            wanted,
            key_window: false,
            applied: false,
            probe: None,
        }
    }

    /// Makes `set_wanted` and `toggle` re-read the key window through `probe`.
    #[must_use]
    pub fn with_key_probe(mut self, probe: fn() -> bool) -> Self {
        self.probe = Some(probe);
        self
    }

    /// The menu's check mark.
    #[must_use]
    pub fn wanted(&self) -> bool {
        self.wanted
    }

    /// Whether our enable is outstanding now (the sounds mute on it).
    #[must_use]
    pub fn applied(&self) -> bool {
        self.applied
    }

    /// Sets the menu state (the caller persists it with [`persist`]).
    pub fn set_wanted(&mut self, wanted: bool) {
        self.wanted = wanted;
        if let Some(probe) = self.probe {
            self.key_window = probe();
        }
        self.sync();
    }

    /// Flips the menu state; returns the new one.
    pub fn toggle(&mut self) -> bool {
        self.set_wanted(!self.wanted);
        self.wanted
    }

    /// A window of ours became key (`true`) or resigned it (`false`), see [`track`].
    pub fn set_window_key(&mut self, key: bool) {
        self.key_window = key;
        self.sync();
    }

    fn sync(&mut self) {
        let want = decide(self.wanted, self.key_window);
        if want && !self.applied {
            self.backend.enable();
            self.applied = true;
        } else if !want && self.applied {
            self.backend.disable();
            self.applied = false;
        }
    }
}

impl<B: Backend> Drop for SecureInput<B> {
    fn drop(&mut self) {
        if self.applied {
            self.backend.disable();
            self.applied = false;
        }
    }
}

/// Keeps the key-window observers of [`track`] registered; dropping it removes them.
pub struct Tracking {
    observers: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

impl fmt::Debug for Tracking {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tracking").finish_non_exhaustive()
    }
}

impl Drop for Tracking {
    fn drop(&mut self) {
        let centre = NSNotificationCenter::defaultCenter();
        for o in self.observers.drain(..) {
            // SAFETY: `o` is the token returned by `addObserverForName:...` on this centre.
            unsafe { centre.removeObserver(AsRef::<AnyObject>::as_ref(&*o)) };
        }
    }
}

/// Drives `secure` from the key window: applies the current state now and on every
/// `NSWindowDidBecomeKey` / `DidResignKey` notification of any window (the hotkey `NSPanel`
/// included). Main thread only; keep the returned guard as long as the controller is used.
/// Dropping the controller (or the last `Rc`) releases an outstanding enable.
#[must_use]
pub fn track<B: Backend + 'static>(
    mtm: MainThreadMarker,
    secure: &Rc<RefCell<SecureInput<B>>>,
) -> Tracking {
    secure.borrow_mut().set_window_key(key_window(mtm));
    let centre = NSNotificationCenter::defaultCenter();
    // SAFETY: immutable `NSString` constants exported by AppKit.
    let names = unsafe {
        [
            NSWindowDidBecomeKeyNotification,
            NSWindowDidResignKeyNotification,
        ]
    };
    let observers = names
        .into_iter()
        .map(|name| {
            let secure = Rc::clone(secure);
            let block = RcBlock::new(move |_note: NonNull<NSNotification>| {
                // `try_borrow_mut`: never panic inside an Objective-C callback. A change that
                // finds the controller borrowed is logged, and the next `set_wanted` /
                // `toggle` re-reads the key window from the system.
                if let Ok(mut s) = secure.try_borrow_mut() {
                    s.set_window_key(key_window_present());
                } else {
                    tracing::warn!(
                        target: "inkterm::secure_input",
                        "secure keyboard entry: key window change dropped (controller busy)"
                    );
                }
            });
            // SAFETY: any sender (`None`) and no queue (`None`): the block runs synchronously
            // on the posting thread, which for these window notifications is the main thread;
            // it only touches the `Rc` it owns, which is main-thread state (the observers live
            // in a `Tracking` that is not `Send`).
            unsafe {
                centre.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
            }
        })
        .collect();
    Tracking { observers }
}

/// The persisted menu state (`false` when never set).
#[must_use]
pub fn load_persisted() -> bool {
    load_key(DEFAULTS_KEY)
}

/// Persists the menu state in the user defaults (domain: the bundle id, or the executable
/// name when run outside the bundle).
pub fn persist(wanted: bool) {
    persist_key(DEFAULTS_KEY, wanted);
}

fn load_key(key: &str) -> bool {
    NSUserDefaults::standardUserDefaults().boolForKey(&NSString::from_str(key))
}

fn persist_key(key: &str, wanted: bool) {
    NSUserDefaults::standardUserDefaults().setBool_forKey(wanted, &NSString::from_str(key));
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::cell::Cell;
    use std::rc::Rc;

    /// Counts calls (shared, so the counts survive the controller's drop).
    #[derive(Debug, Default, Clone)]
    struct Fake {
        enables: Rc<Cell<u32>>,
        disables: Rc<Cell<u32>>,
    }

    impl Backend for Fake {
        fn enable(&mut self) {
            self.enables.set(self.enables.get() + 1);
        }
        fn disable(&mut self) {
            self.disables.set(self.disables.get() + 1);
            assert!(
                self.disables.get() <= self.enables.get(),
                "unbalanced disable"
            );
        }
    }

    #[test]
    fn a_key_window_applies_the_switch_and_leaving_releases_it() {
        let fake = Fake::default();
        let mut s = SecureInput::with_backend(fake.clone(), false);
        s.set_window_key(true);
        assert!(!s.applied(), "the toggle is off");
        assert!(s.toggle());
        assert!(s.applied());
        // Repeated key notifications do not stack enables.
        s.set_window_key(true);
        s.set_wanted(true);
        assert_eq!(fake.enables.get(), 1);
        // The window resigns key (also when another application activates): released, the menu
        // state stays.
        s.set_window_key(false);
        assert!(!s.applied() && s.wanted());
        s.set_window_key(true);
        assert!(s.applied());
        assert!(!s.toggle());
        assert!(!s.applied());
        assert_eq!((fake.enables.get(), fake.disables.get()), (2, 2));
    }

    /// The decision of the switch: the user's toggle and a key window of ours (MR-1).
    #[test]
    fn the_switch_needs_the_toggle_and_a_key_window() {
        assert!(
            decide(true, true),
            "a key window with the toggle on enables"
        );
        assert!(!decide(true, false), "leaving the window disables");
        assert!(!decide(false, true), "a manual off stays off");
        assert!(!decide(false, false));
    }

    /// The hotkey `NSPanel` is a window of ours: its becoming key applies the switch although
    /// no terminal window is (MR-1).
    #[test]
    fn the_hotkey_panel_counts_as_a_key_window() {
        let fake = Fake::default();
        let mut s = SecureInput::with_backend(fake.clone(), false);
        assert!(s.toggle());
        assert!(!s.applied(), "no window of ours is key yet");
        s.set_window_key(true);
        assert!(s.applied());
        assert_eq!(fake.enables.get(), 1);
    }

    #[test]
    fn persisted_state_waits_for_a_key_window_and_drop_releases() {
        let fake = Fake::default();
        let mut s = SecureInput::with_backend(fake.clone(), true);
        assert!(s.wanted() && !s.applied());
        assert_eq!(fake.enables.get(), 0);
        s.set_window_key(true);
        assert!(s.applied());
        drop(s);
        assert_eq!((fake.enables.get(), fake.disables.get()), (1, 1));
    }

    static PROBE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    fn probe() -> bool {
        PROBE.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// A key-window notification that was dropped (controller busy) is made up by the next
    /// toggle, which re-reads the state from the system.
    #[test]
    fn toggle_rereads_the_key_window_after_a_dropped_notification() {
        let fake = Fake::default();
        let mut s = SecureInput::with_backend(fake.clone(), false).with_key_probe(probe);
        // A window of ours became key, but the notification found the controller borrowed.
        PROBE.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(s.toggle());
        assert!(s.applied(), "key window re-read, enable applied");
        // It resigned and that notification was dropped too.
        PROBE.store(false, std::sync::atomic::Ordering::SeqCst);
        s.set_wanted(true);
        assert!(!s.applied(), "released although the notification was lost");
        assert_eq!((fake.enables.get(), fake.disables.get()), (1, 1));
    }

    /// The menu state survives a relaunch: written to and read from the user defaults under a
    /// scratch key (the real key and the system-wide switch are never touched).
    #[test]
    fn menu_state_persists_in_the_user_defaults() {
        const KEY: &str = "InktermTestSecureKeyboardEntryScratch";
        /// Removes the scratch key on drop, also when an assertion below panics (D252).
        struct RemoveKey;
        impl Drop for RemoveKey {
            fn drop(&mut self) {
                NSUserDefaults::standardUserDefaults().removeObjectForKey(&NSString::from_str(KEY));
            }
        }
        let defaults = NSUserDefaults::standardUserDefaults();
        defaults.removeObjectForKey(&NSString::from_str(KEY));
        let _remove = RemoveKey;
        assert!(!load_key(KEY), "unset reads as off");
        persist_key(KEY, true);
        assert!(load_key(KEY));
        // A new controller starts from the persisted state and applies nothing until a window
        // of ours is key.
        let fake = Fake::default();
        let s = SecureInput::with_backend(fake.clone(), load_key(KEY));
        assert!(s.wanted() && !s.applied());
        assert_eq!(fake.enables.get(), 0);
        persist_key(KEY, false);
        assert!(!load_key(KEY));
        assert_eq!(DEFAULTS_KEY, "SecureKeyboardEntry");
    }

    /// Changes the login session's secure input state for a moment, so it is not part of the
    /// default run: `cargo test -p inkterm-app secure_input -- --ignored`.
    #[test]
    #[ignore = "toggles the system-wide secure event input"]
    fn system_switch_round_trip() {
        let before = system_enabled();
        let mut s = SecureInput::with_backend(Carbon, true);
        s.set_window_key(true);
        assert!(system_enabled());
        s.set_window_key(false);
        assert_eq!(system_enabled(), before);
    }
}
