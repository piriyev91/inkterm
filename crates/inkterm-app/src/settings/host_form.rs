//! The window of a login's, a gateway's or a host's form and of a server's question (FR-HOST-2 to
//! FR-HOST-4, FR-HOST-9): native AppKit in the paper look of the Settings window. It shows what
//! `hosts::form` says and reports what the person does; it decides nothing itself.
//!
//! `unsafe` only for AppKit calls that need it, each with its SAFETY note.

use std::cell::{OnceCell, RefCell};
use std::rc::{Rc, Weak};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, Message as _, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSAlert, NSAlertSecondButtonReturn, NSAlertStyle, NSAppearance, NSAppearanceCustomization as _,
    NSAppearanceNameAqua, NSBackingStoreType, NSBox, NSButton, NSControl, NSControlStateValueOff,
    NSControlStateValueOn, NSControlTextEditingDelegate, NSLayoutAttribute, NSLayoutConstraint,
    NSLayoutConstraintOrientation, NSPopUpButton, NSScreen, NSScrollView, NSSecureTextField,
    NSStackView, NSTextField, NSTextFieldDelegate, NSView, NSWindow, NSWindowDelegate,
    NSWindowStyleMask,
};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

use super::build::{
    accessible, filled_box, label, mono_font, pin, size_constraint, stack, ui_font, v, wrapping,
};
use super::classes::{FlippedView, srgb};
use super::logic::palette;
use super::widgets::Segments;
use crate::hosts::form::{Act, Field, Input, Key, Look, Values};

const LABEL_W: f64 = 92.0;
const FIELD_W: f64 = 318.0;
/// The room between a card's edge and its rows.
const CARD_PAD: f64 = 12.0;
const PAD: f64 = 20.0;
const WIDTH: f64 = LABEL_W + 10.0 + FIELD_W;
/// An error: dark enough for text on the paper.
const ERROR: (u8, u8, u8) = (0x8C, 0x1D, 0x18);

