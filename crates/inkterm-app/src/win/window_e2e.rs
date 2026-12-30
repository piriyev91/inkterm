//! Real-window probe (`docs/specs/bugfix-1.md` section 4; `e2e-hooks` only).
//!
//! With `INKTERM_WINDOW_E2E=<scenario>` the app runs a fixed script against its first window:
//! actions (a new tab, a configured action, bytes typed into the shell) and AppKit input events
//! built here and delivered from an `NSTimer` callback, outside any winit handler ([`deliver`]).
//!
//! - **A window on screen** (a run without `--bench-hidden`; the stage `e2e-window` with
//!   `CI_VISIBLE=1`): a mouse event is put at the end of the application's event queue
//!   (`-[NSApplication postEvent:atStart:]`), so the run loop takes it out again and it travels
//!   `-[NSApplication sendEvent:]`, `-[NSWindow sendEvent:]`, the hit test and the view, the
//!   path of a real click from the queue on; AppKit's own tracking loops (a press in the title
//!   bar) find the following events in the queue. A key event goes to `-[NSWindow sendEvent:]`.
//! - **A hidden window** (`--bench-hidden`) is never the key window and takes no event from
//!   the queue: there a mouse event goes to the content view (`mouseDown:` and so on) and a key
//!   event to the first responder (`keyDown:`), the path of the key probe (`key_e2e.rs`). No hit
//!   test and no title bar take part, so the scenarios about them are run on screen only.
//!
//! The script prints one `window e2e:` line per report step and `window e2e: done` at its end;
//! the run then ends. The app drives the steps (`App::window_poll`). Nothing in a script reads
//! the pointer or the keyboard of the machine.

use std::ptr::NonNull;
use std::time::{Duration, Instant};

use block2::RcBlock;
use inkterm_config::keys::Action;
use inkterm_workspace::Side;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, class, msg_send};
use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSWindow};
use objc2_foundation::{NSPoint, NSString, NSTimer};

use super::Win;

/// Environment variable: the scenario name.
pub(crate) const ENV: &str = "INKTERM_WINDOW_E2E";

/// An input event is delivered this many seconds after its step ran.
const EVENT_DELAY_S: f64 = 0.02;
/// A place in the window a mouse step aims at.
#[derive(Clone, Copy)]
pub(crate) enum Spot {
    /// The sidebar's width handle at half the window's height, moved right by this many points.
    Handle(f64),
    /// The middle of the label of the tab cell with this index.
    Tab(usize),
    /// The empty part of the tab bar, 30 points right of the last tab cell.
    BarEmpty,
    /// The title strip of a window without a tab bar, 60 points from its right edge.
    Strip,
    /// The same strip over the expanded sidebar, 30 points left of the sidebar's right edge.
    StripSide,
    /// The focused pane's grid: this many points right of its left edge and this many points
    /// down from its top (a negative value is above the grid, in the pane's top margin).
    Pane(f64, f64),
    /// The middle of a cell of the focused pane: row, column.
    Cell(u16, u16),
    /// The "Letter blast" button while the lamp is carried.
    LetterBlast,
    /// The "Break" button.
    Break,
}

/// A key a key step types.
#[derive(Clone, Copy)]
pub(crate) enum Key {
    Char(char),
    Escape,
    Return,
}

