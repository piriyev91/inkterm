//! The window of a gateway's or a host's form (FR-HOST-2, FR-HOST-3): native AppKit in the paper
//! look of the Settings window. It shows what `hosts::form` says and reports what the person does;
//! it decides nothing itself.
//!
//! `unsafe` only for AppKit calls that need it, each with its SAFETY note.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::{Rc, Weak};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, Message as _, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSAlert, NSAlertSecondButtonReturn, NSAlertStyle, NSAppearance, NSAppearanceCustomization as _,
    NSAppearanceNameAqua, NSBackingStoreType, NSBox, NSButton, NSControl,
    NSControlTextEditingDelegate, NSLayoutAttribute, NSLayoutConstraintOrientation, NSPopUpButton,
    NSSecureTextField, NSStackView, NSTextAlignment, NSTextField, NSTextFieldDelegate, NSView,
    NSWindow, NSWindowDelegate, NSWindowStyleMask,
};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

use super::build::{
    accessible, filled_box, label, mono_font, pin, size_constraint, stack, ui_font, v, wrapping,
};
use super::classes::srgb;
use super::logic::palette;
use crate::hosts::form::{Act, Field, Input, Key, Values};

const LABEL_W: f64 = 104.0;
const FIELD_W: f64 = 250.0;
const PAD: f64 = 20.0;
const WIDTH: f64 = LABEL_W + 10.0 + FIELD_W;
/// An error: dark enough for text on the paper.
const ERROR: (u8, u8, u8) = (0x8C, 0x1D, 0x18);

thread_local! {
    /// The form's `NSWindow` address (0 = none): the key-window test of the menu.
    static WINDOW_PTR: Cell<usize> = const { Cell::new(0) };
}

/// Whether `w` is the open form.
pub(crate) fn is_host_form(w: &NSWindow) -> bool {
    let p = WINDOW_PTR.with(Cell::get);
    p != 0 && p == std::ptr::from_ref(w) as usize
}

struct TargetIvars {
    owner: Weak<Inner>,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements; the methods are plain actions and
    // delegate calls, and the ivars hold a `Weak` of the window state (main thread only).
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "InktermHostFormTarget"]
    #[ivars = TargetIvars]
    struct Target;

    impl Target {
        #[unsafe(method(picked:))]
        fn picked(&self, _sender: &NSControl) {
            self.post(Act::Changed);
        }

        #[unsafe(method(savePressed:))]
        fn save_pressed(&self, _sender: &NSControl) {
            self.post(Act::Save);
        }

        #[unsafe(method(connectPressed:))]
        fn connect_pressed(&self, _sender: &NSControl) {
            self.post(Act::Connect);
        }

        #[unsafe(method(deletePressed:))]
        fn delete_pressed(&self, _sender: &NSControl) {
            self.post(Act::Delete);
        }

        #[unsafe(method(cancelPressed:))]
        fn cancel_pressed(&self, _sender: &NSControl) {
            self.post(Act::Cancel);
        }
    }

    unsafe impl NSObjectProtocol for Target {}

    unsafe impl NSControlTextEditingDelegate for Target {
        #[unsafe(method(controlTextDidChange:))]
        fn text_changed(&self, _n: &NSNotification) {
            self.post(Act::Changed);
        }
    }

    unsafe impl NSTextFieldDelegate for Target {}

    unsafe impl NSWindowDelegate for Target {
        #[unsafe(method(windowWillClose:))]
        fn will_close(&self, _n: &NSNotification) {
            self.post(Act::Cancel);
        }
    }
);

impl Target {
    fn new(mtm: MainThreadMarker, owner: Weak<Inner>) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(TargetIvars { owner });
        // SAFETY: `init` of the superclass on a freshly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    fn post(&self, act: Act) {
        if let Some(i) = self.ivars().owner.upgrade() {
            (i.post)(act);
        }
    }
}

