//! Small AppKit calls: system beep (BEL-1), key repeat instead of the accent chooser (KEY-4),
//! the close confirmation alert (FR-PTY-5) and the foreground program's name.

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly as _};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSAlertStyle, NSApplication,
    NSCursor, NSFont, NSLineBreakMode, NSMutableParagraphStyle, NSScrollView, NSTextField,
    NSTextView, NSView,
};
use objc2_foundation::{NSDictionary, NSNumber, NSPoint, NSRect, NSSize, NSString, NSUserDefaults};

/// Makes this the active application (the cooperative `activate()` does nothing while another
/// app stays in front, and the hotkey panel is non-activating), as D121 does before its alert.
pub fn activate_app() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
}

/// The effective user id of the process (the Settings window's ownership checks).
#[must_use]
pub fn effective_uid() -> u32 {
    // SAFETY: `geteuid` takes no arguments and cannot fail.
    unsafe { libc::geteuid() }
}

/// The system alert sound (interim audible bell until the M5 bell sample; the
/// `SystemBeep` bell of `WezTerm`).
pub fn beep() {
    objc2_app_kit::NSBeep();
}

/// Sets the Dock tile's badge text, or clears it with `None` (D-FIX-18).
pub fn set_dock_badge(text: Option<&str>) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let label = text.map(NSString::from_str);
    // SAFETY: `dockTile` returns the application's NSDockTile, and `setBadgeLabel:` takes an
    // NSString or nil; both objects are alive for the call.
    unsafe {
        let dock: Retained<AnyObject> = msg_send![&*app, dockTile];
        let _: () = msg_send![&*dock, setBadgeLabel: label.as_deref()];
    }
}

unsafe extern "C" {
    fn malloc_zone_pressure_relief(zone: *mut libc::c_void, goal: libc::size_t) -> libc::size_t;
}

/// Asks the malloc zones to return free pages to the system (`malloc_zone_pressure_relief`
/// on every zone, no byte goal); returns the bytes released. Called once after a bulk output
/// burst ends, because a burst leaves the allocator's free lists (and so the RSS) high.
pub fn release_free_memory() -> usize {
    // SAFETY: a null zone means all zones and a zero goal means as much as possible; the call
    // takes no pointers into our memory and is safe from any thread.
    unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) }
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

/// The close confirmation alert (FR-PTY-5): `message` and `info` as built by `close::texts`,
/// buttons Close and Cancel. Returns `true` to close. Without the main thread (never in the
/// app) it closes.
#[must_use]
pub fn confirm_close(message: &str, info: &str) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return true;
    };
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.setMessageText(&NSString::from_str(message));
    alert.setInformativeText(&NSString::from_str(info));
    alert.addButtonWithTitle(&NSString::from_str("Close"));
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    alert.runModal() == NSAlertFirstButtonReturn
}

/// Width of the paste sheet's text box in points (D-FIX-23).
const PASTE_VIEW_WIDTH: f64 = 480.0;
/// Height of the paste sheet's text box in points; longer text scrolls (D-FIX-23).
const PASTE_VIEW_MAX_H: f64 = 300.0;
/// Width taken by the vertical scroller inside the paste sheet's box, in points.
const PASTE_SCROLLER_PT: f64 = 20.0;

/// `"1 line"`, `"2 lines"`: the count with its noun in the singular for one.
fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The paste sheet's read-only text (D-FIX-23): the FULL text in a fixed-size view. It is not
/// sized to its text (a huge paste would lay out every line); non-contiguous layout lays out only
/// the glyphs that are on screen.
fn paste_text_view(mtm: MainThreadMarker, text: &str) -> Retained<NSTextView> {
    let frame = NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(PASTE_VIEW_WIDTH - PASTE_SCROLLER_PT, PASTE_VIEW_MAX_H),
    );
    let view = NSTextView::initWithFrame(NSTextView::alloc(mtm), frame);
    let font =
        NSFont::userFixedPitchFontOfSize(11.0).unwrap_or_else(|| NSFont::systemFontOfSize(11.0));
    view.setEditable(false);
    view.setSelectable(true);
    view.setDrawsBackground(false);
    view.setHorizontallyResizable(false);
    view.setVerticallyResizable(true);
    // `setAllowsNonContiguousLayout:` is an NSLayoutManager selector (not NSTextView's): send it
    // to the view's layout manager, which exists once the text container does.
    // SAFETY: main-thread AppKit calls on the view created above; the manager is kept by it.
    unsafe {
        let lm: Option<Retained<AnyObject>> = msg_send![&*view, layoutManager];
        if let Some(lm) = lm {
            let _: () = msg_send![&*lm, setAllowsNonContiguousLayout: true];
        }
    }
    view.setFont(Some(&font));
    // SAFETY: the text container of a view created on the main thread; character wrapping only.
    unsafe {
        if let Some(container) = view.textContainer() {
            container.setLineBreakMode(NSLineBreakMode::ByCharWrapping);
            container.setWidthTracksTextView(true);
        }
    }
    view.setString(&NSString::from_str(text));
    view
}

