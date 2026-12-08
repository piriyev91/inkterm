//! Display-link shim (refactor step 9, `docs/specs/refactor-step9.md` section 5): the
//! `CADisplayLink` of a window (macOS 14). While it runs it calls a closure on the main thread
//! once per refresh of the display the window is on; it is created stopped, so a window that
//! asks for no frame costs no wakeup.

use std::cell::Cell;
use std::time::Duration;

use objc2::encode::{Encode, Encoding, RefEncode};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{
    DefinedClass as _, MainThreadMarker, MainThreadOnly, Message as _, define_class, msg_send, sel,
};
use objc2_app_kit::NSWindow;
use objc2_foundation::{NSObject, NSString};

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopCommonModes: *const AnyObject;
}

/// The refresh interval assumed when the window's screen reports no rate: 60 Hz.
pub const FALLBACK_INTERVAL: Duration = Duration::from_micros(16_667);

/// `CAFrameRateRange`, for `setPreferredFrameRateRange:` (macOS 14).
#[repr(C)]
#[derive(Clone, Copy)]
struct FrameRateRange {
    minimum: f32,
    maximum: f32,
    preferred: f32,
}

// SAFETY: the layout and the encoding of QuartzCore's `CAFrameRateRange`.
unsafe impl Encode for FrameRateRange {
    const ENCODING: Encoding = Encoding::Struct(
        "CAFrameRateRange",
        &[f32::ENCODING, f32::ENCODING, f32::ENCODING],
    );
}

// SAFETY: as above, for a reference to it.
unsafe impl RefEncode for FrameRateRange {
    const ENCODING_REF: Encoding = Encoding::Pointer(&<Self as Encode>::ENCODING);
}

/// The rate asked of the link on a display that shows `fps` frames per second: that rate, and
/// never less than half of it (60 Hz when `fps` is not positive).
fn range_of(fps: isize) -> FrameRateRange {
    let top = if fps > 0 { fps as f32 } else { 60.0 };
    FrameRateRange {
        minimum: top / 2.0,
        maximum: top,
        preferred: top,
    }
}

struct Ivars {
    on_tick: Box<dyn Fn()>,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements; the class adds one method and its
    // ivar is a plain Rust closure that is only called on the main thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "InktermFrameLinkTarget"]
    #[ivars = Ivars]
    struct Target;

    impl Target {
        #[unsafe(method(tick:))]
        fn tick(&self, _link: &AnyObject) {
            (self.ivars().on_tick)();
        }
    }
);

/// The refresh interval of a display that shows `fps` frames per second
/// ([`FALLBACK_INTERVAL`] when `fps` is not positive).
#[must_use]
pub fn interval_of(fps: isize) -> Duration {
    match u64::try_from(fps) {
        Ok(n) if n > 0 => Duration::from_nanos(1_000_000_000 / n),
        _ => FALLBACK_INTERVAL,
    }
}

/// A window's display link. Dropping it invalidates the link (which releases the closure).
pub struct DisplayLink {
    link: Retained<AnyObject>,
    _target: Retained<Target>,
    window: Retained<NSWindow>,
    running: Cell<bool>,
    /// The display rate the link was last asked to follow (0: not asked yet).
    asked_fps: Cell<isize>,
}

impl std::fmt::Debug for DisplayLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DisplayLink")
            .field("running", &self.running.get())
            .finish_non_exhaustive()
    }
}

