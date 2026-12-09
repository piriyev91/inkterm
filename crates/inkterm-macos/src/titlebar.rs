//! The title-bar band of a window whose content lies under a transparent title bar
//! (`docs/specs/bugfix-1.md` section 8).
//!
//! AppKit treats a press on a view inside the title-bar band as a press on the title bar (a
//! drag moves the window, a double click zooms it) for as long as the view answers YES to
//! `mouseDownCanMoveWindow`, which a view that is not opaque does by default. winit's content
//! view does not override it, so the tab bar drawn in the band lost its presses to the window.
//! [`claim_presses`] adds the override (NO) to the view's class; the app then moves the window
//! itself on a press on the empty part of the band and runs the user's double-click action
//! there ([`double_click_action`], [`run`]). While the tab bar is shown the window's own title
//! text is hidden ([`set_title_shown`]): AppKit draws it in a text field over the band, and
//! that field took the presses meant for the tabs under it.

use std::ffi::CStr;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{Encode as _, class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSView, NSWindow, NSWindowTitleVisibility};
use objc2_foundation::MainThreadMarker;
use objc2_foundation::{NSString, NSUserDefaults};

/// What a double click on the empty part of the title-bar band does: the user's setting
/// "Double-click a window's title bar to" of System Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoubleClickAction {
    /// Zoom (the default; the setting calls it "Zoom", older systems "Maximize").
    Zoom,
    /// Minimise.
    Minimize,
    /// Do nothing.
    Nothing,
}

impl DoubleClickAction {
    /// A short name for logs and reports.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Zoom => "zoom",
            Self::Minimize => "minimize",
            Self::Nothing => "none",
        }
    }
}

/// The action for the two global preference values: `AppleActionOnDoubleClick` (macOS 10.11
/// and later: `Maximize`, `Minimize` or `None`) and, when that key is not set, the older
/// boolean `AppleMiniaturizeOnDoubleClick`. Neither set: zoom, the system default.
#[must_use]
pub fn action_from(action: Option<&str>, miniaturize: Option<bool>) -> DoubleClickAction {
    match (action, miniaturize) {
        (Some("Minimize"), _) | (None, Some(true)) => DoubleClickAction::Minimize,
        (Some("None"), _) => DoubleClickAction::Nothing,
        _ => DoubleClickAction::Zoom,
    }
}

/// The user's double-click action, read from the global preferences now.
#[must_use]
pub fn double_click_action() -> DoubleClickAction {
    let defaults = NSUserDefaults::standardUserDefaults();
    let action = defaults
        .stringForKey(&NSString::from_str("AppleActionOnDoubleClick"))
        .map(|s| s.to_string());
    let key = NSString::from_str("AppleMiniaturizeOnDoubleClick");
    let miniaturize = defaults
        .objectForKey(&key)
        .is_some()
        .then(|| defaults.boolForKey(&key));
    action_from(action.as_deref(), miniaturize)
}

/// Runs `action` on `window`, as a double click on its title bar would.
pub fn run(window: &NSWindow, action: DoubleClickAction) {
    match action {
        DoubleClickAction::Zoom => window.performZoom(None),
        DoubleClickAction::Minimize => window.performMiniaturize(None),
        DoubleClickAction::Nothing => {}
    }
}

/// `NSEventTypeLeftMouseDown`.
const LEFT_MOUSE_DOWN: usize = 1;

/// Starts the system's window drag of `window` from the press being handled now, as a press on
/// its title bar does. Only while the application's current event is a left press in this
/// window (AppKit needs that event); otherwise nothing happens. Returns whether a drag started.
pub fn drag(window: &NSWindow) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let app = NSApplication::sharedApplication(mtm);
    // SAFETY: `currentEvent` returns the event being handled (an `NSEvent`) or nil.
    let event: Option<Retained<AnyObject>> = unsafe { msg_send![&*app, currentEvent] };
    let Some(event) = event else {
        return false;
    };
    // SAFETY: plain queries of a live `NSEvent`: its type (an `NSUInteger` enum) and window.
    let kind: usize = unsafe { msg_send![&*event, type] };
    // SAFETY: as above.
    let of: Option<Retained<NSWindow>> = unsafe { msg_send![&*event, window] };
    let here = of.is_some_and(|w| std::ptr::eq(Retained::as_ptr(&w), std::ptr::from_ref(window)));
    if kind != LEFT_MOUSE_DOWN || !here {
        return false;
    }
    // SAFETY: a left press of this window, the event `performWindowDragWithEvent:` asks for.
    let _: () = unsafe { msg_send![window, performWindowDragWithEvent: &*event] };
    true
}