enum Control {
    Text(Retained<NSTextField>),
    Pick(Retained<NSPopUpButton>, Vec<String>),
}

struct RowUi {
    key: Key,
    root: Retained<NSStackView>,
    control: Control,
    note: Retained<NSTextField>,
}

struct Ui {
    content: Retained<NSBox>,
    column: Retained<NSStackView>,
    rows: Vec<RowUi>,
    way: Retained<NSTextField>,
    error: Retained<NSTextField>,
    buttons: Vec<Retained<NSButton>>,
}

struct Inner {
    mtm: MainThreadMarker,
    window: Retained<NSWindow>,
    target: OnceCell<Retained<Target>>,
    ui: OnceCell<Ui>,
    post: Box<dyn Fn(Act)>,
}

/// What the window is built from.
pub(crate) struct Spec {
    pub(crate) title: &'static str,
    pub(crate) fields: Vec<Field>,
    /// The entry is in the file: it can be deleted.
    pub(crate) delete: bool,
    /// The form has **Connect**.
    pub(crate) connect: bool,
}

/// What the rows show now.
pub(crate) struct Shown {
    pub(crate) key: Key,
    pub(crate) on: bool,
    pub(crate) note: Option<&'static str>,
    pub(crate) hint: String,
}

/// The open window. Dropping it closes it.
pub(crate) struct FormWindow {
    inner: Rc<Inner>,
}