/// One step of a script.
#[derive(Clone, Copy)]
pub(crate) enum Step {
    /// A new tab (the action New Tab).
    NewTab,
    /// A configured action, run as its shortcut would.
    Act(Action),
    /// Bytes typed into the focused pane's shell.
    Type(&'static [u8]),
    /// The left button goes down at the spot, with this click count.
    Press(Spot, u8),
    /// The same with Option held.
    OptPress(Spot),
    /// The pointer moves to the spot with the left button down.
    Move(Spot),
    /// The left button goes up at the spot, with this click count.
    Release(Spot, u8),
    /// A key press and its release.
    Key(Key),
    /// Print the state line with this label.
    Report(&'static str),
    /// A quit Apple Event with this reason code (`None`: Dock Quit, `AppleScript` `quit`),
    /// handled as a real one is (AC-9.6).
    QuitEvent(Option<[u8; 4]>),
    /// The red X of the first window, handled as `WindowEvent::CloseRequested` (AC-9.2).
    RedX,
    /// The first tab is dropped outside every window: it gets a window of its own.
    TearOff,
    /// A Dock icon click (`kAEReopenApplication`), handled as the real request (AC-9.2).
    Reopen,
    /// Print `window e2e: done` and end the run.
    Exit,
}

/// The script of `scenario`: each step with the time it waits after the one before, in ms.
#[allow(
    clippy::too_many_lines,
    reason = "a table of scripts, one arm per scenario"
)]
fn script(scenario: &str) -> Option<Vec<(u64, Step)>> {
    use Step::{Act, Exit, Move, NewTab, OptPress, Press, Release, Report, Type};
    let steps = match scenario {
        // The letter blast (docs/specs/letter-blast.md): the lamp is picked up, the second
        // button starts the game; one click, a letter key, a button held for 2.9 s, Escape.
        "letter-blast" => vec![
            (2500, OptPress(Spot::Cell(8, 40))),
            (60, Release(Spot::Cell(8, 40), 1)),
            (400, Report("offer")),
            (100, Press(Spot::LetterBlast, 1)),
            (60, Release(Spot::LetterBlast, 1)),
            (600, Report("playing")),
            (100, Press(Spot::Cell(5, 20), 1)),
            (60, Release(Spot::Cell(5, 20), 1)),
            (3000, Report("one")),
            (100, Step::Key(Key::Char('a'))),
            (300, Press(Spot::Cell(8, 30), 1)),
            (300, Report("two")),
            (2500, Release(Spot::Cell(8, 30), 1)),
            (3000, Report("held")),
            (100, Step::Key(Key::Escape)),
            (300, Report("escaped")),
            (3500, Report("home")),
            (100, Exit),
        ],
        // Break (docs/specs/break-glass.md): the third button breaks the window; a click and a
        // letter key do nothing; Escape repairs it.
        "break-glass" => vec![
            (2500, OptPress(Spot::Cell(8, 40))),
            (60, Release(Spot::Cell(8, 40), 1)),
            (400, Report("offer")),
            (100, Press(Spot::Break, 1)),
            (60, Release(Spot::Break, 1)),
            (300, Report("broken")),
            (100, Press(Spot::Cell(5, 20), 1)),
            (60, Release(Spot::Cell(5, 20), 1)),
            (100, Step::Key(Key::Char('a'))),
            (5000, Report("lying")),
            (100, Step::Key(Key::Escape)),
            (300, Report("escaped")),
            (3500, Report("home")),
            (100, Exit),
        ],
        // SK-1: a key in a pane that shows its exit message closes that pane only. Two tabs;
        // the shell of the second one exits with status 3 and is held; `a` is typed.
        "hold-key" => vec![
            (1500, NewTab),
            (1500, Type(b"exit 3\r")),
            (1500, Report("held")),
            (100, Step::Key(Key::Char('a'))),
            (800, Report("keyed")),
            (100, Act(Action::NewTab)),
            (800, Report("alive")),
            (100, Exit),
        ],
        // FR-SP-2, FR-SP-4: a program of every state in its own tab (the done one with the reports
        // of a real turn of Claude Code 2.1.357), then Cmd+J four times from a
        // plain shell: the waiting ones, the error and the done one.
        "program-states" => vec![
            (1500, Type(b"printf '\\033]2;fix tests\\007\\033]133;C\\007\\033]7501;state=working:app=claude-code\\033\\\\'; sleep 60\r")),
            (600, NewTab),
            (900, Type(b"printf '\\033]2;deploy\\007\\033]133;C\\007\\033]7501;state=blocked:app=claude-code:kind=permission\\033\\\\'; sleep 60\r")),
            (600, NewTab),
            (900, Type(b"printf '\\033]2;docs\\007\\033]133;C\\007'; sleep 6; printf '\\033]7501;state=idle:app=claude-code\\007\\033]7501;state=working:app=claude-code\\007'; sleep 1; printf '\\033]7501;state=done:app=claude-code\\007'; sleep 60\r")),
            (600, NewTab),
            (900, Type(b"printf '\\033]2;api\\007\\033]133;C\\007'; sleep 3; printf '\\033]7501;state=error:app=claude-code\\033\\\\'; sleep 60\r")),
            (600, NewTab),
            (900, Type(b"printf '\\033]2;review\\007\\033]133;C\\007\\033]7501;state=idle:app=claude-code\\033\\\\'; sleep 60\r")),
            (600, NewTab),
            (900, Type(b"printf '\\033]2;schema\\007\\033]133;C\\007\\033]7501;state=blocked:app=claude-code:kind=question\\033\\\\'; sleep 60\r")),
            (900, NewTab),
            (4500, Report("states")),
            (100, Act(Action::NextWaiting)),
            (300, Report("jump1")),
            (100, Act(Action::NextWaiting)),
            (300, Report("jump2")),
            (100, Act(Action::NextWaiting)),
            (300, Report("jump3")),
            (100, Act(Action::NextWaiting)),
            (300, Report("jump4")),
            (100, Act(Action::NewTab)),
            (600, Report("after")),
            (100, Exit),
        ],
        // FR-SP-4, FR-SP-5: a waiting program in each of two windows, then Cmd+J three times.
        "program-windows" => vec![
            (
                1500,
                Type(b"printf '\\033]133;C\\007\\033]7501;state=blocked:app=claude-code:kind=permission\\007'; sleep 60\r"),
            ),
            (600, NewTab),
            (600, Step::TearOff),
            (
                1200,
                Type(b"printf '\\033]133;C\\007\\033]7501;state=blocked:app=claude-code:kind=question\\007'; sleep 60\r"),
            ),
            (900, Report("states")),
            (100, Act(Action::NextWaiting)),
            (300, Report("jump1")),
            (100, Act(Action::NextWaiting)),
            (300, Report("jump2")),
            (100, Act(Action::NextWaiting)),
            (300, Report("jump3")),
            (100, Exit),
        ],
        // SK-2: Escape during a drag of the sidebar's width handle ends the drag only.
        "esc-drag" => vec![
            (1500, NewTab),
            (800, Report("start")),
            (100, Press(Spot::Handle(0.0), 1)),
            (50, Move(Spot::Handle(20.0))),
            (50, Move(Spot::Handle(40.0))),
            (300, Report("dragging")),
            (100, Step::Key(Key::Escape)),
            (500, Report("escaped")),
            (100, Release(Spot::Handle(40.0), 1)),
            (500, Report("released")),
            (100, Exit),
        ],
        // D461: a drag of the width handle, released.
        "side-drag" => vec![
            (1500, Report("start")),
            (100, Press(Spot::Handle(0.0), 1)),
            (50, Move(Spot::Handle(20.0))),
            (50, Move(Spot::Handle(40.0))),
            (100, Release(Spot::Handle(40.0), 1)),
            (500, Report("released")),
            (100, Exit),
        ],
        // TS-2, TS-3: Rename Tab with one tab and no tab bar opens an editor that stays open,
        // takes a typed letter and commits it with Return.
        "rename-one-tab" => vec![
            (1500, Act(Action::RenameTab)),
            (1500, Report("open")),
            (100, Step::Key(Key::Char('x'))),
            (300, Step::Key(Key::Return)),
            (800, Report("named")),
            (100, Exit),
        ],
        // TS-3, TS-8: with two tabs the editor over the tab stays open; Return on the
        // untouched text keeps the automatic title.
        "rename-untouched" => vec![
            (1500, NewTab),
            (800, Act(Action::RenameTab)),
            (1500, Report("open")),
            (100, Step::Key(Key::Return)),
            (800, Report("kept")),
            (100, Exit),
        ],
        // TS-1, VS-1: a click on the first tab (under the place of the window's title text)
        // selects it, a second click renames it; the window is never zoomed.
        "tab-double" => vec![
            (1500, NewTab),
            (800, Report("start")),
            (100, Press(Spot::Tab(0), 1)),
            (30, Release(Spot::Tab(0), 1)),
            (600, Report("clicked")),
            (700, Press(Spot::Tab(0), 1)),
            (30, Release(Spot::Tab(0), 1)),
            (40, Press(Spot::Tab(0), 2)),
            (30, Release(Spot::Tab(0), 2)),
            (800, Report("double")),
            (100, Exit),
        ],
        // TS-4: a drag from the first tab to the second reorders the tabs; the window stays.
        "tab-drag" => vec![
            (1500, NewTab),
            (800, Report("start")),
            (100, Press(Spot::Tab(0), 1)),
            (50, Move(Spot::Tab(0))),
            (50, Move(Spot::Tab(1))),
            (50, Move(Spot::Tab(1))),
            (50, Release(Spot::Tab(1), 1)),
            (800, Report("dragged")),
            (100, Exit),
        ],
        // D-BF1-41, D-BF1-42: the empty part of the tab bar is the title bar: a press is taken
        // by the band, a double-click runs the user's title-bar action.
        "band-double" => vec![
            (1500, NewTab),
            (800, Report("start")),
            (100, Press(Spot::BarEmpty, 1)),
            (30, Release(Spot::BarEmpty, 1)),
            (40, Press(Spot::BarEmpty, 2)),
            (30, Release(Spot::BarEmpty, 2)),
            (1500, Report("double")),
            (100, Exit),
        ],
        // The same in the title strip of a window with one tab and no tab bar.
        "strip-double" => vec![
            (1500, Report("start")),
            (100, Press(Spot::Strip, 1)),
            (30, Release(Spot::Strip, 1)),
            (40, Press(Spot::Strip, 2)),
            (30, Release(Spot::Strip, 2)),
            (1500, Report("double")),
            (100, Exit),
        ],
        // D-BF1-45: the same over the expanded sidebar.
        "strip-side" => vec![
            (1500, Report("start")),
            (100, Press(Spot::StripSide, 1)),
            (30, Release(Spot::StripSide, 1)),
            (40, Press(Spot::StripSide, 2)),
            (30, Release(Spot::StripSide, 2)),
            (1500, Report("double")),
            (100, Exit),
        ],
        // SK-3: a focus change by keyboard in a zoomed tab ends the zoom on screen too.
        "zoom-focus" => vec![
            (1500, Act(Action::SplitRight)),
            (800, Act(Action::ZoomPane)),
            (800, Report("zoomed")),
            (100, Act(Action::FocusPaneLeft)),
            (800, Report("moved")),
            (100, Exit),
        ],
        // SS-1: a split tab with a zoomed pane, saved by the quit.
        "session-zoom" => vec![
            (1500, Act(Action::SplitRight)),
            (800, Act(Action::ZoomPane)),
            (800, Report("saved")),
            (100, Exit),
        ],
        // SS-1: three panes of three sizes, saved by the quit.
        "session-split" => vec![
            (1500, Act(Action::SplitRight)),
            (800, Act(Action::SplitDown)),
            (800, Report("saved")),
            (100, Exit),
        ],
        // SS-2: two tabs, saved by the quit.
        "session-tabs" => vec![(1500, NewTab), (800, Report("saved")), (100, Exit)],
        // SS-3: a second tab, then the last window closes before the debounced write.
        "session-last-close" => vec![
            (1500, NewTab),
            (1000, Act(Action::CloseWindow)),
            (1500, Report("closed")),
            (100, Exit),
        ],
        // The state a launch restored (SS-1 to SS-4).
        "session-report" => vec![(1500, Report("restored")), (100, Exit)],
        // AC-2.4 (WP-SS6): the state reaches the server, then a split right before the GUI is
        // killed (the test sends SIGKILL after `split`, before the debounced `Model.Put`).
        "session-split-kill" => vec![
            (2500, Report("saved")),
            (100, Act(Action::SplitRight)),
            (200, Report("split")),
            (30_000, Exit),
        ],
        // AC-2.5 (WP-SS6): two tabs reach the server, then the second tab is closed (Pane.Kill)
        // right before the GUI is killed.
        "session-close-kill" => vec![
            (1500, NewTab),
            (2500, Report("saved")),
            (100, Act(Action::ClosePane)),
            (200, Report("closed")),
            (30_000, Exit),
        ],
        // AC-2.3 (WP-SS6b): the second tab starts a command that fails and rings 6 s later,
        // then the first tab is shown again and the state reaches the server (the test kills
        // the GUI after `saved`).
        "session-hidden-finish" => vec![
            (1500, NewTab),
            (
                300,
                Type(b"printf '\\033]133;C\\007'; sleep 6; printf '\\033]133;D;1\\007\\007'\r"),
            ),
            (300, Act(Action::GotoTab1)),
            (2000, Report("saved")),
            (30_000, Exit),
        ],
        // AC-2.3: a relaunch that waits for the hidden tab's command to finish.
        "session-report-late" => vec![(7000, Report("restored")), (100, Exit)],
        // FR-SP-3: a program in the second tab asks for a permission; the first tab is shown
        // again and the state reaches the server (the test kills the GUI after `saved`).
        "session-hidden-waiting" => vec![
            (1500, NewTab),
            (
                300,
                Type(
                    b"printf '\\033]133;C\\007\\033]7501;state=blocked:app=claude-code:kind=permission\\033\\\\'; sleep 60\r",
                ),
            ),
            (300, Act(Action::GotoTab1)),
            (2000, Report("saved")),
            (30_000, Exit),
        ],
        // FR-SP-3, FR-SP-4: what a relaunch knows of a tab it never showed, then Cmd+J.
        "session-report-jump" => vec![
            (2500, Report("restored")),
            (100, Act(Action::NextWaiting)),
            (500, Report("jumped")),
            (100, Exit),
        ],
        // AC-2.5 (WP-SS6): two tabs reach the server; the second tab's shell exits 2 s later,
        // after the GUI is killed.
        "session-exit-detached" => vec![
            (1500, NewTab),
            (100, Type(b"sleep 2; exit\r")),
            (2500, Report("saved")),
            (30_000, Exit),
        ],
        // AC-9.1 (WP-SS7): a program runs, Cmd+Q detaches with no dialog.
        "session-quit" => vec![
            (1500, Type(b"sleep 600\r")),
            (2500, Report("saved")),
            (100, Act(Action::Quit)),
            (30_000, Exit),
        ],
        // AC-9.4: two programs in two tabs, "Quit and End All Sessions".
        "session-end-all" => vec![
            (1500, Type(b"sleep 600\r")),
            (300, NewTab),
            (800, Type(b"sleep 700\r")),
            (2500, Report("saved")),
            (100, Act(Action::QuitEndSessions)),
            (30_000, Exit),
        ],
        // AC-9.5: Cmd+W on a split pane that runs `sleep`.
        "session-close-busy" => vec![
            (1500, Act(Action::SplitRight)),
            (800, Type(b"sleep 600\r")),
            (1500, Report("split")),
            (100, Act(Action::ClosePane)),
            (800, Report("closed")),
            (100, Exit),
        ],
        // AC-9.6: a quit event with a logout reason while `sleep` runs.
        "session-logout" => vec![
            (1500, Type(b"sleep 600\r")),
            (2500, Report("saved")),
            (100, Step::QuitEvent(Some(*b"logo"))),
            (30_000, Exit),
        ],
        // AC-9.6: the same event without a reason (Dock Quit).
        "session-dock-quit" => vec![
            (1500, Type(b"sleep 600\r")),
            (2500, Report("saved")),
            (100, Step::QuitEvent(None)),
            (30_000, Exit),
        ],
        // AC-1.4 (WP-SS8): a split and a second tab; the test kills the server after `saved`,
        // the windows come back within 2 s with new shells in the same layout.
        "session-server-crash" => vec![
            // The test shell has no shell integration: the folder is reported by hand (OSC 7),
            // as the integration's prompt hook does.
            (
                1500,
                Type(b"cd /usr/bin; printf '\\033]7;file://localhost/usr/bin\\a'\r"),
            ),
            (300, Act(Action::SplitRight)),
            (800, NewTab),
            (1500, Report("saved")),
            (2500, Report("recovered")),
            (100, Exit),
        ],
        // AC-9.2 (WP-SS7b): a program runs, the red X hides the window with no dialog, the
        // Dock click shows it again with its program still running.
        "session-hide" => vec![
            (1500, Type(b"sleep 600\r")),
            (2500, Report("saved")),
            (100, Step::RedX),
            (800, Report("hidden")),
            (100, Step::Reopen),
            (800, Report("shown")),
            (100, Exit),
        ],
        // AC-9.3: two tabs with programs, "Close Window and End Sessions" asks once and ends
        // every pane of the window.
        "session-close-end" => vec![
            (1500, Type(b"sleep 600\r")),
            (300, NewTab),
            (800, Type(b"sleep 700\r")),
            (2500, Report("saved")),
            (100, Act(Action::CloseWindowEndSessions)),
            (30_000, Exit),
        ],
        // MR-4 (D-BF2-12): a press in the pane's first row, held above the grid top while the
        // shell streams output; the auto-scroll steps every 50 ms. Reports the pane's scroll
        // offset, its selection and the number of steps taken.
        "autoscroll-stream" => vec![
            (1500, Report("start")),
            (100, Type(b"while :; do echo line; sleep 0.02; done\r")),
            (800, Report("streaming")),
            (100, Press(Spot::Pane(24.0, 1.0), 1)),
            (30, Move(Spot::Pane(24.0, -6.0))),
            (300, Report("held")),
            (100, Release(Spot::Pane(24.0, -6.0), 1)),
            (200, Report("released")),
            (100, Exit),
        ],
        // docs/specs/copied-toast.md: a copy shows the "Copied" pill for 1.2 s and it then goes
        // away on its own frame. A line is printed first so there is text to copy.
        "copied-toast" => vec![
            (1500, Type(b"echo copied\r")),
            (600, Report("start")),
            (100, Act(Action::SelectAll)),
            (200, Act(Action::Copy)),
            (100, Report("copied")),
            (1300, Report("gone")),
            (100, Exit),
        ],
        _ => return None,
    };
    Some(steps)
}