/// The SEC-3 paste confirmation (D-FIX-23): the FULL text, control characters already made
/// visible, in a fixed 480 x 300 pt scrollable read-only box with a summary line above it.
/// Returns `true` to paste.
#[must_use]
pub fn confirm_paste(message: &str, preview: &str) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    paste_sheet(mtm, message, preview).runModal() == NSAlertFirstButtonReturn
}

/// The paste sheet of [`confirm_paste`], built but not run (the debug `--ui-selftest` builds it
/// to catch a wrong selector or encoding before a real paste does).
pub(crate) fn paste_sheet(
    mtm: MainThreadMarker,
    message: &str,
    preview: &str,
) -> Retained<NSAlert> {
    let summary = format!(
        "{}, {}",
        plural(preview.lines().count(), "line", "lines"),
        plural(preview.chars().count(), "character", "characters")
    );
    let text_view = paste_text_view(mtm, preview);
    let box_h = PASTE_VIEW_MAX_H;
    let scroll = NSScrollView::initWithFrame(
        NSScrollView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(PASTE_VIEW_WIDTH, box_h)),
    );
    scroll.setHasVerticalScroller(true);
    scroll.setDrawsBackground(false);
    scroll.setDocumentView(Some(&text_view));
    let label = NSTextField::labelWithString(&NSString::from_str(&summary), mtm);
    label.sizeToFit();
    let gap = 6.0;
    let label_h = label.frame().size.height;
    label.setFrameOrigin(NSPoint::new(0.0, box_h + gap));
    let holder = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(PASTE_VIEW_WIDTH, box_h + gap + label_h),
        ),
    );
    holder.addSubview(&scroll);
    holder.addSubview(&label);
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.setMessageText(&NSString::from_str(message));
    alert.setAccessoryView(Some(&holder));
    alert.addButtonWithTitle(&NSString::from_str("Paste"));
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    alert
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

/// Width of the D121 dialog's accessory view in points.
const IPC_VIEW_WIDTH: f64 = 460.0;
/// The command box shows at most this many lines, then scrolls.
const IPC_COMMAND_MAX_LINES: f64 = 12.0;

/// Splits the details text of `instance::command_prompt` (`Command:\n<cmd>\n\nFolder:\n...`)
/// into the command and the rest (`Folder:` onwards). The command is escaped, so it holds no
/// newline and the marker cannot occur inside it. Without the marker everything is the command.
fn split_ipc_info(info: &str) -> (&str, &str) {
    let body = info.strip_prefix("Command:\n").unwrap_or(info);
    match body.find("\n\nFolder:\n") {
        Some(i) => (&body[..i], &body[i + 2..]),
        None => (body, ""),
    }
}

/// D121 buttons in order with their key equivalents: Cancel is first and owns Return, Run is
/// second and has none, so Return can never run the command.
const IPC_BUTTONS: [(&str, &str); 2] = [("Cancel", "\r"), ("Run", "")];

/// D121: maps the alert's response to "run". Cancel is the first button and the default; only
/// the second button (Run) runs, every other value refuses.
fn ipc_answer(response: objc2_app_kit::NSModalResponse) -> bool {
    response == NSAlertSecondButtonReturn
}

/// A non-editable, selectable monospaced text view of `text`, `IPC_VIEW_WIDTH` wide, wrapping
/// at any character with no hyphenation, sized to its text. Returns the view and the height of
/// one line.
fn ipc_text_view(mtm: MainThreadMarker, text: &str) -> (Retained<NSTextView>, f64) {
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(IPC_VIEW_WIDTH, 100.0));
    let view = NSTextView::initWithFrame(NSTextView::alloc(mtm), frame);
    let font =
        NSFont::userFixedPitchFontOfSize(11.0).unwrap_or_else(|| NSFont::systemFontOfSize(11.0));
    view.setEditable(false);
    view.setSelectable(true);
    view.setDrawsBackground(false);
    view.setHorizontallyResizable(false);
    view.setVerticallyResizable(true);
    view.setMinSize(NSSize::new(IPC_VIEW_WIDTH, 0.0));
    view.setMaxSize(NSSize::new(IPC_VIEW_WIDTH, f64::MAX));
    view.setFont(Some(&font));
    // SAFETY: the text container of a view created on the main thread; only its line break
    // mode and width tracking are set (character wrapping, so no hyphenation).
    unsafe {
        if let Some(container) = view.textContainer() {
            container.setLineBreakMode(NSLineBreakMode::ByCharWrapping);
            container.setWidthTracksTextView(true);
        }
    }
    // Character wrapping on the paragraph style too: the container's mode alone leaves word
    // breaks, which hide trailing spaces at a break.
    let style = NSMutableParagraphStyle::new();
    style.setLineBreakMode(NSLineBreakMode::ByCharWrapping);
    view.setDefaultParagraphStyle(Some(&style));
    view.setString(&NSString::from_str(text));
    view.sizeToFit();
    (view, font.ascender() - font.descender() + font.leading())
}