impl FormWindow {
    /// Builds the window (not shown).
    pub(crate) fn new(mtm: MainThreadMarker, spec: &Spec, post: Box<dyn Fn(Act)>) -> Self {
        let rect = NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(WIDTH + 2.0 * PAD, 400.0),
        );
        // SAFETY: a plain window, created on the main thread with a valid rect and style.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                mtm.alloc(),
                rect,
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: `Retained` owns the window; closing must not release it once more.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str(spec.title));
        window.setTitlebarAppearsTransparent(true);
        window.setBackgroundColor(Some(&srgb(palette::PAPER, 1.0)));
        window.setAutorecalculatesKeyViewLoop(true);
        // The paper look in both system appearances, as the Settings window.
        // SAFETY: AppKit's appearance-name constant.
        let aqua = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua });
        window.setAppearance(aqua.as_deref());
        let inner = Rc::new(Inner {
            mtm,
            window,
            target: OnceCell::new(),
            ui: OnceCell::new(),
            post,
        });
        let target = Target::new(mtm, Rc::downgrade(&inner));
        inner
            .window
            .setDelegate(Some(ProtocolObject::from_ref(&*target)));
        let ui = build(mtm, spec, &target);
        inner.window.setContentView(Some(&ui.content));
        let _ = inner.target.set(target);
        let _ = inner.ui.set(ui);
        WINDOW_PTR.with(|p| p.set(Retained::as_ptr(&inner.window) as usize));
        Self { inner }
    }

    fn rows(&self) -> &[RowUi] {
        self.inner.ui.get().map_or(&[], |u| &u.rows)
    }

    /// Fills the fields in; the password stays as it is.
    pub(crate) fn set_values(&self, values: &Values) {
        for row in self.rows() {
            let value = values.get(&row.key).map_or("", String::as_str);
            match &row.control {
                Control::Text(_) if row.key == Key::Password => {}
                Control::Text(f) => {
                    // The same text again would move the insertion point.
                    if f.stringValue().to_string() != value {
                        f.setStringValue(&NSString::from_str(value));
                    }
                }
                Control::Pick(p, codes) => {
                    let at = codes.iter().position(|c| c == value).unwrap_or(0);
                    p.selectItemAtIndex(isize::try_from(at).unwrap_or(0));
                }
            }
        }
    }

    /// The fields as they are, without the password.
    pub(crate) fn values(&self) -> Values {
        self.rows()
            .iter()
            .filter(|r| r.key != Key::Password)
            .map(|r| {
                let value = match &r.control {
                    Control::Text(f) => f.stringValue().to_string(),
                    Control::Pick(p, codes) => usize::try_from(p.indexOfSelectedItem())
                        .ok()
                        .and_then(|i| codes.get(i).cloned())
                        .unwrap_or_default(),
                };
                (r.key, value)
            })
            .collect()
    }

    /// The typed password. The caller clears it.
    pub(crate) fn password(&self) -> String {
        self.field(Key::Password)
            .map_or_else(String::new, |f| f.stringValue().to_string())
    }

    fn field(&self, key: Key) -> Option<&NSTextField> {
        self.rows().iter().find_map(|r| match &r.control {
            Control::Text(f) if r.key == key => Some(&**f),
            _ => None,
        })
    }

    /// Shows the rows as `rows` says, and the way of a host.
    pub(crate) fn show_rows(&self, rows: &[Shown], way: Option<&str>) {
        for (ui, s) in self.rows().iter().zip(rows) {
            debug_assert_eq!(ui.key, s.key);
            ui.root.setHidden(!s.on);
            set_line(&ui.note, s.note);
            if let Control::Text(f) = &ui.control {
                f.setPlaceholderString(Some(&NSString::from_str(&s.hint)));
            }
        }
        if let Some(ui) = self.inner.ui.get() {
            set_line(&ui.way, way);
        }
        self.fit();
    }

    /// Shows `text` over the buttons and puts the keys on the field it is about.
    pub(crate) fn set_error(&self, text: Option<&str>, key: Option<Key>) {
        if let Some(ui) = self.inner.ui.get() {
            set_line(&ui.error, text);
        }
        if let Some(f) = key.and_then(|k| self.field(k)) {
            self.inner.window.makeFirstResponder(Some(f));
        }
        self.fit();
    }

    /// While the helper works nothing can be pressed.
    pub(crate) fn set_busy(&self, busy: bool) {
        for b in self.inner.ui.get().iter().flat_map(|u| &u.buttons) {
            b.setEnabled(!busy);
        }
    }

    /// The window takes the height of its rows; its upper edge stays.
    fn fit(&self) {
        let Some(ui) = self.inner.ui.get() else {
            return;
        };
        ui.content.layoutSubtreeIfNeeded();
        let h = ui.column.fittingSize().height;
        let w = &self.inner.window;
        let frame = w.frame();
        let top = NSPoint::new(frame.origin.x, frame.origin.y + frame.size.height);
        w.setContentSize(NSSize::new(WIDTH + 2.0 * PAD, h));
        w.setFrameTopLeftPoint(top);
    }

    /// Brings the window to the front, in the middle of the screen, on its first field.
    pub(crate) fn show(&self) {
        let w = &self.inner.window;
        if !w.isVisible() {
            w.center();
            if let Some(Control::Text(f)) = self.rows().first().map(|r| &r.control) {
                w.setInitialFirstResponder(Some(f));
            }
        }
        w.makeKeyAndOrderFront(None);
    }

    /// Whether the keys go to this window.
    pub(crate) fn is_key(&self) -> bool {
        self.inner.window.isKeyWindow()
    }

    /// Closes it as its close button does.
    pub(crate) fn close(&self) {
        self.inner.window.performClose(None);
    }

    /// Asks `question` on the window; **Delete** posts [`Act::DeleteNow`]. Cancel is the default.
    pub(crate) fn ask_delete(&self, question: &str, detail: &str) {
        let alert = NSAlert::new(self.inner.mtm);
        alert.setAlertStyle(NSAlertStyle::Warning);
        alert.setMessageText(&NSString::from_str(question));
        alert.setInformativeText(&NSString::from_str(detail));
        let cancel = alert.addButtonWithTitle(&NSString::from_str("Cancel"));
        cancel.setKeyEquivalent(&NSString::from_str("\r"));
        let delete = alert.addButtonWithTitle(&NSString::from_str("Delete"));
        delete.setKeyEquivalent(&NSString::from_str(""));
        let owner = RefCell::new(Some(Rc::downgrade(&self.inner)));
        let block = RcBlock::new(move |response: objc2_app_kit::NSModalResponse| {
            if response == NSAlertSecondButtonReturn
                && let Some(i) = owner.borrow_mut().take().and_then(|w| w.upgrade())
            {
                (i.post)(Act::DeleteNow);
            }
        });
        alert.beginSheetModalForWindow_completionHandler(&self.inner.window, Some(&block));
    }

    /// Types `text` into the field of `key` (a scripted run).
    #[cfg(feature = "e2e-hooks")]
    pub(crate) fn fill(&self, key: Key, text: &str) {
        if let Some(f) = self.field(key) {
            f.setStringValue(&NSString::from_str(text));
        }
    }

    /// The window's content as a PNG.
    #[cfg(all(feature = "e2e-hooks", debug_assertions))]
    pub(crate) fn png(&self) -> Result<Vec<u8>, String> {
        let ui = self.inner.ui.get().ok_or("no views")?;
        ui.content.layoutSubtreeIfNeeded();
        super::selftest::png(&ui.content, 2.0)
    }
}

