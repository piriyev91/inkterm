//! Single instance and the intake of open requests (SPEC FR-CFG-6, FR-CFG-7, SEC-7).
//!
//! Every launch (shell, Finder, Dock, `open`) goes through [`acquire`] before anything heavy
//! is built:
//!
//! 1. [`ipc::claim_default`]: the holder of the instance lock is the instance.
//! 2. Another instance runs: the request (cwd = where the command was typed, `-e` command) is
//!    forwarded over the socket and the process exits 0 ([`Acquired::Forwarded`]). A failed
//!    forward falls through and this process runs on its own.
//! 3. Otherwise this process is the primary: [`serve`] answers socket requests on a
//!    background thread and Apple Events ([`install_apple_events`]) arrive on the main
//!    thread. Both hand an [`OpenRequest`] to the [`Intake`].
//!
//! The [`Intake`] queues requests until the event loop is ready (the launch `odoc` of
//! `open -a Inkterm DIR` arrives before winit's `Init`), then forwards each one to the event
//! loop as `UserEvent::Open`, which ends in `App::open`.
//!
//! Nothing that arrives is ever executed: a folder or file path only chooses a working
//! directory ([`OpenRequest::spawn_params`]); only an explicit `command` of the socket
//! protocol (the CLI's `-e`) names a program, and it runs only after the user confirmed it
//! ([`command_allowed`], D121).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::cli::Options;
use crate::config_bridge::{ProfileNames, check_profile};
use crate::ipc::{self, Claim, NewWindow, Requester};
use inkterm_macos::apple_events::{self, Request, Target};

/// Most requests held before the event loop is ready; the rest are dropped (a launch delivers
/// a handful, a flood is a misbehaving sender).
const MAX_QUEUED: usize = 64;

/// Where a request came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origin {
    /// Launch Services: Finder, Dock, `open`, services (Apple Events).
    LaunchServices,
    /// The IPC socket: a second `inkterm` run from a shell.
    Ipc,
}

/// What the user asked to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OpenRequest {
    /// A new window (`inkterm` run again, `open -a Inkterm DIR`, "New Inkterm Window at
    /// Folder").
    Window {
        /// Where the request came from.
        origin: Origin,
        /// Working directory (absolute), or the default.
        cwd: Option<PathBuf>,
        /// Profile name (`App::open` applies it through the configuration).
        profile: Option<String>,
        /// Program and arguments instead of the login shell (the CLI's `-e`).
        command: Option<Vec<String>>,
        /// Who sent it over the socket (D121: shown in the confirmation of a `command`);
        /// empty for Launch Services requests.
        requester: Requester,
    },
    /// "New Inkterm Tab at Folder". P3 (tabs) turns this into a tab of the front window;
    /// until then it opens a window.
    Tab {
        /// Working directory (absolute).
        cwd: PathBuf,
    },
    /// Dock click or relaunch: bring a window forward, or open one when there is none.
    Reopen,
    /// Dock menu "New Window": a plain new window.
    NewWindow,
    /// Dock menu entry of an open window (winit window id): bring it forward.
    ShowWindow(u64),
    /// Dock menu "Show All Windows" (FR-SS-9).
    ShowAllWindows,
    /// Dock menu "Quit and End All Sessions" (D-SS-42).
    QuitEndSessions,
}

/// What a new pane is started with.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct SpawnParams {
    pub(crate) cwd: Option<PathBuf>,
    pub(crate) profile: Option<String>,
    pub(crate) command: Option<Vec<String>>,
}

impl OpenRequest {
    /// From a validated socket request.
    pub(crate) fn from_ipc(req: NewWindow, requester: Requester) -> Self {
        Self::Window {
            origin: Origin::Ipc,
            cwd: req.cwd,
            profile: req.profile,
            command: req.command,
            requester,
        }
    }

    /// From a Launch Services request (`folder` is already reduced to a directory).
    pub(crate) fn from_apple_event(req: Request) -> Self {
        match req {
            Request::OpenFolder {
                folder,
                target: Target::Window,
            } => Self::Window {
                origin: Origin::LaunchServices,
                cwd: Some(folder),
                profile: None,
                command: None,
                requester: Requester::default(),
            },
            Request::OpenFolder {
                folder,
                target: Target::Tab,
            } => Self::Tab { cwd: folder },
            Request::Reopen => Self::Reopen,
            Request::NewWindow => Self::NewWindow,
            Request::ShowWindow(id) => Self::ShowWindow(id),
            Request::ShowAllWindows => Self::ShowAllWindows,
            Request::QuitEndSessions => Self::QuitEndSessions,
        }
    }

