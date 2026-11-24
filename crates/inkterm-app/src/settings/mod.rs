//! The Settings window (SPEC 4.13, `docs/specs/settings-window.md`): a native AppKit window that
//! edits the same TOML file the app loads.
//!
//! - `logic`: palette and contrast, drag coalescing, the shortcut recorder's rules (no AppKit).
//! - `classes`: the Objective-C classes (action target, drawn buttons, flipped view).
//! - `build`: the views, built from the row table of `inkterm_config::rows`.
//! - this file: the window state [`Inner`], the control handlers and the public
//!   [`SettingsWindow`] the app drives.
//!
//! One control change is one `inkterm_config::settings::Settings::apply`: re-read the file, edit
//! the one key, replace the file atomically, load it once and hand the result to the app's
//! reload path (`Deps::reload`). The window never holds a second configuration.
//!
//! `unsafe` only for AppKit calls that need it, each with its SAFETY note.

mod build;
mod classes;
pub(crate) mod logic;
#[cfg(debug_assertions)]
pub(crate) mod selftest;
mod widgets;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::rc::{Rc, Weak};
use std::time::Instant;

use block2::RcBlock;
use inkterm_config::keys::{Action, Chord, Mods};
use inkterm_config::rows::{self, ButtonAction, Control, Options, Row, Section, TextKind};
use inkterm_config::schema::{Config, Kind, Val};
use inkterm_config::settings::{
    Banner as ModelBanner, Notes, ReloadSink, RowView, Settings, Typed, effective_note, hex_srgb,
    stepped, typed_number, validate_schemes, validate_separators,
};
use inkterm_config::store::{Change, Policy};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAlertSecondButtonReturn, NSAlertStyle, NSAppearance, NSAppearanceCustomization as _,
    NSAppearanceNameAqua, NSApplication, NSBackingStoreType, NSColor, NSColorPanel, NSColorSpace,
    NSColorWell, NSControl, NSControlStateValueOff, NSControlStateValueOn, NSEvent, NSEventMask,
    NSEventType, NSPopUpButton, NSWindow, NSWindowDidResignKeyNotification, NSWindowStyleMask,
};
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSObjectNSDelayedPerforming as _, NSPoint, NSRect,
    NSSize, NSString,
};

use self::build::{Controls, PART, RowUi, Ui, WINDOW, parse_hex, shown};
use self::classes::{DrawnButton, Look, Target};
use self::logic::{Coalescer, Recorded, Recording, palette, swatch_needs_outline};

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
    /// Opens the config file in the default editor (`open_config_file`).
    pub(crate) open_config: Box<dyn Fn()>,
    /// Plays the sample with the pack and volume shown in the window.
    pub(crate) play_sample: Box<dyn Fn(inkterm_audio::Pack, f32)>,
    /// Releases (`true`) or takes back (`false`) the global hotkey registration.
    pub(crate) suspend_hotkey: Box<dyn Fn(bool)>,
    /// Asks before `images.kitty_file_transfer` goes on; calls back with the answer.
    pub(crate) confirm_kitty: ConfirmSheet,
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
    coalescer: RefCell<Coalescer<(usize, Val)>>,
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

/// The closures of [`Deps`] the window keeps.
struct DepsRest {
    wrote: Box<dyn Fn(&str)>,
    open_config: Box<dyn Fn()>,
    play_sample: Box<dyn Fn(inkterm_audio::Pack, f32)>,
    confirm_kitty: ConfirmSheet,
}

/// The Settings window the app owns: created on the first Cmd+, and kept (FR-SET-1).
#[derive(Clone)]
pub(crate) struct SettingsWindow {
    inner: Rc<Inner>,
}

const FRAME_NAME: &str = "InktermSettings";

