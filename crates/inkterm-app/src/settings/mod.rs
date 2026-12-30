//! The Settings window (SPEC 4.13, `docs/specs/settings-window.md`): a native AppKit window that
//! edits the same TOML file the app loads.
//!
//! - `logic`: palette and contrast, drag coalescing, the shortcut recorder's rules (no AppKit).
//! - `classes`: the Objective-C classes (action target, drawn buttons, flipped view).
//! - `build`: the views, built from the row table of `inkterm_config::rows`.
//! - this file: the window state [`Inner`], the control handlers and the public
//!   [`SettingsWindow`] the app drives.
//!
//! One control change is one write job (`inkterm_config::settings::WriteJob`): the model prepares
//! it, the writer thread ([`writer`]) runs it (re-read the file, edit the one key, replace it
//! atomically, load it once), and the result comes back to the main thread, which hands it to the
//! app's reload path (`Deps::reload`). The window never holds a second configuration.
//!
//! `unsafe` only for AppKit calls that need it, each with its SAFETY note.

mod build;
#[cfg(feature = "e2e-hooks")]
pub(crate) mod burst;
mod classes;
pub(crate) mod host_form;
pub(crate) mod logic;
#[cfg(debug_assertions)]
pub(crate) mod selftest;
mod widgets;
pub(crate) mod writer;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::rc::{Rc, Weak};

use block2::RcBlock;
use inkterm_config::keys::{Action, Chord, Mods};
use inkterm_config::rows::{self, ButtonAction, Control, Options, Row, Section, TextKind};
use inkterm_config::schema::{Config, Kind, Val};
use inkterm_config::settings::{
    Banner as ModelBanner, Notes, Refresh, ReloadSink, RowView, Settings, Typed, effective_note,
    hex_srgb, stepped, typed_number, validate_schemes, validate_separators,
};
use inkterm_config::store::{Change, Policy};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAlertSecondButtonReturn, NSAlertStyle, NSAppearance, NSAppearanceCustomization as _,
    NSAppearanceNameAqua, NSApplication, NSBackingStoreType, NSColor, NSColorPanel, NSColorSpace,
    NSColorWell, NSControl, NSControlStateValueOff, NSControlStateValueOn, NSEvent, NSEventMask,
    NSEventType, NSPopUpButton, NSResponder, NSWindow, NSWindowDidResignKeyNotification,
    NSWindowStyleMask,
};
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSObjectNSDelayedPerforming as _, NSPoint, NSRect,
    NSSize, NSString,
};

use self::build::{Controls, PART, RowUi, Ui, WINDOW, parse_hex, shown};
use self::classes::{DrawnButton, Look, Target};
use self::logic::{Coalescer, Recorded, Recording, palette, swatch_needs_outline};
use self::writer::{Completed, DEBOUNCE, Post, Tag, Writer, ends_preview};
use inkterm_config::settings::Outcome;
use objc2_foundation::{NSArray, NSRunLoopCommonModes};

thread_local! {
    /// The Settings `NSWindow` address (0 = none yet): the key-window test of the menu.
    static WINDOW_PTR: Cell<usize> = const { Cell::new(0) };
}

/// Whether `w` is the Settings window.
pub(crate) fn is_settings_window(w: &NSWindow) -> bool {
    let p = WINDOW_PTR.with(Cell::get);
    p != 0 && p == std::ptr::from_ref(w) as usize
}

/// Asks before `images.kitty_file_transfer` goes on: shows the sheet on the window and calls
/// back with the answer.
pub(crate) type ConfirmSheet = Box<dyn Fn(&NSWindow, Box<dyn FnOnce(bool)>)>;

/// Shows a drag's value of a key in the terminal windows (the file is not written).
pub(crate) type PreviewSink = Box<dyn Fn(&str, &Val)>;

/// Ends a drag: `Some(reason)` when its write was refused or failed.
pub(crate) type PreviewEnd = Box<dyn Fn(Option<String>)>;

/// Everything the window needs from the app; closures so a test can stand in for each.
pub(crate) struct Deps {
    /// The config file the window edits (`--config`, else the default location).
    pub(crate) path: PathBuf,
    /// The effective uid, for the ownership checks.
    pub(crate) policy: Policy,
    /// The configuration in force.
    pub(crate) last_good: Config,
    /// Hands the reload of the file just written to the app.
    pub(crate) reload: ReloadSink,
    /// A key was written (clears the run-time overrides of lamp and theme keys).
    pub(crate) wrote: Box<dyn Fn(&str)>,
    /// A drag moved a key to a value: the windows show it, the file is not written (FR-SET-4).
    pub(crate) preview: PreviewSink,
    /// A drag ended: `Some(reason)` when its write was refused or failed.
    pub(crate) preview_end: PreviewEnd,
    /// Opens the config file in the default editor (`open_config_file`).
    pub(crate) open_config: Box<dyn Fn()>,
    /// Plays the sample with the pack and volume shown in the window.
    pub(crate) play_sample: Box<dyn Fn(inkterm_audio::Pack, f32)>,
    /// Releases (`true`) or takes back (`false`) the global hotkey registration.
    pub(crate) suspend_hotkey: Box<dyn Fn(bool)>,
    /// Asks before `images.kitty_file_transfer` goes on; calls back with the answer.
    pub(crate) confirm_kitty: ConfirmSheet,
    /// Claude resume (D-SS-63): `false` reads the state, `true` enables or removes it.
    pub(crate) claude_resume: ClaudeResume,
    /// Posts a finished write to the event loop (the writer thread). `None`: writes run inline
    /// (the debug self-test).
    pub(crate) post: Option<Post>,
}

/// A value the window staged for the writer (P-3).
#[derive(Debug, Clone, PartialEq)]
struct Staged {
    index: usize,
    key: &'static str,
    val: Val,
    warning: Option<String>,
    /// The value ends a drag: its completion ends the preview.
    ends_drag: bool,
    /// The colour pick's sequence number (0 for a slider release).
    seq: u64,
}

/// The message of a write the model did not make.
fn reason(outcome: &Outcome) -> String {
    outcome
        .error
        .clone()
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| "the setting was not saved".to_owned())
}

/// The state of the window; shared by the app, the action target and the monitor.
struct Inner {
    mtm: MainThreadMarker,
    weak: Weak<Inner>,
    window: Retained<NSWindow>,
    target: OnceCell<Retained<Target>>,
    ui: OnceCell<Ui>,
    model: RefCell<Settings>,
    deps: DepsRest,
    section: Cell<Section>,
    notes: RefCell<Notes>,
    bindings: RefCell<BTreeMap<Chord, Action>>,
    /// The sequence number of the last colour pick (F3).
    pick_seq: Cell<u64>,
    /// The staged write of the debounce (P-3).
    staged: RefCell<Coalescer<Staged>>,
    /// The file writer (P-3): one worker thread, or inline.
    writer: RefCell<Writer>,
    active_row: Cell<Option<usize>>,
    recording: RefCell<Recording>,
    recording_row: Cell<Option<usize>>,
    monitor: RefCell<Option<Retained<AnyObject>>>,
    resign: RefCell<
        Option<Retained<objc2::runtime::ProtocolObject<dyn objc2_foundation::NSObjectProtocol>>>,
    >,
    custom_row: Cell<Option<usize>>,
    placed: Cell<bool>,
}

/// Reads (`false`) or switches (`true`) Claude resume; `Err` is a message for the user.
pub(crate) type ClaudeResume = Box<dyn Fn(bool) -> Result<crate::claude_hooks::State, String>>;

