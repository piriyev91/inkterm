//! Building the Settings window's views from the row table (FR-SET-1, FR-SET-2). Every control
//! is a native AppKit control; the layout is fixed (the window is not resizable).

use std::cell::{Cell, RefCell};

use inkterm_config::rows::{
    self, ButtonAction, Control, Dep, Options, Row, Section, Slider, TextKind, Unit,
};
use inkterm_config::schema::Kind;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, Message as _, sel};
use objc2_app_kit::{
    NSAccessibility as _, NSAccessibilityRadioButtonRole, NSAccessibilityTabGroupRole, NSBox,
    NSBoxType, NSButton, NSColorWell, NSControl, NSControlSize, NSFont, NSFontDescriptor,
    NSFontManager, NSFontWeightBold, NSFontWeightRegular, NSLayoutAttribute,
    NSLayoutConstraintOrientation, NSPopUpButton, NSScrollView, NSSlider, NSStackView, NSStepper,
    NSTextAlignment, NSTextField, NSTitlePosition, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSArray, NSData, NSEdgeInsets, NSPoint, NSRect, NSSize, NSString};

use super::Inner;
use super::classes::{DrawnButton, FlippedView, Look, Target, srgb};
use super::logic::palette;
use super::widgets::{Segments, Switch};

/// Window and layout metrics, points.
pub(super) const WINDOW: (f64, f64) = (920.0, 660.0);
pub(super) const SIDEBAR_W: f64 = 212.0;
const CONTENT_W: f64 = WINDOW.0 - SIDEBAR_W;
const PAD: f64 = 32.0;
const ROW_W: f64 = CONTENT_W - 2.0 * PAD;
const FOOTER_H: f64 = 48.0;
/// The label column of a row; the control gets the rest of the row.
const LEFT_W: f64 = 300.0;

/// Tag arithmetic: the row index, and which part of the row a control is.
pub(super) const PART: isize = 10_000;

pub(super) fn tag(index: usize, part: isize) -> isize {
    isize::try_from(index).unwrap_or(0) + part * PART
}

/// One built row: the views the window updates in place.
pub(super) struct RowUi {
    pub(super) row: &'static Row,
    pub(super) root: Retained<NSStackView>,
    /// The label, the hint and the key line change with the active scheme (D303).
    pub(super) name: Retained<NSTextField>,
    pub(super) hint: Option<Retained<NSTextField>>,
    pub(super) key_line: Option<Retained<NSTextField>>,
    pub(super) note: Retained<NSTextField>,
    pub(super) warn: Retained<NSTextField>,
    pub(super) profile_button: Retained<NSButton>,
    pub(super) default_button: Option<Retained<NSButton>>,
    pub(super) controls: Controls,
}

pub(super) enum Controls {
    Toggle(Retained<Switch>),
    Segmented(Retained<Segments>),
    Slider {
        slider: Retained<NSSlider>,
        field: Retained<NSTextField>,
    },
    Number {
        field: Retained<NSTextField>,
        stepper: Retained<NSStepper>,
    },
    Select {
        popup: Retained<NSPopUpButton>,
        values: RefCell<Vec<String>>,
    },
    Swatches {
        chips: Vec<Retained<DrawnButton>>,
        custom: Cell<Option<(u8, u8, u8)>>,
    },
    Colour(Retained<NSColorWell>),
    Text(Retained<NSTextField>),
    Shortcut(Retained<NSButton>),
    Button(Retained<NSButton>),
}

pub(super) struct Banner {
    pub(super) boxed: Retained<NSBox>,
    pub(super) text: Retained<NSTextField>,
    pub(super) revert: Retained<NSButton>,
}

pub(super) struct Ui {
    pub(super) content: Retained<NSView>,
    pub(super) sidebar: Vec<Retained<DrawnButton>>,
    pub(super) scroll: Retained<NSScrollView>,
    pub(super) docs: Vec<Retained<FlippedView>>,
    /// The row column inside each document (its height follows the visible rows).
    pub(super) columns: Vec<Retained<NSStackView>>,
    /// Per section: its document must be fitted before it is shown (a row of it changed height
    /// while it was not on screen; P-1).
    pub(super) dirty_fit: Vec<Cell<bool>>,
    pub(super) banner: Banner,
    pub(super) rows: Vec<Option<RowUi>>,
}