thread_local! {
    /// The `NSWindow` addresses of the open form and question: the key-window test of the menu.
    static WINDOWS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

/// Whether `w` is the open form or a server's question.
pub(crate) fn is_host_form(w: &NSWindow) -> bool {
    WINDOWS.with(|p| p.borrow().contains(&(std::ptr::from_ref(w) as usize)))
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

        #[unsafe(method(rowPressed:))]
        fn row_pressed(&self, sender: &NSControl) {
            self.press(sender.tag());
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

    /// The button of row `at`.
    fn press(&self, at: isize) {
        let Some(i) = self.ivars().owner.upgrade() else {
            return;
        };
        let key = i.ui.get().and_then(|ui| {
            let row = ui.rows.get(usize::try_from(at).ok()?)?;
            Some(row.key)
        });
        if let Some(key) = key {
            (i.post)(Act::Press(key));
        }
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
    Segments(Retained<Segments>, Vec<String>),
    /// A title with its **Remove**.
    Title(Retained<NSTextField>, Retained<NSButton>),
    Button(Retained<NSButton>),
    Check(Retained<NSButton>),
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
    doc: Retained<FlippedView>,
    /// The height of the part that scrolls.
    height: Retained<NSLayoutConstraint>,
    foot: Retained<NSStackView>,
    rows: Vec<RowUi>,
    /// The boxes of the servers, each with the key of its title.
    cards: Vec<(Key, Retained<NSBox>)>,
    summary: Retained<NSTextField>,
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
    pub(crate) title: String,
    /// The lines over the fields.
    pub(crate) intro: Vec<String>,
    pub(crate) fields: Vec<Field>,
    /// The name of the button that saves.
    pub(crate) save: &'static str,
    /// The entry is in the file: it can be deleted.
    pub(crate) delete: bool,
    /// The form has **Connect**.
    pub(crate) connect: bool,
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
        window.setTitle(&NSString::from_str(&spec.title));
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
        let address = Retained::as_ptr(&inner.window) as usize;
        WINDOWS.with(|p| p.borrow_mut().push(address));
        Self { inner }
    }

    fn rows(&self) -> &[RowUi] {
        self.inner.ui.get().map_or(&[], |u| &u.rows)
    }

    /// Fills the fields in; a secret stays as it is.
    pub(crate) fn set_values(&self, values: &Values) {
        let place = |codes: &[String], value: &str| {
            let at = codes.iter().position(|c| c == value).unwrap_or(0);
            isize::try_from(at).unwrap_or(0)
        };
        for row in self.rows() {
            let value = values.get(&row.key).map_or("", String::as_str);
            match &row.control {
                Control::Text(f) if !is_secret(row.key) => {
                    // The same text again would move the insertion point.
                    if f.stringValue().to_string() != value {
                        f.setStringValue(&NSString::from_str(value));
                    }
                }
                Control::Pick(p, codes) => p.selectItemAtIndex(place(codes, value)),
                Control::Segments(c, codes) => c.set_selected_segment(place(codes, value)),
                Control::Check(b) => b.setState(if value.is_empty() {
                    NSControlStateValueOff
                } else {
                    NSControlStateValueOn
                }),
                Control::Text(_) | Control::Title(..) | Control::Button(_) => {}
            }
        }
    }

    /// The fields as they are, without the secrets.
    pub(crate) fn values(&self) -> Values {
        let code = |codes: &[String], at: isize| {
            let at = usize::try_from(at).ok();
            at.and_then(|i| codes.get(i).cloned()).unwrap_or_default()
        };
        self.rows()
            .iter()
            .filter(|r| !is_secret(r.key))
            .filter_map(|r| {
                let value = match &r.control {
                    Control::Text(f) => f.stringValue().to_string(),
                    Control::Pick(p, codes) => code(codes, p.indexOfSelectedItem()),
                    Control::Segments(c, codes) => code(codes, c.selected_segment()),
                    Control::Check(b) if b.state() == NSControlStateValueOn => "yes".to_owned(),
                    Control::Check(_) => String::new(),
                    Control::Title(..) | Control::Button(_) => return None,
                };
                Some((r.key, value))
            })
            .collect()
    }

    /// The typed password or code. The caller clears it.
    pub(crate) fn secret(&self) -> String {
        [Key::Password, Key::Code]
            .iter()
            .find_map(|k| self.field(*k))
            .map_or_else(String::new, |f| f.stringValue().to_string())
    }

    fn field(&self, key: Key) -> Option<&NSTextField> {
        self.rows().iter().find_map(|r| match &r.control {
            Control::Text(f) if r.key == key => Some(&**f),
            _ => None,
        })
    }

    /// Shows the rows as `looks` says, and the lines under them.
    pub(crate) fn show_rows(&self, looks: &[Look], summary: Option<&str>) {
        let Some(ui) = self.inner.ui.get() else {
            return;
        };
        for (row, look) in ui.rows.iter().zip(looks) {
            row.root.setHidden(!look.on);
            set_line(&row.note, look.note.as_deref());
            let text = look.text.as_deref().map(NSString::from_str);
            match (&row.control, text) {
                (Control::Text(f), _) => {
                    f.setPlaceholderString(Some(&NSString::from_str(&look.hint)));
                }
                (Control::Title(t, remove), text) => {
                    if let Some(text) = text {
                        accessible(remove, &format!("Remove {text}"), "");
                        t.setStringValue(&text);
                    }
                    remove.setHidden(!look.remove);
                }
                (Control::Button(b), Some(text)) => b.setTitle(&text),
                // What the empty choice means now.
                (Control::Pick(p, _), Some(text)) => {
                    if let Some(first) = p.itemAtIndex(0) {
                        first.setTitle(&text);
                    }
                }
                _ => {}
            }
            if let Some((_, card)) = ui.cards.iter().find(|(k, _)| *k == row.key) {
                card.setHidden(!look.on);
            }
        }
        set_line(&ui.summary, summary);
        self.fit();
    }

    /// Shows `text` over the buttons and puts the keys on the field it is about.
    pub(crate) fn set_error(&self, text: Option<&str>, key: Option<Key>) {
        if let Some(ui) = self.inner.ui.get() {
            set_line(&ui.error, text);
        }
        self.fit();
        if let Some(f) = key.and_then(|k| self.field(k)) {
            self.inner.window.makeFirstResponder(Some(f));
            f.scrollRectToVisible(f.bounds());
        }
    }

    /// While the helper works nothing can be pressed.
    pub(crate) fn set_busy(&self, busy: bool) {
        for b in self.inner.ui.get().iter().flat_map(|u| &u.buttons) {
            b.setEnabled(!busy);
        }
    }

    /// The window takes the height of its rows, up to that of the screen; its upper edge stays
    /// when there is room.
    fn fit(&self) {
        let Some(ui) = self.inner.ui.get() else {
            return;
        };
        let w = &self.inner.window;
        let screen = w.screen().or_else(|| NSScreen::mainScreen(self.inner.mtm));
        let screen = screen.map(|s| s.visibleFrame());
        let frame = w.frame();
        let bar = frame.size.height - w.contentRectForFrameRect(frame).size.height;
        ui.doc.layoutSubtreeIfNeeded();
        let all = ui.column.fittingSize().height;
        ui.doc.setFrame(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(WIDTH + 2.0 * PAD, all),
        ));
        let foot = ui.foot.fittingSize().height;
        let most = screen.map_or(f64::MAX, |s| (s.size.height - bar - foot).max(200.0));
        let h = all.min(most);
        ui.height.setConstant(h);
        let top = frame.origin.y + frame.size.height;
        w.setContentSize(NSSize::new(WIDTH + 2.0 * PAD, h + foot));
        // Never below the screen: the buttons are there.
        let low = screen.map_or(f64::MIN, |s| s.origin.y + w.frame().size.height);
        w.setFrameTopLeftPoint(NSPoint::new(frame.origin.x, top.max(low)));
        ui.content.layoutSubtreeIfNeeded();
    }

    /// Brings the window to the front, in the middle of the screen, on its first field.
    pub(crate) fn show(&self) {
        let w = &self.inner.window;
        if !w.isVisible() {
            w.center();
            let first = self.rows().iter().find_map(|r| match &r.control {
                Control::Text(f) if !r.root.isHidden() => Some(f),
                _ => None,
            });
            if let Some(f) = first {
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
            return;
        }
        let mut values = self.values();
        values.insert(key, text.to_owned());
        self.set_values(&values);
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
        for f in [Key::Password, Key::Code]
            .iter()
            .filter_map(|k| self.field(*k))
        {
            f.setStringValue(&NSString::from_str(""));
        }
        let address = Retained::as_ptr(&self.inner.window) as usize;
        WINDOWS.with(|p| p.borrow_mut().retain(|a| *a != address));
        self.inner.window.setDelegate(None);
        self.inner.window.close();
    }
}

/// A field whose text is never kept among the values.
fn is_secret(key: Key) -> bool {
    matches!(key, Key::Password | Key::Code)
}

/// Shows `text` in `f`, or takes the line away.
fn set_line(f: &NSTextField, text: Option<&str>) {
    f.setStringValue(&NSString::from_str(text.unwrap_or_default()));
    f.setHidden(text.is_none());
}

/// Whether a row stands in the box of a server.
fn in_card(key: Key) -> bool {
    matches!(
        key,
        Key::At(_)
            | Key::Account(_)
            | Key::Fold(_)
            | Key::Next(_)
            | Key::First
            | Key::Form(_)
            | Key::Jump(_)
            | Key::Typed(_)
            | Key::Port(_)
    )
}

fn build(mtm: MainThreadMarker, spec: &Spec, target: &Target) -> Ui {
    let mut rows: Vec<RowUi> = Vec::new();
    // The rows of each box, and the rows between the boxes.
    let mut blocks: Vec<(Option<Key>, Vec<Retained<NSView>>)> = Vec::new();
    for (f, tag) in spec.fields.iter().zip(0..) {
        let card = matches!(f.key, Key::Card(_));
        let inside = card || in_card(f.key);
        let row = build_row(mtm, f, (target, tag), if inside { CARD_PAD } else { 0.0 });
        let root = v(&row.root).retain();
        match blocks.last_mut() {
            Some((k, block)) if !card && k.is_some() == inside => block.push(root),
            _ => blocks.push((card.then_some(f.key), vec![root])),
        }
        rows.push(row);
    }
    let mut views = build_intro(mtm, spec);
    let mut cards = Vec::new();
    for (key, block) in blocks {
        let Some(key) = key else {
            views.extend(block);
            continue;
        };
        let refs: Vec<&NSView> = block.iter().map(|b| &**b).collect();
        let inner = stack(mtm, &refs, true, 8.0);
        inner.setAlignment(NSLayoutAttribute::Leading);
        let card = filled_box(mtm, (0xFF, 0xFF, 0xFF), 0.35);
        card.setCornerRadius(8.0);
        card.setContentView(Some(v(&inner)));
        pin(&inner, &card, (CARD_PAD, CARD_PAD, CARD_PAD, CARD_PAD));
        size_constraint(&card, Some(WIDTH), None);
        views.push(v(&card).retain());
        cards.push((key, card));
    }
    let summary = wrapping(mtm, "", &mono_font(12.0, true), palette::INK, WIDTH);
    size_constraint(&summary, Some(WIDTH), None);
    views.push(v(&summary).retain());
    let refs: Vec<&NSView> = views.iter().map(|b| &**b).collect();
    let column = stack(mtm, &refs, true, 11.0);
    column.setAlignment(NSLayoutAttribute::Leading);
    column.setEdgeInsets(objc2_foundation::NSEdgeInsets {
        top: 12.0,
        left: PAD,
        bottom: 12.0,
        right: PAD,
    });
    let doc = FlippedView::new(mtm);
    doc.addSubview(v(&column));
    column.setTranslatesAutoresizingMaskIntoConstraints(false);
    for c in [
        column.topAnchor().constraintEqualToAnchor(&doc.topAnchor()),
        column
            .leadingAnchor()
            .constraintEqualToAnchor(&doc.leadingAnchor()),
    ] {
        c.setActive(true);
    }
    let scroll = NSScrollView::new(mtm);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setDrawsBackground(false);
    scroll.setDocumentView(Some(v(&doc)));
    size_constraint(&scroll, Some(WIDTH + 2.0 * PAD), None);
    let height = scroll.heightAnchor().constraintEqualToConstant(200.0);
    height.setActive(true);

    let error = wrapping(mtm, "", &ui_font(12.0, true), ERROR, WIDTH);
    size_constraint(&error, Some(WIDTH), None);
    error.setHidden(true);
    let (line, buttons) = build_buttons(mtm, spec, target);
    let foot = stack(mtm, &[v(&error), v(&line)], true, 12.0);
    foot.setAlignment(NSLayoutAttribute::Leading);
    foot.setEdgeInsets(objc2_foundation::NSEdgeInsets {
        top: 6.0,
        left: PAD,
        bottom: PAD,
        right: PAD,
    });
    let outer = stack(mtm, &[v(&scroll), v(&foot)], true, 0.0);
    outer.setAlignment(NSLayoutAttribute::Leading);
    let content = filled_box(mtm, palette::PAPER, 1.0);
    content.setContentView(Some(v(&outer)));
    pin(&outer, &content, (0.0, 0.0, 0.0, 0.0));
    Ui {
        content,
        column,
        doc,
        height,
        foot,
        rows,
        cards,
        summary,
        error,
        buttons,
    }
}

/// The lines over the fields.
fn build_intro(mtm: MainThreadMarker, spec: &Spec) -> Vec<Retained<NSView>> {
    let line = |(i, text): (usize, &String)| {
        let (font, colour) = if i == 0 {
            (ui_font(13.0, false), palette::SECONDARY)
        } else {
            (ui_font(12.0, true), palette::INK)
        };
        let l = wrapping(mtm, text, &font, colour, WIDTH);
        size_constraint(&l, Some(WIDTH), None);
        v(&l).retain()
    };
    spec.intro.iter().enumerate().map(line).collect()
}

/// Sends the control's action to `target`.
fn wire(control: &NSControl, target: &Target, tag: isize, action: objc2::runtime::Sel) {
    control.setTag(tag);
    // SAFETY: `Target` implements every action given here; the window state owns it for as long as
    // the control exists.
    unsafe {
        control.setTarget(Some(target));
        control.setAction(Some(action));
    }
}

fn build_control(
    mtm: MainThreadMarker,
    f: &Field,
    (target, tag): (&Target, isize),
    width: f64,
) -> Control {
    let codes = |options: &[(String, String)]| options.iter().map(|(c, _)| c.clone()).collect();
    match &f.input {
        Input::Pick(options) => {
            let p = NSPopUpButton::initWithFrame_pullsDown(
                mtm.alloc(),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, 26.0)),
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
            wire(&p, target, tag, sel!(picked:));
            Control::Pick(p, codes(options))
        }
        Input::Segments(options) => {
            let titles: Vec<&str> = options.iter().map(|(_, t)| t.as_str()).collect();
            let c = Segments::new(mtm, &titles);
            wire(&c, target, tag, sel!(picked:));
            Control::Segments(c, codes(options))
        }
        Input::Title(remove) => {
            // SAFETY: no target and no action yet: `wire` sets them.
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str("Remove"),
                    None,
                    None,
                    mtm,
                )
            };
            b.setControlSize(objc2_app_kit::NSControlSize::Small);
            b.setHidden(!remove);
            wire(&b, target, tag, sel!(rowPressed:));
            Control::Title(label(mtm, "", &ui_font(13.0, true), palette::INK), b)
        }
        Input::Button => {
            let b = NSButton::new(mtm);
            b.setBordered(false);
            b.setFont(Some(&ui_font(13.0, false)));
            b.setContentTintColor(Some(&srgb(palette::INK, 1.0)));
            wire(&b, target, tag, sel!(rowPressed:));
            Control::Button(b)
        }
        Input::Check => {
            // SAFETY: no target and no action: nothing is called.
            let b = unsafe {
                NSButton::checkboxWithTitle_target_action(
                    &NSString::from_str(f.label),
                    None,
                    None,
                    mtm,
                )
            };
            Control::Check(b)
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
    }
}

