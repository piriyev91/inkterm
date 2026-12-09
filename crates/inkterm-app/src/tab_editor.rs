//! The inline title editor of a tab (B-008, D-FIX-15): a single-line `NSTextField` laid over the
//! tab label. Its delegate posts how the edit ended to the event loop: Enter commits, Escape and
//! focus loss cancel (AppKit ends the edit with no text movement for those two).

use crate::app::UserEvent;
use objc2::DefinedClass as _;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSTextField, NSView};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString};
use winit::event_loop::EventLoopProxy;
use winit::window::WindowId;

/// `NSReturnTextMovement`: the text field ended its edit on Enter.
const NS_RETURN_TEXT_MOVEMENT: isize = 0x10;

struct Ivars {
    proxy: EventLoopProxy<UserEvent>,
    window: WindowId,
    generation: u64,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements; the class adds one delegate method and
    // its ivars are plain Rust values.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "InktermTabRenameDelegate"]
    #[ivars = Ivars]
    struct RenameDelegate;

    impl RenameDelegate {
        // `controlTextDidEndEditing:` of the field's delegate.
        #[unsafe(method(controlTextDidEndEditing:))]
        fn ended(&self, notification: &AnyObject) {
            let (commit, text) = end_of_edit(notification);
            let iv = self.ivars();
            if iv
                .proxy
                .send_event(UserEvent::TabRenameEnd {
                    window: iv.window,
                    generation: iv.generation,
                    commit,
                    text,
                })
                .is_err()
            {
                tracing::warn!("tab rename: the event loop is gone");
            }
        }
    }
);

impl RenameDelegate {
    fn new(mtm: MainThreadMarker, ivars: Ivars) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(ivars);
        // SAFETY: `init` of the superclass, called once on the freshly allocated object.
        unsafe { msg_send![super(this), init] }
    }
}

/// `(commit, text)` of the end of an edit, read from its `controlTextDidEndEditing:`
/// notification: the field is its object and `NSTextMovement` its user info entry.
fn end_of_edit(notification: &AnyObject) -> (bool, String) {
    // SAFETY: AppKit passes an NSNotification whose object is the NSTextField being edited and
    // whose user info is a dictionary (or nil); every message below is a read-only getter.
    unsafe {
        let field: Option<Retained<AnyObject>> = msg_send![notification, object];
        let text = match field {
            Some(f) => {
                let s: Option<Retained<NSString>> = msg_send![&*f, stringValue];
                s.map(|s| s.to_string()).unwrap_or_default()
            }
            None => String::new(),
        };
        let info: Option<Retained<AnyObject>> = msg_send![notification, userInfo];
        let movement: isize = match info {
            Some(d) => {
                let key = NSString::from_str("NSTextMovement");
                let n: Option<Retained<AnyObject>> = msg_send![&*d, objectForKey: &*key];
                match n {
                    Some(n) => msg_send![&*n, integerValue],
                    None => 0,
                }
            }
            None => 0,
        };
        (movement == NS_RETURN_TEXT_MOVEMENT, text)
    }
}

/// An open title editor: the field in its view and the delegate that reports its end.
pub(crate) struct TabEditor {
    generation: u64,
    field: Retained<NSTextField>,
    // Kept alive for the field's lifetime: NSTextField holds its delegate weakly.
    _delegate: Retained<RenameDelegate>,
}

impl TabEditor {
    /// Opens the editor showing `text` (all selected) over `rect` (view points) in `view`, and
    /// makes it the first responder of the view's window. `None` off the main thread.
    pub(crate) fn open(
        window: WindowId,
        proxy: EventLoopProxy<UserEvent>,
        generation: u64,
        view: &NSView,
        rect: NSRect,
        text: &str,
    ) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let field = make_field(mtm, rect, text);
        let delegate = RenameDelegate::new(
            mtm,
            Ivars {
                proxy,
                window,
                generation,
            },
        );
        // SAFETY: `setDelegate:` with the delegate kept by the returned editor.
        unsafe {
            let _: () = msg_send![&*field, setDelegate: &*delegate];
        }
        view.addSubview(&field);
        // `selectText:` alone starts the edit: it makes the field's editor the first responder
        // and selects the text. A `makeFirstResponder:` before it started a first edit that
        // `selectText:` then ended, and that end cancelled the rename (bugfix-1 D-BF1-30).
        // SAFETY: main-thread AppKit call; `nil` sender selects the whole text.
        unsafe {
            field.selectText(None);
        }
        Some(Self {
            generation,
            field,
            _delegate: delegate,
        })
    }

    /// The generation this editor reports its end with.
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// Removes the field from its view and hands the first responder back to that view, so the
    /// terminal regains the keys. The field stops reporting first (no late end event).
    pub(crate) fn close(self) {
        let window = self.field.window();
        // SAFETY: main-thread AppKit read of the field's parent view.
        let superview = unsafe { self.field.superview() };
        // SAFETY: main-thread AppKit calls on the field this editor owns; `nil` clears the delegate.
        unsafe {
            let _: () = msg_send![&*self.field, setDelegate: None::<&AnyObject>];
        }
        self.field.removeFromSuperview();
        if let (Some(w), Some(v)) = (window, superview) {
            // SAFETY: main-thread AppKit call on the live window; the view is a responder.
            let _: bool = unsafe { msg_send![&*w, makeFirstResponder: &*v] };
        }
    }
}

/// The single-line field of an editor: `text` in full, editable, at `rect` (view points). Its
/// delegate is set by [`TabEditor::open`].
pub(crate) fn make_field(mtm: MainThreadMarker, rect: NSRect, text: &str) -> Retained<NSTextField> {
    let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), rect);
    field.setStringValue(&NSString::from_str(text));
    field.setEditable(true);
    field.setSelectable(true);
    field
}

/// The rect of an editor over a tab label: `x`, `y_top`, `w`, `h` in points with `y_top` from the
/// top of the view; `flipped` says whether the view's y axis runs downwards.
pub(crate) fn editor_rect(
    x: f64,
    y_top: f64,
    w: f64,
    h: f64,
    view_h: f64,
    flipped: bool,
) -> NSRect {
    let y = if flipped { y_top } else { view_h - y_top - h };
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}
