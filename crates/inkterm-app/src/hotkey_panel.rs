//! The hotkey window's panel (SPEC 4.9, FR-HK-1 / FR-HK-3): a normal [`Win`] whose `NSWindow`
//! is turned into a non-activating `NSPanel` at runtime, so it can appear over another
//! application's fullscreen Space without activating Inkterm, while winit keeps the input,
//! IME and renderer path of every window.
//!
//! * The class swap (`object_setClass` of winit's `WinitWindow`, which has no ivars, to an
//!   `NSPanel` subclass) is the technique of tauri-nspanel, written here from the AppKit
//!   documentation. Style mask `NonactivatingPanel`, collection behaviour `canJoinAllSpaces |
//!   fullScreenAuxiliary | stationary`, status window level, `hidesOnDeactivate = NO`.
//! * The slide is driven by a `CADisplayLink` of the target screen (`NSScreen`
//!   `displayLinkWithTarget:selector:`, macOS 14), one window-origin move per display refresh;
//!   nothing blocks the event loop. The window content is rendered while the window is hidden
//!   (pre-warm) and again on show, so the paper is never blank during the slide.
//! * Frame timing of every slide is logged: frames, longest interval, frames over 1.5 times
//!   the refresh interval (failures), and the time from the hotkey to the first frame.
//!
//! The geometry and the easing are pure functions (unit tests below).

use crate::win::Win;
use objc2::encode::{Encode, Encoding, RefEncode};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{ClassType as _, MainThreadMarker, MainThreadOnly, class, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSColor, NSEvent, NSPanel, NSScreen, NSView, NSWindow,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};
use winit::raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
use winit::window::Window;

/// Length of the slide (show and hide).
pub(crate) const SLIDE_SECS: f64 = 0.200;
/// A blur right after a show is the show itself settling, not the user leaving.
const BLUR_GRACE: Duration = Duration::from_millis(400);
/// `NSStatusWindowLevel`: above floating windows and the Dock.
const STATUS_WINDOW_LEVEL: isize = 25;
/// Length of the Reduce Motion cross-fade.
pub(crate) const FADE_SECS: f64 = 0.150;
/// How long a freshly created hidden window keeps rendering (pre-warm of the first frame).
pub(crate) const PREWARM: Duration = Duration::from_millis(800);
/// A frame longer than this many refresh intervals counts as a failure.
const FAIL_FACTOR: f64 = 1.5;

/// Whether the slide's measurements go to the log (MR-7): the per-frame lines, the slow-frame
/// line, the sheet offsets and the stats line are for the self-test only, so a normal run
/// writes none of them. The failure lines are always logged.
fn slide_log_enabled(env: Option<&std::ffi::OsStr>) -> bool {
    env.is_some()
}

/// [`slide_log_enabled`] for this process: `INKTERM_HOTKEY_SELFTEST` asks for the slide log,
/// and a release build has no such hook (its name is not compiled in).
fn slide_log() -> bool {
    #[cfg(debug_assertions)]
    let env = std::env::var_os(crate::hotkey::selftest::ENV);
    #[cfg(not(debug_assertions))]
    let env: Option<std::ffi::OsString> = None;
    slide_log_enabled(env.as_deref())
}

/// A rectangle in AppKit screen coordinates (origin bottom left, points).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Rect {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) w: f64,
    pub(crate) h: f64,
}

impl Rect {
    fn contains(self, px: f64, py: f64) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }

    fn ns(self) -> NSRect {
        NSRect::new(NSPoint::new(self.x, self.y), NSSize::new(self.w, self.h))
    }

    fn from_ns(r: NSRect) -> Self {
        Self {
            x: r.origin.x,
            y: r.origin.y,
            w: r.size.width,
            h: r.size.height,
        }
    }
}

/// The shown frame (full width, `height` of the screen, top edge on the screen's top edge)
/// and the hidden frame (the same size, just above the screen).
pub(crate) fn frames(screen: Rect, height: f32) -> (Rect, Rect) {
    let h = (screen.h * f64::from(height.clamp(0.1, 1.0)))
        .round()
        .max(1.0);
    let top = screen.y + screen.h;
    let shown = Rect {
        x: screen.x,
        y: top - h,
        w: screen.w,
        h,
    };
    let hidden = Rect { y: top, ..shown };
    (shown, hidden)
}

/// The screen containing the point (the mouse), else the first one.
pub(crate) fn screen_for(point: (f64, f64), screens: &[Rect]) -> Option<usize> {
    screens
        .iter()
        .position(|s| s.contains(point.0, point.1))
        .or(if screens.is_empty() { None } else { Some(0) })
}

/// Ease-out (fast start, soft stop), cubic.
pub(crate) fn ease_out(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Ease-in, the time mirror of [`ease_out`].
pub(crate) fn ease_in(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t.powi(3)
}

/// Direction of a slide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dir {
    Show,
    Hide,
}

/// How far the panel is hidden (0 = shown, 1 = fully above the screen) at progress `t` of a
/// slide that started at hidden fraction `from`: ease-out on show, its mirror on hide.
pub(crate) fn hidden_fraction(dir: Dir, from: f64, t: f64) -> f64 {
    match dir {
        Dir::Show => from * (1.0 - ease_out(t)),
        Dir::Hide => from + (1.0 - from) * ease_in(t),
    }
}

/// Window alpha at progress `t` of a Reduce Motion fade.
pub(crate) fn fade_alpha(dir: Dir, from: f64, t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    match dir {
        Dir::Show => from + (1.0 - from) * t,
        Dir::Hide => from * (1.0 - t),
    }
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopCommonModes: *const AnyObject;
}

define_class!(
    /// The class winit's window is turned into: a panel that can become key (a borderless
    /// panel refuses by default), never main, and is never pushed back below the menu bar.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[name = "InktermHotkeyPanel"]
    struct HotkeyPanel;

    impl HotkeyPanel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            true
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main(&self) -> bool {
            false
        }

        #[unsafe(method(constrainFrameRect:toScreen:))]
        fn constrain(&self, rect: NSRect, _screen: Option<&NSScreen>) -> NSRect {
            rect
        }
    }
);