/// The closures of [`Deps`] the window keeps.
struct DepsRest {
    wrote: Box<dyn Fn(&str)>,
    preview: PreviewSink,
    preview_end: PreviewEnd,
    open_config: Box<dyn Fn()>,
    play_sample: Box<dyn Fn(inkterm_audio::Pack, f32)>,
    confirm_kitty: ConfirmSheet,
    claude_resume: ClaudeResume,
    /// The last Claude resume state read (the button's title).
    claude_state: Cell<crate::claude_hooks::State>,
}

/// The Settings window the app owns: created on the first Cmd+, and kept (FR-SET-1).
#[derive(Clone)]
pub(crate) struct SettingsWindow {
    inner: Rc<Inner>,
}

const FRAME_NAME: &str = "InktermSettings";

impl SettingsWindow {
    /// A finished write from the writer thread (`UserEvent::SettingsWrote`): applied here, on
    /// the main thread.
    pub(crate) fn write_done(&self, c: Completed) {
        self.inner.write_done(c);
    }

    /// The P-5 burst hook (`INKTERM_PERF_SETTINGS_BURST`): one drag step of `key` through the
    /// window's own path, a preview (`final_step` false) or the release. False when no row edits
    /// `key`.
    #[cfg(feature = "e2e-hooks")]
    pub(crate) fn e2e_drag(&self, key: &str, val: Val, final_step: bool) -> bool {
        let Some(index) = self.inner.index_of_key(key) else {
            return false;
        };
        let colour = self
            .inner
            .row_ui(index)
            .is_some_and(|ui| matches!(ui.row.control, Control::Colour));
        if colour {
            // A colour pick: previewed and staged; the release flushes the staged write now.
            self.inner.panel_drag(index, val);
            if final_step {
                self.inner.cancel_flush();
                self.inner.flush_staged();
            }
        } else {
            self.inner.drag(index, val, final_step);
        }
        true
    }

    /// Quit: the staged write is queued, the queued writes finish (at most [`writer::SHUTDOWN_WAIT`]).
    /// True when the writer finished.
    pub(crate) fn shutdown(&self) -> bool {
        self.inner.flush_staged();
        self.inner
            .writer
            .borrow_mut()
            .shutdown(writer::SHUTDOWN_WAIT)
    }

    /// Builds the window (not shown).
    pub(crate) fn new(mtm: MainThreadMarker, deps: Deps) -> Self {
        let Deps {
            path,
            policy,
            last_good,
            reload,
            wrote,
            preview,
            preview_end,
            open_config,
            play_sample,
            suspend_hotkey,
            confirm_kitty,
            claude_resume,
            post,
        } = deps;
        let claude_state =
            Cell::new(claude_resume(false).unwrap_or(crate::claude_hooks::State::Unreadable));
        let footer = footer_path(&path);
        let model = Settings::new(path, policy, last_good.clone(), reload);
        let bindings = last_good.keybindings();
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable;
        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WINDOW.0, WINDOW.1));
        // SAFETY: a plain window, created on the main thread with a valid rect and style.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                mtm.alloc(),
                rect,
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: the app keeps the one instance and re-shows it (FR-SET-1).
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str("Settings"));
        // Tab reaches every control, in reading order.
        window.setAutorecalculatesKeyViewLoop(true);
        // The paper look in both system appearances (FR-SET-1).
        // SAFETY: AppKit's appearance-name constant.
        let aqua = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua });
        window.setAppearance(aqua.as_deref());

        let inner = Rc::new_cyclic(|weak| Inner {
            mtm,
            weak: weak.clone(),
            window,
            target: OnceCell::new(),
            ui: OnceCell::new(),
            model: RefCell::new(model),
            deps: DepsRest {
                wrote,
                preview,
                preview_end,
                open_config,
                play_sample,
                confirm_kitty,
                claude_resume,
                claude_state,
            },
            section: Cell::new(Section::General),
            notes: RefCell::new(Notes::default()),
            bindings: RefCell::new(bindings),
            pick_seq: Cell::new(0),
            staged: RefCell::new(Coalescer::default()),
            writer: RefCell::new(match post {
                Some(post) => Writer::thread(post),
                None => Writer::Inline,
            }),
            active_row: Cell::new(None),
            recording: RefCell::new(Recording::new(suspend_hotkey)),
            recording_row: Cell::new(None),
            monitor: RefCell::new(None),
            resign: RefCell::new(None),
            custom_row: Cell::new(None),
            placed: Cell::new(false),
        });
        let target = Target::new(mtm, Rc::downgrade(&inner));
        let ui = inner.build_ui(&target, &footer);
        inner.window.setContentView(Some(&ui.content));
        let _ = inner.target.set(target);
        let _ = inner.ui.set(ui);
        WINDOW_PTR.with(|p| p.set(Retained::as_ptr(&inner.window) as usize));
        inner.observe_resign();
        inner.show_section(Section::General);
        inner.refill_profile_pops();
        inner.update_all();
        Self { inner }
    }

    /// Brings the window to the front and makes it key; the first time it is centred on the
    /// screen of the key terminal window (or restored by AppKit's frame autosave).
    pub(crate) fn show(&self, last_good: &Config, notes: Notes) {
        let i = &self.inner;
        i.refresh(last_good, notes);
        // Claude's settings may have changed while the window was closed.
        i.claude_resume_set(&(i.deps.claude_resume)(false));
        if !i.placed.replace(true) {
            let restored = i.window.setFrameUsingName(&NSString::from_str(FRAME_NAME));
            let _ = i
                .window
                .setFrameAutosaveName(&NSString::from_str(FRAME_NAME));
            if !restored {
                let screen = NSApplication::sharedApplication(i.mtm)
                    .keyWindow()
                    .and_then(|w| w.screen());
                match screen {
                    Some(s) => {
                        let f = s.visibleFrame();
                        let w = i.window.frame();
                        i.window.setFrameOrigin(NSPoint::new(
                            f.origin.x + (f.size.width - w.size.width) / 2.0,
                            f.origin.y + (f.size.height - w.size.height) / 2.0,
                        ));
                    }
                    None => i.window.center(),
                }
            }
        }
        i.window.makeKeyAndOrderFront(None);
    }

    /// The facts next to the rows changed (a run-time shortcut in a terminal window): redraws
    /// only when they differ.
    pub(crate) fn set_notes(&self, notes: Notes) {
        if *self.inner.notes.borrow() != notes {
            *self.inner.notes.borrow_mut() = notes;
            self.inner.update_all();
        }
    }

    /// Re-reads the file after a reload and redraws (an outside edit refreshes the rows).
    pub(crate) fn refresh(&self, last_good: &Config, notes: Notes) {
        self.inner.refresh(last_good, notes);
    }

    /// Cmd+W while Settings is key.
    pub(crate) fn perform_close(&self) {
        self.inner.window.performClose(None);
    }

    /// Cmd+] / Cmd+[ while Settings is key: the next or previous section.
    pub(crate) fn step_section(&self, delta: isize) {
        self.inner.step_section(delta);
    }

    /// The section shown.
    #[cfg(any(test, debug_assertions))]
    pub(crate) fn section(&self) -> Section {
        self.inner.section.get()
    }

    /// Shows `section`.
    #[cfg(debug_assertions)]
    pub(crate) fn select(&self, section: Section) {
        self.inner.show_section(section);
    }

    /// The message under the row of `key` (a refused hotkey registration), or none.
    pub(crate) fn set_message(&self, key: &str, message: Option<String>) {
        self.inner.model.borrow_mut().set_message(key, message);
        self.inner.update_all();
    }
}