impl Drop for FormWindow {
    fn drop(&mut self) {
        // The password does not stay in a view that waits for its release.
        if let Some(f) = self.field(Key::Password) {
            f.setStringValue(&NSString::from_str(""));
        }
        WINDOW_PTR.with(|p| p.set(0));
        self.inner.window.setDelegate(None);
        self.inner.window.close();
    }
}

/// Shows `text` in `f`, or takes the line away.
fn set_line(f: &NSTextField, text: Option<&str>) {
    f.setStringValue(&NSString::from_str(text.unwrap_or_default()));
    f.setHidden(text.is_none());
}

fn build(mtm: MainThreadMarker, spec: &Spec, target: &Target) -> Ui {
    let rows: Vec<RowUi> = spec
        .fields
        .iter()
        .map(|f| build_row(mtm, f, target))
        .collect();
    let way = label(mtm, "", &mono_font(12.0, true), palette::INK);
    way.setAlignment(NSTextAlignment::Center);
    size_constraint(&way, Some(WIDTH), None);
    let error = wrapping(mtm, "", &ui_font(12.0, true), ERROR, WIDTH);
    size_constraint(&error, Some(WIDTH), None);
    error.setHidden(true);
    let (line, buttons) = build_buttons(mtm, spec, target);

    let mut views: Vec<&NSView> = rows.iter().map(|r| v(&r.root)).collect();
    views.extend([v(&way), v(&error), v(&line)]);
    let column = stack(mtm, &views, true, 11.0);
    column.setAlignment(NSLayoutAttribute::Leading);
    column.setCustomSpacing_afterView(18.0, &error);
    column.setEdgeInsets(objc2_foundation::NSEdgeInsets {
        top: 12.0,
        left: PAD,
        bottom: PAD,
        right: PAD,
    });
    let content = filled_box(mtm, palette::PAPER, 1.0);
    content.setContentView(Some(v(&column)));
    pin(&column, &content, (0.0, 0.0, 0.0, 0.0));
    Ui {
        content,
        column,
        rows,
        way,
        error,
        buttons,
    }
}

