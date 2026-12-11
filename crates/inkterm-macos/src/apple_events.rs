//! Launch Services entry points (SPEC FR-CFG-6, FR-CFG-7, risk 13): open-document, reopen and
//! get-URL Apple Events, and the Finder services "New Inkterm Window at Folder" / "New Inkterm
//! Tab at Folder".
//!
//! winit 0.30 owns the `NSApplication` delegate and implements neither
//! `application:openURLs:` nor `applicationShouldHandleReopen:` (docs/STACK.md, "macOS glue").
//! So the handlers are registered directly with `NSAppleEventManager` and one object of our
//! own class is set as `NSApp.servicesProvider`; winit's delegate stays untouched. Everything
//! that arrives is reduced to a folder: a directory opens itself, any other existing path opens
//! its parent directory. Nothing that arrives is ever executed or opened as a document.
//!
//! Handlers run on the main thread and hand a [`Request`] to the sink given to [`install`]
//! (the app forwards it to the event loop through its proxy).

use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationDidFinishLaunchingNotification,
    NSApplicationWillFinishLaunchingNotification, NSPasteboard, NSPasteboardTypeFileURL,
};
use objc2_foundation::{
    NSAppleEventDescriptor, NSAppleEventManager, NSNotification, NSNotificationCenter, NSString,
};

use crate::registry;

/// Where an opened folder goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A new window (open-document events, "New Inkterm Window at Folder").
    Window,
    /// A new tab in the key window ("New Inkterm Tab at Folder").
    Tab,
}

/// What Launch Services asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Open a pane whose working directory is `folder` (already reduced by [`folder_for`]).
    OpenFolder {
        /// Existing directory.
        folder: PathBuf,
        /// Window or tab.
        target: Target,
    },
    /// The Dock icon was clicked or the app was launched again (`kAEReopenApplication`):
    /// bring a window forward, or create one if there is none.
    Reopen,
    /// Dock menu "New Window" (D-APP-REOPEN-1).
    NewWindow,
    /// Dock menu entry of an open window (winit window id as `u64`): bring it forward,
    /// deminiaturise it when minimised, show it when hidden.
    ShowWindow(u64),
    /// Dock menu "Show All Windows": every hidden window comes back (FR-SS-9).
    ShowAllWindows,
    /// Dock menu "Quit and End All Sessions" (D-SS-42).
    QuitEndSessions,
}

/// `FourCharCode` of a four-byte ASCII code.
const fn four_cc(code: [u8; 4]) -> u32 {
    u32::from_be_bytes(code)
}

/// `kCoreEventClass`.
const CORE_EVENT_CLASS: u32 = four_cc(*b"aevt");
/// `kAEOpenDocuments`.
const OPEN_DOCUMENTS: u32 = four_cc(*b"odoc");
/// `kAEReopenApplication`.
const REOPEN_APPLICATION: u32 = four_cc(*b"rapp");
/// `kAEQuitApplication`.
const QUIT_APPLICATION: u32 = four_cc(*b"quit");
/// `keyErrorNumber` and `userCanceledErr`: the reply that aborts a logout or shutdown.
const ERROR_NUMBER: u32 = four_cc(*b"errn");
const USER_CANCELED: i32 = -128;
/// `kInternetEventClass` and `kAEGetURL` (both `'GURL'`).
const INTERNET_EVENT_CLASS: u32 = four_cc(*b"GURL");
const GET_URL: u32 = four_cc(*b"GURL");
/// `keyDirectObject`.
const DIRECT_OBJECT: u32 = four_cc(*b"----");

/// The folder a path opens (FR-CFG-7): a directory opens itself, any other existing path
/// (file, socket, device, ...) opens its parent directory. Symbolic links are followed, the
/// way Finder resolves them. `None` for relative paths and paths that do not exist. The path
/// is only inspected with `stat`; it is never opened, read or executed.
#[must_use]
pub fn folder_for(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    // Normalises `a//b/` to `a/b` so `dir` and `dir/` are the same folder.
    let path: PathBuf = path.components().collect();
    let meta = std::fs::metadata(&path).ok()?;
    if meta.is_dir() {
        return Some(path);
    }
    let parent = path.parent()?;
    std::fs::metadata(parent)
        .ok()
        .filter(std::fs::Metadata::is_dir)
        .map(|_| parent.to_path_buf())
}