/// The text of a row follows the key it edits now (the colour row under each scheme). True when
/// a text changed.
fn set_row_texts(ui: &RowUi, view: &RowView) -> bool {
    let mut changed = set_str(&ui.name, view.label);
    if let Some(h) = &ui.hint {
        changed |= set_str(h, view.hint);
    }
    if let Some(k) = &ui.key_line {
        changed |= set_str(k, view.key);
    }
    build::update_access(ui, view.label, view.hint, view.key);
    changed
}

/// Sets `f`'s text when it shows another; true when it changed (P-1).
fn set_str(f: &objc2_app_kit::NSTextField, text: &str) -> bool {
    if f.stringValue().to_string() == text {
        return false;
    }
    f.setStringValue(&NSString::from_str(text));
    true
}

/// Sets `v`'s hidden flag when it differs; true when it changed (P-1).
fn set_hidden(v: &objc2_app_kit::NSView, hidden: bool) -> bool {
    if v.isHidden() == hidden {
        return false;
    }
    v.setHidden(hidden);
    true
}

/// Enables or disables `c` when it differs (P-1).
fn set_enabled(c: &objc2_app_kit::NSControl, on: bool) {
    if c.isEnabled() != on {
        c.setEnabled(on);
    }
}

/// Sets the title of `b` when it differs (P-1).
fn set_title(b: &objc2_app_kit::NSButton, title: &str) {
    if b.title().to_string() != title {
        b.setTitle(&NSString::from_str(title));
    }
}

/// Sets the alpha of `v` when it differs (P-1).
fn set_alpha(v: &objc2_app_kit::NSView, alpha: f64) {
    if v.alphaValue().to_bits() != alpha.to_bits() {
        v.setAlphaValue(alpha);
    }
}

/// Fills a popup with the file's value, adding a "not installed" / "not defined" item when the
/// file names one that is not in the list.
fn show_select(row: &Row, popup: &NSPopUpButton, values: &RefCell<Vec<String>>, v: &str) {
    let mut vals = values.borrow_mut();
    let at = if let Some(i) = vals.iter().position(|x| x == v) {
        i
    } else {
        // A family or profile the file names that is not there.
        let title = match row.control {
            Control::Select(Options::Fonts) => format!("{v} (not installed)"),
            _ => format!("{v} (not defined)"),
        };
        popup.addItemWithTitle(&NSString::from_str(&title));
        vals.push(v.to_owned());
        vals.len() - 1
    };
    if popup.indexOfSelectedItem() != at.cast_signed() {
        popup.selectItemAtIndex(at.cast_signed());
    }
}

/// Shows the chips of a swatch row and the custom chip (the file's colour when it is not one of
/// the palette's).
fn show_swatches(
    row: &Row,
    chips: &[Retained<DrawnButton>],
    custom: &Cell<Option<(u8, u8, u8)>>,
    v: &str,
    interactive: bool,
) {
    let Control::Swatches(sw) = row.control else {
        return;
    };
    let hit = sw.iter().position(|s| s.1.eq_ignore_ascii_case(v));
    let rgb = parse_hex(v);
    custom.set(if hit.is_none() { rgb } else { None });
    for (i, c) in chips.iter().enumerate() {
        set_enabled(c, interactive);
        let is_custom = i == sw.len();
        let look = if is_custom {
            Look::Chip {
                rgb: custom.get(),
                selected: hit.is_none(),
            }
        } else {
            Look::Chip {
                rgb: parse_hex(sw[i].1),
                selected: hit == Some(i),
            }
        };
        c.set_look(look);
    }
}

/// A `CGColorRef`: a pointer to the opaque `CGColor` struct. The Objective-C encoding must be
/// `^{CGColor=}`; a plain `*const c_void` encodes as `^v` and makes `msg_send!` panic in debug.
#[repr(transparent)]
#[derive(Clone, Copy)]
struct CgColorRef(*const std::ffi::c_void);
// SAFETY: a CGColorRef is a pointer to the opaque struct CGColor.
unsafe impl objc2::Encode for CgColorRef {
    const ENCODING: objc2::Encoding =
        objc2::Encoding::Pointer(&objc2::Encoding::Struct("CGColor", &[]));
}
// SAFETY: the reference encoding is a pointer to the encoding of the pointee above.
unsafe impl objc2::RefEncode for CgColorRef {
    const ENCODING_REF: objc2::Encoding =
        objc2::Encoding::Pointer(&<Self as objc2::Encode>::ENCODING);
}

/// Paints a colour well and, for a pale colour, its 1 px outline in ink (FR-SET-1, D304).
fn paint_colour_well(w: &NSColorWell, rgb: (u8, u8, u8)) {
    let want = format!("#{:02X}{:02X}{:02X}", rgb.0, rgb.1, rgb.2);
    if color_hex(&w.color()).as_deref() != Some(want.as_str()) {
        w.setColor(&classes::srgb(rgb, 1.0));
    }
    // A pale colour vanishes on the window: a 1 px outline in ink (FR-SET-1). The outline is
    // checked on every paint, so a colour the well already holds still gets it.
    let width: f64 = if swatch_needs_outline(rgb, palette::PAPER) {
        1.0
    } else {
        0.0
    };
    // SAFETY: the well is layer-backed (build.rs), so `layer` is its CALayer;
    // `borderWidth`, `setBorderWidth:`, `setBorderColor:` and `CGColor` have these signatures,
    // and the ink colour lives until the call returns.
    unsafe {
        let layer: Option<Retained<AnyObject>> = msg_send![w, layer];
        if let Some(layer) = layer {
            let shown: f64 = msg_send![&*layer, borderWidth];
            if shown.to_bits() != width.to_bits() {
                let _: () = msg_send![&*layer, setBorderWidth: width];
                let ink = classes::srgb(palette::SECONDARY, 1.0);
                let cg: CgColorRef = msg_send![&*ink, CGColor];
                let _: () = msg_send![&*layer, setBorderColor: cg];
            }
        }
    }
}

/// The path shown in the footer: `~` for the home directory.
fn footer_path(path: &std::path::Path) -> String {
    let shown = inkterm_config::store::resolve(path);
    let text = shown.display().to_string();
    match std::env::var_os("HOME") {
        Some(h) if !h.is_empty() => {
            let home = std::path::Path::new(&h);
            shown
                .strip_prefix(home)
                .map_or(text, |rest| format!("~/{}", rest.display()))
        }
        _ => text,
    }
}

fn val_f64(v: &Val) -> Option<f64> {
    match v {
        // The decimal the `f32` names (`0.85`, not `0.8500000238418579`).
        Val::Float(x) => x.to_string().parse().ok(),
        Val::Int(i) => Some(*i as f64),
        _ => None,
    }
}

impl Inner {
    fn ui(&self) -> &Ui {
        self.ui
            .get()
            .unwrap_or_else(|| unreachable!("the UI is built in `new`"))
    }

    fn target(&self) -> &Target {
        self.target
            .get()
            .unwrap_or_else(|| unreachable!("the target is set in `new`"))
    }

