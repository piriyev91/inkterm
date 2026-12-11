//! The GUI's link to the session server (WP-SS5a, FR-SS-1): whether this run uses it (D-SS-6,
//! D-SS-7), connecting on a thread while the window and GPU come up (D-SS-2), the crash-loop cap
//! and its notice (D-SS-57), and the takeover by a newer GUI (D-SS-54). Panes stay in the app
//! until the remote pane backend (WP-SS5b) uses this link.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use inkterm_mux::client::{
    ConnectError, ControlClient, Endpoint, Push, StartBudget, Welcomed, connect, sibling_exe,
};
use inkterm_mux::remote::{Remote, RemotePane};
use inkterm_term::{PtyOptions, TermSize, Terminal, TerminalConfig};

/// The live server of this run, for the pane spawn sites (`None`: in-app panes). Set and
/// cleared by the [`Link`] on the event loop; read where a pane is created.
static REMOTE: Mutex<Option<Arc<Remote>>> = Mutex::new(None);

/// How long the first window waits for the connect that started at launch (D-SS-2).
pub(crate) const SETTLE_WAIT: Duration = Duration::from_secs(5);

fn current_remote() -> Option<Arc<Remote>> {
    REMOTE.lock().ok().and_then(|r| r.clone())
}

fn set_remote(remote: Option<Arc<Remote>>) {
    if let Ok(mut r) = REMOTE.lock() {
        *r = remote;
    }
}

/// Starts a pane's child: in the session server when this run has one (a remote pane, WP-SS5b),
/// else on a PTY of this process (D-SS-6). A remote spawn that fails falls back to an in-app
/// pane with a log line, so a new tab never fails because of the server.
///
/// # Errors
/// The in-app child could not be started.
pub(crate) fn spawn_terminal(
    size: TermSize,
    config: TerminalConfig,
    options: &PtyOptions,
    wakeup: impl Fn() + Send + Sync + 'static,
) -> Result<(Terminal, Option<RemotePane>), String> {
    let wakeup = Arc::new(wakeup);
    if let Some(remote) = current_remote() {
        let w = Arc::clone(&wakeup);
        match remote.spawn(size, config.clone(), options, move || w()) {
            Ok((term, pane)) => {
                tracing::info!(key = pane.key(), "remote pane started");
                return Ok((term, Some(pane)));
            }
            Err(e) => tracing::warn!("session server: {e}; this pane runs in the app"),
        }
    }
    Terminal::spawn(size, config, options, move || wakeup())
        .map(|t| (t, None))
        .map_err(|e| format!("cannot start the child process: {e}"))
}

/// D-SS-57 notice.
pub(crate) const KEEPS_STOPPING: &str =
    "The session server keeps stopping; this run uses in-app sessions.";