define_class!(
    /// Target of the display link: forwards every refresh to [`on_tick`].
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "InktermSlideTarget"]
    struct SlideTarget;

    impl SlideTarget {
        #[unsafe(method(tick:))]
        fn tick(&self, link: &AnyObject) {
            on_tick(link);
        }
    }
);

/// The `NSWindow` behind a winit window.
pub(crate) fn ns_window(window: &Window) -> Option<Retained<NSWindow>> {
    let RawWindowHandle::AppKit(h) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    // SAFETY: winit hands out the pointer of its live NSView; it is used on the main thread
    // (the only thread that creates windows) while the window exists.
    let view: &NSView = unsafe { h.ns_view.cast().as_ref() };
    view.window()
}

/// Turns winit's `NSWindow` into the non-activating panel (FR-HK-3). The window stays ordered
/// out; [`Panel::show`] brings it in.
///
/// Returns the class the window had (winit's, under the KVO subclass of its appearance
/// observer): [`restore`] must put it back before the window is destroyed, or the observer
/// removal in winit's delegate throws.
///
/// # Errors
/// The instance sizes of the two classes differ: swapping the class would corrupt the object.
pub(crate) fn convert(window: &NSWindow) -> Result<*const AnyClass, String> {
    // SAFETY: the class pointer of a live object.
    let original = unsafe { objc2::ffi::object_getClass(std::ptr::from_ref(window).cast()) };
    let panel_class = std::ptr::from_ref::<AnyClass>(HotkeyPanel::class());
    // SAFETY: plain size queries of two live classes.
    let (a, b) = unsafe {
        (
            objc2::ffi::class_getInstanceSize(original.cast()),
            objc2::ffi::class_getInstanceSize(panel_class),
        )
    };
    if a != b {
        return Err(format!(
            "hotkey window: class swap refused (instance size {a} != {b})"
        ));
    }
    // SAFETY: `WinitWindow` declares no ivars (winit 0.30) and the instance sizes were just
    // checked to be equal, so the layout is the same; the object is a live NSWindow.
    unsafe {
        objc2::ffi::object_setClass(
            std::ptr::from_ref(window).cast_mut().cast::<AnyObject>(),
            std::ptr::from_ref::<AnyClass>(HotkeyPanel::class()),
        );
    }
    // Only an NSPanel accepts the non-activating style bit: set it after the swap.
    window.setStyleMask(window.styleMask() | NSWindowStyleMask::NonactivatingPanel);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary,
    );
    window.setLevel(STATUS_WINDOW_LEVEL);
    window.setHidesOnDeactivate(false);
    window.setHasShadow(true);
    window.setExcludedFromWindowsMenu(true);
    Ok(original.cast())
}

/// Puts the class [`convert`] returned back (before the window is destroyed).
///
/// Required on every path that drops the window (D119): winit's `WindowDelegate::drop`
/// removes its `effectiveAppearance` KVO observer, which KVO registered on the window's KVO
/// subclass of `WinitWindow`. Removed from an `InktermHotkeyPanel` instead, KVO throws "not
/// registered as an observer"; the exception unwinds into objc2's `extern "C"` `dealloc` and
/// the process aborts (`panic in a function that cannot unwind`).
pub(crate) fn restore(window: &NSWindow, original: *const AnyClass) {
    // SAFETY: the class pointer of a live object.
    let now = unsafe { objc2::ffi::object_getClass(std::ptr::from_ref(window).cast()) };
    if !std::ptr::eq(now.cast::<AnyClass>(), HotkeyPanel::class()) {
        // Something re-classed the panel after the swap (e.g. a KVO observer added while it
        // was a panel): the restore below still runs, but the log names the cause if winit's
        // observer removal aborts afterwards.
        // SAFETY: a live class pointer.
        let name = unsafe {
            (*now.cast::<AnyClass>())
                .name()
                .to_string_lossy()
                .into_owned()
        };
        tracing::error!(class = %name, "hotkey window: unexpected class at restore");
    }
    // SAFETY: `original` is the class the same object had before `convert`.
    unsafe {
        objc2::ffi::object_setClass(
            std::ptr::from_ref(window).cast_mut().cast::<AnyObject>(),
            original,
        );
    }
}

/// Bundle id of the frontmost application (focus proof, logs).
pub(crate) fn frontmost_bundle() -> String {
    objc2_app_kit::NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .and_then(|a| a.bundleIdentifier())
        .map_or_else(|| "?".to_owned(), |b| b.to_string())
}

/// The frames of the screens, in AppKit coordinates, and the mouse position.
fn screens_and_mouse(mtm: MainThreadMarker) -> (Vec<Retained<NSScreen>>, Vec<Rect>, (f64, f64)) {
    let screens: Vec<Retained<NSScreen>> = NSScreen::screens(mtm).iter().collect();
    let rects = screens.iter().map(|s| Rect::from_ns(s.frame())).collect();
    let m = NSEvent::mouseLocation();
    (screens, rects, (m.x, m.y))
}

/// Timing of one slide.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SlideStats {
    pub(crate) dir: Option<Dir>,
    pub(crate) frames: u32,
    pub(crate) max_interval_ms: f64,
    pub(crate) refresh_ms: f64,
    /// The screen's `maximumFramesPerSecond` (the rate the slide aims at).
    pub(crate) target_hz: f64,
    /// Seconds between the first and the last frame (achieved rate = (frames - 1) / span).
    pub(crate) span_s: f64,
    pub(crate) failures: u32,
    pub(crate) first_frame_ms: Option<f64>,
    /// The sheet moved the right way (down on show, up on hide), measured on the layer
    /// (`None` for a fade or a slide that started half way).
    pub(crate) direction_ok: Option<bool>,
}