    fn profile_names(&self) -> Vec<String> {
        self.model
            .borrow()
            .snapshot()
            .config
            .profile_names()
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    fn row_ui(&self, index: usize) -> Option<&RowUi> {
        self.ui().rows.get(index)?.as_ref()
    }

    /// The row UI that edits `key`.
    fn row_ui_for(&self, key: &str) -> Option<&RowUi> {
        self.ui().rows.iter().flatten().find(|r| r.row.key == key)
    }

    // ---- showing ----

    fn refresh(&self, last_good: &Config, notes: Notes) {
        let notes_changed = *self.notes.borrow() != notes;
        *self.notes.borrow_mut() = notes;
        *self.bindings.borrow_mut() = last_good.keybindings();
        let change = self.model.borrow_mut().refresh(last_good);
        // A redraw-worthy reload after a write of this window is a re-apply the own write did not need (P-5).
        #[cfg(feature = "e2e-hooks")]
        if change == Refresh::Changed
            && crate::win::perf_counts::get(&crate::win::perf_counts::FILE_WRITES) > 0
        {
            crate::win::perf_counts::bump(&crate::win::perf_counts::OWN_WRITE_REAPPLY);
        }
        let pops_changed = self.refill_profile_pops();
        // The echo of the window's own write draws nothing again (P-1).
        if change == Refresh::Changed || notes_changed || pops_changed {
            self.update_all();
        }
    }

    fn show_section(&self, section: Section) {
        let i = Section::ALL.iter().position(|s| *s == section).unwrap_or(0);
        self.section.set(section);
        let ui = self.ui();
        for (n, b) in ui.sidebar.iter().enumerate() {
            b.set_look(Look::Section { selected: n == i });
        }
        // The selected item is the key view, so the system focus ring sits on it and moves
        // with the selection (the selection fill and the ring are the same row).
        if let Some(item) = ui.sidebar.get(i) {
            let item: &NSResponder = item;
            let _ = self.window.makeFirstResponder(Some(item));
        }
        if let Some(doc) = ui.docs.get(i) {
            ui.scroll.setDocumentView(Some(doc));
            // A row of this section changed height while it was not shown (P-1).
            if let Some(dirty) = ui.dirty_fit.get(i)
                && dirty.replace(false)
            {
                build::fit_document(ui, i);
            }
            doc.scrollPoint(NSPoint::new(0.0, 0.0));
        }
    }

    fn step_section(&self, delta: isize) {
        let n = Section::ALL.len().cast_signed();
        let cur = Section::ALL
            .iter()
            .position(|s| *s == self.section.get())
            .unwrap_or(0)
            .cast_signed();
        let next = (cur + delta).clamp(0, n - 1) as usize;
        self.show_section(Section::ALL[next]);
    }

    fn section_picked(&self, sender: &NSControl) {
        let i = usize::try_from(sender.tag()).unwrap_or(0);
        if let Some(s) = Section::ALL.get(i) {
            self.show_section(*s);
        }
    }

    // ---- drawing the model ----

    /// Redraws every row and the banner from the model.
    fn update_all(&self) {
        #[cfg(feature = "e2e-hooks")]
        crate::win::perf_counts::bump(&crate::win::perf_counts::UPDATE_ALL);
        let ui = self.ui();
        let model = self.model.borrow();
        let notes = self.notes.borrow();
        let mut layout = false;
        for r in ui.rows.iter().flatten() {
            let view = model.row(r.row);
            layout |= self.update_row(r, &view, &notes);
        }
        self.update_banner(model.banner());
        self.fit_after_layout(layout);
    }

    /// The section on screen.
    fn section_index(&self) -> usize {
        Section::ALL
            .iter()
            .position(|s| *s == self.section.get())
            .unwrap_or(0)
    }

    /// Rows changed their layout (notes, warnings, hints, profile buttons): the section on
    /// screen is fitted now, the others when they are shown. Nothing changed: no fit (P-1).
    fn fit_after_layout(&self, layout_changed: bool) {
        if !layout_changed {
            return;
        }
        let ui = self.ui();
        let on_screen = self.section_index();
        for (i, dirty) in ui.dirty_fit.iter().enumerate() {
            if i == on_screen {
                build::fit_document(ui, i);
                dirty.set(false);
            } else {
                dirty.set(true);
            }
        }
    }

    fn update_banner(&self, banner: Option<&ModelBanner>) {
        let b = &self.ui().banner;
        let (text, revert, show) = match banner {
            None => (String::new(), false, false),
            Some(ModelBanner::Refused(t) | ModelBanner::Syntax(t)) => (t.clone(), false, true),
            Some(ModelBanner::Error(t)) => (
                format!("The file has an error after this change.\n{t}"),
                true,
                true,
            ),
        };
        set_str(&b.text, &text);
        set_hidden(&b.revert, !revert);
        set_hidden(&b.boxed, !show);
    }

    /// The key row `index` reads and writes now: the active scheme's key for the colour row
    /// (D303), else the row's own.
    fn key_at(&self, index: usize) -> &'static str {
        let Some(row) = rows::ROWS.get(index) else {
            return "";
        };
        self.model.borrow().key_of(row)
    }