/// A row; `inset` is the room its box takes on each side.
fn build_row(mtm: MainThreadMarker, f: &Field, to: (&Target, isize), inset: f64) -> RowUi {
    let width = FIELD_W - 2.0 * inset;
    let control = build_control(mtm, f, to, width);
    // A title and a button have no label beside them, and an example command under them.
    let wide = matches!(control, Control::Title(..) | Control::Button(_));
    let full = WIDTH - 2.0 * inset;
    let (font, room) = if wide {
        (mono_font(11.0, false), full)
    } else {
        (ui_font(11.0, false), width)
    };
    let note = wrapping(mtm, "", &font, palette::SECONDARY, room);
    size_constraint(&note, Some(room), None);
    note.setHidden(true);
    let view: Retained<NSView> = match &control {
        Control::Text(t) => v(t).retain(),
        Control::Pick(p, _) => v(p).retain(),
        Control::Segments(c, _) => v(c).retain(),
        Control::Button(b) | Control::Check(b) => v(b).retain(),
        Control::Title(t, b) => {
            let gap = NSView::new(mtm);
            gap.setContentHuggingPriority_forOrientation(
                1.0,
                NSLayoutConstraintOrientation::Horizontal,
            );
            let line = stack(mtm, &[v(t), &gap, v(b)], false, 8.0);
            size_constraint(&line, Some(full), None);
            v(&line).retain()
        }
    };
    if matches!(control, Control::Text(_) | Control::Pick(..)) {
        size_constraint(&view, Some(width), None);
    }
    if !f.label.is_empty() {
        accessible(&view, f.label, "");
    }
    let right = stack(mtm, &[&view, v(&note)], true, 3.0);
    right.setAlignment(NSLayoutAttribute::Leading);
    let root = if wide {
        right
    } else {
        let text = if matches!(control, Control::Check(_)) {
            ""
        } else {
            f.label
        };
        let name = label(mtm, text, &ui_font(13.0, false), palette::INK);
        size_constraint(&name, Some(LABEL_W), None);
        let root = stack(mtm, &[v(&name), v(&right)], false, 10.0);
        root.setAlignment(if matches!(control, Control::Segments(..)) {
            NSLayoutAttribute::Top
        } else {
            NSLayoutAttribute::FirstBaseline
        });
        root
    };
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
        right.push(button(spec.save, sel!(savePressed:), ""));
        right.push(button("Connect", sel!(connectPressed:), "\r"));
    } else {
        right.push(button(spec.save, sel!(savePressed:), "\r"));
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
