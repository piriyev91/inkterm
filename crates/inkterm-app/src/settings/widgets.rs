//! The Settings window's own controls (D182): the switch and the segmented control are drawn in
//! the design colours (`NSSwitch` has no tint API and `NSSegmentedControl` shows its selection
//! in the system's colours). Both are `NSControl`s with the usual target and action, keyboard
//! focus, a standard focus ring and accessibility roles.

use std::cell::{Cell, RefCell};

use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message as _, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility as _, NSAccessibilityCheckBoxRole, NSAccessibilityElement,
    NSAccessibilityPostNotification, NSAccessibilityRadioButtonRole, NSAccessibilityRadioGroupRole,
    NSAccessibilitySwitchSubrole, NSAccessibilityValueChangedNotification, NSBezierPath, NSControl,
    NSControlStateValue, NSControlStateValueOff, NSControlStateValueOn, NSEvent,
    NSStringDrawing as _, NSView,
};
use objc2_foundation::{NSArray, NSNumber, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

use super::classes::{draw_text_in, srgb, text_attrs};
use super::logic::palette;

/// Track colours of the switch: on is the ember accent, off a pale paper tone.
pub(super) const SWITCH_ON: (u8, u8, u8) = palette::ACCENT;
pub(super) const SWITCH_OFF: (u8, u8, u8) = (0xC7, 0xB2, 0xA3);
/// The 1 px inside border of the off track (3:1 against the paper, D182).
pub(super) const SWITCH_OFF_BORDER: (u8, u8, u8) = (0x80, 0x6B, 0x5D);
/// Unselected segments sit on this track.
const SEGMENT_TRACK: (u8, u8, u8) = (0xD9, 0xC8, 0xBB);
/// The switch's size, as `NSSwitch`'s regular one.
const SWITCH_SIZE: (f64, f64) = (38.0, 22.0);
const SEGMENT_HEIGHT: f64 = 22.0;
const SEGMENT_PAD: f64 = 12.0;
const KEY_SPACE: u16 = 49;
const KEY_LEFT: u16 = 123;
const KEY_RIGHT: u16 = 124;

fn send_action(c: &NSControl) {
    // SAFETY: the action and target are what the window wired onto this control.
    unsafe {
        c.sendAction_to(c.action(), c.target().as_deref());
    }
}

/// Tells assistive technology that the control's value changed.
fn post_value_changed(c: &NSControl) {
    // SAFETY: a live element and AppKit's notification-name constant.
    unsafe { NSAccessibilityPostNotification(c, NSAccessibilityValueChangedNotification) };
}

fn rounded(r: NSRect) -> Retained<NSBezierPath> {
    let radius = r.size.height / 2.0;
    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(r, radius, radius)
}

fn centred(b: NSRect, w: f64, h: f64) -> NSRect {
    NSRect::new(
        NSPoint::new(
            b.origin.x + (b.size.width - w) / 2.0,
            b.origin.y + (b.size.height - h) / 2.0,
        ),
        NSSize::new(w, h),
    )
}

pub(super) struct SwitchIvars {
    on: Cell<bool>,
    /// The mouse went down inside and is still down.
    pressed: Cell<bool>,
}

define_class!(
    // SAFETY: `NSControl` has no subclassing requirements; the overrides keep the superclass
    // signatures and the ivars are plain Rust values.
    #[unsafe(super(NSControl))]
    #[thread_kind = MainThreadOnly]
    #[name = "InktermSwitch"]
    #[ivars = SwitchIvars]
    pub(super) struct Switch;

    impl Switch {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let b = self.bounds();
            let alpha = 1.0;
            let track = centred(b, SWITCH_SIZE.0, SWITCH_SIZE.1);
            let colour = if self.ivars().on.get() { SWITCH_ON } else { SWITCH_OFF };
            srgb(colour, alpha).setFill();
            rounded(track).fill();
            if !self.ivars().on.get() {
                // 1 px inside the edge, so the track keeps its size.
                let inner = NSRect::new(
                    NSPoint::new(track.origin.x + 0.5, track.origin.y + 0.5),
                    NSSize::new(track.size.width - 1.0, track.size.height - 1.0),
                );
                let ring = rounded(inner);
                ring.setLineWidth(1.0);
                srgb(SWITCH_OFF_BORDER, alpha).setStroke();
                ring.stroke();
            }
            let d = SWITCH_SIZE.1 - 4.0;
            let x = if self.ivars().on.get() {
                track.origin.x + track.size.width - d - 2.0
            } else {
                track.origin.x + 2.0
            };
            let knob = NSRect::new(NSPoint::new(x, track.origin.y + 2.0), NSSize::new(d, d));
            srgb((255, 255, 255), alpha).setFill();
            NSBezierPath::bezierPathWithOvalInRect(knob).fill();
        }

        #[unsafe(method(intrinsicContentSize))]
        fn intrinsic_content_size(&self) -> NSSize {
            NSSize::new(SWITCH_SIZE.0, SWITCH_SIZE.1)
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            self.isEnabled()
        }

        /// Like `NSSwitch`: the press arms it, the release inside the control toggles, and a
        /// drag out before the release cancels.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            self.ivars().pressed.set(self.isEnabled());
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let armed = self.ivars().pressed.replace(false);
            let p = self.convertPoint_fromView(event.locationInWindow(), None);
            let b = self.bounds();
            let inside = p.x >= b.origin.x
                && p.x <= b.origin.x + b.size.width
                && p.y >= b.origin.y
                && p.y <= b.origin.y + b.size.height;
            if armed && inside && self.isEnabled() {
                self.toggle();
            }
        }

        /// Reachable with Tab whenever it is enabled.
        #[unsafe(method(canBecomeKeyView))]
        fn can_become_key_view(&self) -> bool {
            self.isEnabled() && !self.isHidden()
        }

        /// Space toggles; the other keys go on.
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if event.keyCode() == KEY_SPACE && self.isEnabled() {
                self.toggle();
            } else {
                // SAFETY: the superclass implementation, same arguments.
                unsafe { msg_send![super(self), keyDown: event] }
            }
        }

        #[unsafe(method(focusRingMaskBounds))]
        fn focus_ring_mask_bounds(&self) -> NSRect {
            centred(self.bounds(), SWITCH_SIZE.0, SWITCH_SIZE.1)
        }

        #[unsafe(method(drawFocusRingMask))]
        fn draw_focus_ring_mask(&self) {
            rounded(centred(self.bounds(), SWITCH_SIZE.0, SWITCH_SIZE.1)).fill();
        }

        #[unsafe(method(isAccessibilityElement))]
        fn is_accessibility_element(&self) -> bool {
            true
        }

        /// A switch is a checkbox with the switch subrole: VoiceOver says "switch".
        #[unsafe(method(accessibilityRole))]
        fn accessibility_role(&self) -> *mut NSString {
            // SAFETY: an immutable AppKit constant.
            Retained::autorelease_ptr(unsafe { NSAccessibilityCheckBoxRole }.retain())
        }

        #[unsafe(method(accessibilitySubrole))]
        fn accessibility_subrole(&self) -> *mut NSString {
            // SAFETY: an immutable AppKit constant.
            Retained::autorelease_ptr(unsafe { NSAccessibilitySwitchSubrole }.retain())
        }

        /// 1 for on, 0 for off.
        #[unsafe(method(accessibilityValue))]
        fn accessibility_value(&self) -> *mut NSNumber {
            Retained::autorelease_ptr(NSNumber::new_i32(i32::from(self.ivars().on.get())))
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn accessibility_perform_press(&self) -> bool {
            let enabled = self.isEnabled();
            if enabled {
                self.toggle();
            }
            enabled
        }
    }

    unsafe impl NSObjectProtocol for Switch {}
);