/// Path of a local `file:` URL (`file:///p`, `file://localhost/p`), percent-decoded. `None`
/// for other schemes, remote hosts, non-UTF-8 escapes, an embedded NUL, or a query.
#[must_use]
pub fn file_url_path(url: &str) -> Option<PathBuf> {
    let (scheme, rest) = url.split_once(':')?;
    if !scheme.eq_ignore_ascii_case("file") {
        return None;
    }
    let rest = rest.strip_prefix("//")?;
    let slash = rest.find('/')?;
    let (host, path) = rest.split_at(slash);
    if !(host.is_empty() || host.eq_ignore_ascii_case("localhost")) {
        return None;
    }
    if path.contains('?') {
        return None;
    }
    let path = path.split('#').next().unwrap_or(path);
    let decoded = percent_decode(path)?;
    if decoded.contains('\0') {
        return None;
    }
    Some(PathBuf::from(decoded))
}

/// `%XX` decoding into UTF-8; `None` on a malformed escape or invalid UTF-8.
fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = bytes.get(i + 1..i + 3)?;
            // `from_str_radix` alone would accept a sign (`%+f`).
            if !hex.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            let hex = std::str::from_utf8(hex).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Requests for a list of paths: one per distinct folder, in order.
pub fn folder_requests(paths: impl IntoIterator<Item = PathBuf>, target: Target) -> Vec<Request> {
    let mut seen: Vec<PathBuf> = Vec::new();
    for path in paths {
        match folder_for(&path) {
            Some(folder) if !seen.contains(&folder) => seen.push(folder),
            Some(_) => {}
            None => {
                tracing::info!(
                    target: "inkterm::apple_events",
                    "apple events: ignored a path that is not an existing folder or file"
                );
            }
        }
    }
    seen.into_iter()
        .map(|folder| Request::OpenFolder { folder, target })
        .collect()
}

/// What a quit event (Dock menu Quit, logout, `AppleScript` `quit`) does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitReply {
    /// Nothing runs: quit now, without a dialog.
    Proceed,
    /// A program runs: reply "user canceled" (a logout aborts cleanly) and let the app ask;
    /// it quits itself when the user agrees.
    Ask,
}

/// The decision of a quit event from whether a program runs in any window.
#[must_use]
pub fn quit_reply(busy: bool) -> QuitReply {
    if busy {
        QuitReply::Ask
    } else {
        QuitReply::Proceed
    }
}

/// What a quit event does now (MR-2, D-BF2-2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuitPath {
    /// Nothing runs modally: answer the event now ([`quit_reply`]).
    Now,
    /// An alert holds the main run loop in its modal session: `terminate:` inside it leaves the
    /// session running. The request is recorded instead (see [`take_quit_asked`]) and the code
    /// that ran the alert quits when the alert returns.
    Defers,
}

/// The path of a quit event from whether an alert runs its modal loop (`NSApp.modalWindow`).
/// The busy answer does not matter here: nothing can be answered from inside the session.
#[must_use]
fn quit_during_modal(modal_window: bool) -> QuitPath {
    if modal_window {
        QuitPath::Defers
    } else {
        QuitPath::Now
    }
}

/// Takes the quit request that arrived while an alert ran its modal session (MR-2): `true`
/// asks the caller to quit once, after the alert returned. The request is cleared, so a retry
/// the user cancels does not loop.
#[must_use]
pub fn take_quit_asked() -> bool {
    registry::with(|r| r.quit_asked.replace(false))
}

/// Whether the deferred quit of [`take_quit_asked`] came from the system (D-SS-64); cleared.
#[must_use]
pub fn take_quit_system() -> bool {
    registry::with(|r| r.quit_system.replace(false))
}

/// The quit event's reason attribute (`keyAEQuitReason`, `'why?'`, an `AERegistry.h` constant).
const KEY_QUIT_REASON: u32 = four_cc(*b"why?");
/// The reasons the system sends when it ends the session (`AERegistry.h`): log out (with and
/// without the confirmation), the restart and shutdown dialogs, restart and shutdown.
const SYSTEM_REASONS: [u32; 6] = [
    four_cc(*b"logo"),
    four_cc(*b"rlgo"),
    four_cc(*b"rrst"),
    four_cc(*b"rsdn"),
    four_cc(*b"rest"),
    four_cc(*b"shut"),
];