/// The D121 alert, laid out but not shown: critical style (the application icon with the
/// caution badge), the command in a monospaced, selectable, character-wrapped box (at most 12
/// lines, then it scrolls) so the text is exactly what runs, folder and requester below it,
/// buttons from [`IPC_BUTTONS`]. Shared by the real dialog and the debug render path, so the
/// render cannot drift from what the user sees.
fn build_ipc_alert(mtm: MainThreadMarker, message: &str, info: &str) -> Retained<NSAlert> {
    let (command, details) = split_ipc_info(info);
    let (cmd_view, line_h) = ipc_text_view(mtm, command);
    let (details_view, _) = ipc_text_view(mtm, details);
    let max_h = line_h * IPC_COMMAND_MAX_LINES + 8.0;
    let cmd_h = cmd_view.frame().size.height.min(max_h);
    let details_h = details_view.frame().size.height;
    let gap = 8.0;
    let scroll = NSScrollView::initWithFrame(
        NSScrollView::alloc(mtm),
        NSRect::new(
            NSPoint::new(0.0, details_h + gap),
            NSSize::new(IPC_VIEW_WIDTH, cmd_h),
        ),
    );
    scroll.setHasVerticalScroller(true);
    scroll.setDrawsBackground(false);
    scroll.setDocumentView(Some(&cmd_view));
    details_view.setFrameOrigin(NSPoint::new(0.0, 0.0));
    let holder = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(IPC_VIEW_WIDTH, details_h + gap + cmd_h),
        ),
    );
    holder.addSubview(&scroll);
    holder.addSubview(&details_view);
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Critical);
    alert.setMessageText(&NSString::from_str(message));
    alert.setInformativeText(&NSString::from_str("Command:"));
    alert.setAccessoryView(Some(&holder));
    for (title, key) in IPC_BUTTONS {
        let button = alert.addButtonWithTitle(&NSString::from_str(title));
        button.setKeyEquivalent(&NSString::from_str(key));
    }
    alert.layout();
    alert
}

/// The D121 confirmation before an IPC request runs a command: app-modal, Cancel is the
/// default (first) button, so Return and Escape do not run it. Returns `true` to run it.
/// Without the main thread (never in the app) it refuses.
#[must_use]
pub fn confirm_ipc_command(message: &str, info: &str) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let alert = build_ipc_alert(mtm, message, info);
    // An inactive app shows no default button and Return would not reach the alert. The
    // cooperative `activate()` does nothing while another app stays in front, so force it.
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    ipc_answer(alert.runModal())
}

/// Debug builds only (`inkterm --render-ipc-dialog PNG`): builds the D121 alert from fixed
/// sample data through [`build_ipc_alert`], draws its content view into a bitmap and writes the
/// PNG. The window is never ordered front, nothing is run modally and no command is executed.
/// Prints the button frames, so the order can be checked without looking at the screen.
///
/// # Errors
/// A message when this is not the main thread or the bitmap cannot be made or written.
#[cfg(debug_assertions)]
pub fn render_ipc_dialog(path: &std::path::Path) -> Result<(), String> {
    use objc2_app_kit::NSBitmapImageFileType;
    let mtm = MainThreadMarker::new().ok_or("not on the main thread")?;
    let _app = NSApplication::sharedApplication(mtm);
    let (message, info) = crate::instance::sample_command_prompt();
    let alert = build_ipc_alert(mtm, &message, &info);
    for button in &alert.buttons() {
        eprintln!(
            "button {:?}: x={} width={} key={:?}",
            button.title().to_string(),
            button.frame().origin.x,
            button.frame().size.width,
            button.keyEquivalent().to_string(),
        );
    }
    let view = alert
        .window()
        .contentView()
        .ok_or("the alert has no content view")?;
    let bounds = view.bounds();
    let rep = view
        .bitmapImageRepForCachingDisplayInRect(bounds)
        .ok_or("no bitmap for the alert")?;
    view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
    // SAFETY: an empty property dictionary is valid for PNG output.
    let data = unsafe {
        rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }
    .ok_or("PNG encoding failed")?;
    std::fs::write(path, data.to_vec()).map_err(|e| format!("{}: {e}", path.display()))
}