impl SettingsWindow {
    /// Builds the window (not shown).
    pub(crate) fn new(mtm: MainThreadMarker, deps: Deps) -> Self {
        let Deps {
            path,
            policy,
            last_good,
            reload,
            wrote,
            open_config,
            play_sample,
            suspend_hotkey,
            confirm_kitty,
        } = deps;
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
                open_config,
                play_sample,
                confirm_kitty,
            },
            section: Cell::new(Section::General),
            notes: RefCell::new(Notes::default()),
            bindings: RefCell::new(bindings),
            coalescer: RefCell::new(Coalescer::default()),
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
        inner.update_all();
        Self { inner }
    }

    /// Brings the window to the front and makes it key; the first time it is centred on the
    /// screen of the key terminal window (or restored by AppKit's frame autosave).
    pub(crate) fn show(&self, last_good: &Config, notes: Notes) {
        let i = &self.inner;
        i.refresh(last_good, notes);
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

/// The text of a row follows the key it edits now (the colour row under each scheme).
fn set_row_texts(ui: &RowUi, view: &RowView) {
    ui.name.setStringValue(&NSString::from_str(view.label));
    if let Some(h) = &ui.hint {
        h.setStringValue(&NSString::from_str(view.hint));
    }
    if let Some(k) = &ui.key_line {
        k.setStringValue(&NSString::from_str(view.key));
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
    popup.selectItemAtIndex(at.cast_signed());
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
        c.setEnabled(interactive);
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

/// Paints a colour well and, for a pale colour, its 1 px outline in ink (FR-SET-1, D304).
fn paint_colour_well(w: &NSColorWell, rgb: (u8, u8, u8)) {
    w.setColor(&classes::srgb(rgb, 1.0));
    // A pale colour vanishes on the window: a 1 px outline in ink (FR-SET-1).
    let width = if swatch_needs_outline(rgb, palette::PAPER) {
        1.0
    } else {
        0.0
    };
    // SAFETY: the well is layer-backed (build.rs), so `layer` is its CALayer;
    // `setBorderWidth:`, `setBorderColor:` and `CGColor` have these signatures,
    // and the ink colour lives until the call returns.
    unsafe {
        let layer: Option<Retained<AnyObject>> = msg_send![w, layer];
        if let Some(layer) = layer {
            let _: () = msg_send![&*layer, setBorderWidth: width];
            let ink = classes::srgb(palette::SECONDARY, 1.0);
            let cg: *const std::ffi::c_void = msg_send![&*ink, CGColor];
            let _: () = msg_send![&*layer, setBorderColor: cg];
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
        *self.notes.borrow_mut() = notes;
        *self.bindings.borrow_mut() = last_good.keybindings();
        self.model.borrow_mut().refresh(last_good);
        self.refill_profile_pops();
        self.update_all();
    }

    fn show_section(&self, section: Section) {
        let i = Section::ALL.iter().position(|s| *s == section).unwrap_or(0);
        self.section.set(section);
        let ui = self.ui();
        for (n, b) in ui.sidebar.iter().enumerate() {
            b.set_look(Look::Section { selected: n == i });
        }
        if let Some(doc) = ui.docs.get(i) {
            ui.scroll.setDocumentView(Some(doc));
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
        let ui = self.ui();
        let model = self.model.borrow();
        let notes = self.notes.borrow();
        for r in ui.rows.iter().flatten() {
            let view = model.row(r.row);
            self.update_row(r, &view, &notes);
        }
        self.update_banner(model.banner());
        // Notes, warnings and the banner change the height of rows: keep each document as tall
        // as its rows.
        for (doc, column) in ui.docs.iter().zip(&ui.columns) {
            build::fit_document(doc, column);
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
        b.text.setStringValue(&NSString::from_str(&text));
        b.revert.setHidden(!revert);
        b.boxed.setHidden(!show);
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one arm per control type of FR-SET-2"
    )]
    /// The key row `index` reads and writes now: the active scheme's key for the colour row
    /// (D303), else the row's own.
    fn key_at(&self, index: usize) -> &'static str {
        let Some(row) = rows::ROWS.get(index) else {
            return "";
        };
        self.model.borrow().key_of(row)
    }

    fn update_row(&self, ui: &RowUi, view: &RowView, notes: &Notes) {
        let row = ui.row;
        let interactive = !view.dimmed && !view.locked;
        set_row_texts(ui, view);
        ui.root.setAlphaValue(if view.dimmed {
            logic::palette::DIMMED_ALPHA
        } else {
            1.0
        });
        // The line under the key: a profile override, else a difference in effective value.
        let note = match &view.profile {
            Some(p) => Some(format!("Set in [profiles.{p}]")),
            None => effective_note(row.key, notes).map(str::to_owned),
        };
        set_text(&ui.note, note.as_deref());
        ui.profile_button.setHidden(view.profile.is_none());
        set_text(&ui.warn, view.error.as_deref().or(view.warning.as_deref()));
        if let Some(d) = &ui.default_button {
            d.setEnabled(view.is_set && !view.locked && !view.dimmed);
        }
        let skip_value =
            self.active_row.get() == rows::ROWS.iter().position(|r| std::ptr::eq(r, row));
        match &ui.controls {
            Controls::Toggle(s) => {
                s.setEnabled(interactive);
                if !skip_value {
                    s.set_state(if view.value == Val::Bool(true) {
                        NSControlStateValueOn
                    } else {
                        NSControlStateValueOff
                    });
                }
            }
            Controls::Segmented(c) => {
                c.setEnabled(interactive);
                if let (Control::Segmented(segs), Val::Str(v)) = (row.control, &view.value)
                    && let Some(i) = segs.iter().position(|s| s.1 == v)
                {
                    c.set_selected_segment(i.cast_signed());
                }
            }
            Controls::Slider { slider, field } => {
                slider.setEnabled(interactive);
                field.setEnabled(interactive);
                if let (Control::Slider(s), Some(x)) = (row.control, val_f64(&view.value)) {
                    if !skip_value {
                        slider.setDoubleValue(x.clamp(f64::from(s.min), f64::from(s.max)));
                    }
                    field.setStringValue(&NSString::from_str(&shown(x, f64::from(s.step), s.unit)));
                }
            }
            Controls::Number { field, stepper } => {
                field.setEnabled(interactive);
                stepper.setEnabled(interactive);
                if let Some(x) = val_f64(&view.value) {
                    field.setStringValue(&NSString::from_str(&format!("{}", x as i64)));
                    stepper.setDoubleValue(x);
                }
            }
            Controls::Select { popup, values } => {
                popup.setEnabled(interactive);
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
                w.setEnabled(interactive);
                if let Val::Str(v) = &view.value
                    && let Some(rgb) = parse_hex(v)
                {
                    paint_colour_well(w, rgb);
                }
            }
            Controls::Text(f) => {
                f.setEnabled(interactive);
                match &view.value {
                    Val::Str(s) => f.setStringValue(&NSString::from_str(s)),
                    Val::List(l) => f.setStringValue(&NSString::from_str(&l.join(", "))),
                    _ => {}
                }
            }
            Controls::Shortcut(b) => {
                b.setEnabled(interactive);
                if self.recording_row.get().is_none()
                    && let Val::Str(s) = &view.value
                {
                    b.setTitle(&NSString::from_str(&chord_title(s)));
                }
            }
            Controls::Button(b) => {
                let open = matches!(row.control, Control::Button(ButtonAction::OpenConfig));
                b.setEnabled(open || !view.dimmed);
            }
        }
    }

    /// The profile pop-ups list the profiles of the file now.
    fn refill_profile_pops(&self) {
        let names = self.profile_names();
        for r in self.ui().rows.iter().flatten() {
            if let (Controls::Select { popup, values }, Control::Select(Options::Profiles)) =
                (&r.controls, r.row.control)
            {
                popup.removeAllItems();
                for n in &names {
                    popup.addItemWithTitle(&NSString::from_str(n));
                }
                values.borrow_mut().clone_from(&names);
            }
        }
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
                self.drag(index, Val::Str(hex), false);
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
        self.commit(&Change::set(self.key_at(index), val), warning);
    }

    /// A text value the window refuses: the message under the row, the field back to the file.
    fn reject(&self, index: usize, message: &str) {
        if let Some(ui) = self.row_ui(index) {
            set_text(&ui.warn, Some(message));
        }
        let model = self.model.borrow();
        if let Some(ui) = self.row_ui(index) {
            let view = model.row(ui.row);
            let notes = self.notes.borrow();
            // Keep the message: `update_row` would replace it with the model's.
            self.update_row(ui, &view, &notes);
            set_text(&ui.warn, Some(message));
        }
    }

    fn redraw_row(&self, index: usize) {
        if let Some(ui) = self.row_ui(index) {
            let model = self.model.borrow();
            let view = model.row(ui.row);
            self.update_row(ui, &view, &self.notes.borrow());
        }
    }

    /// A drag step (slider, colour): at most one write per 100 ms, a trailing flush, and the
    /// final write on release (FR-SET-4).
    fn drag(&self, index: usize, val: Val, final_step: bool) {
        let item = (index, val);
        if final_step {
            self.cancel_flush();
            let write = self.coalescer.borrow_mut().release(item);
            if let Some((i, v)) = write {
                self.active_row.set(Some(i));
                self.commit(&Change::set(self.key_at(i), v), None);
                self.active_row.set(None);
            }
            return;
        }
        let write = self.coalescer.borrow_mut().step(Instant::now(), item);
        match write {
            Some((i, v)) => self.commit(&Change::set(self.key_at(i), v), None),
            None => self.schedule_flush(),
        }
    }

    fn schedule_flush(&self) {
        let t = self.target();
        // SAFETY: `flushPending:` is implemented by the target, which this window owns.
        unsafe {
            objc2_foundation::NSObject::cancelPreviousPerformRequestsWithTarget(t);
            t.performSelector_withObject_afterDelay(sel!(flushPending:), None, 0.12);
        }
    }

    fn cancel_flush(&self) {
        // SAFETY: cancels delayed performs on the target this window owns.
        unsafe {
            objc2_foundation::NSObject::cancelPreviousPerformRequestsWithTarget(self.target());
        };
    }

    fn flush_pending(&self) {
        let write = self.coalescer.borrow_mut().flush(Instant::now());
        if let Some((i, v)) = write {
            self.commit(&Change::set(self.key_at(i), v), None);
        }
    }

    /// Writes one change and redraws.
    fn commit(&self, change: &Change, warning: Option<String>) {
        let key = change.path();
        let outcome = self.model.borrow_mut().apply(change, warning);
        tracing::info!(
            key = %key,
            outcome = if outcome.written { "written" } else if outcome.error.is_some() { "failed" } else { "refused" },
            rebased = outcome.rebased,
            "settings write"
        );
        if outcome.written {
            (self.deps.wrote)(&key);
        }
        self.update_all();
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
            self.drag(index, Val::Str(hex), false);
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
            _ => {}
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

fn set_text(f: &objc2_app_kit::NSTextField, text: Option<&str>) {
    if let Some(t) = text.filter(|t| !t.is_empty()) {
        f.setStringValue(&NSString::from_str(t));
        f.setHidden(false);
    } else {
        f.setStringValue(&NSString::from_str(""));
        f.setHidden(true);
    }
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