/// Whether a quit event with reason code `reason` is the system's (D-SS-64); a quit without a
/// reason (Dock Quit, `AppleScript` `quit`, `NSApp terminate`) is not.
#[must_use]
pub fn system_quit(reason: Option<u32>) -> bool {
    reason.is_some_and(|r| SYSTEM_REASONS.contains(&r))
}

/// The reason code of a quit event, if it carries one.
fn quit_reason(event: &NSAppleEventDescriptor) -> Option<u32> {
    // SAFETY: `attributeDescriptorForKeyword:` takes an `AEKeyword` (`FourCharCode`, `u32`) and
    // returns an autoreleased descriptor or nil, which `Option<Retained<_>>` models.
    let d: Option<Retained<NSAppleEventDescriptor>> =
        unsafe { msg_send![event, attributeDescriptorForKeyword: KEY_QUIT_REASON] };
    let d = d?;
    let code = d.enumCodeValue();
    let code = if code == 0 { d.typeCodeValue() } else { code };
    (code != 0).then_some(code)
}

/// How quit events reach the app. `busy(system)` asks now whether a program runs that the
/// quit should ask about; `ask(system)` tells the event loop to run the quit dialog;
/// `leaving(system)` runs right before a quit that needs no dialog. `system` is
/// [`system_quit`] of the event.
pub struct QuitHook {
    pub busy: Box<dyn Fn(bool) -> bool>,
    pub ask: Box<dyn Fn(bool)>,
    pub leaving: Box<dyn Fn(bool)>,
}

/// Sets the quit hook; without one a quit event quits at once.
pub fn set_quit_hook(hook: QuitHook) {
    registry::with(|r| *r.quit.borrow_mut() = Some(Rc::new(hook)));
}

/// Registration state (main thread only; the `launch` slot of [`crate::registry`]).
pub(crate) struct State {
    /// Kept alive here: `NSAppleEventManager` and `servicesProvider` do not retain it.
    handler: Retained<Handler>,
    /// Launch notification observers (see [`install`]).
    observers: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

/// The app's sink (shared, so it can be cloned out of the cell before it runs; the `sink` slot
/// of [`crate::registry`]).
pub(crate) type Sink = Rc<dyn Fn(Request)>;

/// Hands the requests to the sink. The sink is cloned out and the cell's borrow released
/// before it runs: it is called from an Objective-C callback, where a panic from a re-entrant
/// [`install`] (a `RefCell` double borrow) would abort the process.
pub(crate) fn deliver(requests: Vec<Request>) {
    let Some(sink) = registry::with(|r| r.sink.borrow().clone()) else {
        return;
    };
    for r in requests {
        sink(r);
    }
}

/// A quit event (or [`simulate_quit`]): asks, defers or quits (MR-2, D-SS-64). `reply` is
/// the event's reply, cancelled when the quit does not happen now.
fn on_quit(mtm: MainThreadMarker, reason: Option<u32>, reply: Option<&NSAppleEventDescriptor>) {
    let hook = registry::with(|r| r.quit.borrow().clone());
    let system = system_quit(reason);
    let busy = hook.as_ref().is_some_and(|h| (h.busy)(system));
    // An alert's modal session owns the main run loop, and AppKit still dispatches
    // Apple Events inside it.
    let modal = NSApplication::sharedApplication(mtm)
        .modalWindow()
        .is_some();
    tracing::info!(
        target: "inkterm::apple_events",
        busy,
        modal,
        system,
        reason = reason.unwrap_or(0),
        "apple event: quit"
    );
    if quit_during_modal(modal) == QuitPath::Defers {
        // Recorded for the code that ran the alert; it quits when the alert returns.
        registry::with(|r| {
            r.quit_asked.set(true);
            r.quit_system.set(system);
        });
        if let Some(reply) = reply {
            reply_canceled(reply);
        }
        return;
    }
    match quit_reply(busy) {
        QuitReply::Proceed => {
            if let Some(h) = &hook {
                (h.leaving)(system);
            }
            // AppKit's own quit handler is replaced by ours, so quit as it would.
            NSApplication::sharedApplication(mtm).terminate(None);
        }
        QuitReply::Ask => {
            if let Some(reply) = reply {
                reply_canceled(reply);
            }
            if let Some(h) = hook {
                (h.ask)(system);
            }
        }
    }
}

/// Runs the quit event's handling as if a quit event with `reason` had arrived (the e2e hook of
/// AC-9.6; a real event cannot be sent by a hidden test run without automation rights).
pub fn simulate_quit(reason: Option<[u8; 4]>) {
    // Queued on the main queue so it runs between events, as a real Apple Event does: a
    // `terminate:` from inside winit's event handler would re-enter it.
    let block = RcBlock::new(move || {
        if let Some(mtm) = MainThreadMarker::new() {
            on_quit(mtm, reason.map(four_cc), None);
        }
    });
    // SAFETY: the block captures only a `Copy` reason code (sendable) and runs on the main
    // queue, where `on_quit` checks for the main thread again.
    unsafe { objc2_foundation::NSOperationQueue::mainQueue().addOperationWithBlock(&block) };
}

define_class!(
    /// Apple Event handler and services provider (one object for both).
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "InktermLaunchServicesHandler"]
    struct Handler;