/// Why this run keeps its panes in the app, or where its server is.
#[derive(Debug)]
pub(crate) enum Mode {
    /// In-app panes (D-SS-6); the reason is logged once.
    Monolithic(&'static str),
    /// Panes in the server of this endpoint.
    Server(Endpoint),
}

/// The inputs of [`choose`].
// Independent facts of one launch, each a reason on its own; not a state machine.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Default)]
pub(crate) struct Choice {
    /// `session.persistent`.
    pub persistent: bool,
    /// `--no-session`.
    pub no_session: bool,
    /// `-e`: exit-code semantics stay in-app.
    pub command: bool,
    /// Screenshot, benchmark or timed-exit run.
    pub automation: bool,
    /// The GUI binary.
    pub exe: PathBuf,
    /// `INKTERM_MUX_DIR`.
    pub mux_dir: Option<PathBuf>,
    /// The server binary instead of the one beside `exe` (e2e hook `INKTERM_MUX_EXE`).
    pub mux_exe: Option<PathBuf>,
}

impl Choice {
    /// The choice of this process: its options, binary and environment. With the cargo feature
    /// `e2e-hooks`, `INKTERM_SESSION_E2E` lets a hidden automation run use the server and
    /// `INKTERM_MUX_EXE` names the server binary (T-SS-E2E).
    pub(crate) fn of(opts: &crate::cli::Options) -> Self {
        let env_path = |k: &str| {
            std::env::var_os(k)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        #[cfg(feature = "e2e-hooks")]
        let (e2e, mux_exe) = (
            std::env::var_os("INKTERM_SESSION_E2E").is_some(),
            env_path("INKTERM_MUX_EXE"),
        );
        #[cfg(not(feature = "e2e-hooks"))]
        let (e2e, mux_exe) = (false, None);
        Self {
            persistent: opts.session_persistent,
            no_session: opts.no_session,
            command: opts.command.is_some(),
            automation: crate::instance::is_automation(opts) && !e2e,
            exe: std::env::current_exe().unwrap_or_default(),
            mux_dir: env_path("INKTERM_MUX_DIR"),
            mux_exe,
        }
    }
}

/// Whether `exe` runs from an `.app` bundle (`X.app/Contents/MacOS/exe`).
pub(crate) fn in_bundle(exe: &Path) -> bool {
    let mut up = exe.ancestors().skip(1);
    matches!(
        (up.next(), up.next(), up.next()),
        (Some(macos), Some(contents), Some(app))
            if macos.file_name().is_some_and(|n| n == "MacOS")
                && contents.file_name().is_some_and(|n| n == "Contents")
                && app.extension().is_some_and(|e| e == "app")
    )
}

/// D-SS-6 / D-SS-7: the server is used only when `session.persistent` is on, the run is not
/// `--no-session`, `-e` or automation, and the binary is a bundle or names its own server
/// directory with `INKTERM_MUX_DIR` (a development build never touches the live server).
pub(crate) fn choose(c: &Choice) -> Mode {
    if !c.persistent {
        return Mode::Monolithic("session.persistent is off");
    }
    if c.no_session {
        return Mode::Monolithic("--no-session");
    }
    if c.command {
        return Mode::Monolithic("-e runs keep their panes in the app");
    }
    if c.automation {
        return Mode::Monolithic("automation runs keep their panes in the app");
    }
    if !in_bundle(&c.exe) && c.mux_dir.is_none() {
        return Mode::Monolithic("a development build uses a server only with INKTERM_MUX_DIR");
    }
    let exe = c.mux_exe.clone().unwrap_or_else(|| sibling_exe(&c.exe));
    match Endpoint::resolve(exe, c.mux_dir.clone()) {
        Ok(ep) => Mode::Server(ep),
        Err(e) => {
            tracing::warn!("session server directory: {e}");
            Mode::Monolithic("no usable session server directory")
        }
    }
}

/// A signal from the link's threads to the event loop.
#[derive(Debug, Clone, PartialEq)]
pub enum MuxSignal {
    /// A connect attempt ended; [`Link::on_signal`] takes its result.
    Attempted,
    /// A push of the live connection.
    Push(Push),
}

/// What the app does after a signal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Nothing.
    None,
    /// Show this notice in every window (or the first one to open).
    Notice(&'static str),
    /// A newer GUI took over: quit without ending anything (D-SS-54).
    Quit,
}

type Post = Arc<dyn Fn(MuxSignal) + Send + Sync>;

/// A connect result, and the condition the first window waits on.
#[derive(Default)]
struct Slot {
    result: Mutex<Option<Result<Welcomed, ConnectError>>>,
    cv: Condvar,
}

/// The link of one run.
pub(crate) struct Link {
    ep: Endpoint,
    build: String,
    budget: Arc<Mutex<StartBudget>>,
    slot: Arc<Slot>,
    post: Post,
    /// Whether a connect attempt is running.
    pending: bool,
    remote: Option<Arc<Remote>>,
    replaced: bool,
    off: bool,
}

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Link")
            .field("dir", &self.ep.dir)
            .field("live", &self.remote.is_some())
            .field("off", &self.off)
            .finish_non_exhaustive()
    }
}

impl Link {
    /// Starts connecting (and the server, when none answers) on a thread; the result arrives as
    /// [`MuxSignal::Attempted`].
    pub(crate) fn start(ep: Endpoint, build: String, post: Post) -> Self {
        let link = Self {
            ep,
            build,
            budget: Arc::default(),
            slot: Arc::default(),
            post,
            pending: false,
            remote: None,
            replaced: false,
            off: false,
        };
        let mut link = link;
        link.attempt();
        link
    }

    fn attempt(&mut self) {
        self.pending = true;
        let (ep, build, budget, slot, post) = (
            self.ep.clone(),
            self.build.clone(),
            Arc::clone(&self.budget),
            Arc::clone(&self.slot),
            Arc::clone(&self.post),
        );
        let spawned = std::thread::Builder::new()
            .name("mux-connect".into())
            .spawn(move || {
                let result = match budget.lock() {
                    Ok(mut b) => connect(&ep, &mut b, &build),
                    Err(_) => Err(ConnectError::Exhausted),
                };
                if let Ok(mut s) = slot.result.lock() {
                    *s = Some(result);
                }
                slot.cv.notify_all();
                post(MuxSignal::Attempted);
            });
        if let Err(e) = spawned {
            tracing::warn!("session server: cannot start the connect thread: {e}");
            self.pending = false;
            self.off = true;
        }
    }

    /// Waits (at most `wait`) for a running connect attempt and takes its result, so that the
    /// panes of the window about to open are made where this run keeps them.
    pub(crate) fn settle(&mut self, wait: Duration) -> Outcome {
        if !self.pending {
            return Outcome::None;
        }
        let end = Instant::now() + wait;
        if let Ok(mut r) = self.slot.result.lock() {
            while r.is_none() {
                let left = end.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                match self.slot.cv.wait_timeout(r, left) {
                    Ok((g, _)) => r = g,
                    Err(_) => return Outcome::None,
                }
            }
        }
        self.attempted()
    }