/// This machine's host name (`file://host/...` links count as local, SEC-4).
#[must_use]
pub fn host_name() -> Option<String> {
    static NAME: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let mut buf = [0u8; 256];
        // SAFETY: `buf` is writable for its whole length; `gethostname` writes at most that
        // many bytes and NUL-terminates unless it truncates (the last byte stays zero).
        let rc = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len() - 1) };
        if rc != 0 {
            return None;
        }
        let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
        let name = String::from_utf8_lossy(&buf[..end]).trim().to_owned();
        (!name.is_empty()).then_some(name)
    })
    .clone()
}

/// The program that opens links: the system `open`, by absolute path (no `PATH` lookup).
pub const OPEN_PROGRAM: &str = "/usr/bin/open";

/// The arguments of [`OPEN_PROGRAM`] for a checked link (SEC-4): a URL goes to the system
/// handler (`open -- URL`), a local file is only revealed in Finder (`open -R -- PATH`), never
/// opened or executed. `--` ends the options, so a target that starts with `-` is an operand.
#[must_use]
pub fn open_link_args(target: &inkterm_term::LinkTarget) -> Vec<std::ffi::OsString> {
    match target {
        inkterm_term::LinkTarget::Url(u) => vec!["--".into(), u.into()],
        inkterm_term::LinkTarget::File(p) => vec!["-R".into(), "--".into(), p.into()],
    }
}

/// Opens a checked link (SEC-4), see [`open_link_args`]. Arguments go to `open` directly, no
/// shell.
pub fn open_link(target: &inkterm_term::LinkTarget) {
    let mut cmd = std::process::Command::new(OPEN_PROGRAM);
    cmd.args(open_link_args(target));
    if let Err(e) = cmd.spawn() {
        tracing::warn!("open link: {e}");
    }
}

/// Executable path of a process (`proc_pidpath`); `None` if it is gone or not readable.
#[must_use]
pub fn process_path(pid: u32) -> Option<String> {
    let pid = libc::c_int::try_from(pid).ok()?;
    let mut buf = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: `buf` is writable for the `buf.len()` bytes passed; `proc_pidpath` writes at most
    // that many and returns the length (0 or less on failure).
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    let n = usize::try_from(n).ok().filter(|n| *n > 0)?;
    let path = String::from_utf8_lossy(&buf[..n.min(buf.len())]).into_owned();
    (!path.is_empty()).then_some(path)
}

/// Executable path of the process an audit token names (`proc_pidpath_audittoken`, looked up
/// at run time because it does not exist on older systems): a reused pid cannot be named by
/// mistake. `None` if the symbol is missing or the process is gone.
#[must_use]
pub fn process_path_by_token(token: &[u32; 8]) -> Option<String> {
    type Fun = unsafe extern "C" fn(*const [u32; 8], *mut libc::c_void, u32) -> libc::c_int;
    // SAFETY: `dlsym` with a valid NUL-terminated name; the result is null or a function
    // with this C signature (macOS libproc).
    let sym = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"proc_pidpath_audittoken".as_ptr()) };
    if sym.is_null() {
        return None;
    }
    // SAFETY: the symbol is `int proc_pidpath_audittoken(audit_token_t *, void *, uint32_t)`.
    let fun: Fun = unsafe { std::mem::transmute::<*mut libc::c_void, Fun>(sym) };
    let mut buf = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: `token` points to 8 `u32`; `buf` is writable for the `buf.len()` bytes passed.
    let n = unsafe { fun(token, buf.as_mut_ptr().cast(), buf.len() as u32) };
    let n = usize::try_from(n).ok().filter(|n| *n > 0)?;
    let path = String::from_utf8_lossy(&buf[..n.min(buf.len())]).into_owned();
    (!path.is_empty()).then_some(path)
}