    impl Handler {
        #[unsafe(method(handleOpenDocuments:withReplyEvent:))]
        fn handle_open_documents(
            &self,
            event: &NSAppleEventDescriptor,
            _reply: &NSAppleEventDescriptor,
        ) {
            let paths = document_paths(event);
            tracing::info!(
                target: "inkterm::apple_events",
                count = paths.len(),
                "apple event: open documents"
            );
            deliver(folder_requests(paths, Target::Window));
        }

        #[unsafe(method(handleQuit:withReplyEvent:))]
        fn handle_quit(&self, event: &NSAppleEventDescriptor, reply: &NSAppleEventDescriptor) {
            on_quit(self.mtm(), quit_reason(event), Some(reply));
        }

        #[unsafe(method(handleReopen:withReplyEvent:))]
        fn handle_reopen(&self, _event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            tracing::info!(target: "inkterm::apple_events", "apple event: reopen");
            deliver(vec![Request::Reopen]);
        }

        #[unsafe(method(handleGetURL:withReplyEvent:))]
        fn handle_get_url(&self, event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            let url = direct_object(event)
                .and_then(|d| d.stringValue())
                .map(|s| s.to_string());
            let path = url.as_deref().and_then(file_url_path);
            tracing::info!(
                target: "inkterm::apple_events",
                file = path.is_some(),
                "apple event: get URL"
            );
            deliver(folder_requests(path, Target::Window));
        }

        #[unsafe(method(newWindowAtFolder:userData:error:))]
        fn new_window_at_folder(
            &self,
            pboard: &NSPasteboard,
            _user_data: Option<&NSString>,
            _error: *mut *mut NSString,
        ) {
            tracing::info!(target: "inkterm::apple_events", "service: new window at folder");
            deliver(folder_requests(pasteboard_paths(pboard), Target::Window));
        }

        #[unsafe(method(newTabAtFolder:userData:error:))]
        fn new_tab_at_folder(
            &self,
            pboard: &NSPasteboard,
            _user_data: Option<&NSString>,
            _error: *mut *mut NSString,
        ) {
            tracing::info!(target: "inkterm::apple_events", "service: new tab at folder");
            deliver(folder_requests(pasteboard_paths(pboard), Target::Tab));
        }
    }
);

/// Replies `userCanceledErr` to a quit event, so a logout or shutdown aborts cleanly instead of
/// killing the app in a modal session.
fn reply_canceled(reply: &NSAppleEventDescriptor) {
    let code = NSAppleEventDescriptor::descriptorWithInt32(USER_CANCELED);
    // SAFETY: `setParamDescriptor:forKeyword:` takes a descriptor and an `AEKeyword` (`u32`);
    // both are valid and the reply outlives the call.
    unsafe {
        let _: () = msg_send![reply, setParamDescriptor: &*code, forKeyword: ERROR_NUMBER];
    }
}