    /// Whether this is a Launch Services request that opens a window.
    fn is_launch_services_window(&self) -> bool {
        matches!(
            self,
            Self::Tab { .. }
                | Self::Window {
                    origin: Origin::LaunchServices,
                    ..
                }
        )
    }

    /// The pane parameters of a request that opens one. A path only ever sets the working
    /// directory: `command` is `None` for everything that came from Launch Services.
    pub(crate) fn spawn_params(&self) -> Option<SpawnParams> {
        match self {
            Self::Window {
                cwd,
                profile,
                command,
                ..
            } => Some(SpawnParams {
                cwd: cwd.clone(),
                profile: profile.clone(),
                command: command.clone(),
            }),
            Self::Tab { cwd } => Some(SpawnParams {
                cwd: Some(cwd.clone()),
                ..SpawnParams::default()
            }),
            Self::NewWindow => Some(SpawnParams::default()),
            Self::Reopen | Self::ShowWindow(_) | Self::ShowAllWindows | Self::QuitEndSessions => {
                None
            }
        }
    }
}

/// Whether the requests queued before the loop was ready replace the primary's own default
/// window: only Launch Services window requests do (`open -a Inkterm DIR` starts the app
/// in `DIR`), and not when the launch itself named a command (`-e`). A request forwarded
/// over the socket never does.
pub(crate) fn replaces_default_window(launch_has_command: bool, queued: &[OpenRequest]) -> bool {
    !launch_has_command && queued.iter().any(OpenRequest::is_launch_services_window)
}

/// The working directory a new pane starts in: `cwd` when it is an existing directory, else
/// `$HOME` (the pty would silently ignore a failed `chdir`). `None` keeps the default.
pub(crate) fn resolve_cwd(cwd: Option<&Path>) -> Option<PathBuf> {
    let cwd = cwd?;
    if std::fs::metadata(cwd).is_ok_and(|m| m.is_dir()) {
        return Some(cwd.to_path_buf());
    }
    if let Some(notice) = cwd_notice(Some(cwd)) {
        tracing::warn!("{notice}");
    }
    home_folder()
}

/// The home folder, when `HOME` is set to an absolute path.
fn home_folder() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|h| h.is_absolute())
}

/// The notice for a requested working directory that is not an existing directory (B-018):
/// the pane starts in the home folder instead. `None` when there is nothing to report.
pub(crate) fn cwd_notice(cwd: Option<&Path>) -> Option<String> {
    let cwd = cwd?;
    if std::fs::metadata(cwd).is_ok_and(|m| m.is_dir()) {
        return None;
    }
    let home = home_folder().map_or_else(
        || "the default folder".to_owned(),
        |h| h.display().to_string(),
    );
    Some(format!(
        "working directory {} not found; using {home}",
        cwd.display()
    ))
}

type Sender = Box<dyn Fn(OpenRequest) + Send>;

#[derive(Default)]
struct IntakeState {
    queue: Vec<OpenRequest>,
    /// Set once the event loop is ready.
    sender: Option<Sender>,
}

/// Collects open requests from the IPC thread and the main thread (Apple Events) and delivers
/// them in arrival order once the event loop can take them.
#[derive(Clone, Default)]
pub(crate) struct Intake {
    state: Arc<Mutex<IntakeState>>,
}

impl Intake {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Delivers `req` to the sender, or queues it while there is none.
    pub(crate) fn push(&self, req: OpenRequest) {
        let Ok(mut st) = self.state.lock() else {
            tracing::warn!("open request dropped: intake lock poisoned");
            return;
        };
        if let Some(send) = &st.sender {
            send(req);
        } else if st.queue.len() < MAX_QUEUED {
            st.queue.push(req);
        } else {
            tracing::warn!("open request dropped: queue full");
        }
    }

    /// The event loop is ready: later requests go to `send`; the requests that arrived before
    /// are returned in order (the caller handles them in place, so the order against what
    /// follows is kept). Nothing can slip in between: both happen under the lock.
    pub(crate) fn ready(&self, send: impl Fn(OpenRequest) + Send + 'static) -> Vec<OpenRequest> {
        let Ok(mut st) = self.state.lock() else {
            return Vec::new();
        };
        st.sender = Some(Box::new(send));
        std::mem::take(&mut st.queue)
    }
}