impl Switch {
    pub(super) fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(SwitchIvars {
            on: Cell::new(false),
            pressed: Cell::new(false),
        });
        // SAFETY: `init` of the superclass on a freshly allocated object.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.setTranslatesAutoresizingMaskIntoConstraints(false);
        this
    }

    /// `NSSwitch`'s `state`.
    pub(super) fn state(&self) -> NSControlStateValue {
        if self.ivars().on.get() {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        }
    }

    /// `NSSwitch`'s `setState:`; no action is sent.
    pub(super) fn set_state(&self, state: NSControlStateValue) {
        self.ivars().on.set(state == NSControlStateValueOn);
        let v: &NSView = self;
        v.setNeedsDisplay(true);
    }

    /// A user toggle: flips, redraws and sends the action.
    fn toggle(&self) {
        self.ivars().on.set(!self.ivars().on.get());
        let v: &NSView = self;
        v.setNeedsDisplay(true);
        post_value_changed(self);
        send_action(self);
    }
}

pub(super) struct SegIvars {
    labels: RefCell<Vec<String>>,
    selected: Cell<isize>,
    /// One accessibility element per segment, made on first use.
    children: RefCell<Vec<Retained<SegmentElement>>>,
}

define_class!(
    // SAFETY: `NSControl` has no subclassing requirements; the overrides keep the superclass
    // signatures and the ivars are plain Rust values.
    #[unsafe(super(NSControl))]
    #[thread_kind = MainThreadOnly]
    #[name = "InktermSegments"]
    #[ivars = SegIvars]
    pub(super) struct Segments;

    impl Segments {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let alpha = 1.0;
            let b = self.bounds();
            let track = centred(b, self.total_width(), SEGMENT_HEIGHT);
            srgb(SEGMENT_TRACK, alpha).setFill();
            rounded(track).fill();
            let font = super::build::ui_font(12.0, false);
            let selected = self.ivars().selected.get();
            for (i, rect) in self.segment_rects(track).into_iter().enumerate() {
                let on = i.cast_signed() == selected;
                if on {
                    srgb(palette::INK, alpha).setFill();
                    rounded(NSRect::new(
                        NSPoint::new(rect.origin.x + 1.0, rect.origin.y + 1.0),
                        NSSize::new(rect.size.width - 2.0, rect.size.height - 2.0),
                    ))
                    .fill();
                }
                let colour = if on { palette::SELECTED_TEXT } else { palette::INK };
                let label = self.ivars().labels.borrow()[i].clone();
                draw_text_in(&label, &font, &srgb(colour, alpha), rect, None);
            }
        }

        #[unsafe(method(intrinsicContentSize))]
        fn intrinsic_content_size(&self) -> NSSize {
            NSSize::new(self.total_width(), SEGMENT_HEIGHT)
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            self.isEnabled()
        }

        /// Reachable with Tab whenever it is enabled.
        #[unsafe(method(canBecomeKeyView))]
        fn can_become_key_view(&self) -> bool {
            self.isEnabled() && !self.isHidden()
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if !self.isEnabled() {
                return;
            }
            let p = self.convertPoint_fromView(event.locationInWindow(), None);
            let track = centred(self.bounds(), self.total_width(), SEGMENT_HEIGHT);
            let hit = self.segment_rects(track).iter().position(|r| {
                p.x >= r.origin.x && p.x < r.origin.x + r.size.width
            });
            if let Some(i) = hit {
                self.choose(i.cast_signed());
            }
        }

        /// Left and Right move the selection.
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let step = match event.keyCode() {
                KEY_LEFT => -1,
                KEY_RIGHT => 1,
                _ => 0,
            };
            if step == 0 || !self.isEnabled() {
                // SAFETY: the superclass implementation, same arguments.
                unsafe { msg_send![super(self), keyDown: event] }
            } else {
                self.step(step);
            }
        }

        #[unsafe(method(focusRingMaskBounds))]
        fn focus_ring_mask_bounds(&self) -> NSRect {
            centred(self.bounds(), self.total_width(), SEGMENT_HEIGHT)
        }

        #[unsafe(method(drawFocusRingMask))]
        fn draw_focus_ring_mask(&self) {
            rounded(centred(self.bounds(), self.total_width(), SEGMENT_HEIGHT)).fill();
        }

        #[unsafe(method(isAccessibilityElement))]
        fn is_accessibility_element(&self) -> bool {
            true
        }

        #[unsafe(method(accessibilityRole))]
        fn accessibility_role(&self) -> *mut NSString {
            // SAFETY: an immutable AppKit constant.
            Retained::autorelease_ptr(unsafe { NSAccessibilityRadioGroupRole }.retain())
        }

        /// The selected label.
        #[unsafe(method(accessibilityValue))]
        fn accessibility_value(&self) -> *mut NSString {
            let label = usize::try_from(self.ivars().selected.get())
                .ok()
                .and_then(|i| self.ivars().labels.borrow().get(i).cloned());
            label.map_or(std::ptr::null_mut(), |l| {
                Retained::autorelease_ptr(NSString::from_str(&l))
            })
        }
    }

    impl Segments {
        /// One radio button per segment (made once; frames and values are refreshed).
        #[unsafe(method(accessibilityChildren))]
        fn accessibility_children(&self) -> *mut NSArray<AnyObject> {
            let rects = self.segment_rects(centred(
                self.bounds(),
                self.total_width(),
                SEGMENT_HEIGHT,
            ));
            if self.ivars().children.borrow().is_empty() {
                let mtm = self.mtm();
                let made: Vec<_> = (0..rects.len())
                    .map(|i| SegmentElement::new(mtm, self, i))
                    .collect();
                *self.ivars().children.borrow_mut() = made;
            }
            let kids = self.ivars().children.borrow();
            for (k, r) in kids.iter().zip(&rects) {
                k.setAccessibilityFrameInParentSpace(*r);
            }
            let refs: Vec<&AnyObject> = kids.iter().map(|k| &***k as &AnyObject).collect();
            Retained::autorelease_ptr(NSArray::from_slice(&refs))
        }

        #[unsafe(method(accessibilityPerformIncrement))]
        fn accessibility_perform_increment(&self) -> bool {
            self.step(1)
        }

        #[unsafe(method(accessibilityPerformDecrement))]
        fn accessibility_perform_decrement(&self) -> bool {
            self.step(-1)
        }
    }

    unsafe impl NSObjectProtocol for Segments {}
);