fn build_row(mtm: MainThreadMarker, f: &Field, target: &Target) -> RowUi {
    let name = label(mtm, f.label, &ui_font(13.0, false), palette::INK);
    size_constraint(&name, Some(LABEL_W), None);
    let control = match &f.input {
        Input::Pick(options) => {
            let p = NSPopUpButton::initWithFrame_pullsDown(
                mtm.alloc(),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(FIELD_W, 26.0)),
                false,
            );
            // Item by item: `addItemWithTitle` would drop one of two gateways of one name.
            if let Some(menu) = p.menu() {
                for (_, title) in options {
                    let item = objc2_app_kit::NSMenuItem::new(mtm);
                    item.setTitle(&NSString::from_str(title));
                    menu.addItem(&item);
                }
            }
            p.setFont(Some(&mono_font(13.0, false)));
            // SAFETY: `picked:` is implemented by `Target`, which the window state owns for as
            // long as the control exists.
            unsafe {
                p.setTarget(Some(target));
                p.setAction(Some(sel!(picked:)));
            }
            let codes = options.iter().map(|(c, _)| c.clone()).collect();
            Control::Pick(p, codes)
        }
        Input::Text | Input::Secret => {
            let t: Retained<NSTextField> = if f.input == Input::Secret {
                Retained::into_super(NSSecureTextField::new(mtm))
            } else {
                NSTextField::textFieldWithString(&NSString::from_str(""), mtm)
            };
            t.setFont(Some(&mono_font(13.0, false)));
            t.setTextColor(Some(&srgb(palette::INK, 1.0)));
            // SAFETY: the delegate is owned by the window state, which outlives the field.
            unsafe { t.setDelegate(Some(ProtocolObject::from_ref(target))) };
            Control::Text(t)
        }
    };
    let view: Retained<NSView> = match &control {
        Control::Text(t) => v(t).retain(),
        Control::Pick(p, _) => v(p).retain(),
    };
    size_constraint(&view, Some(FIELD_W), None);
    accessible(&view, f.label, "");
    let note = wrapping(mtm, "", &ui_font(11.0, false), palette::SECONDARY, FIELD_W);
    size_constraint(&note, Some(FIELD_W), None);
    let right = stack(mtm, &[&view, v(&note)], true, 3.0);
    right.setAlignment(NSLayoutAttribute::Leading);
    let root = stack(mtm, &[v(&name), v(&right)], false, 10.0);
    root.setAlignment(NSLayoutAttribute::FirstBaseline);
    RowUi {
        key: f.key,
        root,
        control,
        note,
    }
}

/// Delete at the left; Cancel, Save and Connect at the right, the last one on Return.
fn build_buttons(
    mtm: MainThreadMarker,
    spec: &Spec,
    target: &Target,
) -> (Retained<NSStackView>, Vec<Retained<NSButton>>) {
    let button = |title: &str, action, key: &str| {
        // SAFETY: `target` implements every action used here; the window state owns it for as
        // long as the button exists.
        let b = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(title),
                Some(target),
                Some(action),
                mtm,
            )
        };
        b.setKeyEquivalent(&NSString::from_str(key));
        if key == "\r" {
            b.setBezelColor(Some(&srgb(palette::ACCENT, 1.0)));
        }
        b
    };
    let mut left = Vec::new();
    if spec.delete {
        left.push(button("Delete...", sel!(deletePressed:), ""));
    }
    let mut right = vec![button("Cancel", sel!(cancelPressed:), "\u{1b}")];
    if spec.connect {
        right.push(button("Save", sel!(savePressed:), ""));
        right.push(button("Connect", sel!(connectPressed:), "\r"));
    } else {
        right.push(button("Save", sel!(savePressed:), "\r"));
    }
    let gap = NSView::new(mtm);
    gap.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
    let mut views: Vec<&NSView> = left.iter().map(|b| v(b)).collect();
    views.push(&gap);
    views.extend(right.iter().map(|b| v(b)));
    let line = stack(mtm, &views, false, 8.0);
    size_constraint(&line, Some(WIDTH), None);
    left.extend(right);
    (line, left)
}

#[cfg(test)]
mod tests {
    use super::super::logic::{contrast, palette};
    use super::ERROR;

    #[test]
    fn the_texts_of_the_form_are_readable() {
        for (fg, bg) in [
            (palette::INK, (0xFF, 0xFF, 0xFF)),
            (palette::INK, palette::PAPER),
            (palette::SECONDARY, palette::PAPER),
            (ERROR, palette::PAPER),
        ] {
            assert!(contrast(fg, bg) >= 4.5, "{fg:?} on {bg:?}");
        }
    }
}