/// Result of [`acquire`].
pub(crate) enum Acquired {
    /// This process is the instance (`Some` listens on the socket; `None` when the instance
    /// directory is unusable or another instance holds the lock but did not answer).
    Primary(Option<ipc::Server>),
    /// The request went to the running instance; exit 0.
    Forwarded,
    /// The running instance refused the request; print the reason and exit 2.
    Refused(String),
}

/// Single-instance start (see the module documentation) in `dir`. `forward` is the request
/// sent if another instance runs.
pub(crate) fn acquire_in(dir: &Path, forward: &NewWindow) -> Acquired {
    // Twice: a lock holder that is still starting, or that died while we connected, may let
    // the second claim succeed.
    for _ in 0..2 {
        match ipc::claim(dir) {
            Ok(Claim::Primary(server)) => return Acquired::Primary(Some(server)),
            Ok(Claim::Running) => match ipc::send(dir, forward) {
                Ok(()) => return Acquired::Forwarded,
                Err(ipc::Error::Invalid(m)) => return Acquired::Refused(m),
                Err(e) => tracing::warn!("ipc: forwarding failed ({e})"),
            },
            Err(e) => {
                tracing::warn!("ipc: {e}; starting without single instance");
                return Acquired::Primary(None);
            }
        }
    }
    tracing::warn!("ipc: starting without single instance");
    Acquired::Primary(None)
}

/// Automation runs (screenshot, benchmark, timed exit) are independent processes: they
/// neither take the instance lock nor forward to a running instance.
pub(crate) fn is_automation(opts: &Options) -> bool {
    opts.shot.is_some() || opts.bench_cat.is_some() || opts.exit_after.is_some()
}

/// The flags of a launch that a forwarded request does not carry (everything but
/// `--profile`, `--working-directory` and `-e`): they only shape a new instance.
pub(crate) fn ignored_flags(opts: &Options) -> Vec<String> {
    opts.given
        .iter()
        .filter(|f| {
            !matches!(
                f.as_str(),
                "--profile" | "--working-directory" | "--command"
            )
        })
        .cloned()
        .collect()
}

/// [`acquire_in`] for this launch, in the default directory.
pub(crate) fn acquire(opts: &Options) -> Acquired {
    if is_automation(opts) {
        return Acquired::Primary(None);
    }
    let here = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    // `--working-directory` (relative to where the command was typed) and `--profile` travel
    // with the request; without them the new window opens where the command was typed.
    let forward = NewWindow::from_cli(
        opts.working_directory.as_deref(),
        opts.profile.clone(),
        opts.command.clone(),
        &here,
    );
    acquire_in(&ipc::default_dir(), &forward)
}

/// Serves the socket on a background thread; each valid request goes to `intake`.
///
/// A request naming a profile that is not defined is refused (the client exits with the
/// reason): `profiles` is the live list of defined names.
pub(crate) fn serve(server: ipc::Server, intake: &Intake, profiles: ProfileNames) {
    let intake = intake.clone();
    let check = move |req: &ipc::NewWindow| check_profile(&profiles, req.profile.as_deref());
    if let Err(e) = server.spawn_from(check, move |req, requester| {
        intake.push(OpenRequest::from_ipc(req, requester));
    }) {
        tracing::warn!("ipc: cannot start the server thread: {e}");
    }
}

/// Longest command text (characters, after quoting) the confirmation shows. A longer one is
/// refused without a dialog: the user could not read what would run.
const MAX_SHOWN_COMMAND: usize = 4000;

/// Quotes one argument for display so that the argument boundaries are visible.
fn quote_arg(arg: &str) -> String {
    let plain = !arg.is_empty()
        && arg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-+,:=@%".contains(c));
    if plain {
        arg.to_owned()
    } else {
        format!("'{}'", arg.replace('\'', "'\\''"))
    }
}

/// Code points of general category Cf (format) that are not escaped by `char::is_control`
/// (Cc). The standard library has no category data and no dependency may be added, so this
/// is an explicit list (Unicode 16 Cf).
const FORMAT_RANGES: &[(u32, u32)] = &[
    (0x00AD, 0x00AD),
    (0x0600, 0x0605),
    (0x061C, 0x061C),
    (0x06DD, 0x06DD),
    (0x070F, 0x070F),
    (0x0890, 0x0891),
    (0x08E2, 0x08E2),
    (0x180E, 0x180E),
    (0x200B, 0x200F),
    (0x2028, 0x2029), // Zl, Zp
    // Invisible fillers that are not Cf (Hangul / Braille-style blanks, combining grapheme joiner).
    (0x034F, 0x034F),
    (0x115F, 0x1160),
    (0x3164, 0x3164),
    (0xFFA0, 0xFFA0),
    (0x202A, 0x202E),
    (0x2060, 0x2064),
    (0x2066, 0x206F),
    (0xFEFF, 0xFEFF),
    (0xFFF9, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x1343F),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0001, 0xE0001),
    (0xE0020, 0xE007F),
];