thread_local! {
    static FONTS: RefCell<[Option<Retained<NSFontDescriptor>>; 2]> =
        const { RefCell::new([None, None]) };
}

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    fn CTFontManagerCreateFontDescriptorsFromData(data: *const AnyObject) -> *mut AnyObject;
}

/// The bundled Courier Prime as a font descriptor (regular = 0, bold = 1), made from the font
/// data compiled into the binary; no registration and no file path.
fn bundled(index: usize) -> Option<Retained<NSFontDescriptor>> {
    if let Some(d) = FONTS.with(|f| f.borrow()[index].clone()) {
        return Some(d);
    }
    let family = inkterm_render::text::bundled_family();
    let bytes = family.files.get(index)?;
    let data = NSData::with_bytes(bytes);
    // SAFETY: `data` is a live NSData (toll-free bridged to CFData); the call follows the
    // create rule, so the returned CFArray (an NSArray of font descriptors) is ours.
    let raw = unsafe { CTFontManagerCreateFontDescriptorsFromData(Retained::as_ptr(&data).cast()) };
    // SAFETY: `raw` is null or an owned NSArray of NSFontDescriptor, per the call above.
    let array: Retained<NSArray<NSFontDescriptor>> = unsafe { Retained::from_raw(raw.cast()) }?;
    let first = array.firstObject()?;
    FONTS.with(|f| f.borrow_mut()[index] = Some(first.clone()));
    Some(first)
}

/// Courier Prime (the artboard's face for titles and key lines); the system monospaced face if
/// the bundled one cannot be made.
pub(super) fn mono_font(size: f64, bold: bool) -> Retained<NSFont> {
    bundled(usize::from(bold))
        .and_then(|d| NSFont::fontWithDescriptor_size(&d, size))
        .unwrap_or_else(|| {
            // SAFETY: AppKit's weight constants.
            let w = unsafe {
                if bold {
                    NSFontWeightBold
                } else {
                    NSFontWeightRegular
                }
            };
            NSFont::monospacedSystemFontOfSize_weight(size, w)
        })
}

/// The system font.
pub(super) fn ui_font(size: f64, bold: bool) -> Retained<NSFont> {
    if bold {
        NSFont::boldSystemFontOfSize(size)
    } else {
        NSFont::systemFontOfSize(size)
    }
}

/// A view as `&NSView` (deref coercion up the class chain).
pub(super) fn v(x: &NSView) -> &NSView {
    x
}

/// An owned view of any control: `Retained<NSView>`.
macro_rules! up {
    ($x:expr) => {{
        let r: &NSView = &$x;
        r.retain()
    }};
}

pub(super) fn array(views: &[&NSView]) -> Retained<NSArray<NSView>> {
    NSArray::from_slice(views)
}

pub(super) fn label(
    mtm: MainThreadMarker,
    text: &str,
    font: &NSFont,
    rgb: (u8, u8, u8),
) -> Retained<NSTextField> {
    let f = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    f.setFont(Some(font));
    f.setTextColor(Some(&srgb(rgb, 1.0)));
    f
}

pub(super) fn wrapping(
    mtm: MainThreadMarker,
    text: &str,
    font: &NSFont,
    rgb: (u8, u8, u8),
    width: f64,
) -> Retained<NSTextField> {
    let f = NSTextField::wrappingLabelWithString(&NSString::from_str(text), mtm);
    f.setFont(Some(font));
    f.setTextColor(Some(&srgb(rgb, 1.0)));
    f.setPreferredMaxLayoutWidth(width);
    f
}

pub(super) fn size_constraint(view: &NSView, w: Option<f64>, h: Option<f64>) {
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    if let Some(w) = w {
        view.widthAnchor()
            .constraintEqualToConstant(w)
            .setActive(true);
    }
    if let Some(h) = h {
        view.heightAnchor()
            .constraintEqualToConstant(h)
            .setActive(true);
    }
}

/// `child` fills `parent` with `insets` (top, left, bottom, right).
/// Points `control` at `action` of `target`.
fn wire(control: &NSControl, target: &Target, action: objc2::runtime::Sel) {
    // SAFETY: every action wired here is implemented by `Target`, which the window state owns
    // for as long as the controls exist.
    unsafe {
        control.setTarget(Some(target));
        control.setAction(Some(action));
    }
}

