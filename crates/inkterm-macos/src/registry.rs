//! The one main-thread registry (refactor step 8, `docs/specs/refactor-step8.md`): the state
//! that AppKit callbacks reach.
//!
//! An Objective-C callback (an Apple Event handler, a delegate method added at run time, a
//! menu item's action) receives no Rust context, so what it needs lives in thread-local state
//! of the main thread. Before step 8 every module kept its own `thread_local!` statics; this
//! module holds them as the slots of one [`Registry`], so that all callback state is listed in
//! one place. A module that gains callback state adds a slot here instead of a
//! `thread_local!` of its own.
//!
//! Every slot keeps its own `RefCell`, exactly as its `thread_local!` static did: slots are
//! borrowed independently, and the rules of each slot (who clones a value out before calling
//! into it, who may replace it) stay with the module that owns the slot. Like the statics it
//! replaces, the registry is per thread: on a thread other than the main one it is simply
//! empty.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;

use crate::{apple_events, dock};

/// The slots. Each field names its owner module; only that module borrows it.
pub(crate) struct Registry {
    /// `apple_events`: the quit hook (`set_quit_hook`).
    pub(crate) quit: RefCell<Option<Rc<apple_events::QuitHook>>>,
    /// `apple_events`: a quit request that arrived while an alert ran its modal session
    /// (`take_quit_asked`).
    pub(crate) quit_asked: Cell<bool>,
    /// That deferred quit came from the system (logout, restart, shutdown; D-SS-64).
    pub(crate) quit_system: Cell<bool>,
    /// `dock`: the Dock menu offers "Quit and End All Sessions" (session mode, D-SS-66).
    pub(crate) dock_end_sessions: Cell<bool>,
    /// `apple_events`: the registration state (handler object and launch observers).
    pub(crate) launch: RefCell<Option<apple_events::State>>,
    /// `apple_events`: the app's request sink (`install`, `deliver`).
    pub(crate) sink: RefCell<Option<apple_events::Sink>>,
    /// `dock`: the open windows the Dock menu lists (`set_windows`).
    pub(crate) dock_windows: RefCell<Vec<dock::DockWindow>>,
    /// `dock`: the action target of the Dock menu items (`NSMenuItem` does not retain it).
    pub(crate) dock_target: RefCell<Option<Retained<dock::Target>>>,
}

thread_local! {
    static REGISTRY: Registry = const {
        Registry {
            quit: RefCell::new(None),
            quit_asked: Cell::new(false),
            quit_system: Cell::new(false),
            dock_end_sessions: Cell::new(false),
            launch: RefCell::new(None),
            sink: RefCell::new(None),
            dock_windows: RefCell::new(Vec::new()),
            dock_target: RefCell::new(None),
        }
    };
}

/// Runs `f` with this thread's registry. `f` must not keep a borrow of a slot across a call
/// that may re-enter the same slot (clone the value out first, as `apple_events::deliver`
/// does).
pub(crate) fn with<R>(f: impl FnOnce(&Registry) -> R) -> R {
    REGISTRY.with(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_thread_has_an_empty_registry() {
        std::thread::spawn(|| {
            with(|r| {
                assert!(r.quit.borrow().is_none());
                assert!(!r.quit_asked.get());
                assert!(r.launch.borrow().is_none());
                assert!(r.sink.borrow().is_none());
                assert!(r.dock_windows.borrow().is_empty());
                assert!(r.dock_target.borrow().is_none());
            });
        })
        .join()
        .expect("the thread ran");
    }

    #[test]
    fn slots_are_borrowed_independently() {
        with(|r| {
            let _windows = r.dock_windows.borrow_mut();
            // A second slot is free while the first is mutably borrowed, as two separate
            // `thread_local!` statics were.
            assert!(r.sink.try_borrow_mut().is_ok());
            assert!(r.quit.try_borrow().is_ok());
        });
    }

    #[test]
    fn the_registry_is_per_thread() {
        with(|r| {
            r.dock_windows.borrow_mut().push(dock::DockWindow {
                id: 7,
                title: "t".to_owned(),
                key: false,
                hidden: false,
            });
        });
        let other = std::thread::spawn(|| with(|r| r.dock_windows.borrow().len()))
            .join()
            .expect("the thread ran");
        assert_eq!(other, 0);
        with(|r| r.dock_windows.borrow_mut().clear());
    }
}