impl Segments {
    pub(super) fn new(mtm: MainThreadMarker, labels: &[&str]) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(SegIvars {
            labels: RefCell::new(labels.iter().map(|s| (*s).to_owned()).collect()),
            selected: Cell::new(0),
            children: RefCell::new(Vec::new()),
        });
        // SAFETY: `init` of the superclass on a freshly allocated object.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.setTranslatesAutoresizingMaskIntoConstraints(false);
        this
    }

    /// `NSSegmentedControl`'s `selectedSegment`.
    pub(super) fn selected_segment(&self) -> isize {
        self.ivars().selected.get()
    }

    /// `NSSegmentedControl`'s `setSelectedSegment:`; no action is sent.
    pub(super) fn set_selected_segment(&self, i: isize) {
        self.ivars().selected.set(i);
        let v: &NSView = self;
        v.setNeedsDisplay(true);
    }

    /// A user choice of segment `i`: selects, tells assistive technology and sends the action.
    /// Nothing happens when the control is disabled or `i` is already selected.
    fn choose(&self, i: isize) {
        let n = self.ivars().labels.borrow().len().cast_signed();
        if self.isEnabled() && (0..n).contains(&i) && i != self.ivars().selected.get() {
            self.set_selected_segment(i);
            post_value_changed(self);
            send_action(self);
        }
    }

    /// Moves the selection by `delta`, stopping at the ends; whether it moved or could.
    fn step(&self, delta: isize) -> bool {
        let last = self.ivars().labels.borrow().len().cast_signed() - 1;
        let next = (self.ivars().selected.get() + delta).clamp(0, last.max(0));
        let enabled = self.isEnabled();
        self.choose(next);
        enabled
    }

    /// The rect of segment `i` in the control's own coordinates (hit testing, tests).
    #[cfg(debug_assertions)]
    pub(super) fn segment_rect(&self, i: usize) -> Option<NSRect> {
        let track = centred(self.bounds(), self.total_width(), SEGMENT_HEIGHT);
        self.segment_rects(track).get(i).copied()
    }

    fn widths(&self) -> Vec<f64> {
        let font = super::build::ui_font(12.0, false);
        let attrs = text_attrs(&font, &srgb(palette::INK, 1.0));
        self.ivars()
            .labels
            .borrow()
            .iter()
            .map(|l| {
                // SAFETY: `attrs` holds the font and colour objects AppKit expects.
                let w = unsafe { NSString::from_str(l).sizeWithAttributes(Some(&attrs)) }.width;
                w.ceil() + 2.0 * SEGMENT_PAD
            })
            .collect()
    }

    fn total_width(&self) -> f64 {
        self.widths().iter().sum()
    }

    fn segment_rects(&self, track: NSRect) -> Vec<NSRect> {
        let mut x = track.origin.x;
        self.widths()
            .into_iter()
            .map(|w| {
                let r = NSRect::new(
                    NSPoint::new(x, track.origin.y),
                    NSSize::new(w, track.size.height),
                );
                x += w;
                r
            })
            .collect()
    }
}

