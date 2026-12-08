//! Secure Keyboard Entry (SPEC FR-IN-7, SEC-9): `EnableSecureEventInput` /
//! `DisableSecureEventInput` from `HIToolbox` (Carbon), the state shown in the Inkterm menu and
//! persisted in the user defaults.
//!
//! The system call is reference-counted per process and blocks other processes (event taps,
//! keyloggers, also accessibility tools) from seeing keystrokes system-wide. So, like
//! Terminal.app and iTerm2, the wanted state applies only while Inkterm is the active
//! application: [`SecureInput::set_app_active`] enables it on activation and disables it when
//! another application becomes active. The calls are kept balanced (at most one enable
//! outstanding), and dropping the controller releases it.
//!
//! "Active" is the application's, not a window's: [`track`] drives it from
//! `NSApplicationDidBecomeActiveNotification` / `NSApplicationDidResignActiveNotification`,
//! so moving between Inkterm windows (a `Focused(false)` / `Focused(true)` pair on winit's
//! per-window events) never toggles the system switch. Do not feed it per-window focus.

use std::cell::RefCell;
use std::fmt;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2_app_kit::{
    NSApplication, NSApplicationDidBecomeActiveNotification,
    NSApplicationDidResignActiveNotification,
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
    /// Inkterm is the active application.
    active: bool,
    /// Our enable is outstanding.
    applied: bool,
    /// Reads the application's activation from the system. [`SecureInput::set_wanted`] and
    /// [`SecureInput::toggle`] re-read it, so an activation notification that could not be
    /// applied (see [`track`]) never leaves a stale `active`.
    probe: Option<fn() -> bool>,
}

/// Whether Inkterm is the active application (`NSApp.isActive`); `false` off the main thread.
fn app_is_active() -> bool {
    MainThreadMarker::new().is_some_and(|mtm| NSApplication::sharedApplication(mtm).isActive())
}

impl SecureInput<Carbon> {
    /// The controller with the persisted state; nothing is applied until the app is active.
    #[must_use]
    pub fn from_defaults() -> Self {
        Self::with_backend(Carbon, load_persisted()).with_active_probe(app_is_active)
    }
}

impl<B: Backend> SecureInput<B> {
    /// A controller over `backend` with the menu state `wanted`, app inactive.
    pub fn with_backend(backend: B, wanted: bool) -> Self {
        Self {
            backend,
            wanted,
            active: false,
            applied: false,
            probe: None,
        }
    }

    /// Makes `set_wanted` and `toggle` re-read the application's activation through `probe`.
    #[must_use]
    pub fn with_active_probe(mut self, probe: fn() -> bool) -> Self {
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
            self.active = probe();
        }
        self.sync();
    }

    /// Flips the menu state; returns the new one.
    pub fn toggle(&mut self) -> bool {
        self.set_wanted(!self.wanted);
        self.wanted
    }

    /// Application activation changed (see [`track`]; never a single window's focus).
    pub fn set_app_active(&mut self, active: bool) {
        self.active = active;
        self.sync();
    }

    fn sync(&mut self) {
        let want = self.wanted && self.active;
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

/// Keeps the application-activation observers of [`track`] registered; dropping it removes
/// them.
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

/// Drives `secure` from the application's activation: applies the current state now and on
/// every `NSApplicationDidBecomeActive` / `DidResignActive` notification. Main thread only;
/// keep the returned guard as long as the controller is used. Dropping the controller (or the
/// last `Rc`) releases an outstanding enable.
#[must_use]
pub fn track<B: Backend + 'static>(
    mtm: MainThreadMarker,
    secure: &Rc<RefCell<SecureInput<B>>>,
) -> Tracking {
    secure
        .borrow_mut()
        .set_app_active(NSApplication::sharedApplication(mtm).isActive());
    let centre = NSNotificationCenter::defaultCenter();
    // SAFETY: immutable `NSString` constants exported by AppKit.
    let names = unsafe {
        [
            (NSApplicationDidBecomeActiveNotification, true),
            (NSApplicationDidResignActiveNotification, false),
        ]
    };
    let observers = names
        .into_iter()
        .map(|(name, active)| {
            let secure = Rc::clone(secure);
            let block = RcBlock::new(move |_note: NonNull<NSNotification>| {
                // `try_borrow_mut`: never panic inside an Objective-C callback. A change that
                // finds the controller borrowed is logged, and the next `set_wanted` /
                // `toggle` re-reads the activation from the system.
                if let Ok(mut s) = secure.try_borrow_mut() {
                    s.set_app_active(active);
                } else {
                    tracing::warn!(
                        target: "inkterm::secure_input",
                        active,
                        "secure keyboard entry: activation change dropped (controller busy)"
                    );
                }
            });
            // SAFETY: any sender (`None`) and no queue (`None`): the block runs synchronously
            // on the posting thread, which for these application notifications is the main
            // thread; it only touches the `Rc` it owns, which is main-thread state (the
            // observers live in a `Tracking` that is not `Send`).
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
    fn applies_only_while_active_and_stays_balanced() {
        let fake = Fake::default();
        let mut s = SecureInput::with_backend(fake.clone(), false);
        s.set_app_active(true);
        assert!(!s.applied());
        assert!(s.toggle());
        assert!(s.applied());
        // Repeated activation does not stack enables.
        s.set_app_active(true);
        s.set_wanted(true);
        assert_eq!(fake.enables.get(), 1);
        // Another app becomes active: released, the menu state stays.
        s.set_app_active(false);
        assert!(!s.applied() && s.wanted());
        s.set_app_active(true);
        assert!(s.applied());
        assert!(!s.toggle());
        assert!(!s.applied());
        assert_eq!((fake.enables.get(), fake.disables.get()), (2, 2));
    }

    #[test]
    fn persisted_state_waits_for_activation_and_drop_releases() {
        let fake = Fake::default();
        let mut s = SecureInput::with_backend(fake.clone(), true);
        assert!(s.wanted() && !s.applied());
        assert_eq!(fake.enables.get(), 0);
        s.set_app_active(true);
        assert!(s.applied());
        drop(s);
        assert_eq!((fake.enables.get(), fake.disables.get()), (1, 1));
    }

    static PROBE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    fn probe() -> bool {
        PROBE.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// An activation notification that was dropped (controller busy) is made up by the next
    /// toggle, which re-reads the system state.
    #[test]
    fn toggle_rereads_the_activation_after_a_dropped_notification() {
        let fake = Fake::default();
        let mut s = SecureInput::with_backend(fake.clone(), false).with_active_probe(probe);
        // The app became active, but the notification found the controller borrowed.
        PROBE.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(s.toggle());
        assert!(s.applied(), "activation re-read, enable applied");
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
        // A new controller starts from the persisted state and applies nothing until active.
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
        s.set_app_active(true);
        assert!(system_enabled());
        s.set_app_active(false);
        assert_eq!(system_enabled(), before);
    }
}
