//! Small AppKit calls: system beep (BEL-1), key repeat instead of the accent chooser (KEY-4),
//! the close confirmation alert (FR-PTY-5) and the foreground program's name.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSAlertStyle};
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSUserDefaults};

/// The system alert sound (interim audible bell until the M5 bell sample; the
/// `SystemBeep` bell of `WezTerm`).
pub fn beep() {
    objc2_app_kit::NSBeep();
}

/// Registers `ApplePressAndHoldEnabled = NO` in this process's defaults (volatile, our domain
/// only), so a held letter repeats instead of opening the accent chooser (Ghostty
/// `AppDelegate.swift`).
pub fn disable_press_and_hold() {
    let key = NSString::from_str("ApplePressAndHoldEnabled");
    let no = NSNumber::new_bool(false);
    let value: Retained<AnyObject> = Retained::into_super(Retained::into_super(no)).into();
    let dict: Retained<NSDictionary<NSString, AnyObject>> =
        NSDictionary::from_retained_objects(&[&*key], &[value]);
    let defaults = NSUserDefaults::standardUserDefaults();
    // SAFETY: `registerDefaults` takes a property-list dictionary with string keys; the only
    // value is an `NSNumber`, a property-list type.
    unsafe { defaults.registerDefaults(&dict) };
}

/// Asks before closing while `program` runs in the foreground. Returns `true` to close.
/// Without the main thread (never in the app) it closes.
#[must_use]
pub fn confirm_close(program: &str) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return true;
    };
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.setMessageText(&NSString::from_str(&format!(
        "Close the window while \u{201c}{program}\u{201d} is running?"
    )));
    alert.setInformativeText(&NSString::from_str(
        "The program will be terminated (SIGHUP).",
    ));
    alert.addButtonWithTitle(&NSString::from_str("Close"));
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    alert.runModal() == NSAlertFirstButtonReturn
}

/// The SEC-3 paste confirmation: shows the text (control characters already made visible,
/// long text cut to its first lines) and asks. Returns `true` to paste.
#[must_use]
pub fn confirm_paste(message: &str, preview: &str) -> bool {
    use std::fmt::Write as _;
    const MAX_LINES: usize = 24;
    const MAX_CHARS: usize = 2000;
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let mut shown: String = preview
        .lines()
        .take(MAX_LINES)
        .collect::<Vec<_>>()
        .join("\n");
    if shown.chars().count() > MAX_CHARS {
        shown = shown.chars().take(MAX_CHARS).collect();
    }
    let lines = preview.lines().count();
    if lines > MAX_LINES || preview.chars().count() > MAX_CHARS {
        let _ = write!(shown, "\n\u{2026} ({lines} lines in all)");
    }
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.setMessageText(&NSString::from_str(message));
    alert.setInformativeText(&NSString::from_str(&shown));
    alert.addButtonWithTitle(&NSString::from_str("Paste"));
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    alert.runModal() == NSAlertFirstButtonReturn
}

/// The OSC 52 clipboard read confirmation (SEC-2), naming the program and the window.
/// Returns `true` to let it read the clipboard.
#[must_use]
pub fn confirm_clipboard_read(program: &str, window: &str) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.setMessageText(&NSString::from_str(&format!(
        "\u{201c}{program}\u{201d} wants to read the clipboard"
    )));
    alert.setInformativeText(&NSString::from_str(&format!(
        "Pane in \u{201c}{window}\u{201d}. Allow it to read what you copied (OSC 52)?"
    )));
    alert.addButtonWithTitle(&NSString::from_str("Don\u{2019}t Allow"));
    alert.addButtonWithTitle(&NSString::from_str("Allow"));
    // The safe choice is the default (first) button.
    alert.runModal() != NSAlertFirstButtonReturn
}

/// This machine's host name (`file://host/...` links count as local, SEC-4).
#[must_use]
pub fn host_name() -> Option<String> {
    let out = std::process::Command::new("/bin/hostname").output().ok()?;
    let name = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (!name.is_empty()).then_some(name)
}

/// Opens a checked link (SEC-4): URLs with the system handler (`open URL`), local files
/// revealed in Finder (`open -R PATH`), never executed. Arguments go to `open` directly, no
/// shell.
pub fn open_link(target: &inkterm_term::LinkTarget) {
    let mut cmd = std::process::Command::new("/usr/bin/open");
    match target {
        inkterm_term::LinkTarget::Url(u) => {
            cmd.arg("--").arg(u);
        }
        inkterm_term::LinkTarget::File(p) => {
            cmd.arg("-R").arg("--").arg(p);
        }
    }
    if let Err(e) = cmd.spawn() {
        tracing::warn!("open link: {e}");
    }
}

/// Command name of a process (`ps -o comm=`), last path component; `None` if it is gone.
#[must_use]
pub fn process_name(pid: u32) -> Option<String> {
    let out = std::process::Command::new("/bin/ps")
        .args(["-o", "comm=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    let name = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let name = name.rsplit('/').next().unwrap_or_default().to_owned();
    (!name.is_empty()).then_some(name)
}