/// Whether this run is a session scenario (`session-*`). Such a run reads and writes the
/// session file and stays open without a window, as a launch by hand does and an automation
/// run otherwise does not, so the restore and save paths run under the probe.
pub(crate) fn session_run() -> bool {
    std::env::var(ENV).is_ok_and(|s| s.starts_with("session-"))
}

pub(crate) struct Probe {
    steps: Vec<(u64, Step)>,
    next: usize,
    /// When the step before `next` ran.
    since: Instant,
}

impl Probe {
    /// The probe of `INKTERM_WINDOW_E2E`, when it is set. An unknown scenario is an error of the
    /// run (exit 2).
    pub(crate) fn from_env(now: Instant) -> Option<Self> {
        let scenario = std::env::var(ENV).ok()?;
        let Some(steps) = script(&scenario) else {
            eprintln!("window e2e: error=unknown-scenario");
            std::process::exit(2);
        };
        Some(Self {
            steps,
            next: 0,
            since: now,
        })
    }

    /// Whether no step ran yet.
    pub(crate) fn at_start(&self) -> bool {
        self.next == 0
    }

    /// The step due at `now`.
    pub(crate) fn poll(&mut self, now: Instant) -> Option<Step> {
        let (wait, step) = *self.steps.get(self.next)?;
        if now.duration_since(self.since) < Duration::from_millis(wait) {
            return None;
        }
        self.next += 1;
        self.since = now;
        Some(step)
    }