/// The event's direct object (`keyDirectObject`).
fn direct_object(event: &NSAppleEventDescriptor) -> Option<Retained<NSAppleEventDescriptor>> {
    // SAFETY: `paramDescriptorForKeyword:` takes an `AEKeyword` (`FourCharCode`, `u32`) and
    // returns a nullable autoreleased descriptor, which `Option<Retained<_>>` retains. Sent
    // through `msg_send!` because the typed binding needs the `objc2-core-services` crate.
    unsafe { msg_send![event, paramDescriptorForKeyword: DIRECT_OBJECT] }
}

/// File paths of an open-documents event (a list of file URLs, or a single one).
fn document_paths(event: &NSAppleEventDescriptor) -> Vec<PathBuf> {
    let Some(direct) = direct_object(event) else {
        return Vec::new();
    };
    let count = direct.numberOfItems();
    let items: Vec<Retained<NSAppleEventDescriptor>> = if count > 0 {
        // AppleEvent lists are 1-based.
        (1..=count)
            .filter_map(|i| direct.descriptorAtIndex(i))
            .collect()
    } else {
        vec![direct]
    };
    items
        .iter()
        .filter_map(|d| d.fileURLValue())
        .filter_map(|url| url.path())
        .map(|p| PathBuf::from(p.to_string()))
        .collect()
}

/// File URLs on a services pasteboard, one per item.
fn pasteboard_paths(pboard: &NSPasteboard) -> Vec<PathBuf> {
    let Some(items) = pboard.pasteboardItems() else {
        return Vec::new();
    };
    items
        .iter()
        // SAFETY: `NSPasteboardTypeFileURL` is an immutable framework constant.
        .filter_map(|item| item.stringForType(unsafe { NSPasteboardTypeFileURL }))
        .filter_map(|s| file_url_path(&s.to_string()))
        .collect()
}

/// Registers the Apple Event handlers and the services provider (the sink replaces an
/// earlier one). Call it on the main thread after the winit event loop is built and before it
/// runs. AppKit installs its own open-document and reopen handlers while it finishes
/// launching (they would call delegate methods winit does not implement), so the handlers are
/// registered again from the `NSApplicationWillFinishLaunching` notification, which comes
/// after AppKit's installation and before the launch event (`open -a Inkterm DIR` when Inkterm
/// is not running) is dispatched, and once more on `NSApplicationDidFinishLaunching`.
/// Verified in the M4 spike (docs/STACK.md, "macOS glue").
pub fn install(mtm: MainThreadMarker, sink: impl Fn(Request) + 'static) {
    let existing = registry::with(|r| r.launch.borrow().as_ref().map(|st| st.handler.clone()));
    let handler = existing.unwrap_or_else(|| {
        let this = Handler::alloc(mtm).set_ivars(());
        // SAFETY: `NSObject`'s `init` on a freshly allocated instance of our subclass.
        unsafe { msg_send![super(this), init] }
    });
    let observers = registry::with(|r| r.launch.borrow_mut().take().map(|st| st.observers))
        .unwrap_or_else(launch_observers);
    registry::with(|r| *r.sink.borrow_mut() = Some(Rc::new(sink)));
    registry::with(|r| {
        *r.launch.borrow_mut() = Some(State {
            handler: handler.clone(),
            observers,
        });
    });
    register(mtm, &handler);
}

/// Registers again with the existing handler and sink; no-op before [`install`].
pub fn reinstall(mtm: MainThreadMarker) {
    if let Some(handler) =
        registry::with(|r| r.launch.borrow().as_ref().map(|st| st.handler.clone()))
    {
        register(mtm, &handler);
    }
}

/// Observers that call [`reinstall`] when the application will / did finish launching.
fn launch_observers() -> Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>> {
    let centre = NSNotificationCenter::defaultCenter();
    // SAFETY: immutable `NSString` constants exported by AppKit.
    let names = unsafe {
        [
            NSApplicationWillFinishLaunchingNotification,
            NSApplicationDidFinishLaunchingNotification,
        ]
    };
    names
        .into_iter()
        .map(|name| {
            let block = RcBlock::new(|_note: NonNull<NSNotification>| {
                if let Some(mtm) = MainThreadMarker::new() {
                    reinstall(mtm);
                }
            });
            // SAFETY: any sender (`None`) and no queue (`None`): the block runs synchronously
            // on the posting thread, which for these application notifications is the main
            // thread; the block checks that before touching main-thread state. It captures
            // nothing.
            unsafe {
                centre.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
            }
        })
        .collect()
}