impl SlideStats {
    /// One frame arrived `interval` seconds after the previous one on a display refreshing
    /// every `refresh` seconds.
    fn frame(&mut self, interval: Option<f64>, refresh: f64) {
        self.frames += 1;
        self.refresh_ms = refresh * 1e3;
        if let Some(i) = interval {
            self.max_interval_ms = self.max_interval_ms.max(i * 1e3);
            if i > refresh * FAIL_FACTOR {
                if slide_log() {
                    tracing::debug!(
                        frame = self.frames,
                        interval_ms = i * 1e3,
                        "slow slide frame"
                    );
                }
                self.failures += 1;
            }
        }
    }

    /// Frames per second the slide really ran at.
    pub(crate) fn achieved_hz(&self) -> f64 {
        if self.span_s > 0.0 && self.frames > 1 {
            f64::from(self.frames - 1) / self.span_s
        } else {
            0.0
        }
    }

    pub(crate) fn line(&self) -> String {
        format!(
            "slide {:?}: frames {}, target {:.0} Hz / achieved {:.0} Hz, refresh {:.2} ms, max interval {:.2} ms, failures {}, direction {}, first frame {} after the hotkey",
            self.dir,
            self.frames,
            self.target_hz,
            self.achieved_hz(),
            self.refresh_ms,
            self.max_interval_ms,
            self.failures,
            self.direction_ok
                .map_or("n/a", |ok| if ok { "ok" } else { "WRONG" }),
            self.first_frame_ms
                .map_or_else(|| "n/a".to_owned(), |m| format!("{m:.1} ms")),
        )
    }
}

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

/// `CGAffineTransform`, for `setAffineTransform:`.
#[repr(C)]
#[derive(Clone, Copy)]
struct AffineTransform {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    tx: f64,
    ty: f64,
}

// SAFETY: the layout and the encoding of CoreGraphics' `CGAffineTransform`.
unsafe impl Encode for AffineTransform {
    const ENCODING: Encoding = Encoding::Struct(
        "CGAffineTransform",
        &[
            f64::ENCODING,
            f64::ENCODING,
            f64::ENCODING,
            f64::ENCODING,
            f64::ENCODING,
            f64::ENCODING,
        ],
    );
}

// SAFETY: as above, for a reference to it.
unsafe impl RefEncode for AffineTransform {
    const ENCODING_REF: Encoding = Encoding::Pointer(&<Self as Encode>::ENCODING);
}

/// The wgpu `CAMetalLayer` of the window: a sublayer of the view's backing layer (the view's
/// own layer belongs to AppKit and is not touched). Falls back to the backing layer when the
/// sublayer is not found.
fn content_layer(window: &NSWindow) -> Option<Retained<AnyObject>> {
    let view = window.contentView()?;
    // SAFETY: plain property reads (`layer`, `sublayers`, `count`, `objectAtIndex:`) and class
    // checks on the main thread.
    unsafe {
        let backing: Option<Retained<AnyObject>> = msg_send![&*view, layer];
        let backing = backing?;
        let subs: Option<Retained<AnyObject>> = msg_send![&*backing, sublayers];
        if let Some(subs) = subs {
            let n: usize = msg_send![&*subs, count];
            for i in 0..n {
                let sub: Retained<AnyObject> = msg_send![&*subs, objectAtIndex: i];
                let is_metal: bool = msg_send![&*sub, isKindOfClass: class!(CAMetalLayer)];
                if is_metal {
                    return Some(sub);
                }
            }
        }
        Some(backing)
    }
}

/// Moves the content layer `ty` points up inside the (fixed) window frame, without implicit
/// animation; the window clips what leaves its frame, so nothing shows on a screen above.
fn set_layer_ty(layer: &AnyObject, ty: f64) {
    let t = AffineTransform {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty,
    };
    // SAFETY: CATransaction and CALayer calls with plain arguments on the main thread.
    unsafe {
        let _: () = msg_send![class!(CATransaction), begin];
        let _: () = msg_send![class!(CATransaction), setDisableActions: true];
        let _: () = msg_send![layer, setAffineTransform: t];
        let _: () = msg_send![class!(CATransaction), commit];
    }
}

/// While the sheet moves inside a fixed frame the window is transparent, shadowless and
/// ignores the mouse; [`end_motion`] restores it.
fn begin_motion(window: &NSWindow) {
    window.setOpaque(false);
    window.setBackgroundColor(Some(&NSColor::clearColor()));
    window.setHasShadow(false);
    window.setIgnoresMouseEvents(true);
}

fn end_motion(window: &NSWindow, layer: Option<&AnyObject>) {
    if let Some(layer) = layer {
        set_layer_ty(layer, 0.0);
    }
    window.setOpaque(true);
    window.setBackgroundColor(Some(&NSColor::windowBackgroundColor()));
    window.setHasShadow(true);
    window.setIgnoresMouseEvents(false);
    window.invalidateShadow();
}

/// The slide in flight (one at a time: a new one replaces it from where the sheet is).
struct Slide {
    window: Retained<NSWindow>,
    layer: Option<Retained<AnyObject>>,
    link: Retained<AnyObject>,
    _target: Retained<SlideTarget>,
    dir: Dir,
    fade: bool,
    from: f64,
    secs: f64,
    /// Height of the sheet in points (the layer travels this far).
    height: f64,
    /// +1 when a positive translation moves the layer up on screen, -1 when down (measured).
    sign: f64,
    /// Measured distance of the sheet's top edge above the window top, per frame (points).
    offsets: Vec<f64>,
    start_ts: Option<f64>,
    first_ts: Option<f64>,
    last_ts: Option<f64>,
    event_at: Option<Instant>,
    stats: SlideStats,
}

thread_local! {
    static SLIDE: RefCell<Option<Slide>> = const { RefCell::new(None) };
    static DONE: RefCell<Vec<SlideStats>> = const { RefCell::new(Vec::new()) };
    static HIDDEN_BY_SLIDE: Cell<bool> = const { Cell::new(false) };
    static SHOWN_BY_SLIDE: Cell<bool> = const { Cell::new(false) };
    /// Sheet height and measured per-frame offsets of the first show slide (self-test frames).
    static FIRST_SHOW: RefCell<Option<(f64, Vec<f64>)>> = const { RefCell::new(None) };
    /// How far the sheet is hidden (1 = fully above the window frame), or its alpha under
    /// Reduce Motion as `1 - alpha`.
    static HIDDEN_FRAC: Cell<f64> = const { Cell::new(1.0) };
}