    /// When the event loop must wake for the probe.
    pub(crate) fn next_due(&self) -> Option<Instant> {
        let (wait, _) = self.steps.get(self.next)?;
        Some(self.since + Duration::from_millis(*wait))
    }
}

/// A left-button mouse event of `kind` at `at` (window points, y from the bottom).
fn mouse_event(
    window: &NSWindow,
    kind: NSEventType,
    at: (f64, f64),
    clicks: isize,
    flags: NSEventModifierFlags,
) -> Option<Retained<NSEvent>> {
    NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        kind,
        NSPoint::new(at.0, at.1),
        flags,
        super::latency_e2e::now_ns() as f64 / 1e9,
        window.windowNumber(),
        None,
        0,
        clicks,
        1.0,
    )
}

/// A key event of `key` for `window`.
fn key_event(window: &NSWindow, kind: NSEventType, key: Key) -> Option<Retained<NSEvent>> {
    // ANSI virtual key codes (D-R0-13).
    let (text, code): (String, u16) = match key {
        Key::Escape => ("\u{1b}".to_owned(), 53),
        Key::Return => ("\r".to_owned(), 36),
        Key::Char(c) => (
            c.to_string(),
            match c {
                'a' => 0,
                'b' => 11,
                _ => 7,
            },
        ),
    };
    let text = NSString::from_str(&text);
    let none: Option<&AnyObject> = None;
    // SAFETY: the documented NSEvent factory with plain arguments, on the main thread.
    unsafe {
        msg_send![class!(NSEvent),
            keyEventWithType: kind,
            location: NSPoint::new(0.0, 0.0),
            modifierFlags: NSEventModifierFlags::empty(),
            timestamp: super::latency_e2e::now_ns() as f64 / 1e9,
            windowNumber: window.windowNumber(),
            context: none,
            characters: &*text,
            charactersIgnoringModifiers: &*text,
            isARepeat: false,
            keyCode: code]
    }
}