    /// Draws one row from its view. A setter runs only when the control shows another value
    /// (P-1). Returns whether the row changed its layout: a text the document shows changed, or
    /// the profile button was shown or hidden.
    #[allow(
        clippy::too_many_lines,
        reason = "one arm per control type of FR-SET-2"
    )]
    fn update_row(&self, ui: &RowUi, view: &RowView, notes: &Notes) -> bool {
        let row = ui.row;
        let interactive = !view.dimmed && !view.locked;
        let mut layout = set_row_texts(ui, view);
        set_alpha(
            &ui.root,
            if view.dimmed {
                logic::palette::DIMMED_ALPHA
            } else {
                1.0
            },
        );
        // The line under the key: a profile override, else a difference in effective value.
        let note = match &view.profile {
            Some(p) => Some(format!("Set in [profiles.{p}]")),
            None => effective_note(row.key, notes).map(str::to_owned),
        };
        layout |= set_text(&ui.note, note.as_deref());
        layout |= set_hidden(&ui.profile_button, view.profile.is_none());
        layout |= set_text(&ui.warn, view.error.as_deref().or(view.warning.as_deref()));
        if let Some(d) = &ui.default_button {
            set_enabled(d, view.is_set && !view.locked && !view.dimmed);
        }
        let skip_value =
            self.active_row.get() == rows::ROWS.iter().position(|r| std::ptr::eq(r, row));
        match &ui.controls {
            Controls::Toggle(s) => {
                set_enabled(s, interactive);
                let want = if view.value == Val::Bool(true) {
                    NSControlStateValueOn
                } else {
                    NSControlStateValueOff
                };
                if !skip_value && s.state() != want {
                    s.set_state(want);
                }
            }
            Controls::Segmented(c) => {
                set_enabled(c, interactive);
                if let (Control::Segmented(segs), Val::Str(v)) = (row.control, &view.value)
                    && let Some(i) = segs.iter().position(|s| s.1 == v)
                    && c.selected_segment() != i.cast_signed()
                {
                    c.set_selected_segment(i.cast_signed());
                }
            }
            Controls::Slider { slider, field } => {
                set_enabled(slider, interactive);
                set_enabled(field, interactive);
                if let (Control::Slider(s), Some(x)) = (row.control, val_f64(&view.value)) {
                    if !skip_value {
                        let at = x.clamp(f64::from(s.min), f64::from(s.max));
                        if slider.doubleValue().to_bits() != at.to_bits() {
                            slider.setDoubleValue(at);
                        }
                    }
                    set_str(field, &shown(x, f64::from(s.step), s.unit));
                }
            }
            Controls::Number { field, stepper } => {
                set_enabled(field, interactive);
                set_enabled(stepper, interactive);
                if let Some(x) = val_f64(&view.value) {
                    set_str(field, &format!("{}", x as i64));
                    if stepper.doubleValue().to_bits() != x.to_bits() {
                        stepper.setDoubleValue(x);
                    }
                }
            }
            Controls::Select { popup, values } => {
                set_enabled(popup, interactive);
                if let Val::Str(v) = &view.value {
                    show_select(row, popup, values, v);
                }
            }
            Controls::Swatches { chips, custom } => {
                if let Val::Str(v) = &view.value {
                    show_swatches(row, chips, custom, v, interactive);
                }
            }
            Controls::Colour(w) => {
                set_enabled(w, interactive);
                if let Val::Str(v) = &view.value
                    && let Some(rgb) = parse_hex(v)
                {
                    paint_colour_well(w, rgb);
                }
            }
            Controls::Text(f) => {
                set_enabled(f, interactive);
                match &view.value {
                    Val::Str(s) => {
                        set_str(f, s);
                    }
                    Val::List(l) => {
                        set_str(f, &l.join(", "));
                    }
                    _ => {}
                }
            }
            Controls::Shortcut(b) => {
                set_enabled(b, interactive);
                if self.recording_row.get().is_none()
                    && let Val::Str(s) = &view.value
                {
                    set_title(b, &chord_title(s));
                }
            }
            Controls::Button(b) => {
                if matches!(row.control, Control::Button(ButtonAction::ClaudeResume)) {
                    let state = self.deps.claude_state.get();
                    set_title(b, claude_resume_title(state));
                    set_enabled(b, state != crate::claude_hooks::State::Unreadable);
                } else {
                    let open = matches!(row.control, Control::Button(ButtonAction::OpenConfig));
                    set_enabled(b, open || !view.dimmed);
                }
            }
        }
        layout
    }

    /// The profile pop-ups list the profiles of the file now. Only a pop-up whose items differ
    /// is refilled (its selection is reset by the refill); true when one was.
    fn refill_profile_pops(&self) -> bool {
        let names = self.profile_names();
        let mut changed = false;
        for r in self.ui().rows.iter().flatten() {
            if let (Controls::Select { popup, values }, Control::Select(Options::Profiles)) =
                (&r.controls, r.row.control)
            {
                // Items a missing profile added (show_select) come after the names.
                let same = {
                    let v = values.borrow();
                    v.len() >= names.len() && v[..names.len()] == names[..]
                };
                if same {
                    continue;
                }
                changed = true;
                popup.removeAllItems();
                for n in &names {
                    popup.addItemWithTitle(&NSString::from_str(n));
                }
                values.borrow_mut().clone_from(&names);
            }
        }
        changed
    }

    // ---- control handlers ----

    #[allow(clippy::unused_self, reason = "kept with the other handlers")]
    fn index_of(&self, sender: &NSControl) -> Option<(usize, isize)> {
        let t = sender.tag();
        let index = usize::try_from(t.rem_euclid(PART)).ok()?;
        (index < rows::ROWS.len()).then_some((index, t.div_euclid(PART)))
    }

    /// Any change of a row's main control, its value field or its stepper.
    fn row_changed(&self, sender: &NSControl) {
        let Some((index, part)) = self.index_of(sender) else {
            return;
        };
        let Some(ui) = self.row_ui(index) else { return };
        let row = ui.row;
        let Some(kind) = row.field().map(|f| f.kind) else {
            return;
        };
        let final_step = current_step_is_final();
        let (val, warning) = match (&ui.controls, part) {
            (Controls::Toggle(s), _) => {
                let on = s.state() == NSControlStateValueOn;
                if row.key == "images.kitty_file_transfer" && on {
                    self.confirm_kitty(index);
                    return;
                }
                (Val::Bool(on), None)
            }
            (Controls::Segmented(c), _) => {
                let Control::Segmented(segs) = row.control else {
                    return;
                };
                let Some(seg) = usize::try_from(c.selected_segment())
                    .ok()
                    .and_then(|i| segs.get(i))
                else {
                    return;
                };
                (Val::Str(seg.1.to_owned()), None)
            }
            (Controls::Slider { slider, .. }, 0) => {
                let Control::Slider(s) = row.control else {
                    return;
                };
                let v = stepped(&s, kind, slider.doubleValue());
                self.active_row.set(Some(index));
                self.drag(index, v, final_step);
                return;
            }
            (Controls::Slider { field, .. } | Controls::Number { field, .. }, 1) => {
                match typed_number(row, &field.stringValue().to_string()) {
                    Typed::Value(v, w) => (v, w),
                    Typed::Invalid => {
                        self.redraw_row(index);
                        return;
                    }
                }
            }
            (Controls::Number { stepper, .. }, 2) => {
                let n = stepper.doubleValue() as i64;
                match typed_number(row, &n.to_string()) {
                    Typed::Value(v, w) => (v, w),
                    Typed::Invalid => return,
                }
            }
            (Controls::Select { popup, values }, _) => {
                let i = usize::try_from(popup.indexOfSelectedItem()).ok();
                let Some(v) = i.and_then(|i| values.borrow().get(i).cloned()) else {
                    return;
                };
                (Val::Str(v), None)
            }
            (Controls::Colour(w), _) => {
                let Some(hex) = color_hex(&w.color()) else {
                    return;
                };
                // A colour well pick is a colour panel change: previewed, and written on idle or
                // at most every 125 ms (P-2, the same path as the "Custom" swatch panel).
                self.panel_drag(index, Val::Str(hex));
                return;
            }
            (Controls::Text(f), _) => {
                let text = f.stringValue().to_string();
                match row.control {
                    Control::Text(TextKind::Schemes) => match validate_schemes(&text) {
                        Ok(l) => (Val::List(l), None),
                        Err(e) => {
                            self.reject(index, &e);
                            return;
                        }
                    },
                    Control::Text(TextKind::Separators) => match validate_separators(&text) {
                        Ok(s) => (Val::Str(s), None),
                        Err(e) => {
                            self.reject(index, &e);
                            return;
                        }
                    },
                    _ => {
                        // `font.family` is a pop-up; no other free text exists.
                        return;
                    }
                }
            }
            _ => return,
        };
        self.write_control(index, &ui.controls, val, warning);
    }

    /// A control's value: a text field or a toggle is written after the debounce (P-3); a pop-up
    /// or a segmented control is written at once.
    fn write_control(&self, index: usize, controls: &Controls, val: Val, warning: Option<String>) {
        let key = self.key_at(index);
        if matches!(
            controls,
            Controls::Toggle(_)
                | Controls::Slider { .. }
                | Controls::Number { .. }
                | Controls::Text(_)
        ) {
            self.stage(Staged {
                index,
                key,
                val,
                warning,
                ends_drag: false,
                seq: 0,
            });
        } else {
            self.commit(&Change::set(key, val), warning);
        }
    }

    /// A text value the window refuses: the message under the row, the field back to the file.
    fn reject(&self, index: usize, message: &str) {
        let mut layout = false;
        if let Some(ui) = self.row_ui(index) {
            layout |= set_text(&ui.warn, Some(message));
        }
        let model = self.model.borrow();
        if let Some(ui) = self.row_ui(index) {
            let view = model.row(ui.row);
            let notes = self.notes.borrow();
            // Keep the message: `update_row` would replace it with the model's.
            layout |= self.update_row(ui, &view, &notes);
            layout |= set_text(&ui.warn, Some(message));
        }
        self.fit_after_layout(layout);
    }

    fn redraw_row(&self, index: usize) {
        if let Some(ui) = self.row_ui(index) {
            let model = self.model.borrow();
            let view = model.row(ui.row);
            let layout = self.update_row(ui, &view, &self.notes.borrow());
            self.fit_after_layout(layout);
        }
    }

    /// A drag step (slider, colour): previewed, not written. The release writes it at once.
    fn drag(&self, index: usize, val: Val, final_step: bool) {
        let key = self.key_at(index);
        if !final_step {
            // A slider step is a preview only: the file is not written during the drag (P-2).
            // The dragged row's number follows the knob; the other rows keep their text.
            (self.deps.preview)(key, &val);
            self.redraw_field(index, &val);
            return;
        }
        self.cancel_flush();
        // A staged value of another key is written first, so the writes keep their order; a
        // staged value of this key is superseded by the release.
        let staged = self.staged.borrow_mut().take();
        if let Some(s) = staged.filter(|s| s.key != key) {
            self.submit_staged(s);
        }
        let write = self.staged.borrow_mut().release(Staged {
            index,
            key,
            val,
            warning: None,
            ends_drag: true,
            seq: 0,
        });
        self.active_row.set(Some(index));
        if let Some(s) = write {
            self.submit_staged(s);
        } else {
            // Nothing to write, but the release still ends the preview and redraws (P-1).
            (self.deps.preview_end)(None);
            self.update_all();
        }
        self.active_row.set(None);
    }

    /// The text beside a slider's knob, set to `val` (only the dragged row changes).
    fn redraw_field(&self, index: usize, val: &Val) {
        let Some(ui) = self.row_ui(index) else {
            return;
        };
        let Control::Slider(s) = ui.row.control else {
            return;
        };
        if let (Controls::Slider { field, .. }, Some(x)) = (&ui.controls, val_f64(val)) {
            set_str(field, &shown(x, f64::from(s.step), s.unit));
        }
    }

    /// A colour panel pick: previewed at once, written once the panel has been idle for the
    /// debounce; that write ends the preview (see [`Self::settled`]).
    fn panel_drag(&self, index: usize, val: Val) {
        let key = self.key_at(index);
        (self.deps.preview)(key, &val);
        let seq = self.pick_seq.get() + 1;
        self.pick_seq.set(seq);
        self.stage(Staged {
            index,
            key,
            val,
            warning: None,
            ends_drag: true,
            seq,
        });
    }

    /// Stages a value for the debounced write (text fields, toggles, colour picks). A staged
    /// value of another key is written first.
    fn stage(&self, s: Staged) {
        // The inline writer has no timer (the self-test rig): it writes at once.
        if matches!(&*self.writer.borrow(), Writer::Inline) {
            self.flush_staged();
            self.submit_staged(s);
            return;
        }
        let other = self
            .staged
            .borrow()
            .pending()
            .is_some_and(|p| p.key != s.key);
        if other {
            let displaced = self.staged.borrow_mut().take();
            if let Some(d) = displaced {
                self.submit_staged(d);
            }
        }
        self.staged.borrow_mut().stage(s);
        self.schedule_flush();
    }

    fn schedule_flush(&self) {
        let t = self.target();
        // The timer runs in the common run-loop modes, so it also fires during mouse tracking.
        // SAFETY: the run-loop mode constant of AppKit.
        let modes = NSArray::from_slice(&[unsafe { NSRunLoopCommonModes }]);
        // SAFETY: `flushPending:` is implemented by the target, which this window owns.
        unsafe {
            objc2_foundation::NSObject::cancelPreviousPerformRequestsWithTarget(t);
            t.performSelector_withObject_afterDelay_inModes(
                sel!(flushPending:),
                None,
                DEBOUNCE.as_secs_f64(),
                &modes,
            );
        }
    }

    fn cancel_flush(&self) {
        // SAFETY: cancels delayed performs on the target this window owns.
        unsafe {
            objc2_foundation::NSObject::cancelPreviousPerformRequestsWithTarget(self.target());
        };
    }

    /// The debounce ran out: the staged value is written.
    fn flush_pending(&self) {
        let write = self.staged.borrow_mut().take();
        match write {
            Some(s) => self.submit_staged(s),
            // The trailing flush always ends with a full redraw (P-1).
            None => self.update_all(),
        }
    }

    /// Writes the staged value now, without the debounce (the window closes, the app quits).
    fn flush_staged(&self) {
        let write = self.staged.borrow_mut().take();
        if let Some(s) = write {
            self.submit_staged(s);
        }
    }

    /// Writes one change at once (pop-ups, segmented controls, swatches, Default). A staged
    /// value goes first, so the writes keep their order.
    fn commit(&self, change: &Change, warning: Option<String>) {
        self.flush_staged();
        self.submit(change, warning, false, 0);
    }

    fn submit_staged(&self, s: Staged) {
        let change = Change::set(s.key, s.val);
        self.submit(&change, s.warning, s.ends_drag, s.seq);
    }

    /// Hands one write to the writer (P-3). The model checks and prepares it here; a write it
    /// refuses ends at once.
    fn submit(&self, change: &Change, warning: Option<String>, ends_drag: bool, seq: u64) {
        let tag = Tag {
            ends_drag,
            had_messages: self.model.borrow().has_messages(),
            seq,
        };
        let prepared = self.model.borrow().begin(change, warning);
        match prepared {
            Ok(job) => {
                let done = self.writer.borrow().submit(job, tag.clone());
                if let Some(c) = done {
                    self.write_done(c);
                }
            }
            Err(outcome) => self.settled(&change.path(), &tag, false, Some(reason(&outcome))),
        }
    }

    /// A finished write, on the main thread (`UserEvent::SettingsWrote`): the model takes the
    /// result (the reload of the file just written goes out here) and the window settles.
    fn write_done(&self, c: Completed) {
        let Completed { tag, done } = c;
        let key = done.key().to_owned();
        let outcome = self.model.borrow_mut().finish(done);
        #[cfg(feature = "e2e-hooks")]
        if outcome.written {
            crate::win::perf_counts::bump(&crate::win::perf_counts::FILE_WRITES);
        }
        let error = (!outcome.written).then(|| reason(&outcome));
        self.settled(&key, &tag, outcome.written, error);
    }

    /// The end of a write: the written hook, a drag's preview end (with the reason when it was
    /// refused), and the redraw. The preview stays until this runs, so the windows show the
    /// dragged value until the write has completed.
    fn settled(&self, key: &str, tag: &Tag, written: bool, error: Option<String>) {
        if written {
            (self.deps.wrote)(key);
        }
        if tag.ends_drag && error.is_some() {
            self.active_row.set(None);
        }
        // A colour pick superseded by a newer one keeps the preview: that pick's write ends it (F3).
        if ends_preview(tag, self.pick_seq.get()) {
            (self.deps.preview_end)(error);
        }
        let messages = self.model.borrow().has_messages();
        // A drag tick redraws its row and the rows that name its key (P-1); any other write
        // redraws everything, as the rows of a pop-up or a toggle can depend on other keys.
        match self.index_of_key(key) {
            Some(index) if tag.ends_drag && written && !tag.had_messages && !messages => {
                self.redraw_written(index, key);
            }
            _ => self.update_all(),
        }
    }

    /// The row that edits `key`, if any row shows it now.
    fn index_of_key(&self, key: &str) -> Option<usize> {
        (0..rows::ROWS.len()).find(|&i| self.key_at(i) == key)
    }

    /// One written change: redraws only the row at `index` and the rows whose dependencies name
    /// `key` (P-1).
    fn redraw_written(&self, index: usize, key: &str) {
        let ui = self.ui();
        let model = self.model.borrow();
        let notes = self.notes.borrow();
        let mut layout = false;
        for (i, r) in ui.rows.iter().enumerate() {
            let Some(r) = r else { continue };
            let depends = r.row.deps.iter().any(|d| d.watches(key));
            if i == index || depends {
                let view = model.row(r.row);
                layout |= self.update_row(r, &view, &notes);
            }
        }
        self.update_banner(model.banner());
        self.fit_after_layout(layout);
    }

    fn swatch_picked(&self, sender: &NSControl) {
        let t = sender.tag();
        let Some((index, _)) = self.index_of(sender) else {
            return;
        };
        let chip = usize::try_from(t.div_euclid(PART * 10)).unwrap_or(0);
        let Some(ui) = self.row_ui(index) else { return };
        let Control::Swatches(sw) = ui.row.control else {
            return;
        };
        if let Some((_, hex)) = sw.get(chip) {
            self.commit(&Change::set(ui.row.key, Val::Str((*hex).to_owned())), None);
        } else {
            // "Custom": the system colour panel, on the user's click.
            self.custom_row.set(Some(index));
            let panel = NSColorPanel::sharedColorPanel(self.mtm);
            // SAFETY: `customColour:` is implemented by the target, which this window owns.
            unsafe {
                panel.setTarget(Some(self.target()));
                panel.setAction(Some(sel!(customColour:)));
            }
            panel.makeKeyAndOrderFront(None);
        }
    }

    fn custom_colour_changed(&self, _sender: Option<&AnyObject>) {
        let Some(index) = self.custom_row.get() else {
            return;
        };
        let panel = NSColorPanel::sharedColorPanel(self.mtm);
        if let Some(hex) = color_hex(&panel.color()) {
            self.panel_drag(index, Val::Str(hex));
        }
    }

    fn default_pressed(&self, sender: &NSControl) {
        let Some((index, _)) = self.index_of(sender) else {
            return;
        };
        self.commit(&Change::remove(self.key_at(index)), None);
    }

    fn button_pressed(&self, sender: &NSControl) {
        let Some((index, _)) = self.index_of(sender) else {
            return;
        };
        let Some(ui) = self.row_ui(index) else { return };
        match ui.row.control {
            Control::Button(ButtonAction::PlaySample) => self.play_sample(),
            Control::Button(ButtonAction::OpenConfig) => (self.deps.open_config)(),
            Control::Button(ButtonAction::ClaudeResume) => {
                let result = (self.deps.claude_resume)(true);
                if let Err(e) = &result {
                    tracing::warn!(error = %e, "claude resume");
                    claude_resume_alert(self.mtm, e);
                }
                self.claude_resume_set(&result);
            }
            _ => {}
        }
    }

    /// Stores a Claude resume state read or switched and redraws its row.
    fn claude_resume_set(&self, result: &Result<crate::claude_hooks::State, String>) {
        let state = match result {
            Ok(s) => *s,
            Err(_) => {
                (self.deps.claude_resume)(false).unwrap_or(crate::claude_hooks::State::Unreadable)
            }
        };
        if self.deps.claude_state.replace(state) != state {
            self.update_all();
        }
    }

    /// Play sample: the pack and volume shown in the window, even before they are written.
    fn play_sample(&self) {
        let pack = match self.row_ui_for("sound.pack").map(|r| &r.controls) {
            Some(Controls::Select { popup, values }) => {
                usize::try_from(popup.indexOfSelectedItem())
                    .ok()
                    .and_then(|i| values.borrow().get(i).cloned())
            }
            _ => None,
        };
        let pack = match pack.as_deref() {
            Some("typewriter") => inkterm_audio::Pack::Typewriter,
            _ => inkterm_audio::Pack::Mechanical,
        };
        let volume = match self
            .row_ui_for("sound.volume")
            .map(|r| (&r.controls, r.row.control))
        {
            Some((Controls::Slider { slider, .. }, Control::Slider(s))) => val_f64(&stepped(
                &s,
                Kind::Float { min: 0.0, max: 1.0 },
                slider.doubleValue(),
            ))
            .unwrap_or(0.5)
                as f32,
            _ => 0.5,
        };
        (self.deps.play_sample)(pack, volume);
    }

    fn revert_pressed(&self) {
        let out = self.model.borrow_mut().revert();
        tracing::info!(written = out.written, "settings revert");
        self.update_all();
    }

    fn open_config(&self) {
        (self.deps.open_config)();
    }

    // ---- the kitty confirmation (FR-SET-7) ----

    fn confirm_kitty(&self, index: usize) {
        let weak = self.weak.clone();
        (self.deps.confirm_kitty)(
            &self.window,
            Box::new(move |ok| {
                let Some(inner) = weak.upgrade() else { return };
                if ok {
                    inner.commit(
                        &Change::set("images.kitty_file_transfer", Val::Bool(true)),
                        None,
                    );
                } else {
                    // Cancel writes nothing; the switch goes back to the file's value.
                    inner.redraw_row(index);
                }
            }),
        );
    }

    // ---- the shortcut recorder (FR-SET-2) ----

    fn recorder_pressed(&self, sender: &NSControl) {
        let Some((index, _)) = self.index_of(sender) else {
            return;
        };
        if self.recording_row.get() == Some(index) {
            self.end_recording(None);
            return;
        }
        self.end_recording(None);
        self.begin_recording(index);
        self.install_monitor();
    }

    /// Starts recording for the shortcut row `index`: the global hotkey is released (Carbon
    /// would consume the chord before the window sees it) and the field asks for the keys.
    fn begin_recording(&self, index: usize) {
        self.recording.borrow_mut().start();
        self.recording_row.set(Some(index));
        if let Some(Controls::Shortcut(b)) = self.row_ui(index).map(|r| &r.controls) {
            b.setTitle(&NSString::from_str("Press the new keys\u{2026}"));
        }
    }

    fn install_monitor(&self) {
        let weak = self.weak.clone();
        let block = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit passes a valid event for the duration of the call.
            let ev = unsafe { event.as_ref() };
            let Some(inner) = weak.upgrade() else {
                return event.as_ptr();
            };
            inner.monitor_event(ev, event.as_ptr())
        });
        // SAFETY: the block returns the event or null (swallowed), as the monitor contract
        // requires; local monitors run on the main thread, and the block only touches state of
        // this window. The monitor is scoped to this window in `monitor_event`.
        let token = unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                NSEventMask::KeyDown | NSEventMask::LeftMouseDown,
                &block,
            )
        };
        *self.monitor.borrow_mut() = token;
    }

    /// A key or click while recording: only events of this window are looked at.
    fn monitor_event(&self, ev: &NSEvent, raw: *mut NSEvent) -> *mut NSEvent {
        if !self.recording.borrow().is_active() {
            return raw;
        }
        let in_window = ev
            .window(self.mtm)
            .is_some_and(|w| std::ptr::eq(&raw const *w, &raw const *self.window));
        if !in_window {
            return raw;
        }
        if ev.r#type() == NSEventType::LeftMouseDown {
            // A click anywhere else ends the recording (the click itself goes on).
            let on_button = self
                .recording_row
                .get()
                .and_then(|i| self.row_ui(i))
                .is_some_and(|r| match &r.controls {
                    Controls::Shortcut(b) => {
                        let p = b.convertPoint_fromView(ev.locationInWindow(), None);
                        let r = b.bounds();
                        p.x >= r.origin.x
                            && p.x <= r.origin.x + r.size.width
                            && p.y >= r.origin.y
                            && p.y <= r.origin.y + r.size.height
                    }
                    _ => false,
                });
            if !on_button {
                self.end_recording(None);
            }
            return raw;
        }
        let mods = mods_of(ev);
        let result = logic::record(ev.keyCode(), mods, &self.bindings.borrow());
        match result {
            Recorded::Ignore => raw,
            Recorded::Refused(msg) => {
                if let Some(i) = self.recording_row.get()
                    && let Some(ui) = self.row_ui(i)
                {
                    set_text(&ui.warn, Some(&msg));
                }
                std::ptr::null_mut()
            }
            other => {
                self.end_recording(Some(other));
                std::ptr::null_mut()
            }
        }
    }

    /// Ends recording (taking the global hotkey back) and applies what ended it.
    fn end_recording(&self, result: Option<Recorded>) {
        let Some(index) = self.recording_row.take() else {
            return;
        };
        if let Some(token) = self.monitor.borrow_mut().take() {
            // SAFETY: `token` is what `addLocalMonitor...` returned.
            unsafe { NSEvent::removeMonitor(&token) };
        }
        self.recording.borrow_mut().end();
        match result {
            Some(Recorded::Chord(chord, conflict)) => {
                self.commit(
                    &Change::set("hotkey_window.key", Val::Str(chord.to_string())),
                    conflict,
                );
            }
            Some(Recorded::Clear) => {
                // The field shows nothing; the file keeps its chord until something is typed.
                if let Some(Controls::Shortcut(b)) = self.row_ui(index).map(|r| &r.controls) {
                    b.setTitle(&NSString::from_str("Not set"));
                }
            }
            _ => self.redraw_row(index),
        }
    }

    /// The window losing the keys cancels a recording.
    fn observe_resign(&self) {
        let weak = self.weak.clone();
        let block = RcBlock::new(move |_n: NonNull<NSNotification>| {
            if let Some(inner) = weak.upgrade() {
                inner.end_recording(None);
                // The window hides or loses focus: a staged write does not wait for the debounce.
                inner.flush_staged();
            }
        });
        let centre = NSNotificationCenter::defaultCenter();
        // SAFETY: the name is an AppKit constant; the block runs synchronously on the main
        // thread and only touches state of this window.
        let token = unsafe {
            centre.addObserverForName_object_queue_usingBlock(
                Some(NSWindowDidResignKeyNotification),
                Some(&*self.window),
                None,
                &block,
            )
        };
        *self.resign.borrow_mut() = Some(token);
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(t) = self.monitor.get_mut().take() {
            // SAFETY: the token `addLocalMonitor...` returned.
            unsafe { NSEvent::removeMonitor(&t) };
        }
        if let Some(t) = self.resign.get_mut().take() {
            // SAFETY: the token `addObserverForName...` returned on this centre.
            unsafe {
                NSNotificationCenter::defaultCenter()
                    .removeObserver(AsRef::<AnyObject>::as_ref(&*t));
            }
        }
        WINDOW_PTR.with(|p| p.set(0));
    }
}