/// Stops a slide in flight (the window it moves is going away).
pub(crate) fn stop_slide() {
    drop(cancel_slide());
}

/// The size of the hotkey window on the screen under the mouse.
pub(crate) fn panel_spec(height: f32) -> Option<crate::win::PanelSpec> {
    let mtm = MainThreadMarker::new()?;
    let (_, rects, mouse) = screens_and_mouse(mtm);
    let (shown, _) = frames(rects[screen_for(mouse, &rects)?], height);
    Some(crate::win::PanelSpec {
        width_pt: shown.w,
        height_pt: shown.h,
    })
}

/// One line over all slides: count, frames, longest interval, failures.
pub(crate) fn summary(stats: &[SlideStats]) -> String {
    let frames: u32 = stats.iter().map(|s| s.frames).sum();
    let failures: u32 = stats.iter().map(|s| s.failures).sum();
    let max = stats.iter().map(|s| s.max_interval_ms).fold(0.0, f64::max);
    let first = stats
        .iter()
        .filter_map(|s| s.first_frame_ms)
        .fold(0.0, f64::max);
    let target = stats.iter().map(|s| s.target_hz).fold(0.0, f64::max);
    let achieved = stats
        .iter()
        .map(SlideStats::achieved_hz)
        .filter(|h| *h > 0.0)
        .reduce(f64::min)
        .unwrap_or(0.0);
    format!(
        "SUMMARY slides {}, frames {frames}, target {target:.0} Hz / achieved {achieved:.0} Hz (slowest slide), max interval {max:.2} ms, failures {failures}, worst first-frame latency {first:.1} ms",
        stats.len()
    )
}

/// The summaries of the slides that finished since the last call (self-test, logs).
pub(crate) fn take_slide_stats() -> Vec<SlideStats> {
    DONE.with(|d| std::mem::take(&mut *d.borrow_mut()))
}

/// Height and measured per-frame offsets (points above the window top) of the first show slide
/// (the self-test hook, debug builds only).
#[cfg(debug_assertions)]
pub(crate) fn first_show_offsets() -> Option<(f64, Vec<f64>)> {
    FIRST_SHOW.with(|f| f.borrow().clone())
}

/// Whether a slide is in flight (the sheet moves; the window renders nothing meanwhile).
pub(crate) fn sliding() -> bool {
    SLIDE.with(|s| s.borrow().is_some())
}

/// Whether a show slide finished since the last call (rendering resumes).
pub(crate) fn take_shown() -> bool {
    SHOWN_BY_SLIDE.with(Cell::take)
}

/// Whether a hide slide finished since the last call (the window is ordered out).
pub(crate) fn take_hidden() -> bool {
    HIDDEN_BY_SLIDE.with(Cell::take)
}

fn cancel_slide() -> Option<Slide> {
    let slide = SLIDE.with(|s| s.borrow_mut().take())?;
    // SAFETY: `invalidate` on the live CADisplayLink created by `start_slide`.
    unsafe {
        let _: () = msg_send![&*slide.link, invalidate];
    }
    Some(slide)
}

/// How far the sheet's top edge is above the window's top edge, in points (positive = above,
/// so hidden), measured through the layer tree: the layer's bounds converted to its root
/// layer (every transform on the way counts) and read against the root's own orientation.
fn sheet_offset(layer: &AnyObject) -> f64 {
    // SAFETY: plain CALayer property reads and `convertRect:toLayer:` on the main thread.
    unsafe {
        let mut root: Retained<AnyObject> = match msg_send![layer, superlayer] {
            Some(r) => r,
            None => return 0.0,
        };
        loop {
            let up: Option<Retained<AnyObject>> = msg_send![&*root, superlayer];
            match up {
                Some(u) => root = u,
                None => break,
            }
        }
        let bounds: NSRect = msg_send![layer, bounds];
        let rect: NSRect = msg_send![layer, convertRect: bounds, toLayer: &*root];
        let root_bounds: NSRect = msg_send![&*root, bounds];
        let flipped: bool = msg_send![&*root, isGeometryFlipped];
        let h = root_bounds.size.height;
        let top_from_bottom = if flipped {
            h - rect.origin.y
        } else {
            rect.origin.y + rect.size.height
        };
        top_from_bottom - h
    }
}

/// +1 when a positive y translation of `layer` moves it up on screen, -1 when it moves it
/// down, found by moving it one point and measuring ([`sheet_offset`]); not a hard-coded
/// sign, so it holds whether or not the view or its layer is flipped.
fn calibrate_sign(layer: &AnyObject) -> f64 {
    let before = sheet_offset(layer);
    set_layer_ty(layer, 1.0);
    let after = sheet_offset(layer);
    set_layer_ty(layer, 0.0);
    if after > before {
        1.0
    } else if after < before {
        -1.0
    } else {
        // The layer did not move (no root layer yet?): keep the unflipped default.
        tracing::warn!(
            before,
            after,
            "slide direction calibration measured no movement; assuming +1"
        );
        1.0
    }
}

/// Whether the measured `offsets` (sheet top above the window top, points, one per frame)
/// describe the right motion for a slide of a sheet `height` high that started at hidden
/// fraction `from`: on show the sheet starts at or above the screen top and only moves down
/// to 0; on hide it starts at 0 and only moves up to the full height. A step of up to half a
/// point against the direction is measurement noise.
pub(crate) fn direction_ok(dir: Dir, height: f64, from: f64, offsets: &[f64]) -> bool {
    const TOL: f64 = 0.5;
    let (Some(first), Some(last)) = (offsets.first(), offsets.last()) else {
        return false;
    };
    let monotone = offsets.windows(2).all(|w| match dir {
        Dir::Show => w[1] <= w[0] + TOL,
        Dir::Hide => w[1] >= w[0] - TOL,
    });
    // The first frame (progress 0) is where the slide started.
    let start = from * height;
    match dir {
        Dir::Show => monotone && *first >= start - TOL && *last <= TOL,
        Dir::Hide => monotone && *first <= start + TOL && *last >= height - TOL,
    }
}

