//! macOS accessibility display options (SPEC 3.11): "Reduce motion" and "Increase contrast"
//! read from `NSWorkspace`, and a change observer on the workspace notification centre.
//!
//! `unsafe` code of `inkterm-app` lives here and in `src/macos.rs` (`registerDefaults`), each
//! block with a `SAFETY` comment; the other `unsafe` of the workspace is the PTY code of
//! `inkterm-term` (`sys.rs`, `pane.rs`).

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_app_kit::{NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification};
use objc2_foundation::NSNotification;

/// The display options Inkterm follows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DisplayOptions {
    /// `accessibilityDisplayShouldReduceMotion`.
    pub reduce_motion: bool,
    /// `accessibilityDisplayShouldIncreaseContrast`.
    pub increase_contrast: bool,
}

/// Reads the current options.
#[must_use]
pub fn read() -> DisplayOptions {
    let ws = NSWorkspace::sharedWorkspace();
    DisplayOptions {
        reduce_motion: ws.accessibilityDisplayShouldReduceMotion(),
        increase_contrast: ws.accessibilityDisplayShouldIncreaseContrast(),
    }
}

/// The production [`crate::fall::MotionPolicy`]: the system "Reduce motion" setting (read
/// fresh, the workspace observer only says when to ask again) or `--reduce-motion`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemMotion {
    /// `--reduce-motion`: forces reduced motion on.
    pub forced: bool,
}

impl crate::fall::MotionPolicy for SystemMotion {
    fn reduce_motion(&self) -> bool {
        self.forced || read().reduce_motion
    }
}

/// Keeps the notification observer registered; dropping it removes the observer.
#[derive(Debug)]
pub struct Observer {
    token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl Drop for Observer {
    fn drop(&mut self) {
        let centre = NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: `token` is the object returned by `addObserverForName:...` on this same
        // centre, which is exactly what `removeObserver:` expects.
        unsafe { centre.removeObserver(self.token.as_ref()) };
    }
}

/// Calls `changed` (on the thread that posts the notification) whenever the accessibility
/// display options change. `changed` must be cheap and thread-safe (it sends a user event).
pub fn observe(changed: impl Fn() + Send + Sync + 'static) -> Observer {
    let centre = NSWorkspace::sharedWorkspace().notificationCenter();
    let block = RcBlock::new(move |_note: NonNull<NSNotification>| changed());
    // SAFETY: the notification name is an immutable `NSString` constant exported by AppKit
    // (reading the extern static is the only unsafe part of using it).
    let name = unsafe { NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification };
    // SAFETY: `obj` is `None` (any sender), `queue` is `None` (the block runs synchronously on
    // the posting thread), and the block is `Send + Sync` because `changed` is, as required
    // for a block that may run on another thread. The block only captures `changed`.
    let token = unsafe {
        centre.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
    };
    Observer { token }
}