/// Delivers `events` to `window` in order, from an `NSTimer` callback [`EVENT_DELAY_S`] from
/// now (outside any winit handler).
///
/// A window on screen gets them the way AppKit would hand them on: a mouse event goes to the
/// end of the application's event queue, a key event to the window's `sendEvent:`. A hidden
/// window takes no event from either (it is never the key window and has no hit test), so
/// there a mouse event goes to the content view and a key event to the first responder (the
/// content view while the window itself is the first responder).
fn deliver(window: Retained<NSWindow>, events: Vec<Option<Retained<NSEvent>>>) {
    let block = RcBlock::new(move |_timer: NonNull<NSTimer>| {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let on_screen = window.isVisible();
        for e in events.iter().flatten() {
            let kind = e.r#type();
            let key = kind == NSEventType::KeyDown || kind == NSEventType::KeyUp;
            if on_screen && key {
                window.sendEvent(e);
            } else if on_screen {
                NSApplication::sharedApplication(mtm).postEvent_atStart(e, false);
            } else {
                send_to_view(&window, e, kind);
            }
        }
    });
    // SAFETY: the block is only run by the main run loop, the thread that created it; a
    // one-shot timer is retained by the run loop.
    let _timer = unsafe {
        NSTimer::scheduledTimerWithTimeInterval_repeats_block(EVENT_DELAY_S, false, &block)
    };
}