/// The longest time between the two presses of a double click: the system setting
/// (`NSEvent.doubleClickInterval`).
#[must_use]
pub fn double_click_interval() -> Duration {
    // SAFETY: a class property of `NSEvent` that returns a plain `NSTimeInterval` (a double).
    let seconds: f64 = unsafe { msg_send![class!(NSEvent), doubleClickInterval] };
    Duration::try_from_secs_f64(seconds).unwrap_or(Duration::from_millis(500))
}

/// Shows or hides the title text AppKit draws in the title bar of `window`. The title itself
/// (Window menu, Mission Control, accessibility) is not changed.
pub fn set_title_shown(window: &NSWindow, shown: bool) {
    let want = if shown {
        NSWindowTitleVisibility::Visible
    } else {
        NSWindowTitleVisibility::Hidden
    };
    if window.titleVisibility() != want {
        window.setTitleVisibility(want);
    }
}

/// Whether the title text of `window` is shown.
#[must_use]
pub fn title_shown(window: &NSWindow) -> bool {
    window.titleVisibility() == NSWindowTitleVisibility::Visible
}

/// `mouseDownCanMoveWindow` of a view that keeps its presses.
unsafe extern "C-unwind" fn keeps_presses(_this: *mut AnyObject, _cmd: Sel) -> Bool {
    Bool::NO
}

/// Makes the class of `view` answer NO to `mouseDownCanMoveWindow`, so a press on the view
/// inside the title-bar band is the view's and not the title bar's. Returns whether the class
/// answers NO afterwards. The class of the view itself gets the method (winit's view class, which
/// does not define it); a class that already defines it is left alone.
pub fn claim_presses(view: &NSView) -> bool {
    let object: &AnyObject = view.as_ref();
    let class: &AnyClass = object.class();
    let Ok(encoding) = std::ffi::CString::new(format!("{}@:", Bool::ENCODING)) else {
        return false;
    };
    let encoding: &CStr = &encoding;
    // SAFETY: `Imp` is the untyped form of a method implementation; `keeps_presses` has the
    // argument and return types of the encoding registered with it below (BOOL, object,
    // selector) and is only called through the Objective-C runtime.
    let imp: Imp = unsafe {
        std::mem::transmute::<unsafe extern "C-unwind" fn(*mut AnyObject, Sel) -> Bool, Imp>(
            keeps_presses,
        )
    };
    // SAFETY: `class` is the live class of `view`; `class_addMethod` copies the encoding string
    // and does not replace a method the class itself already has.
    let _added = unsafe {
        objc2::ffi::class_addMethod(
            std::ptr::from_ref(class).cast_mut(),
            sel!(mouseDownCanMoveWindow),
            imp,
            encoding.as_ptr(),
        )
    };
    // SAFETY: a plain query of a live view.
    let can_move: bool = unsafe { msg_send![view, mouseDownCanMoveWindow] };
    !can_move
}

#[cfg(test)]
mod tests {
    use super::{DoubleClickAction, action_from};

    #[test]
    fn the_double_click_action_follows_the_two_preference_keys() {
        assert_eq!(action_from(None, None), DoubleClickAction::Zoom);
        assert_eq!(action_from(Some("Maximize"), None), DoubleClickAction::Zoom);
        assert_eq!(
            action_from(Some("Minimize"), None),
            DoubleClickAction::Minimize
        );
        assert_eq!(action_from(Some("None"), None), DoubleClickAction::Nothing);
        // The newer key wins over the older boolean.
        assert_eq!(
            action_from(Some("Maximize"), Some(true)),
            DoubleClickAction::Zoom
        );
        assert_eq!(action_from(None, Some(true)), DoubleClickAction::Minimize);
        assert_eq!(action_from(None, Some(false)), DoubleClickAction::Zoom);
        // An unknown value is the system default.
        assert_eq!(action_from(Some("Fill"), None), DoubleClickAction::Zoom);
    }
}