    /// Handles a signal on the event loop.
    pub(crate) fn on_signal(&mut self, signal: MuxSignal) -> Outcome {
        match signal {
            MuxSignal::Attempted => self.attempted(),
            MuxSignal::Push(Push::Bye(reason)) => {
                tracing::info!(%reason, "session server: bye");
                if reason == "replaced" {
                    self.replaced = true;
                    return Outcome::Quit;
                }
                Outcome::None
            }
            MuxSignal::Push(Push::Closed) => {
                if let Some(r) = self.remote.take() {
                    r.close_all();
                }
                set_remote(None);
                if self.replaced || self.off {
                    return Outcome::None;
                }
                // D-SS-5: the server went away; a new one is started within the cap. The cold
                // restore of the panes comes with WP-SS8.
                tracing::warn!("session server: connection lost; reconnecting");
                self.attempt();
                Outcome::None
            }
            // Pane events and facts are consumed by the remote panes (WP-SS5b, WP-SS6).
            MuxSignal::Push(_) => Outcome::None,
        }
    }

    fn attempted(&mut self) -> Outcome {
        let Some(result) = self.slot.result.lock().ok().and_then(|mut s| s.take()) else {
            return Outcome::None;
        };
        self.pending = false;
        match result {
            Ok(conn) => {
                let w = conn.welcome.clone();
                let post = Arc::clone(&self.post);
                match ControlClient::new(conn, move |p| post(MuxSignal::Push(p))) {
                    Ok(c) => {
                        tracing::info!(
                            server_pid = w.server_pid,
                            build = %w.build,
                            proto = w.proto,
                            dir = %self.ep.dir.display(),
                            "session server: attached"
                        );
                        let remote = Remote::new(Arc::new(c), self.ep.socket());
                        set_remote(Some(Arc::clone(&remote)));
                        self.remote = Some(remote);
                    }
                    Err(e) => {
                        tracing::warn!("session server: {e}; in-app panes for this run");
                        self.off = true;
                    }
                }
                Outcome::None
            }
            Err(ConnectError::Exhausted) => {
                tracing::warn!("session server: {KEEPS_STOPPING}");
                self.off = true;
                Outcome::Notice(KEEPS_STOPPING)
            }
            Err(e) => {
                tracing::warn!("session server: {e}; in-app panes for this run");
                self.off = true;
                Outcome::None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bundled() -> Choice {
        Choice {
            persistent: true,
            exe: PathBuf::from("/Applications/Inkterm.app/Contents/MacOS/inkterm"),
            ..Choice::default()
        }
    }

    #[test]
    fn a_bundle_with_persistent_sessions_uses_the_server_beside_it() {
        let Mode::Server(ep) = choose(&bundled()) else {
            panic!("expected the server");
        };
        assert_eq!(
            ep.exe,
            Path::new("/Applications/Inkterm.app/Contents/MacOS/inkterm-mux")
        );
        assert!(ep.dir.ends_with("Inkterm/mux") || ep.dir.to_string_lossy().contains("inkterm-"));
    }

    #[test]
    fn each_monolithic_reason_wins_over_a_persistent_bundle() {
        type Set = fn(&mut Choice);
        let cases: [(&str, Set); 4] = [
            ("off", |c| c.persistent = false),
            ("--no-session", |c| c.no_session = true),
            ("-e", |c| c.command = true),
            ("automation", |c| c.automation = true),
        ];
        for (name, set) in cases {
            let mut c = bundled();
            set(&mut c);
            assert!(matches!(choose(&c), Mode::Monolithic(_)), "{name}");
        }
    }

    /// D-SS-7: a development build never reaches the live server.
    #[test]
    fn a_development_build_needs_its_own_server_directory() {
        let mut c = bundled();
        c.exe = PathBuf::from("/Users/x/inkterm/target/debug/inkterm");
        assert!(matches!(choose(&c), Mode::Monolithic(_)));
        c.mux_dir = Some(PathBuf::from("/tmp/mx1"));
        let Mode::Server(ep) = choose(&c) else {
            panic!("expected the server");
        };
        assert_eq!(ep.dir, Path::new("/tmp/mx1"));
        assert_eq!(ep.dir_override.as_deref(), Some(Path::new("/tmp/mx1")));
        assert_eq!(
            ep.exe,
            Path::new("/Users/x/inkterm/target/debug/inkterm-mux")
        );
    }

    #[test]
    fn only_a_real_bundle_layout_counts_as_a_bundle() {
        assert!(in_bundle(Path::new(
            "/A/Inkterm.app/Contents/MacOS/inkterm"
        )));
        assert!(!in_bundle(Path::new("/A/Inkterm/Contents/MacOS/inkterm")));
        assert!(!in_bundle(Path::new("/A/Inkterm.app/MacOS/inkterm")));
        assert!(!in_bundle(Path::new("inkterm")));
    }
}