/// Shows `text` in `f`, hidden when there is none. True when the shown text or its visibility
/// changed.
fn set_text(f: &objc2_app_kit::NSTextField, text: Option<&str>) -> bool {
    let text = text.filter(|t| !t.is_empty()).unwrap_or("");
    let mut changed = set_str(f, text);
    changed |= set_hidden(f, text.is_empty());
    changed
}

/// The chord as the shortcut field shows it.
fn chord_title(s: &str) -> String {
    Chord::parse(s).map_or_else(|_| s.to_owned(), crate::menu::display_chord)
}

fn mods_of(ev: &NSEvent) -> Mods {
    use objc2_app_kit::NSEventModifierFlags as F;
    let f = ev.modifierFlags();
    Mods {
        cmd: f.contains(F::Command),
        ctrl: f.contains(F::Control),
        opt: f.contains(F::Option),
        shift: f.contains(F::Shift),
    }
}

/// A control action that is not part of a drag: a release, a key, or a call without an event.
fn current_step_is_final() -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return true;
    };
    NSApplication::sharedApplication(mtm)
        .currentEvent()
        .is_none_or(|e| {
            !matches!(
                e.r#type(),
                NSEventType::LeftMouseDown | NSEventType::LeftMouseDragged
            )
        })
}

/// `#RRGGBB` of a colour, converted to sRGB first (a Display P3 pick is written as its sRGB
/// value).
pub(crate) fn color_hex(c: &NSColor) -> Option<String> {
    let srgb = c.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    Some(hex_srgb(
        srgb.redComponent(),
        srgb.greenComponent(),
        srgb.blueComponent(),
    ))
}