/// The hidden-window path of [`deliver`].
fn send_to_view(window: &NSWindow, event: &NSEvent, kind: NSEventType) {
    let Some(view) = window.contentView() else {
        return;
    };
    let responder = window.firstResponder();
    let window_is_first = responder
        .as_deref()
        .is_none_or(|r| std::ptr::eq(std::ptr::from_ref(r).cast::<NSWindow>(), window));
    let key_target: &AnyObject = match &responder {
        Some(r) if !window_is_first => r,
        _ => &view,
    };
    // SAFETY: each selector takes one NSEvent and is implemented by every NSResponder; main
    // thread, the receivers are alive (the window keeps its content view and first responder).
    unsafe {
        if kind == NSEventType::KeyDown {
            let _: () = msg_send![key_target, keyDown: event];
        } else if kind == NSEventType::KeyUp {
            let _: () = msg_send![key_target, keyUp: event];
        } else if kind == NSEventType::LeftMouseDown {
            let _: () = msg_send![&*view, mouseDown: event];
        } else if kind == NSEventType::LeftMouseDragged {
            let _: () = msg_send![&*view, mouseDragged: event];
        } else if kind == NSEventType::LeftMouseUp {
            let _: () = msg_send![&*view, mouseUp: event];
        }
    }
}

impl Win {
    /// Where `spot` is, in window points with y from the bottom of the content view.
    fn window_e2e_spot(&self, window: &NSWindow, spot: Spot) -> Option<(f64, f64)> {
        let height = window.contentView()?.frame().size.height;
        let scale = self.window.scale_factor();
        let (x, y_top) = match spot {
            Spot::Handle(wider) => {
                let side = self.model.sidebar_width_pt();
                let x = match self.model.sidebar_side() {
                    Side::Left => side - 1.0 + wider,
                    Side::Right => window.contentView()?.frame().size.width - side + 1.0 - wider,
                };
                (x, height / 2.0)
            }
            Spot::Tab(index) => {
                let cell = self
                    .model
                    .tab_cells()
                    .into_iter()
                    .find(|c| c.index == index)?;
                // Left of the close button, which sits at the cell's right end.
                let x = f64::from(cell.rect.x) + f64::from(cell.close.x - cell.rect.x) / 2.0;
                (x / scale, f64::from(cell.rect.y + cell.rect.h / 2) / scale)
            }
            Spot::BarEmpty => {
                let bar = self.model.computed().and_then(|c| c.tab_bar)?;
                let last = self
                    .model
                    .tab_cells()
                    .into_iter()
                    .map(|c| c.rect)
                    .next_back()?;
                let x = f64::from(last.x + last.w) / scale + 30.0;
                if x * scale >= f64::from(bar.x + bar.w) {
                    return None;
                }
                (x, f64::from(bar.y + bar.h / 2) / scale)
            }
            Spot::Strip => {
                if self.model.tab_bar_visible() {
                    return None;
                }
                let width = window.contentView()?.frame().size.width;
                // The right end holds the Games pill.
                (width / 2.0, 14.0)
            }
            Spot::StripSide => {
                // Right of the window's buttons, left of the width handle.
                let side = self.model.sidebar_width_pt();
                if self.model.tab_bar_visible() || side < 110.0 {
                    return None;
                }
                let x = match self.model.sidebar_side() {
                    Side::Left => side - 30.0,
                    Side::Right => window.contentView()?.frame().size.width - side + 30.0,
                };
                (x, 14.0)
            }
            Spot::Pane(dx, dy) => {
                let geo = self.panes.active().geo;
                (
                    f64::from(geo.grid_x) / scale + dx,
                    f64::from(geo.grid_y) / scale + dy,
                )
            }
            Spot::Cell(row, col) => {
                let geo = self.panes.active().geo;
                (
                    f64::from(geo.grid_x + (f32::from(col) + 0.5) * geo.cell_w) / scale,
                    f64::from(geo.grid_y + (f32::from(row) + 0.5) * geo.cell_h) / scale,
                )
            }
            Spot::LetterBlast | Spot::Break => {
                let r = self.offer_button(if matches!(spot, Spot::Break) { 2 } else { 1 })?;
                (
                    f64::from(f32::midpoint(r.x0, r.x1)),
                    f64::from(f32::midpoint(r.y0, r.y1)),
                )
            }
        };
        Some((x, height - y_top))
    }