pub(super) struct ElementIvars {
    owner: Weak<Segments>,
    index: usize,
}

define_class!(
    // SAFETY: `NSAccessibilityElement` allows subclassing; the overrides keep the superclass
    // signatures and the ivars hold a weak reference to the control.
    #[unsafe(super(NSAccessibilityElement))]
    #[thread_kind = MainThreadOnly]
    #[name = "InktermSegmentElement"]
    #[ivars = ElementIvars]
    pub(super) struct SegmentElement;

    impl SegmentElement {
        /// 1 when this is the selected segment, else 0.
        #[unsafe(method(accessibilityValue))]
        fn accessibility_value(&self) -> *mut NSNumber {
            let on = self.owner().is_some_and(|o| {
                o.ivars().selected.get() == self.ivars().index.cast_signed()
            });
            Retained::autorelease_ptr(NSNumber::new_i32(i32::from(on)))
        }

        /// Pressing the radio button chooses its segment.
        #[unsafe(method(accessibilityPerformPress))]
        fn accessibility_perform_press(&self) -> bool {
            match self.owner() {
                Some(o) if o.isEnabled() => {
                    o.choose(self.ivars().index.cast_signed());
                    true
                }
                _ => false,
            }
        }
    }

    unsafe impl NSObjectProtocol for SegmentElement {}
);

impl SegmentElement {
    fn new(mtm: MainThreadMarker, owner: &Segments, index: usize) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(ElementIvars {
            owner: Weak::from_retained(&owner.retain()),
            index,
        });
        // SAFETY: `init` of the superclass on a freshly allocated object.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let label = owner
            .ivars()
            .labels
            .borrow()
            .get(index)
            .cloned()
            .unwrap_or_default();
        // SAFETY: an immutable AppKit constant.
        this.setAccessibilityRole(Some(unsafe { NSAccessibilityRadioButtonRole }));
        this.setAccessibilityLabel(Some(&NSString::from_str(&label)));
        let parent: &AnyObject = owner;
        // SAFETY: the parent is the live control that owns this element.
        unsafe { this.setAccessibilityParent(Some(parent)) };
        this
    }

    fn owner(&self) -> Option<Retained<Segments>> {
        self.ivars().owner.load()
    }
}
