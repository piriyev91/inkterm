//! The Objective-C classes of the Settings window: the one action target, the custom-drawn
//! sidebar and chip buttons, and a flipped document view. `unsafe` only for the class
//! definitions (each with its SAFETY note) and the AppKit string drawing.

use std::cell::{Cell, RefCell};
use std::rc::Weak;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, Message as _, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSApplication, NSBezierPath, NSButton, NSColor, NSControl, NSEvent, NSFocusRingType, NSFont,
    NSFontAttributeName, NSForegroundColorAttributeName, NSStringDrawing as _, NSView,
};
use objc2_foundation::{NSDictionary, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

use super::Inner;

/// What a [`DrawnButton`] draws.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Look {
    /// A sidebar item: the title, filled with ink when selected.
    Section { selected: bool },
    /// A colour chip: a filled circle, ringed when selected. `None`: the "Custom" chip.
    Chip {
        rgb: Option<(u8, u8, u8)>,
        selected: bool,
    },
}

pub(super) struct ButtonIvars {
    pub(super) look: Cell<Look>,
    pub(super) title: RefCell<String>,
}

pub(super) fn srgb((r, g, b): (u8, u8, u8), alpha: f64) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(
        f64::from(r) / 255.0,
        f64::from(g) / 255.0,
        f64::from(b) / 255.0,
        alpha,
    )
}

define_class!(
    // SAFETY: `NSButton` has no subclassing requirements; the overrides keep the superclass
    // signatures and the ivars are plain Rust values.
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    #[name = "InktermDrawnButton"]
    #[ivars = ButtonIvars]
    pub(super) struct DrawnButton;

    impl DrawnButton {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            self.paint();
        }

        /// `accessibilitySelected` for the sidebar items and the chips.
        #[unsafe(method(isAccessibilitySelected))]
        fn a11y_selected(&self) -> bool {
            match self.ivars().look.get() {
                Look::Section { selected } | Look::Chip { selected, .. } => selected,
            }
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        /// Up and Down in the sidebar change the section (FR-SET-1).
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let step = match (self.ivars().look.get(), event.keyCode()) {
                (Look::Section { .. }, 126) => Some(sel!(sectionPrev:)),
                (Look::Section { .. }, 125) => Some(sel!(sectionNext:)),
                _ => None,
            };
            match step {
                Some(action) => {
                    let mtm = self.mtm();
                    let app = NSApplication::sharedApplication(mtm);
                    // SAFETY: `action` is implemented by the target set on every section
                    // button; sender and target are live objects.
                    unsafe {
                        app.sendAction_to_from(action, self.target().as_deref(), Some(self));
                    }
                }
                None => {
                    // SAFETY: the superclass implementation, same arguments.
                    unsafe { msg_send![super(self), keyDown: event] }
                }
            }
        }
    }

    unsafe impl NSObjectProtocol for DrawnButton {}
);

impl DrawnButton {
    pub(super) fn new(mtm: MainThreadMarker, look: Look, title: &str) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(ButtonIvars {
            look: Cell::new(look),
            title: RefCell::new(title.to_owned()),
        });
        // SAFETY: `init` of the superclass on a freshly allocated object.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.setBordered(false);
        // The selection fill is the focus: AppKit's blue ring around a sidebar item looks like a
        // stray frame around the selected row and reports to the owner as a bug.
        this.setFocusRingType(NSFocusRingType::None);
        this.setTitle(&NSString::from_str(title));
        this
    }

    pub(super) fn set_look(&self, look: Look) {
        self.ivars().look.set(look);
        let view: &NSView = self;
        view.setNeedsDisplay(true);
    }

    fn paint(&self) {
        let b = self.bounds();
        match self.ivars().look.get() {
            Look::Section { selected } => {
                let ink = super::logic::palette::INK;
                if selected {
                    srgb(ink, 1.0).setFill();
                    let r = NSRect::new(
                        NSPoint::new(b.origin.x + 8.0, b.origin.y + 2.0),
                        NSSize::new(b.size.width - 16.0, b.size.height - 4.0),
                    );
                    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(r, 8.0, 8.0).fill();
                }
                let fg = if selected {
                    super::logic::palette::SELECTED_TEXT
                } else {
                    ink
                };
                let font = super::build::ui_font(13.0, selected);
                draw_text(&self.ivars().title.borrow(), &font, &srgb(fg, 1.0), b);
            }
            Look::Chip { rgb, selected } => {
                let d = b.size.width.min(b.size.height) - 8.0;
                let r = NSRect::new(
                    NSPoint::new(
                        b.origin.x + (b.size.width - d) / 2.0,
                        b.origin.y + (b.size.height - d) / 2.0,
                    ),
                    NSSize::new(d, d),
                );
                let oval = NSBezierPath::bezierPathWithOvalInRect(r);
                if let Some(c) = rgb {
                    srgb(c, 1.0).setFill();
                    oval.fill();
                    srgb(super::logic::palette::SECONDARY, 0.5).setStroke();
                } else {
                    {
                        srgb(super::logic::palette::PAPER, 1.0).setFill();
                        oval.fill();
                        srgb(super::logic::palette::SECONDARY, 1.0).setStroke();
                        // A plus: "Custom".
                        let plus = NSBezierPath::bezierPath();
                        let (cx, cy) = (r.origin.x + d / 2.0, r.origin.y + d / 2.0);
                        plus.moveToPoint(NSPoint::new(cx - d / 4.0, cy));
                        plus.lineToPoint(NSPoint::new(cx + d / 4.0, cy));
                        plus.moveToPoint(NSPoint::new(cx, cy - d / 4.0));
                        plus.lineToPoint(NSPoint::new(cx, cy + d / 4.0));
                        plus.setLineWidth(1.5);
                        plus.stroke();
                    }
                }
                oval.setLineWidth(1.0);
                oval.stroke();
                if selected {
                    let ring = NSRect::new(
                        NSPoint::new(r.origin.x - 3.0, r.origin.y - 3.0),
                        NSSize::new(d + 6.0, d + 6.0),
                    );
                    let p = NSBezierPath::bezierPathWithOvalInRect(ring);
                    srgb(super::logic::palette::ACCENT, 1.0).setStroke();
                    p.setLineWidth(2.0);
                    p.stroke();
                }
            }
        }
    }
}