fn apply(slide: &mut Slide, t: f64) {
    if slide.fade {
        let alpha = fade_alpha(slide.dir, slide.from, t);
        slide.window.setAlphaValue(alpha);
        HIDDEN_FRAC.with(|h| h.set(1.0 - alpha));
    } else {
        let f = hidden_fraction(slide.dir, slide.from, t);
        if let Some(layer) = &slide.layer {
            set_layer_ty(layer, slide.sign * slide.height * f);
            slide.offsets.push(sheet_offset(layer));
        }
        HIDDEN_FRAC.with(|h| h.set(f));
    }
}

fn on_tick(link: &AnyObject) {
    if slide_log() {
        tracing::trace!("slide tick");
    }
    // SAFETY: plain property reads of the CADisplayLink the callback came from.
    let (ts, target, refresh): (f64, f64, f64) = unsafe {
        (
            msg_send![link, timestamp],
            msg_send![link, targetTimestamp],
            msg_send![link, duration],
        )
    };
    let finished = SLIDE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let slide = guard.as_mut()?;
        let interval = slide.last_ts.map(|l| ts - l);
        slide.last_ts = Some(ts);
        let first = *slide.first_ts.get_or_insert(ts);
        slide.stats.span_s = ts - first;
        slide.stats.frame(interval, refresh);
        if slide.stats.first_frame_ms.is_none() {
            slide.stats.first_frame_ms = slide.event_at.map(|e| e.elapsed().as_secs_f64() * 1e3);
        }
        // Frame n is shown at its target timestamp: progress counts from the first one.
        let start = *slide.start_ts.get_or_insert(target);
        let t = ((target - start) / slide.secs).clamp(0.0, 1.0);
        apply(slide, t);
        (t >= 1.0).then_some(())
    });
    if finished.is_some()
        && let Some(slide) = cancel_slide()
    {
        if slide.dir == Dir::Hide {
            slide.window.orderOut(None);
            if slide.fade {
                slide.window.setAlphaValue(1.0);
            }
            HIDDEN_BY_SLIDE.with(|h| h.set(true));
        }
        if slide.dir == Dir::Show {
            SHOWN_BY_SLIDE.with(|h| h.set(true));
        }
        end_motion(&slide.window, slide.layer.as_deref());
        let mut stats = slide.stats;
        if !slide.fade {
            let start_hidden = slide.from;
            stats.direction_ok = Some(direction_ok(
                slide.dir,
                slide.height,
                start_hidden,
                &slide.offsets,
            ));
            if slide_log() {
                tracing::debug!(
                    offsets = ?slide.offsets,
                    "sheet offsets above the window top (points)"
                );
            }
            if slide.dir == Dir::Show && FIRST_SHOW.with(|f| f.borrow().is_none()) {
                FIRST_SHOW.with(|f| *f.borrow_mut() = Some((slide.height, slide.offsets.clone())));
            }
        }
        if slide_log() {
            tracing::info!("{}", stats.line());
        }
        DONE.with(|d| d.borrow_mut().push(stats));
    }
}

/// Starts (or replaces) the slide of the sheet inside `window` on `screen`; `height` is the
/// sheet height in points. The window frame stays where it is.
fn start_slide(
    mtm: MainThreadMarker,
    window: &Retained<NSWindow>,
    screen: &NSScreen,
    dir: Dir,
    fade: bool,
    height: f64,
    event_at: Option<Instant>,
) {
    // SAFETY: plain property read of NSScreen (macOS 12).
    let max_fps: isize = unsafe { msg_send![screen, maximumFramesPerSecond] };
    let target_hz = max_fps as f64;
    tracing::info!(?dir, fade, target_hz, "slide start");
    let previous = cancel_slide();
    begin_motion(window);
    // Where the sheet is now: the start of the new slide (a toggle during a slide reverses it
    // from there).
    let hidden = HIDDEN_FRAC.with(Cell::get).clamp(0.0, 1.0);
    let (from, secs) = match (dir, fade) {
        (Dir::Show, false) => (hidden, SLIDE_SECS * hidden.max(0.1)),
        (Dir::Hide, false) => (hidden, SLIDE_SECS * (1.0 - hidden).max(0.1)),
        (Dir::Show, true) => (1.0 - hidden, FADE_SECS * hidden.max(0.1)),
        (Dir::Hide, true) => (1.0 - hidden, FADE_SECS * (1.0 - hidden).max(0.1)),
    };
    let this = mtm.alloc::<SlideTarget>().set_ivars(());
    // SAFETY: `init` of NSObject on a freshly allocated, ivar-less subclass instance.
    let target: Retained<SlideTarget> = unsafe { msg_send![super(this), init] };
    // SAFETY: the documented NSScreen / CADisplayLink API (macOS 14); the link is added to the
    // main run loop in the common modes and invalidated when the slide ends or is replaced.
    let link: Retained<AnyObject> = unsafe {
        let link: Retained<AnyObject> =
            msg_send![screen, displayLinkWithTarget: &*target, selector: sel!(tick:)];
        let runloop: Retained<AnyObject> = msg_send![class!(NSRunLoop), mainRunLoop];
        // The constant itself: CoreFoundation compares the common-modes marker by address.
        let mode: &NSString = &*kCFRunLoopCommonModes.cast();
        // 80..120 Hz, 120 preferred (ProMotion), when the link knows the property (macOS 14).
        let can: bool = msg_send![&*link, respondsToSelector: sel!(setPreferredFrameRateRange:)];
        if can {
            let range = FrameRateRange {
                minimum: 80.0,
                maximum: 120.0,
                preferred: 120.0,
            };
            let _: () = msg_send![&*link, setPreferredFrameRateRange: range];
        }
        let _: () = msg_send![&*link, addToRunLoop: &*runloop, forMode: mode];
        link
    };
    let layer = content_layer(window);
    SLIDE.with(|s| {
        *s.borrow_mut() = Some(Slide {
            window: window.clone(),
            sign: layer.as_deref().map_or(1.0, calibrate_sign),
            offsets: Vec::new(),
            layer,
            link,
            _target: target,
            dir,
            fade,
            from,
            secs,
            height,
            start_ts: None,
            first_ts: None,
            last_ts: None,
            event_at,
            stats: SlideStats {
                dir: Some(dir),
                target_hz,
                ..SlideStats::default()
            },
        });
    });
    drop(previous);
}

