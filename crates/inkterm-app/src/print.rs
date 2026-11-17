//! Print (FR-MENU-5): the buffer text through the standard macOS print panel, as black text on
//! white in a monospaced font, whatever the theme. The text view is never shown: it only lays
//! the text out for the print operation.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly as _};
use objc2_app_kit::{NSColor, NSFont, NSPrintInfo, NSPrintOperation, NSTextView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

/// Point size of the printed text.
const PRINT_FONT_PT: f64 = 10.0;

/// Outcome of [`print_text`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PrintOutcome {
    /// The job ran (or was sent to the spooler / saved as PDF).
    Printed,
    /// The user cancelled the print panel.
    Cancelled,
}

/// Opens the print panel for `text`; blocks until the user finishes or cancels.
///
/// `font` is the configured family and point size (FR-MENU-5); an unknown or absent family
/// falls back to the system fixed-pitch font.
pub(crate) fn print_text(
    mtm: MainThreadMarker,
    text: &str,
    job_title: &str,
    font: Option<(&str, f64)>,
) -> PrintOutcome {
    let info = NSPrintInfo::sharedPrintInfo();
    // Printable width: the paper minus the margins; the text view wraps at this width.
    let paper = info.paperSize();
    let width = (paper.width - info.leftMargin() - info.rightMargin()).max(100.0);
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, 100.0));

    let view = NSTextView::initWithFrame(NSTextView::alloc(mtm), frame);
    view.setEditable(false);
    view.setHorizontallyResizable(false);
    view.setVerticallyResizable(true);
    view.setMinSize(NSSize::new(width, 0.0));
    view.setMaxSize(NSSize::new(width, f64::MAX));

    // Ink on paper: dark text on white, regardless of the theme or the lamp.
    let size = font.map_or(PRINT_FONT_PT, |(_, pt)| pt.clamp(6.0, 36.0));
    let chosen: Option<Retained<NSFont>> = font
        .and_then(|(family, _)| NSFont::fontWithName_size(&NSString::from_str(family), size))
        .or_else(|| NSFont::userFixedPitchFontOfSize(size));
    view.setFont(chosen.as_deref());
    view.setBackgroundColor(&NSColor::whiteColor());
    view.setTextColor(Some(&NSColor::blackColor()));
    view.setString(&NSString::from_str(text));
    view.sizeToFit();

    let op = NSPrintOperation::printOperationWithView(&view);
    op.setJobTitle(Some(&NSString::from_str(job_title)));
    if op.runOperation() {
        PrintOutcome::Printed
    } else {
        PrintOutcome::Cancelled
    }
}
