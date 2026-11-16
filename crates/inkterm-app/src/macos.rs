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