/// The hotkey state of a [`Win`]: the panel and its settings.
pub(crate) struct Panel {
    pub(crate) ns: Retained<NSWindow>,
    /// The window's class before the swap ([`restore`]d when the window goes).
    original: *const AnyClass,
    /// Height as a fraction of the screen (`hotkey_window.height`).
    pub(crate) height: f32,
    /// `hotkey_window.hide_on_blur`.
    pub(crate) hide_on_blur: bool,
    /// The window is shown or sliding in.
    pub(crate) visible: bool,
    shown_at: Option<Instant>,
    /// A blur inside the grace period after a show is judged again at this time.
    blur_check: Option<Instant>,
    /// Focus events and key events the window received (focus proof in the self-test).
    focus_in: u32,
    focus_out: u32,
    keys: u32,
    /// The hidden window keeps rendering until then (pre-warm of its first frame).
    pub(crate) prewarm_until: Option<Instant>,
}

impl Win {
    /// Whether this is the hotkey window.
    pub(crate) fn is_hotkey(&self) -> bool {
        self.hotkey.is_some()
    }

    /// Turns the window into the hotkey panel, hidden, pre-warming its first frame.
    ///
    /// # Errors
    /// The `NSWindow` of the winit window is not available.
    pub(crate) fn install_panel(&mut self, height: f32, hide_on_blur: bool) -> Result<(), String> {
        let ns = ns_window(&self.window).ok_or("hotkey window: no NSWindow")?;
        let original = convert(&ns)?;
        self.hotkey = Some(Panel {
            ns,
            original,
            height,
            hide_on_blur,
            visible: false,
            shown_at: None,
            blur_check: None,
            focus_in: 0,
            focus_out: 0,
            keys: 0,
            prewarm_until: Some(Instant::now() + PREWARM),
        });
        // The first frame is drawn while the window is ordered out.
        self.window.request_redraw();
        Ok(())
    }

    /// Undoes the class swap; called when the window is destroyed.
    pub(crate) fn restore_class(&mut self) {
        if let Some(p) = self.hotkey.as_ref() {
            stop_slide();
            restore(&p.ns, p.original);
        }
    }

    /// Whether the hotkey window is shown or sliding in.
    pub(crate) fn hotkey_visible(&self) -> bool {
        self.hotkey.as_ref().is_some_and(|p| p.visible)
    }