    /// Runs one step of the probe's script on this window. `false`: the step could not run.
    pub(crate) fn window_e2e_step(&mut self, step: Step) -> bool {
        let Some(window) = crate::hotkey_panel::ns_window(&self.window) else {
            return false;
        };
        let mouse = |kind: NSEventType, spot: Spot, clicks: u8| {
            let at = self.window_e2e_spot(&window, spot)?;
            let none = NSEventModifierFlags::empty();
            Some(mouse_event(&window, kind, at, isize::from(clicks), none))
        };
        match step {
            Step::NewTab => self.new_tab(),
            Step::Act(action) => self.run_shortcut(action),
            Step::Type(bytes) => {
                let _ = self.panes.active().pane.term.write_input(bytes);
            }
            Step::Press(spot, clicks) => {
                let Some(e) = mouse(NSEventType::LeftMouseDown, spot, clicks) else {
                    return false;
                };
                deliver(window, vec![e]);
            }
            Step::OptPress(spot) => {
                let Some(at) = self.window_e2e_spot(&window, spot) else {
                    return false;
                };
                let option = NSEventModifierFlags::Option;
                let e = mouse_event(&window, NSEventType::LeftMouseDown, at, 1, option);
                deliver(window, vec![e]);
            }
            Step::Move(spot) => {
                let Some(e) = mouse(NSEventType::LeftMouseDragged, spot, 1) else {
                    return false;
                };
                deliver(window, vec![e]);
            }
            Step::Release(spot, clicks) => {
                let Some(e) = mouse(NSEventType::LeftMouseUp, spot, clicks) else {
                    return false;
                };
                deliver(window, vec![e]);
            }
            Step::Key(key) => {
                let events = vec![
                    key_event(&window, NSEventType::KeyDown, key),
                    key_event(&window, NSEventType::KeyUp, key),
                ];
                deliver(window, events);
            }
            Step::Report(_)
            | Step::Exit
            | Step::QuitEvent(_)
            | Step::RedX
            | Step::TearOff
            | Step::Reopen => {}
        }
        true
    }