/// Sizes the document of `section` to its rows (rows appear and disappear with notes, warnings
/// and profile overrides, so this runs when a row changed its layout; P-1). Other sections are
/// left alone.
pub(super) fn fit_document(ui: &Ui, section: usize) {
    #[cfg(feature = "e2e-hooks")]
    crate::win::perf_counts::bump(&crate::win::perf_counts::FIT_DOCUMENT);
    let (Some(doc), Some(column)) = (ui.docs.get(section), ui.columns.get(section)) else {
        return;
    };
    fit_to_rows(doc, column);
}

/// Sizes one document to its row column.
fn fit_to_rows(doc: &FlippedView, column: &NSStackView) {
    doc.layoutSubtreeIfNeeded();
    let h = column.fittingSize().height.max(300.0);
    doc.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(CONTENT_W, h),
    ));
    doc.layoutSubtreeIfNeeded();
}

pub(super) fn pin(child: &NSView, parent: &NSView, insets: (f64, f64, f64, f64)) {
    child.setTranslatesAutoresizingMaskIntoConstraints(false);
    child
        .topAnchor()
        .constraintEqualToAnchor_constant(&parent.topAnchor(), insets.0)
        .setActive(true);
    child
        .leadingAnchor()
        .constraintEqualToAnchor_constant(&parent.leadingAnchor(), insets.1)
        .setActive(true);
    child
        .bottomAnchor()
        .constraintEqualToAnchor_constant(&parent.bottomAnchor(), -insets.2)
        .setActive(true);
    child
        .trailingAnchor()
        .constraintEqualToAnchor_constant(&parent.trailingAnchor(), -insets.3)
        .setActive(true);
}

pub(super) fn stack(
    mtm: MainThreadMarker,
    views: &[&NSView],
    vertical: bool,
    spacing: f64,
) -> Retained<NSStackView> {
    let s = NSStackView::stackViewWithViews(&array(views), mtm);
    s.setOrientation(if vertical {
        NSUserInterfaceLayoutOrientation::Vertical
    } else {
        NSUserInterfaceLayoutOrientation::Horizontal
    });
    s.setSpacing(spacing);
    s.setTranslatesAutoresizingMaskIntoConstraints(false);
    s
}

pub(super) fn filled_box(mtm: MainThreadMarker, rgb: (u8, u8, u8), alpha: f64) -> Retained<NSBox> {
    let b = NSBox::new(mtm);
    b.setBoxType(NSBoxType::Custom);
    b.setTitlePosition(NSTitlePosition::NoTitle);
    b.setBorderWidth(0.0);
    b.setCornerRadius(0.0);
    b.setFillColor(&srgb(rgb, alpha));
    b.setContentViewMargins(NSSize::new(0.0, 0.0));
    b.setTranslatesAutoresizingMaskIntoConstraints(false);
    b
}

fn separator(mtm: MainThreadMarker) -> Retained<NSBox> {
    let b = NSBox::new(mtm);
    b.setBoxType(NSBoxType::Separator);
    b.setTranslatesAutoresizingMaskIntoConstraints(false);
    b
}

fn button(
    mtm: MainThreadMarker,
    title: &str,
    target: &Target,
    action: objc2::runtime::Sel,
) -> Retained<NSButton> {
    // SAFETY: `target` implements `action`; both outlive the button (the window state owns
    // the target).
    let b = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(title),
            Some(target.as_ref()),
            Some(action),
            mtm,
        )
    };
    b.setControlSize(NSControlSize::Small);
    b
}

pub(super) fn accessible(view: &NSView, label: &str, help: &str) {
    if view
        .accessibilityLabel()
        .is_none_or(|l| l.to_string() != label)
    {
        view.setAccessibilityLabel(Some(&NSString::from_str(label)));
    }
    if !help.is_empty()
        && view
            .accessibilityHelp()
            .is_none_or(|h| h.to_string() != help)
    {
        view.setAccessibilityHelp(Some(&NSString::from_str(help)));
    }
}

/// The help of a row's controls: its hint, then its key (A-013). The hint and the key are the
/// ones of the scheme in force, so the colour row names `paper.night_color` under night.
pub(super) fn row_help(hint: &str, key: &str) -> String {
    match (hint.is_empty(), key.is_empty()) {
        (_, true) => hint.to_owned(),
        (true, false) => key.to_owned(),
        (false, false) if hint.ends_with('.') => format!("{hint} {key}"),
        (false, false) => format!("{hint}. {key}"),
    }
}