    /// Slides the panel in on the screen under the mouse (FR-HK-1). `event_at` is the time of
    /// the hotkey press (first-frame latency in the log).
    pub(crate) fn hotkey_show(&mut self, event_at: Option<Instant>) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        // The class swap hides the window's appearance observer from winit: read the system
        // appearance again on every show.
        if self.follow_system
            && let Some(theme) = self.window.theme()
        {
            self.system_theme(theme);
        }
        let reduce = self.look.reduce_motion;
        let Some(p) = self.hotkey.as_mut() else {
            return;
        };
        let (screens, rects, mouse) = screens_and_mouse(mtm);
        let (Some(idx), true) = (screen_for(mouse, &rects), !rects.is_empty()) else {
            p.ns.orderOut(None);
            p.visible = false;
            return;
        };
        let (Some(rect), Some(screen)) = (rects.get(idx), screens.get(idx)) else {
            p.ns.orderOut(None);
            p.visible = false;
            return;
        };
        let (shown, _) = frames(*rect, p.height);
        let cur = Rect::from_ns(p.ns.frame());
        if (cur.x - shown.x).abs() > 0.5
            || (cur.y - shown.y).abs() > 0.5
            || (cur.w - shown.w).abs() > 0.5
            || (cur.h - shown.h).abs() > 0.5
        {
            p.ns.setFrame_display(shown.ns(), false);
        }
        if !p.ns.isVisible() {
            // The frame stays at its final place; the sheet starts out of it (or transparent).
            begin_motion(&p.ns);
            if let Some(layer) = content_layer(&p.ns) {
                let sign = calibrate_sign(&layer);
                set_layer_ty(&layer, if reduce { 0.0 } else { sign * shown.h });
            }
            p.ns.setAlphaValue(if reduce { 0.0 } else { 1.0 });
            HIDDEN_FRAC.with(|h| h.set(1.0));
            p.ns.orderFrontRegardless();
        }
        p.visible = true;
        p.shown_at = Some(Instant::now());
        p.blur_check = None;
        p.prewarm_until = None;
        let ns = p.ns.clone();
        // One fresh frame before the sheet moves (the content may be older than the output
        // that arrived while hidden); then nothing renders until the slide ends, so the display
        // link has the main thread to itself.
        self.occluded = false;
        self.force_frame = true;
        self.redraw();
        self.occluded = true;
        ns.makeKeyWindow();
        start_slide(mtm, &ns, screen, Dir::Show, reduce, shown.h, event_at);
        tracing::info!(
            app_active = NSApplication::sharedApplication(mtm).isActive(),
            "hotkey window shown"
        );
    }

    /// Slides the panel out and orders it out at the end (the session stays).
    pub(crate) fn hotkey_hide(&mut self, event_at: Option<Instant>) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let reduce = self.look.reduce_motion;
        {
            let Some(p) = self.hotkey.as_mut() else {
                return;
            };
            if !p.visible {
                return;
            }
            p.visible = false;
            p.blur_check = None;
        }
        self.set_occluded(true);
        let Some(p) = self.hotkey.as_mut() else {
            return;
        };
        let (screens, rects, mouse) = screens_and_mouse(mtm);
        // The sheet leaves from the screen it is on (the one the window is on).
        let win = Rect::from_ns(p.ns.frame());
        let idx = screen_for((win.x + win.w * 0.5, win.y + win.h * 0.5), &rects)
            .or_else(|| screen_for(mouse, &rects));
        let Some(screen) = idx.and_then(|i| screens.get(i)) else {
            p.ns.orderOut(None);
            return;
        };
        let ns = p.ns.clone();
        start_slide(mtm, &ns, screen, Dir::Hide, reduce, win.h, event_at);
    }

    /// Whether the panel has the keyboard.
    pub(crate) fn hotkey_is_key(&self) -> bool {
        self.hotkey.as_ref().is_some_and(|p| p.ns.isKeyWindow())
    }

    /// Gives a visible panel the keyboard (the hotkey while it is shown but not key).
    pub(crate) fn hotkey_make_key(&self) {
        if let Some(p) = self.hotkey.as_ref() {
            p.ns.makeKeyWindow();
        }
    }

    /// State line for logs and the self-test: visibility, key status, app activation.
    pub(crate) fn hotkey_status(&self) -> String {
        let active =
            MainThreadMarker::new().map(|m| NSApplication::sharedApplication(m).isActive());
        self.hotkey.as_ref().map_or_else(String::new, |p| {
            format!(
                "visible={} key={} can_key={} mask={:#x} app_active={active:?} frontmost={} focused_events={}/{} key_events={} on_active_space={} frame={:?}",
                p.ns.isVisible(),
                p.ns.isKeyWindow(),
                p.ns.canBecomeKeyWindow(),
                p.ns.styleMask().0,
                frontmost_bundle(),
                p.focus_in,
                p.focus_out,
                p.keys,
                p.ns.isOnActiveSpace(),
                p.ns.frame()
            )
        })
    }

    /// Counts a winit focus event of the panel (focus proof).
    pub(crate) fn hotkey_note_focus(&mut self, focused: bool) {
        if let Some(p) = self.hotkey.as_mut() {
            if focused {
                p.focus_in += 1;
            } else {
                p.focus_out += 1;
            }
        }
    }

    /// Counts a winit keyboard event of the panel (focus proof).
    pub(crate) fn hotkey_note_key(&mut self) {
        if let Some(p) = self.hotkey.as_mut() {
            p.keys += 1;
        }
    }

    /// Self-test: posts a synthetic key press to the application's event queue (it goes to the
    /// key window, so it reaches the panel only if the panel has the keyboard).
    pub(crate) fn hotkey_post_key(&self) {
        use objc2_app_kit::{NSEventModifierFlags, NSEventType};
        let (Some(mtm), Some(p)) = (MainThreadMarker::new(), self.hotkey.as_ref()) else {
            return;
        };
        let x = NSString::from_str("x");
        let none: Option<&AnyObject> = None;
        // SAFETY: the documented NSEvent factory with plain arguments, on the main thread.
        let ev: Option<Retained<NSEvent>> = unsafe {
            msg_send![class!(NSEvent),
                keyEventWithType: NSEventType::KeyDown,
                location: NSPoint::new(0.0, 0.0),
                modifierFlags: NSEventModifierFlags::empty(),
                timestamp: 0.0_f64,
                windowNumber: p.ns.windowNumber(),
                context: none,
                characters: &*x,
                charactersIgnoringModifiers: &*x,
                isARepeat: false,
                keyCode: 7_u16]
        };
        if let Some(ev) = ev {
            NSApplication::sharedApplication(mtm).postEvent_atStart(&ev, false);
        }
    }

    /// The window lost key status: hide it when `hide_on_blur` is on. A blur right after a
    /// show is judged again when the grace period ends ([`Win::hotkey_tick`]).
    pub(crate) fn hotkey_blur(&mut self) {
        let Some(p) = self.hotkey.as_mut() else {
            return;
        };
        if !p.hide_on_blur || !p.visible {
            return;
        }
        match p.shown_at {
            Some(t) if t.elapsed() < BLUR_GRACE => p.blur_check = Some(t + BLUR_GRACE),
            _ => self.hotkey_hide(None),
        }
    }

    /// The next time `hotkey_tick` has work (pre-warm end, blur judgement).
    pub(crate) fn hotkey_deadline(&self) -> Option<Instant> {
        let p = self.hotkey.as_ref()?;
        [p.prewarm_until, p.blur_check].into_iter().flatten().min()
    }

    /// Runs what came due: the end of the pre-warm, a blur judged after the grace period.
    pub(crate) fn hotkey_tick(&mut self, now: Instant) {
        let Some(p) = self.hotkey.as_mut() else {
            return;
        };
        if p.prewarm_until.is_some_and(|t| now >= t) {
            p.prewarm_until = None;
            if !p.visible {
                self.set_occluded(true);
                self.was_animating = false;
            }
        }
        let p = self.hotkey.as_mut();
        if let Some(p) = p
            && p.blur_check.is_some_and(|t| now >= t)
        {
            p.blur_check = None;
            if p.hide_on_blur && p.visible && !p.ns.isKeyWindow() {
                self.hotkey_hide(None);
            }
        }
    }

    /// A show slide finished: rendering resumes (lamp, cursor, new output).
    pub(crate) fn hotkey_shown(&mut self) {
        self.set_occluded(false);
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// A hide slide finished: the window is ordered out, rendering stops.
    pub(crate) fn hotkey_hidden(&mut self) {
        self.set_occluded(true);
        self.was_animating = false;
    }
}