fn register(mtm: MainThreadMarker, handler: &Handler) {
    let manager = NSAppleEventManager::sharedAppleEventManager();
    let object: &AnyObject = handler.as_ref();
    let pairs: [(Sel, u32, u32); 4] = [
        (
            sel!(handleQuit:withReplyEvent:),
            CORE_EVENT_CLASS,
            QUIT_APPLICATION,
        ),
        (
            sel!(handleOpenDocuments:withReplyEvent:),
            CORE_EVENT_CLASS,
            OPEN_DOCUMENTS,
        ),
        (
            sel!(handleReopen:withReplyEvent:),
            CORE_EVENT_CLASS,
            REOPEN_APPLICATION,
        ),
        (
            sel!(handleGetURL:withReplyEvent:),
            INTERNET_EVENT_CLASS,
            GET_URL,
        ),
    ];
    for (selector, class, id) in pairs {
        // SAFETY: `setEventHandler:andSelector:forEventClass:andEventID:` takes an object, a
        // selector with the `(NSAppleEventDescriptor *, NSAppleEventDescriptor *)` signature
        // that the handler class implements (above), and two `FourCharCode`s (`u32`). The
        // manager does not retain the handler; the registry keeps it alive for the process.
        unsafe {
            let _: () = msg_send![
                &*manager,
                setEventHandler: object,
                andSelector: selector,
                forEventClass: class,
                andEventID: id
            ];
        }
    }
    let app = NSApplication::sharedApplication(mtm);
    // SAFETY: the provider implements the `NSMessage` selectors declared under `NSServices`
    // in Info.plist with the `(NSPasteboard *, NSString *, NSString **)` signature; AppKit
    // does not retain it and the registry keeps it alive.
    unsafe { app.setServicesProvider(Some(object)) };
    // No `NSUpdateDynamicServices()`: the services are declared under `NSServices` in
    // Info.plist, which Launch Services reads at registration; the call only re-scans
    // dynamically provided services and cost a pass on each of the three registrations.
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix(&format!("inkterm-ae-{name}-"))
            .tempdir()
            .unwrap()
    }

    #[test]
    fn percent_decoding_accepts_only_hex_digits() {
        assert_eq!(percent_decode("/a%20b%2Fc").as_deref(), Some("/a b/c"));
        for bad in ["%+f", "%f+", "%-1", "% 1", "%g0", "%4", "%"] {
            assert_eq!(percent_decode(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn quit_event_quits_at_once_unless_a_program_runs() {
        assert_eq!(quit_reply(false), QuitReply::Proceed);
        assert_eq!(quit_reply(true), QuitReply::Ask);
    }

    /// `terminate:` inside a modal session leaves the session running, so a quit event that
    /// arrives while an alert runs waits for the alert's caller (MR-2, D-BF2-2).
    #[test]
    fn a_quit_event_waits_while_an_alert_runs_its_modal_loop() {
        assert_eq!(quit_during_modal(false), QuitPath::Now);
        assert_eq!(quit_during_modal(true), QuitPath::Defers);
    }

    /// The deferred request is taken once: a retry the user cancels does not loop. The registry
    /// is per thread, so this test's flag is its own.
    #[test]
    fn a_deferred_quit_is_taken_once() {
        assert!(!take_quit_asked());
        registry::with(|r| r.quit_asked.set(true));
        assert!(take_quit_asked(), "the caller quits after the alert");
        assert!(!take_quit_asked(), "the request is consumed");
    }

    #[test]
    fn deliver_releases_the_cell_before_calling_the_sink() {
        use std::cell::Cell;
        let seen = Rc::new(Cell::new(0));
        let counter = Rc::clone(&seen);
        let replaced = Rc::new(Cell::new(false));
        let flag = Rc::clone(&replaced);
        registry::with(|r| {
            *r.sink.borrow_mut() = Some(Rc::new(move |_| {
                counter.set(counter.get() + 1);
                // What a re-entrant `install` does: replace the sink while it runs.
                registry::with(|r| *r.sink.borrow_mut() = None);
                flag.set(true);
            }));
        });
        deliver(vec![Request::Reopen, Request::Reopen]);
        assert_eq!(
            seen.get(),
            2,
            "the batch is delivered to the sink that started it"
        );
        assert!(replaced.get());
        registry::with(|r| *r.sink.borrow_mut() = None);
        deliver(vec![Request::Reopen]);
        assert_eq!(seen.get(), 2);
    }

    #[test]
    fn folders_open_themselves_and_files_their_parent() {
        let tmp = temp_dir("folders");
        let dir = tmp.path().to_path_buf();
        let sub = dir.join("a b");
        std::fs::create_dir(&sub).unwrap();
        let file = sub.join("run.sh");
        std::fs::write(&file, "#!/bin/sh\ntouch SHOULD_NOT_EXIST\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert_eq!(folder_for(&sub), Some(sub.clone()));
        let mut slashed = sub.clone().into_os_string();
        slashed.push("/");
        assert_eq!(folder_for(Path::new(&slashed)), Some(sub.clone()));
        // An executable script opens its folder and is never run.
        assert_eq!(folder_for(&file), Some(sub.clone()));
        assert!(!sub.join("SHOULD_NOT_EXIST").exists());
        // Missing and relative paths are refused.
        assert_eq!(folder_for(&dir.join("missing")), None);
        assert_eq!(folder_for(Path::new("relative/dir")), None);
        // A symlink to a directory is followed.
        let link = dir.join("link");
        std::os::unix::fs::symlink(&sub, &link).unwrap();
        assert_eq!(folder_for(&link), Some(link.clone()));
    }

    #[test]
    fn file_urls_decode_and_other_urls_are_refused() {
        assert_eq!(
            file_url_path("file:///Users/me/My%20Folder/"),
            Some(PathBuf::from("/Users/me/My Folder/"))
        );
        assert_eq!(
            file_url_path("file://localhost/tmp/%C3%A7"),
            Some(PathBuf::from("/tmp/\u{e7}"))
        );
        assert_eq!(
            file_url_path("FILE:///tmp#frag"),
            Some(PathBuf::from("/tmp"))
        );
        for bad in [
            "https://example.com/x",
            "file://otherhost/tmp",
            "file:/tmp",
            "file:///tmp/%zz",
            "file:///tmp/%",
            "file:///tmp/%00x",
            "file:///tmp/%FF",
            "file:///tmp?x=1",
            "x-man-page://ls",
            "",
        ] {
            assert_eq!(file_url_path(bad), None, "{bad}");
        }
    }

    #[test]
    fn requests_are_one_per_distinct_folder() {
        let tmp = temp_dir("requests");
        let dir = tmp.path().to_path_buf();
        let a = dir.join("a.txt");
        let b = dir.join("b.txt");
        std::fs::write(&a, "").unwrap();
        std::fs::write(&b, "").unwrap();
        let got = folder_requests([a, b, dir.clone(), dir.join("missing")], Target::Tab);
        assert_eq!(
            got,
            vec![Request::OpenFolder {
                folder: dir.clone(),
                target: Target::Tab
            }]
        );
    }

    #[test]
    fn the_system_reasons_and_only_they_make_a_system_quit() {
        for code in [*b"logo", *b"rlgo", *b"rrst", *b"rsdn", *b"rest", *b"shut"] {
            assert!(system_quit(Some(four_cc(code))), "{code:?}");
        }
        assert!(!system_quit(None), "Dock Quit, AppleScript quit");
        assert!(!system_quit(Some(four_cc(*b"quit"))));
        assert_eq!(KEY_QUIT_REASON, 0x7768_793F);
    }

    #[test]
    fn four_char_codes() {
        assert_eq!(CORE_EVENT_CLASS, 0x6165_7674);
        assert_eq!(OPEN_DOCUMENTS, 0x6F64_6F63);
        assert_eq!(DIRECT_OBJECT, 0x2D2D_2D2D);
    }
}