/// Parent process id (`proc_pidinfo`, `PROC_PIDTBSDINFO`); `None` if the process is gone.
#[must_use]
pub fn parent_pid(pid: u32) -> Option<u32> {
    let pid = libc::c_int::try_from(pid).ok()?;
    // SAFETY: an all-zero `proc_bsdinfo` is a valid value for this plain C struct.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = libc::c_int::try_from(std::mem::size_of::<libc::proc_bsdinfo>()).ok()?;
    // SAFETY: `info` is a writable buffer of exactly `size` bytes, as `proc_pidinfo` requires
    // for `PROC_PIDTBSDINFO`; the call only writes inside it.
    let got = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            std::ptr::addr_of_mut!(info).cast(),
            size,
        )
    };
    if got != size {
        return None;
    }
    Some(info.pbi_ppid).filter(|p| *p > 0)
}

/// Command name of a process (`proc_name`); `None` if it is gone.
#[must_use]
pub fn process_name(pid: u32) -> Option<String> {
    let pid = libc::c_int::try_from(pid).ok()?;
    let mut buf = [0u8; 128];
    // SAFETY: `buf` is writable for the `buf.len()` bytes passed; `proc_name` writes at most
    // that many and returns the length (0 on failure).
    let n = unsafe { libc::proc_name(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    let n = usize::try_from(n).ok().filter(|n| *n > 0)?;
    let name = String::from_utf8_lossy(&buf[..n.min(buf.len())])
        .trim()
        .to_owned();
    (!name.is_empty()).then_some(name)
}

/// Current directory of a process (`proc_pidinfo`, FR-PTY-6 fallback when the shell reports
/// none through OSC 7); `None` if it is gone or the call is refused.
#[must_use]
pub fn process_cwd(pid: u32) -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStrExt as _;
    let pid = libc::c_int::try_from(pid).ok()?;
    // SAFETY: an all-zero `proc_vnodepathinfo` is a valid value (integers and byte arrays).
    let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
    let size = libc::c_int::try_from(std::mem::size_of::<libc::proc_vnodepathinfo>()).ok()?;
    // SAFETY: `info` is a writable buffer of exactly `size` bytes, as `proc_pidinfo` requires
    // for `PROC_PIDVNODEPATHINFO`; the call only writes inside it.
    let got = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            std::ptr::addr_of_mut!(info).cast(),
            size,
        )
    };
    if got != size {
        return None;
    }
    let raw = &info.pvi_cdir.vip_path;
    let bytes: Vec<u8> = raw
        .iter()
        .flatten()
        .take_while(|c| **c != 0)
        .map(|c| *c as u8)
        .collect();
    let path = std::path::PathBuf::from(std::ffi::OsStr::from_bytes(&bytes));
    path.is_absolute().then_some(path)
}

/// Hides the pointer until the mouse moves (KEY-5, D140): the OS owns the state, so no
/// show / hide counting is needed and any pointer movement brings it back, over any region of
/// any window.
pub fn hide_pointer_until_moved() {
    NSCursor::setHiddenUntilMouseMoves(true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_answer_maps_cancel_to_refuse_and_run_to_run() {
        // Cancel is the first button (1000), Run the second (1001).
        assert!(!ipc_answer(NSAlertFirstButtonReturn));
        assert!(ipc_answer(NSAlertSecondButtonReturn));
        // Anything else refuses: window closed, stop, abort, third button, garbage.
        for other in [0, 1, -1, -1000, 1002, 1003, isize::MIN, isize::MAX] {
            assert!(!ipc_answer(other), "{other}");
        }
    }

    #[test]
    fn ipc_buttons_cancel_first_with_return_run_second_without() {
        // The dialog itself needs the main thread and a window server, so the table that
        // builds the buttons is what is asserted here.
        assert_eq!(IPC_BUTTONS[0], ("Cancel", "\r"));
        assert_eq!(IPC_BUTTONS[1], ("Run", ""));
    }

    #[test]
    fn ipc_info_splits_the_command_from_the_details() {
        let info = "Command:\n/bin/echo 'a'\n\nFolder:\n/tmp\n\nRequested by:\nx";
        assert_eq!(
            split_ipc_info(info),
            ("/bin/echo 'a'", "Folder:\n/tmp\n\nRequested by:\nx")
        );
        assert_eq!(split_ipc_info("Command:\nonly"), ("only", ""));
        assert_eq!(split_ipc_info("no label"), ("no label", ""));
    }
}

#[cfg(test)]
mod paste_summary_tests {
    use super::plural;

    #[test]
    fn paste_summary_uses_the_singular_for_one() {
        assert_eq!(plural(1, "line", "lines"), "1 line");
        assert_eq!(plural(2, "line", "lines"), "2 lines");
        assert_eq!(plural(0, "character", "characters"), "0 characters");
        assert_eq!(plural(1, "character", "characters"), "1 character");
    }
}