/// Text for the confirmation: every Cc, Cf, Zl and Zp character is shown as `<U+XXXX>`, a
/// line feed as `⏎` and a tab as `⇥`, so the text never breaks a line, never reorders and
/// never hides a character (bidi overrides, zero-width and format characters included).
fn escape_display(text: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let u = c as u32;
        match c {
            '\n' => out.push('\u{23ce}'),
            '\t' => out.push('\u{21e5}'),
            _ if c.is_control() || FORMAT_RANGES.iter().any(|&(a, b)| (a..=b).contains(&u)) => {
                let _ = write!(out, "<U+{u:04X}>");
            }
            _ => out.push(c),
        }
    }
    out
}

/// The texts of the D121 confirmation for an IPC `command` request: the message and the
/// details (exact command with control characters made visible, folder, requester). `None`
/// when the request carries no command (no dialog) or the command is too long to show.
pub(crate) fn command_prompt(request: &OpenRequest) -> Option<(String, String)> {
    let OpenRequest::Window {
        origin: Origin::Ipc,
        cwd,
        command: Some(command),
        requester,
        ..
    } = request
    else {
        return None;
    };
    let shown = command
        .iter()
        .map(|a| quote_arg(a))
        .collect::<Vec<_>>()
        .join(" ");
    let shown = escape_display(&shown);
    if shown.chars().count() > MAX_SHOWN_COMMAND {
        return None;
    }
    let folder = cwd.as_deref().map_or_else(
        || "(default)".to_owned(),
        |c| c.to_string_lossy().into_owned(),
    );
    let describe = |process: &Option<String>, pid: Option<u32>| match (process, pid) {
        (Some(path), Some(pid)) => format!("{path} (pid {pid})"),
        (Some(path), None) => path.clone(),
        (None, Some(pid)) => format!("pid {pid}"),
        (None, None) => "an unknown process".to_owned(),
    };
    let who = describe(&requester.process, requester.pid);
    let parent = describe(&requester.parent_process, requester.parent_pid);
    let info = format!(
        "Command:\n{}\n\nFolder:\n{}\n\nRequested by:\n{}\n\nStarted by:\n{}",
        shown,
        escape_display(&folder),
        escape_display(&who),
        escape_display(&parent),
    );
    Some((
        "Another process asks Inkterm to run a command".to_owned(),
        info,
    ))
}

/// Debug builds only: the D121 prompt texts of a fixed sample request (long command with
/// U+202E and a newline, a folder, a requester and its parent), built by [`command_prompt`]
/// like a real one. For `--render-ipc-dialog`; nothing in it is ever run.
#[cfg(debug_assertions)]
pub(crate) fn sample_command_prompt() -> (String, String) {
    let long = format!(
        "hello_{}\u{202e}_evil\nsecond line {}",
        "A".repeat(120),
        "B".repeat(120)
    );
    let request = OpenRequest::Window {
        origin: Origin::Ipc,
        cwd: Some(PathBuf::from("/private/tmp")),
        profile: None,
        command: Some(vec!["/bin/echo".to_owned(), long]),
        requester: crate::ipc::Requester {
            pid: Some(4242),
            process: Some("/usr/local/bin/inkterm".to_owned()),
            parent_pid: Some(4141),
            parent_process: Some("/bin/zsh".to_owned()),
        },
    };
    command_prompt(&request).unwrap_or_default()
}

/// D121: whether `request` may proceed. A request from the socket that carries a `command`
/// is shown through `ask` (message, details; `true` = run) before anything runs; a command
/// too long to show is refused. Everything else (no command, Launch Services, folders) needs
/// no answer. Logs name the outcome only, never the command or the path.
pub(crate) fn command_allowed(request: &OpenRequest, ask: &dyn Fn(&str, &str) -> bool) -> bool {
    let carries_command = matches!(
        request,
        OpenRequest::Window {
            origin: Origin::Ipc,
            command: Some(_),
            ..
        }
    );
    if !carries_command {
        return true;
    }
    let Some((message, info)) = command_prompt(request) else {
        tracing::warn!("ipc: command request refused (too long to show)");
        return false;
    };
    let run = ask(&message, &info);
    tracing::info!(run, "ipc: command request answered");
    run
}