/// The Claude resume button's title for `state`.
pub(crate) fn claude_resume_title(state: crate::claude_hooks::State) -> &'static str {
    match state {
        crate::claude_hooks::State::Enabled => "Remove Claude resume",
        crate::claude_hooks::State::NotEnabled => "Enable Claude resume",
        crate::claude_hooks::State::Unreadable => "Claude settings unreadable",
    }
}

/// Tells the user why Enable or Remove Claude resume did not finish.
fn claude_resume_alert(mtm: MainThreadMarker, error: &str) {
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.setMessageText(&NSString::from_str("Claude resume was not changed"));
    alert.setInformativeText(&NSString::from_str(error));
    let _ = alert.runModal();
}

/// The kitty confirmation sheet's alert (FR-SET-7): Cancel is the default button.
pub(crate) fn kitty_alert(mtm: MainThreadMarker) -> Retained<NSAlert> {
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.setMessageText(&NSString::from_str("Turn on kitty file transfer?"));
    alert.setInformativeText(&NSString::from_str(
        "Programs running in Inkterm will be able to ask it to read local files by path and \
         send their contents into the terminal (SEC-5). Turn on?",
    ));
    // The first button is the default (Return): Cancel; Esc cancels too.
    let cancel = alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    cancel.setKeyEquivalent(&NSString::from_str("\r"));
    let turn_on = alert.addButtonWithTitle(&NSString::from_str("Turn On"));
    turn_on.setKeyEquivalent(&NSString::from_str(""));
    alert
}