impl DisplayLink {
    /// A stopped link of `window` that calls `on_tick` on the main thread at every refresh
    /// while it runs. `None` when the window cannot make one.
    #[must_use]
    pub fn new(mtm: MainThreadMarker, window: &NSWindow, on_tick: Box<dyn Fn()>) -> Option<Self> {
        // SAFETY: a plain query of a live object.
        let can: bool =
            unsafe { msg_send![window, respondsToSelector: sel!(displayLinkWithTarget:selector:)] };
        if !can {
            return None;
        }
        let this = mtm.alloc::<Target>().set_ivars(Ivars { on_tick });
        // SAFETY: `init` of the superclass, called once on the freshly allocated object.
        let target: Retained<Target> = unsafe { msg_send![super(this), init] };
        // SAFETY: the documented NSWindow / CADisplayLink API (macOS 14) on the main thread;
        // the link is paused before it is added to the main run loop in the common modes, and
        // `Drop` invalidates it.
        let link: Option<Retained<AnyObject>> = unsafe {
            let link: Option<Retained<AnyObject>> =
                msg_send![window, displayLinkWithTarget: &*target, selector: sel!(tick:)];
            if let Some(link) = &link {
                let _: () = msg_send![&**link, setPaused: true];
                let runloop: Retained<AnyObject> = msg_send![objc2::class!(NSRunLoop), mainRunLoop];
                // The constant itself: CoreFoundation compares the common-modes marker by
                // address.
                let mode: &NSString = &*kCFRunLoopCommonModes.cast();
                let _: () = msg_send![&**link, addToRunLoop: &*runloop, forMode: mode];
            }
            link
        };
        Some(Self {
            link: link?,
            _target: target,
            window: window.retain(),
            running: Cell::new(false),
            asked_fps: Cell::new(0),
        })
    }

    /// Frames per second of the screen the window is on (0 while it is on none).
    fn screen_fps(&self) -> isize {
        // SAFETY: plain property reads of live objects on the main thread
        // (`maximumFramesPerSecond` is macOS 12).
        unsafe {
            let screen: Option<Retained<AnyObject>> = msg_send![&*self.window, screen];
            match screen {
                Some(s) => msg_send![&*s, maximumFramesPerSecond],
                None => 0,
            }
        }
    }

    /// Whether the user is resizing the window with the mouse.
    #[must_use]
    pub fn in_live_resize(&self) -> bool {
        self.window.inLiveResize()
    }

    /// The refresh interval of the screen the window is on ([`FALLBACK_INTERVAL`] while it is
    /// on none).
    #[must_use]
    pub fn interval(&self) -> Duration {
        interval_of(self.screen_fps())
    }

    /// Starts or stops the callbacks; a call that changes nothing does nothing.
    pub fn set_running(&self, on: bool) {
        if self.running.replace(on) == on {
            return;
        }
        let fps = self.screen_fps();
        // SAFETY: plain property writes of the live link, on the main thread (the type is not
        // `Send`: it holds main-thread-only objects); the range setter is macOS 14 and checked.
        unsafe {
            if on && self.asked_fps.replace(fps) != fps {
                let can: bool =
                    msg_send![&*self.link, respondsToSelector: sel!(setPreferredFrameRateRange:)];
                if can {
                    let _: () = msg_send![&*self.link, setPreferredFrameRateRange: range_of(fps)];
                }
            }
            let _: () = msg_send![&*self.link, setPaused: !on];
        }
    }

    /// Whether the callbacks run.
    #[must_use]
    pub fn running(&self) -> bool {
        self.running.get()
    }
}

impl Drop for DisplayLink {
    fn drop(&mut self) {
        // SAFETY: `invalidate` of the live link: it leaves the run loop and releases its
        // target.
        let _: () = unsafe { msg_send![&*self.link, invalidate] };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interval_follows_the_rate() {
        assert_eq!(interval_of(120), Duration::from_nanos(8_333_333));
        assert_eq!(interval_of(100), Duration::from_millis(10));
        assert_eq!(interval_of(60), Duration::from_nanos(16_666_666));
    }

    #[test]
    fn the_asked_range_tops_at_the_display_rate() {
        let r = range_of(120);
        assert_eq!((r.minimum, r.maximum, r.preferred), (60.0, 120.0, 120.0));
        let r = range_of(100);
        assert_eq!((r.minimum, r.maximum, r.preferred), (50.0, 100.0, 100.0));
        let r = range_of(0);
        assert_eq!((r.minimum, r.maximum, r.preferred), (30.0, 60.0, 60.0));
    }

    #[test]
    fn no_rate_means_sixty_hertz() {
        assert_eq!(interval_of(0), FALLBACK_INTERVAL);
        assert_eq!(interval_of(-1), FALLBACK_INTERVAL);
    }
}
