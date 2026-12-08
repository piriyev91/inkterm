//! Debug builds: `inkterm --ui-selftest` builds the AppKit views of the paste sheet and of the tab
//! title editor on the main thread, without showing them or running a modal, and exits 0 when they
//! build. A wrong selector or encoding aborts here, not on the first paste or rename. Needs a macOS
//! session (AppKit views on the main thread); it opens no window and writes no file.

use objc2::MainThreadMarker;
use objc2_foundation::{NSPoint, NSRect, NSSize};
use std::process::ExitCode;

/// Runs the checks, printing `PASS <name>` or `FAIL <name>: <why>` per check.
pub(crate) fn run() -> ExitCode {
    let Some(mtm) = MainThreadMarker::new() else {
        println!("FAIL main thread: the views need the main thread");
        return ExitCode::from(1);
    };
    let mut failed = 0_u8;
    // The paste sheet: a short multi-line paste and a huge one (the full text, no full layout).
    let short = inkterm_macos::macos::paste_sheet(mtm, "Paste several lines?", "ls\nrm -rf x\n");
    drop(short);
    println!("PASS paste sheet builds (short)");
    let huge = "line\u{2192}\n".repeat(200_000);
    let big = inkterm_macos::macos::paste_sheet(mtm, "Paste?", &huge);
    drop(big);
    println!("PASS paste sheet builds (200 000 lines)");
    // The tab title editor's field: the label text in full.
    let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(120.0, 20.0));
    let field = crate::tab_editor::make_field(mtm, rect, "build");
    let text = field.stringValue().to_string();
    if text == "build" {
        println!("PASS tab editor field holds its text");
    } else {
        println!("FAIL tab editor field holds its text: got {text:?}");
        failed += 1;
    }
    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(failed)
    }
}