/// Whether a sheet response turns the setting on: only Turn On (the second button). Cancel,
/// Abort, Stop and any other end of the sheet mean not enabled.
pub(crate) fn kitty_decision(response: objc2_app_kit::NSModalResponse) -> bool {
    response == NSAlertSecondButtonReturn
}

/// Shows the confirmation as a sheet on `window`; `done(true)` only for Turn On.
pub(crate) fn kitty_sheet(mtm: MainThreadMarker, window: &NSWindow, done: Box<dyn FnOnce(bool)>) {
    let alert = kitty_alert(mtm);
    let done = RefCell::new(Some(done));
    let block = RcBlock::new(move |response: objc2_app_kit::NSModalResponse| {
        if let Some(d) = done.borrow_mut().take() {
            d(kitty_decision(response));
        }
    });
    alert.beginSheetModalForWindow_completionHandler(window, Some(&block));
}

#[cfg(test)]
mod tests {
    use super::kitty_decision;
    use objc2_app_kit::{
        NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSAlertThirdButtonReturn,
        NSModalResponseAbort, NSModalResponseCancel, NSModalResponseContinue, NSModalResponseOK,
        NSModalResponseStop,
    };

    #[test]
    fn set_kitty_transfer_confirm_only_turn_on_enables() {
        assert!(kitty_decision(NSAlertSecondButtonReturn));
        for r in [
            NSAlertFirstButtonReturn,
            NSAlertThirdButtonReturn,
            NSModalResponseOK,
            NSModalResponseCancel,
            NSModalResponseStop,
            NSModalResponseAbort,
            NSModalResponseContinue,
            0,
            -1,
            i32::MAX as isize,
        ] {
            assert!(!kitty_decision(r), "{r}");
        }
    }
}