/// Sets the label and help of a row's controls and of its Default button to the shown texts
/// (A-013): they follow the scheme like the visible label does.
pub(super) fn update_access(ui: &RowUi, label: &str, hint: &str, key: &str) {
    let help = row_help(hint, key);
    match &ui.controls {
        Controls::Toggle(c) => accessible(c, label, &help),
        Controls::Segmented(c) => accessible(c, label, &help),
        Controls::Slider { slider, .. } => accessible(slider, label, &help),
        Controls::Number { field, .. } => accessible(field, label, &help),
        Controls::Select { popup, .. } => accessible(popup, label, &help),
        Controls::Colour(c) => accessible(c, label, &help),
        Controls::Text(f) => accessible(f, label, &help),
        Controls::Shortcut(b) | Controls::Button(b) => accessible(b, label, &help),
        Controls::Swatches { .. } => {}
    }
    if let Some(b) = &ui.default_button {
        accessible(
            b,
            &format!("{label}: use the default"),
            "Removes the key from the file",
        );
    }
}

fn field(mtm: MainThreadMarker, width: f64, mono: bool) -> Retained<NSTextField> {
    let f = NSTextField::textFieldWithString(&NSString::from_str(""), mtm);
    f.setFont(Some(&*if mono {
        mono_font(12.0, false)
    } else {
        ui_font(12.0, false)
    }));
    f.setAlignment(NSTextAlignment::Right);
    f.setControlSize(NSControlSize::Small);
    size_constraint(&f, Some(width), None);
    if let Some(cell) = f.cell() {
        cell.setSendsActionOnEndEditing(true);
    }
    f
}

/// Digits after the point that `step` needs (`0.05` -> 2).
fn decimals(step: f64) -> usize {
    let t = format!("{step}");
    t.split_once('.').map_or(0, |(_, f)| f.len())
}

/// The text of a value in a slider's or number field: scaled, as many decimals as the step
/// has, no trailing zeros (`55%`, `14.5 pt`, `7`).
pub(super) fn shown(value: f64, step: f64, unit: Unit) -> String {
    let scale = unit.scale();
    let d = decimals(step * scale).min(6);
    let mut t = format!("{:.*}", d, value * scale);
    if t.contains('.') {
        t = t.trim_end_matches('0').trim_end_matches('.').to_owned();
    }
    format!("{t}{}", unit.suffix())
}

/// The families the Text > Font pop-up lists: installed fixed-pitch ones, then the bundled one.
pub(super) fn font_families(mtm: MainThreadMarker) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let fm = NSFontManager::sharedFontManager(mtm);
    for name in fm.availableFontFamilies() {
        let fam = name.to_string();
        // Fixed-pitch: the family's first member is.
        let fixed = fm
            .availableMembersOfFontFamily(&name)
            .and_then(|m| m.firstObject())
            .and_then(|member| member.firstObject())
            .and_then(|o| o.downcast::<NSString>().ok())
            .and_then(|ps| NSFont::fontWithName_size(&ps, 12.0))
            .is_some_and(|f| f.isFixedPitch());
        if fixed && !fam.starts_with('.') {
            out.push(fam);
        }
    }
    out.sort();
    out.dedup();
    let bundled = inkterm_render::text::bundled_family().family;
    if !out.contains(&bundled) {
        out.insert(0, bundled);
    }
    out
}