/// Registers the Apple Event handlers and the services provider (main thread). They are
/// registered again on will / did finish launching by `apple_events` itself.
pub(crate) fn install_apple_events(intake: &Intake) {
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        tracing::warn!("apple events: not on the main thread");
        return;
    };
    let intake = intake.clone();
    apple_events::install(mtm, move |req| {
        intake.push(OpenRequest::from_apple_event(req));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::{SOCKET_NAME, read_frame, write_frame};
    use std::os::unix::net::UnixStream;
    use std::sync::mpsc;
    use std::time::Duration;

    fn temp_dir(name: &str) -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix(&format!("ik-i-{name}-"))
            .tempdir()
            .unwrap()
    }

    fn test_profiles() -> ProfileNames {
        Arc::new(Mutex::new(vec!["default".to_owned(), "work".to_owned()]))
    }

    fn window(cwd: &str) -> OpenRequest {
        OpenRequest::Window {
            origin: Origin::LaunchServices,
            cwd: Some(PathBuf::from(cwd)),
            profile: None,
            command: None,
            requester: Requester::default(),
        }
    }

    #[test]
    fn t_sec_ipc_rejects_unknown_verb() {
        let tmp = temp_dir("verb");
        let dir = tmp.path().to_path_buf();
        let Acquired::Primary(Some(server)) = acquire_in(&dir, &NewWindow::default()) else {
            panic!("not primary");
        };
        let intake = Intake::new();
        let (tx, rx) = mpsc::channel();
        assert!(intake.ready(move |r| tx.send(r).unwrap()).is_empty());
        serve(server, &intake, test_profiles());
        for body in [
            &br#"{"verb":"run","command":["/bin/sh"]}"#[..],
            br#"{"verb":"quit"}"#,
            br#"{"verb":"new_window","exec":"/bin/sh"}"#,
            br#"{"command":["/bin/sh"]}"#,
        ] {
            let mut raw = UnixStream::connect(dir.join(SOCKET_NAME)).unwrap();
            write_frame(&mut raw, body).unwrap();
            let reply: serde_json::Value =
                serde_json::from_slice(&read_frame(&mut raw, 4096).unwrap()).unwrap();
            assert_eq!(reply["ok"], false, "{}", String::from_utf8_lossy(body));
        }
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
    }

    #[test]
    fn t_sec_opened_file_never_executed() {
        let tmp = temp_dir("exec");
        let dir = tmp.path().to_path_buf();
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("run.sh");
        let marker = dir.join("EXECUTED");
        std::fs::write(
            &script,
            format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
        )
        .unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        // The file, the file's URL and its folder all reduce to the folder, as a working
        // directory with no program.
        let url = format!("file://{}", script.display());
        let paths = [script.clone(), apple_events::file_url_path(&url).unwrap()];
        let reqs = apple_events::folder_requests(paths, Target::Window);
        assert_eq!(reqs.len(), 1);
        for tab in [Target::Window, Target::Tab] {
            let Request::OpenFolder { folder, .. } = reqs[0].clone() else {
                panic!("not a folder request");
            };
            let open = OpenRequest::from_apple_event(Request::OpenFolder {
                folder,
                target: tab,
            });
            let params = open.spawn_params().unwrap();
            assert_eq!(params.cwd.as_deref(), Some(dir.as_path()));
            assert_eq!(params.command, None);
            assert_eq!(params.profile, None);
        }
        assert_eq!(OpenRequest::Reopen.spawn_params(), None);
        assert!(!marker.exists());
    }

    #[test]
    fn t_ipc_second_launch_forwards_and_exits() {
        let tmp = temp_dir("fwd");
        let dir = tmp.path().to_path_buf();
        // First launch: the instance.
        let Acquired::Primary(Some(server)) = acquire_in(&dir, &NewWindow::default()) else {
            panic!("first launch is not the instance");
        };
        let intake = Intake::new();
        let (tx, rx) = mpsc::channel();
        assert!(intake.ready(move |r| tx.send(r).unwrap()).is_empty());
        serve(server, &intake, test_profiles());
        // Second launch: forwarded, would exit 0.
        let req = NewWindow {
            cwd: Some(PathBuf::from("/tmp")),
            profile: Some("work".into()),
            command: Some(vec!["/usr/bin/top".into()]),
        };
        assert!(matches!(acquire_in(&dir, &req), Acquired::Forwarded));
        let got = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        // The requester of a command request is this process (D121).
        let OpenRequest::Window { requester, .. } = &got else {
            panic!("{got:?}");
        };
        assert_eq!(requester.pid, Some(std::process::id()));
        assert_eq!(
            got,
            OpenRequest::Window {
                origin: Origin::Ipc,
                cwd: Some(PathBuf::from("/tmp")),
                profile: Some("work".into()),
                command: Some(vec!["/usr/bin/top".into()]),
                requester: requester.clone(),
            }
        );
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
    }

    #[test]
    fn early_requests_are_queued_then_drained_in_order() {
        let intake = Intake::new();
        intake.push(window("/a"));
        intake.push(OpenRequest::Reopen);
        intake.push(window("/b"));
        let (tx, rx) = mpsc::channel();
        let queued = intake.ready(move |r| tx.send(r).unwrap());
        assert_eq!(
            queued,
            vec![window("/a"), OpenRequest::Reopen, window("/b")]
        );
        // Later requests go straight to the sender; the queue is empty.
        intake.push(window("/c"));
        assert_eq!(rx.try_recv().unwrap(), window("/c"));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn only_launch_services_replace_the_default_window() {
        let ls = window("/a");
        let ipc_req = OpenRequest::from_ipc(NewWindow::default(), Requester::default());
        assert!(replaces_default_window(false, std::slice::from_ref(&ls)));
        assert!(replaces_default_window(
            false,
            &[OpenRequest::Tab { cwd: "/a".into() }]
        ));
        assert!(!replaces_default_window(
            false,
            std::slice::from_ref(&ipc_req)
        ));
        assert!(!replaces_default_window(false, &[OpenRequest::Reopen]));
        assert!(!replaces_default_window(true, std::slice::from_ref(&ls)));
        assert!(replaces_default_window(false, &[ipc_req, ls]));
    }

    #[test]
    fn cwd_must_be_a_directory() {
        let tmp = temp_dir("cwd");
        let dir = tmp.path().to_path_buf();
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(resolve_cwd(Some(&dir)), Some(dir.clone()));
        assert_eq!(resolve_cwd(None), None);
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let file = dir.join("f");
        std::fs::write(&file, "").unwrap();
        assert_eq!(resolve_cwd(Some(&file)), home);
        assert_eq!(resolve_cwd(Some(&dir.join("missing"))), home);
    }

    #[test]
    fn a_refused_forward_is_reported() {
        let tmp = temp_dir("refused");
        let dir = tmp.path().to_path_buf();
        let Acquired::Primary(Some(server)) = acquire_in(&dir, &NewWindow::default()) else {
            panic!("not primary");
        };
        let intake = Intake::new();
        serve(server, &intake, test_profiles());
        let bad = NewWindow {
            cwd: Some(PathBuf::from("relative")),
            ..NewWindow::default()
        };
        assert!(matches!(acquire_in(&dir, &bad), Acquired::Refused(_)));
    }

    #[test]
    fn early_queue_is_bounded() {
        let intake = Intake::new();
        for i in 0..MAX_QUEUED + 10 {
            intake.push(window(&format!("/d{i}")));
        }
        let queued = intake.ready(|_| {});
        assert_eq!(queued.len(), MAX_QUEUED);
        assert_eq!(queued[0], window("/d0"));
    }

    #[test]
    fn automation_runs_skip_the_single_instance() {
        let opts = Options::default();
        assert!(!is_automation(&opts));
    }

    #[test]
    fn apple_events_map_to_requests() {
        let f = PathBuf::from("/tmp");
        assert_eq!(
            OpenRequest::from_apple_event(Request::OpenFolder {
                folder: f.clone(),
                target: Target::Window
            }),
            window("/tmp")
        );
        assert_eq!(
            OpenRequest::from_apple_event(Request::OpenFolder {
                folder: f.clone(),
                target: Target::Tab
            }),
            OpenRequest::Tab { cwd: f }
        );
        assert_eq!(
            OpenRequest::from_apple_event(Request::Reopen),
            OpenRequest::Reopen
        );
    }

    #[test]
    fn forwarded_command_and_profile_are_not_listed_as_ignored() {
        let mut o = Options::default();
        for f in [
            "--command",
            "--profile",
            "--working-directory",
            "--font-size",
            "--config",
        ] {
            o.given.insert(f.to_owned());
        }
        assert_eq!(ignored_flags(&o), vec!["--config", "--font-size"]);
    }
}