#[cfg(test)]
#[allow(
    clippy::float_cmp,
    reason = "exact values of the geometry and easing tables"
)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect {
        x: -209.0,
        y: 982.0,
        w: 1920.0,
        h: 1080.0,
    };

    #[test]
    fn the_slide_log_waits_for_the_self_test() {
        // MR-7: a normal run (no INKTERM_HOTKEY_SELFTEST) writes no per-frame, offset or
        // stats lines; the self-test sets the variable and gets them.
        assert!(!slide_log_enabled(None));
        assert!(slide_log_enabled(Some(std::ffi::OsStr::new("/tmp/frames"))));
    }

    #[test]
    fn frames_are_full_width_and_hang_from_the_top() {
        let (shown, hidden) = frames(SCREEN, 0.45);
        assert_eq!(shown.x, SCREEN.x);
        assert_eq!(shown.w, SCREEN.w);
        assert_eq!(shown.h, 486.0);
        // The top edge of the shown frame is the top edge of the screen.
        assert_eq!(shown.y + shown.h, SCREEN.y + SCREEN.h);
        // Hidden: same size, the bottom edge on the screen's top edge.
        assert_eq!(hidden.y, SCREEN.y + SCREEN.h);
        assert_eq!(hidden.h, shown.h);
    }

    #[test]
    fn height_is_clamped_and_rounded() {
        assert_eq!(frames(SCREEN, 5.0).0.h, 1080.0);
        assert_eq!(frames(SCREEN, 0.0).0.h, 108.0);
        assert_eq!(frames(SCREEN, 0.333).0.h, 360.0);
    }

    #[test]
    fn screen_under_the_mouse_else_the_first() {
        let main = Rect {
            x: 0.0,
            y: 0.0,
            w: 1728.0,
            h: 982.0,
        };
        let screens = [main, SCREEN];
        assert_eq!(screen_for((100.0, 100.0), &screens), Some(0));
        assert_eq!(screen_for((0.0, 1500.0), &screens), Some(1));
        assert_eq!(screen_for((9999.0, 9999.0), &screens), Some(0));
        assert_eq!(screen_for((0.0, 0.0), &[]), None);
    }

    #[test]
    fn easing_is_monotone_with_fixed_ends() {
        assert_eq!(ease_out(0.0), 0.0);
        assert_eq!(ease_out(1.0), 1.0);
        assert_eq!(ease_in(0.0), 0.0);
        assert_eq!(ease_in(1.0), 1.0);
        let mut last = (0.0, 0.0);
        for i in 1..=100 {
            let t = f64::from(i) / 100.0;
            assert!(ease_out(t) >= last.0 && ease_in(t) >= last.1);
            last = (ease_out(t), ease_in(t));
        }
        // Ease-out is fast first, ease-in slow first.
        assert!(ease_out(0.2) > 0.4 && ease_in(0.2) < 0.1);
    }

    #[test]
    fn hide_is_the_time_mirror_of_show() {
        for i in 0..=10 {
            let t = f64::from(i) / 10.0;
            let show = hidden_fraction(Dir::Show, 1.0, t);
            let hide = hidden_fraction(Dir::Hide, 0.0, 1.0 - t);
            assert!((show - hide).abs() < 1e-12, "t = {t}");
        }
        assert_eq!(hidden_fraction(Dir::Show, 1.0, 0.0), 1.0);
        assert_eq!(hidden_fraction(Dir::Show, 1.0, 1.0), 0.0);
        assert_eq!(hidden_fraction(Dir::Hide, 0.0, 1.0), 1.0);
        // A show started half way down only covers the rest.
        assert_eq!(hidden_fraction(Dir::Show, 0.5, 0.0), 0.5);
        assert_eq!(hidden_fraction(Dir::Show, 0.5, 1.0), 0.0);
    }

    #[test]
    fn reduce_motion_fades_instead_of_moving() {
        assert_eq!(fade_alpha(Dir::Show, 0.0, 0.0), 0.0);
        assert_eq!(fade_alpha(Dir::Show, 0.0, 1.0), 1.0);
        assert_eq!(fade_alpha(Dir::Hide, 1.0, 0.5), 0.5);
        assert_eq!(fade_alpha(Dir::Hide, 1.0, 1.0), 0.0);
    }

    #[test]
    fn summary_adds_up_the_slides() {
        let a = SlideStats {
            frames: 24,
            max_interval_ms: 8.4,
            failures: 0,
            first_frame_ms: Some(6.0),
            ..SlideStats::default()
        };
        let b = SlideStats {
            frames: 25,
            max_interval_ms: 17.0,
            failures: 1,
            first_frame_ms: Some(9.0),
            ..SlideStats::default()
        };
        let s = summary(&[a, b]);
        assert!(s.contains("slides 2, frames 49"), "{s}");
        assert!(s.contains("target 0 Hz / achieved 0 Hz"), "{s}");
        assert!(s.contains("failures 1") && s.contains("9.0 ms"), "{s}");
    }

    #[test]
    fn direction_check_accepts_the_right_motion_only() {
        let h = 486.0;
        let down: Vec<f64> = (0..=10).map(|i| h * (1.0 - f64::from(i) / 10.0)).collect();
        let up: Vec<f64> = down.iter().rev().copied().collect();
        // Show: from above the screen down to 0; hide: the mirror.
        assert!(direction_ok(Dir::Show, h, 1.0, &down));
        assert!(direction_ok(Dir::Hide, h, 0.0, &up));
        // The wrong way (from below the screen, or reversed) is refused.
        assert!(!direction_ok(Dir::Show, h, 1.0, &up));
        assert!(!direction_ok(Dir::Hide, h, 0.0, &down));
        let from_below: Vec<f64> = (0..=10).map(|i| -h * (1.0 - f64::from(i) / 10.0)).collect();
        assert!(!direction_ok(Dir::Show, h, 1.0, &from_below));
        assert!(!direction_ok(Dir::Show, h, 1.0, &[]));
        // A jitter of half a point is tolerated; a jump back is not.
        let mut jitter = down.clone();
        jitter[5] += 0.4;
        assert!(direction_ok(Dir::Show, h, 1.0, &jitter));
        jitter[5] += 60.0;
        assert!(!direction_ok(Dir::Show, h, 1.0, &jitter));
    }

    #[test]
    fn a_slow_frame_counts_as_a_failure() {
        let mut s = SlideStats::default();
        let refresh = 1.0 / 120.0;
        s.frame(None, refresh);
        s.frame(Some(refresh), refresh);
        s.frame(Some(refresh * 1.4), refresh);
        assert_eq!(s.failures, 0);
        s.frame(Some(refresh * 2.0), refresh);
        assert_eq!(s.failures, 1);
        assert_eq!(s.frames, 4);
        assert!((s.max_interval_ms - 2.0 * refresh * 1e3).abs() < 1e-9);
    }
}