impl Inner {
    /// Builds the whole window content: sidebar, banner, one document per section, footer.
    pub(super) fn build_ui(&self, target: &Target, footer_path: &str) -> Ui {
        let mtm = self.mtm;
        let content = filled_box(mtm, palette::PAPER, 1.0);

        // ---- sidebar ----
        let sidebar_box = filled_box(mtm, palette::SIDEBAR, palette::SIDEBAR_ALPHA);
        size_constraint(&sidebar_box, Some(SIDEBAR_W), None);
        let mut sidebar = Vec::new();
        for (i, s) in Section::ALL.iter().enumerate() {
            let b = DrawnButton::new(mtm, Look::Section { selected: i == 0 }, s.title());
            wire(&b, target, sel!(sectionPicked:));
            b.setTag(isize::try_from(i).unwrap_or(0));
            size_constraint(&b, Some(SIDEBAR_W - 20.0), Some(32.0));
            // SAFETY: an immutable AppKit constant.
            b.setAccessibilityRole(Some(unsafe { NSAccessibilityRadioButtonRole }));
            accessible(&b, s.title(), "");
            sidebar.push(b);
        }
        let side_views: Vec<&NSView> = sidebar.iter().map(|b| v(b)).collect();
        let side_stack = stack(mtm, &side_views, true, 2.0);
        side_stack.setAlignment(NSLayoutAttribute::Leading);
        side_stack.setEdgeInsets(NSEdgeInsets {
            top: 24.0,
            left: 10.0,
            bottom: 10.0,
            right: 10.0,
        });
        // SAFETY: an immutable AppKit constant.
        side_stack.setAccessibilityRole(Some(unsafe { NSAccessibilityTabGroupRole }));
        side_stack.setAccessibilityLabel(Some(&NSString::from_str("Sections")));
        sidebar_box.setContentView(Some(v(&side_stack)));
        pin(&side_stack, &sidebar_box, (0.0, 0.0, 0.0, 0.0));

        // ---- banner ----
        let banner = self.build_banner(target);

        // ---- documents and rows ----
        let scroll = NSScrollView::new(mtm);
        scroll.setHasVerticalScroller(true);
        scroll.setHasHorizontalScroller(false);
        scroll.setAutohidesScrollers(true);
        scroll.setDrawsBackground(false);
        size_constraint(&scroll, Some(CONTENT_W), None);
        scroll
            .setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Vertical);

        let mut rows: Vec<Option<RowUi>> = (0..rows::ROWS.len()).map(|_| None).collect();
        let mut docs = Vec::new();
        let mut doc_columns = Vec::new();
        for section in Section::ALL {
            let (doc, column) = self.build_section(section, target, &mut rows);
            docs.push(doc);
            doc_columns.push(column);
        }