    /// The state of this window for a report line.
    #[allow(
        clippy::too_many_lines,
        reason = "one report line, one field per state the scenarios check"
    )]
    pub(crate) fn window_e2e_state(&self) -> String {
        let (frame, zoomed, mini) = crate::hotkey_panel::ns_window(&self.window).map_or(
            ("0x0@0,0 title_text=false".to_owned(), false, false),
            |w| {
                let f = w.frame();
                (
                    format!(
                        "{:.0}x{:.0} origin={:.0},{:.0} title_text={}",
                        f.size.width,
                        f.size.height,
                        f.origin.x,
                        f.origin.y,
                        inkterm_macos::titlebar::title_shown(&w)
                    ),
                    w.isZoomed(),
                    w.isMiniaturized(),
                )
            },
        );
        let tabs = self.model.tabs();
        let order: Vec<String> = tabs.iter().map(|t| t.id.0.to_string()).collect();
        let titles: Vec<String> = tabs
            .iter()
            .map(|t| t.title().map_or_else(|| "-".to_owned(), str::to_owned))
            .collect();
        let shown: Vec<String> = self
            .visible_panes()
            .iter()
            .map(|p| p.0.to_string())
            .collect();
        // Per pane: the size its terminal has, and the size the layout gave it (`-`: not laid
        // out, behind a zoomed pane).
        let sizes: Vec<String> = self
            .model
            .all_panes()
            .into_iter()
            .filter_map(|id| {
                let t = self.panes.get(id)?.pane.term.size();
                let laid = self
                    .model
                    .laid_out_size(id)
                    .map_or_else(|| "-".to_owned(), |(c, r)| format!("{c}x{r}"));
                Some(format!("{}:{}x{}/{laid}", id.0, t.cols, t.rows))
            })
            .collect();
        // The pane's scroll and selection state, and the auto-scroll steps of a held drag (MR-4).
        let (scroll, sel) = {
            let snap = &self.panes.active().pane.snap;
            let sel = snap.selection.map_or_else(
                || "-".to_owned(),
                |s| {
                    format!(
                        "{}:{}-{}:{}",
                        s.start.row, s.start.col, s.end.row, s.end.col
                    )
                },
            );
            (snap.display_offset, sel)
        };
        // The workspaces by name (`-`: unnamed) and each pane's name in flat order (AC-6.4).
        let spaces: Vec<String> = self
            .model
            .sidebar
            .workspaces()
            .spaces()
            .iter()
            .map(|sp| {
                let n = sp.display_name();
                if n.is_empty() {
                    "-".to_owned()
                } else {
                    n.replace(' ', "_")
                }
            })
            .collect();
        let names: Vec<String> = self
            .model
            .all_panes()
            .into_iter()
            .map(|id| {
                self.panes
                    .get(id)
                    .and_then(|s| s.pane.name.clone())
                    .map_or_else(|| "-".to_owned(), |n| n.replace(' ', "_"))
            })
            .collect();
        // Per pane: its sidebar mark (`-`: none), the server's status source (AC-2.3).
        let marks: Vec<String> = self
            .model
            .all_panes()
            .into_iter()
            .map(|id| {
                let st = self
                    .model
                    .sidebar
                    .status()
                    .pane(crate::layout::space::pane_ref(id));
                format!("{}:{:?}", id.0, st.mark()).replace(' ', "")
            })
            .collect();
        format!(
            "frame={frame} zoomed={zoomed} mini={mini} tabs={} active={} order={} titles={} \
             rename={} editor={} panes={} shown={} focused={} tab_zoomed={} hold={} \
             sidebar={:.0} ghost={} sizes={} band={} band_actions={} dbl={} autoscroll={} \
             scroll={scroll} sel={sel} toast={} mirrors={} bells={} marks={} visible={} \
             hidden={} spaces={} names={} game={:?} blast={} down={} booms={} moving={} \
             glass={}",
            tabs.len(),
            self.model.active_index(),
            order.join(","),
            titles.join(","),
            self.tab_rename.is_some() || self.sidebar_rename.is_some(),
            self.tab_editor.is_some(),
            self.model.all_panes().len(),
            shown.join(","),
            self.model.focused().0,
            self.model.active().is_zoomed(),
            self.panes.active().pane.hold.is_some(),
            self.model.sidebar_width_pt(),
            self.sidebar_paint.ghost().is_some(),
            sizes.join(","),
            self.band_counts.0,
            self.band_counts.1,
            inkterm_macos::titlebar::double_click_action().name(),
            self.autoscroll_steps,
            if self.copied_at.is_some() {
                "shown"
            } else {
                "none"
            },
            inkterm_mux::remote::mirrors_subscribed(),
            super::BELLS.load(std::sync::atomic::Ordering::Relaxed),
            marks.join(","),
            self.window.is_visible().unwrap_or(true),
            self.hidden,
            spaces.join(","),
            names.join(","),
            self.game.phase(),
            self.blast.game.playing(),
            self.blast.game.letters().len(),
            self.blast.game.booms_seen(),
            self.blast.game.moving(),
            self.glass.report(),
        )
    }

    /// Brings a window that is on screen to the front and makes it the key window, so the
    /// script's keys and clicks meet the state a user's would. A hidden window stays hidden.
    pub(crate) fn window_e2e_front(&self) {
        let (Some(mtm), Some(window)) = (
            MainThreadMarker::new(),
            crate::hotkey_panel::ns_window(&self.window),
        ) else {
            return;
        };
        if window.isVisible() {
            #[allow(
                deprecated,
                reason = "the only call that fronts an app that is not active"
            )]
            NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
            window.makeKeyAndOrderFront(None);
        }
    }
}