/// The attribute dictionary for drawing `text` in `font` and `colour`.
pub(super) fn text_attrs(
    font: &NSFont,
    colour: &NSColor,
) -> Retained<NSDictionary<NSString, AnyObject>> {
    // SAFETY: AppKit's own attribute-name constants, read on the main thread.
    let (font_key, colour_key) = unsafe { (NSFontAttributeName, NSForegroundColorAttributeName) };
    NSDictionary::from_retained_objects(
        &[font_key, colour_key],
        &[
            Retained::into_super(Retained::into_super(font.retain())),
            Retained::into_super(Retained::into_super(colour.retain())),
        ],
    )
}

/// Draws `text` in `bounds`: left-aligned with `left` points of inset, or centred when `left`
/// is `None`; always vertically centred.
pub(super) fn draw_text_in(
    text: &str,
    font: &NSFont,
    colour: &NSColor,
    bounds: NSRect,
    left: Option<f64>,
) {
    let s = NSString::from_str(text);
    let attrs = text_attrs(font, colour);
    // SAFETY: `attrs` maps NSString keys to the font and colour objects AppKit expects.
    let size = unsafe { s.sizeWithAttributes(Some(&attrs)) };
    let x = match left {
        Some(l) => bounds.origin.x + l,
        None => bounds.origin.x + (bounds.size.width - size.width) / 2.0,
    };
    let at = NSPoint::new(
        x,
        bounds.origin.y + (bounds.size.height - size.height) / 2.0,
    );
    // SAFETY: same attributes, drawn into the current graphics context of `drawRect:`.
    unsafe { s.drawAtPoint_withAttributes(at, Some(&attrs)) };
}

fn draw_text(text: &str, font: &NSFont, colour: &NSColor, bounds: NSRect) {
    draw_text_in(text, font, colour, bounds, Some(18.0));
}

define_class!(
    // SAFETY: `NSView` has no subclassing requirements; `isFlipped` keeps its signature.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "InktermFlippedView"]
    pub(super) struct FlippedView;

    impl FlippedView {
        /// Rows start at the top of the scroll view.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }

    unsafe impl NSObjectProtocol for FlippedView {}
);

impl FlippedView {
    pub(super) fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(());
        // SAFETY: `init` of the superclass on a freshly allocated object.
        unsafe { msg_send![super(this), init] }
    }
}

pub(super) struct TargetIvars {
    pub(super) owner: Weak<Inner>,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements; the methods are plain actions and
    // the ivars hold a `Weak` of the window state (main thread only).
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "InktermSettingsTarget"]
    #[ivars = TargetIvars]
    pub(super) struct Target;

    impl Target {
        #[unsafe(method(rowChanged:))]
        fn row_changed(&self, sender: &NSControl) {
            self.with(|i| i.row_changed(sender));
        }

        #[unsafe(method(swatchPicked:))]
        fn swatch_picked(&self, sender: &NSControl) {
            self.with(|i| i.swatch_picked(sender));
        }

        #[unsafe(method(customColour:))]
        fn custom_colour(&self, sender: Option<&AnyObject>) {
            self.with(|i| i.custom_colour_changed(sender));
        }

        #[unsafe(method(defaultPressed:))]
        fn default_pressed(&self, sender: &NSControl) {
            self.with(|i| i.default_pressed(sender));
        }

        #[unsafe(method(buttonPressed:))]
        fn button_pressed(&self, sender: &NSControl) {
            self.with(|i| i.button_pressed(sender));
        }

        #[unsafe(method(recorderPressed:))]
        fn recorder_pressed(&self, sender: &NSControl) {
            self.with(|i| i.recorder_pressed(sender));
        }

        #[unsafe(method(revertPressed:))]
        fn revert_pressed(&self, _sender: Option<&AnyObject>) {
            self.with(Inner::revert_pressed);
        }

        #[unsafe(method(openConfig:))]
        fn open_config(&self, _sender: Option<&AnyObject>) {
            self.with(Inner::open_config);
        }

        #[unsafe(method(sectionPicked:))]
        fn section_picked(&self, sender: &NSControl) {
            self.with(|i| i.section_picked(sender));
        }

        #[unsafe(method(sectionPrev:))]
        fn section_prev(&self, _sender: Option<&AnyObject>) {
            self.with(|i| i.step_section(-1));
        }

        #[unsafe(method(sectionNext:))]
        fn section_next(&self, _sender: Option<&AnyObject>) {
            self.with(|i| i.step_section(1));
        }

        /// The trailing flush of a drag that stopped moving (FR-SET-4).
        #[unsafe(method(flushPending:))]
        fn flush_pending(&self, _sender: Option<&AnyObject>) {
            self.with(Inner::flush_pending);
        }
    }

    unsafe impl NSObjectProtocol for Target {}
);

impl Target {
    pub(super) fn new(mtm: MainThreadMarker, owner: Weak<Inner>) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(TargetIvars { owner });
        // SAFETY: `init` of the superclass on a freshly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    fn with(&self, f: impl FnOnce(&Inner)) {
        if let Some(inner) = self.ivars().owner.upgrade() {
            f(&inner);
        }
    }
}