        // ---- footer ----
        let footer_text = format!("Changes apply at once and are saved to {footer_path}");
        let footer_label = label(mtm, &footer_text, &ui_font(11.0, false), palette::SECONDARY);
        footer_label.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingMiddle);
        size_constraint(&footer_label, Some(ROW_W - 150.0), None);
        let open = button(mtm, "Open config file", target, sel!(openConfig:));
        accessible(
            &open,
            "Open config file",
            "Opens the config file in the default editor",
        );
        let footer = stack(mtm, &[v(&footer_label), v(&open)], false, 12.0);
        footer.setEdgeInsets(NSEdgeInsets {
            top: 0.0,
            left: PAD,
            bottom: 0.0,
            right: PAD,
        });
        footer.setAlignment(NSLayoutAttribute::CenterY);
        size_constraint(&footer, Some(CONTENT_W), Some(FOOTER_H));
        let rule = separator(mtm);
        size_constraint(&rule, Some(CONTENT_W), None);

        let right = stack(
            mtm,
            &[v(&banner.boxed), v(&scroll), v(&rule), v(&footer)],
            true,
            0.0,
        );
        right.setAlignment(NSLayoutAttribute::Leading);

        let columns = stack(mtm, &[v(&sidebar_box), v(&right)], false, 0.0);
        columns.setAlignment(NSLayoutAttribute::Top);
        content.setContentView(Some(v(&columns)));
        pin(&columns, &content, (0.0, 0.0, 0.0, 0.0));

        Ui {
            content: up!(content),
            sidebar,
            scroll,
            docs,
            columns: doc_columns,
            // Every document is fitted when its section is first shown.
            dirty_fit: (0..Section::ALL.len()).map(|_| Cell::new(true)).collect(),
            banner,
            rows,
        }
    }

    fn build_banner(&self, target: &Target) -> Banner {
        let mtm = self.mtm;
        let boxed = filled_box(mtm, (0xF3, 0xD9, 0xB8), 1.0);
        let text = wrapping(mtm, "", &ui_font(12.0, false), palette::INK, ROW_W - 200.0);
        text.setSelectable(true);
        let open = button(mtm, "Open config file", target, sel!(openConfig:));
        let revert = button(mtm, "Revert", target, sel!(revertPressed:));
        accessible(&text, "Config file problem", "");
        let buttons = stack(mtm, &[v(&open), v(&revert)], true, 4.0);
        let row = stack(mtm, &[v(&text), v(&buttons)], false, 12.0);
        row.setAlignment(NSLayoutAttribute::CenterY);
        row.setEdgeInsets(NSEdgeInsets {
            top: 10.0,
            left: PAD,
            bottom: 10.0,
            right: PAD,
        });
        boxed.setContentView(Some(v(&row)));
        pin(&row, &boxed, (0.0, 0.0, 0.0, 0.0));
        size_constraint(&boxed, Some(CONTENT_W), None);
        boxed.setHidden(true);
        Banner {
            boxed,
            text,
            revert,
        }
    }

    fn build_section(
        &self,
        section: Section,
        target: &Target,
        rows_out: &mut [Option<RowUi>],
    ) -> (Retained<FlippedView>, Retained<NSStackView>) {
        let mtm = self.mtm;
        let doc = FlippedView::new(mtm);
        let title = label(mtm, section.title(), &mono_font(24.0, true), palette::INK);
        title.setAccessibilityLabel(Some(&NSString::from_str(section.title())));
        let lede = label(
            mtm,
            section.lede(),
            &ui_font(13.0, false),
            palette::SECONDARY,
        );
        let mut items: Vec<Retained<NSView>> = vec![up!(title), up!(lede)];
        let mut group = "";
        for (index, row) in rows::ROWS.iter().enumerate() {
            if row.section != section || !row.present() {
                continue;
            }
            if row.group != group {
                group = row.group;
                let g = label(
                    mtm,
                    &group.to_uppercase(),
                    &mono_font(12.0, true),
                    palette::SECONDARY,
                );
                items.push(up!(g));
            } else if items.len() > 2 {
                let rule = separator(mtm);
                size_constraint(&rule, Some(ROW_W), None);
                items.push(up!(rule));
            }
            let ui = self.build_row(index, row, target);
            size_constraint(&ui.root, Some(ROW_W), None);
            items.push(up!(ui.root));
            rows_out[index] = Some(ui);
        }
        let refs: Vec<&NSView> = items.iter().map(|i| &**i).collect();
        let column = stack(mtm, &refs, true, 10.0);
        column.setAlignment(NSLayoutAttribute::Leading);
        column.setEdgeInsets(NSEdgeInsets {
            top: 28.0,
            left: PAD,
            bottom: 28.0,
            right: PAD,
        });
        doc.addSubview(v(&column));
        pin(&column, &doc, (0.0, 0.0, 0.0, 0.0));
        doc.setTranslatesAutoresizingMaskIntoConstraints(true);
        fit_to_rows(&doc, &column);
        (doc, column)
    }

    fn build_row(&self, index: usize, row: &'static Row, target: &Target) -> RowUi {
        let mtm = self.mtm;
        let kind = row.field().map(|f| f.kind);
        let key_line = if row.key.is_empty() {
            None
        } else {
            Some(label(
                mtm,
                row.key,
                &mono_font(11.0, false),
                palette::SECONDARY,
            ))
        };
        let name = label(mtm, row.label, &ui_font(13.0, false), palette::INK);
        // A row with an alternative, or one that follow_system can override (D-FIX-10), always
        // has a hint view: its text changes with the scheme or the system appearance.
        let hint =
            (!row.hint.is_empty() || row.alt.is_some() || row.deps.contains(&Dep::ManualTheme))
                .then(|| {
                    wrapping(
                        mtm,
                        row.hint,
                        &ui_font(11.0, false),
                        palette::SECONDARY,
                        290.0,
                    )
                });
        let note = wrapping(mtm, "", &ui_font(11.0, false), palette::ACCENT, 290.0);
        note.setHidden(true);
        let warn = wrapping(mtm, "", &ui_font(11.0, false), palette::ACCENT, 290.0);
        warn.setHidden(true);
        let profile_button = button(mtm, "Open config file", target, sel!(openConfig:));
        profile_button.setHidden(true);

        let mut left_views: Vec<&NSView> = vec![v(&name)];
        if let Some(h) = &hint {
            left_views.push(v(h));
        }
        if let Some(k) = &key_line {
            left_views.push(v(k));
        }
        left_views.extend([v(&note), v(&warn), v(&profile_button)]);
        let left = stack(mtm, &left_views, true, 2.0);
        left.setAlignment(NSLayoutAttribute::Leading);
        size_constraint(&left, Some(LEFT_W), None);

        let help = row_help(row.hint, row.key);
        let (controls, mut right_views) = self.build_control(index, row, kind, target, &help);
        let default_button = row.default_button.then(|| {
            let b = button(mtm, "Default", target, sel!(defaultPressed:));
            b.setTag(tag(index, 0));
            accessible(
                &b,
                &format!("{}: use the default", row.label),
                "Removes the key from the file",
            );
            b
        });
        if let Some(b) = &default_button {
            right_views.push(up!(b));
        }
        let refs: Vec<&NSView> = right_views.iter().map(|x| &**x).collect();
        let right = stack(mtm, &refs, false, 8.0);
        right.setAlignment(NSLayoutAttribute::CenterY);
        let root = stack(mtm, &[v(&left), v(&right)], false, 12.0);
        root.setAlignment(NSLayoutAttribute::Top);
        // The left column takes the room; the control keeps its size at the right.
        right.setContentHuggingPriority_forOrientation(
            900.0,
            NSLayoutConstraintOrientation::Horizontal,
        );
        left.setContentHuggingPriority_forOrientation(
            200.0,
            NSLayoutConstraintOrientation::Horizontal,
        );
        RowUi {
            row,
            root,
            name,
            hint,
            key_line,
            note,
            warn,
            profile_button,
            default_button,
            controls,
        }
    }

    /// The control of `row` and the views that make it up (left to right).
    #[allow(
        clippy::too_many_lines,
        reason = "one arm per control type of FR-SET-2"
    )]
    fn build_control(
        &self,
        index: usize,
        row: &'static Row,
        kind: Option<Kind>,
        target: &Target,
        help: &str,
    ) -> (Controls, Vec<Retained<NSView>>) {
        let mtm = self.mtm;
        let rowtag = tag(index, 0);
        match row.control {
            Control::Toggle => {
                let s = Switch::new(mtm);
                s.setTag(rowtag);
                wire(&s, target, sel!(rowChanged:));
                accessible(&s, row.label, help);
                let view = up!(s);
                (Controls::Toggle(s), vec![view])
            }
            Control::Segmented(segs) => {
                let labels: Vec<&str> = segs.iter().map(|s| s.0).collect();
                let c = Segments::new(mtm, &labels);
                c.setTag(rowtag);
                wire(&c, target, sel!(rowChanged:));
                accessible(&c, row.label, help);
                (Controls::Segmented(c.clone()), vec![up!(c)])
            }
            Control::Slider(Slider { min, max, .. }) => {
                // SAFETY: `rowChanged:` is implemented by the target.
                let s = unsafe {
                    NSSlider::sliderWithValue_minValue_maxValue_target_action(
                        f64::from(min),
                        f64::from(min),
                        f64::from(max),
                        Some(target.as_ref()),
                        Some(sel!(rowChanged:)),
                        mtm,
                    )
                };
                s.setTrackFillColor(Some(&srgb(palette::ACCENT, 1.0)));
                s.setControlSize(NSControlSize::Small);
                s.setTag(rowtag);
                size_constraint(&s, Some(180.0), None);
                accessible(&s, row.label, help);
                let f = field(mtm, 64.0, true);
                f.setTag(tag(index, 1));
                wire(&f, target, sel!(rowChanged:));
                accessible(&f, &format!("{} value", row.label), help);
                (
                    Controls::Slider {
                        slider: s.clone(),
                        field: f.clone(),
                    },
                    vec![up!(s), up!(f)],
                )
            }
            Control::Number => {
                let f = field(mtm, 96.0, true);
                f.setTag(tag(index, 1));
                wire(&f, target, sel!(rowChanged:));
                accessible(&f, row.label, help);
                let st = NSStepper::new(mtm);
                let (lo, hi) = kind.and_then(rows::schema_range).unwrap_or((0.0, 1.0e9));
                st.setMinValue(lo);
                st.setMaxValue(hi);
                let range = hi - lo;
                let inc = if range <= 1000.0 {
                    1.0
                } else {
                    10f64.powf((range.log10() - 2.0).floor())
                };
                st.setIncrement(inc);
                st.setValueWraps(false);
                st.setTag(tag(index, 2));
                wire(&st, target, sel!(rowChanged:));
                accessible(&st, &format!("{} stepper", row.label), help);
                (
                    Controls::Number {
                        field: f.clone(),
                        stepper: st.clone(),
                    },
                    vec![up!(f), up!(st)],
                )
            }
            Control::Select(options) => {
                let p = NSPopUpButton::initWithFrame_pullsDown(
                    mtm.alloc(),
                    NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(200.0, 22.0)),
                    false,
                );
                p.setControlSize(NSControlSize::Small);
                p.setTag(rowtag);
                wire(&p, target, sel!(rowChanged:));
                size_constraint(&p, Some(220.0), None);
                accessible(&p, row.label, help);
                let values = match options {
                    Options::Fixed(opts) => {
                        for (l, _) in opts {
                            p.addItemWithTitle(&NSString::from_str(l));
                        }
                        opts.iter().map(|o| o.1.to_owned()).collect()
                    }
                    Options::Fonts => {
                        let fams = font_families(mtm);
                        for f in &fams {
                            p.addItemWithTitle(&NSString::from_str(f));
                        }
                        fams
                    }
                    Options::Profiles => {
                        let names = self.profile_names();
                        for n in &names {
                            p.addItemWithTitle(&NSString::from_str(n));
                        }
                        names
                    }
                };
                (
                    Controls::Select {
                        popup: p.clone(),
                        values: RefCell::new(values),
                    },
                    vec![up!(p)],
                )
            }
            Control::Swatches(swatches) => {
                let mut chips = Vec::new();
                for (i, (name, hex)) in swatches.iter().enumerate() {
                    let rgb = parse_hex(hex);
                    chips.push(chip(mtm, target, rowtag, i, name, rgb));
                }
                chips.push(chip(mtm, target, rowtag, swatches.len(), "Custom", None));
                let views = chips.iter().map(|c| up!(c.clone())).collect();
                (
                    Controls::Swatches {
                        chips,
                        custom: Cell::new(None),
                    },
                    views,
                )
            }
            Control::Colour => {
                let w = NSColorWell::new(mtm);
                w.setTag(rowtag);
                wire(&w, target, sel!(rowChanged:));
                size_constraint(&w, Some(44.0), Some(24.0));
                // A layer, so that `update_row` can outline a pale colour (FR-SET-1).
                w.setWantsLayer(true);
                accessible(&w, row.label, help);
                (Controls::Colour(w.clone()), vec![up!(w)])
            }
            Control::Text(kind) => {
                let f = field(mtm, 240.0, matches!(kind, TextKind::Separators));
                f.setAlignment(NSTextAlignment::Left);
                f.setTag(rowtag);
                wire(&f, target, sel!(rowChanged:));
                accessible(&f, row.label, help);
                (Controls::Text(f.clone()), vec![up!(f)])
            }
            Control::Shortcut => {
                let b = button(mtm, "", target, sel!(recorderPressed:));
                b.setTag(rowtag);
                size_constraint(&b, Some(220.0), None);
                accessible(&b, row.label, "Click, then press the new keys");
                (Controls::Shortcut(b.clone()), vec![up!(b)])
            }
            Control::Button(action) => {
                let title = match action {
                    ButtonAction::PlaySample => "Play sample",
                    ButtonAction::OpenConfig => "Open config file",
                    ButtonAction::ClaudeResume => "Enable Claude resume",
                };
                let b = button(mtm, title, target, sel!(buttonPressed:));
                b.setTag(rowtag);
                accessible(
                    &b,
                    row.label,
                    match action {
                        ButtonAction::PlaySample => "Plays a short sample of the typing sound",
                        ButtonAction::OpenConfig => "Opens the config file in the default editor",
                        ButtonAction::ClaudeResume => {
                            "Adds or removes Inkterm's hooks in Claude Code's settings"
                        }
                    },
                );
                (Controls::Button(b.clone()), vec![up!(b)])
            }
        }
    }
}

fn chip(
    mtm: MainThreadMarker,
    target: &Target,
    rowtag: isize,
    i: usize,
    name: &str,
    rgb: Option<(u8, u8, u8)>,
) -> Retained<DrawnButton> {
    let c = DrawnButton::new(
        mtm,
        Look::Chip {
            rgb,
            selected: false,
        },
        "",
    );
    wire(&c, target, sel!(swatchPicked:));
    c.setTag(rowtag + isize::try_from(i).unwrap_or(0) * PART * 10);
    size_constraint(&c, Some(28.0), Some(28.0));
    accessible(&c, name, "");
    c
}

/// `#RRGGBB` to bytes.
pub(super) fn parse_hex(hex: &str) -> Option<(u8, u8, u8)> {
    let h = hex.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let n = u32::from_str_radix(h, 16).ok()?;
    Some(((n >> 16) as u8, (n >> 8) as u8, n as u8))
}
