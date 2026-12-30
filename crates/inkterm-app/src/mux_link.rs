//! The GUI's link to the session server (WP-SS5a, FR-SS-1): whether this run uses it (D-SS-6,
//! D-SS-7), connecting on a thread while the window and GPU come up (D-SS-2), the crash-loop cap
//! and its notice (D-SS-57), and the takeover by a newer GUI (D-SS-54). Pane spawn sites go
//! through [`spawn_terminal`] (WP-SS5b); the model document goes to the server with
//! `Model.Put` and comes back with `Model.Get` for the restore (WP-SS6, D-SS-10).

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use inkterm_mux::client::{
    ConnectError, ControlClient, Endpoint, Push, StartBudget, Welcomed, connect, sibling_exe,
};
use inkterm_mux::remote::{Remote, RemoteError, RemotePane};
use inkterm_mux_proto::Control;

use crate::layout::session::Session;
use inkterm_term::{PtyOptions, TermSize, Terminal, TerminalConfig};

/// The live server of this run, for the pane spawn sites (`None`: in-app panes). Set and
/// cleared by the [`Link`] on the event loop; read where a pane is created.
static REMOTE: Mutex<Option<Arc<Remote>>> = Mutex::new(None);

/// How long the first window waits for the connect that started at launch (D-SS-2).
pub(crate) const SETTLE_WAIT: Duration = Duration::from_secs(5);

/// How long a model request may take (local socket; the server answers at once).
const MODEL_TIMEOUT: Duration = Duration::from_secs(2);

/// What the server had when this run attached (`Model.Get`), and the revision of the next
/// `Model.Put` (D-SS-10).
#[derive(Debug, Default)]
struct ModelState {
    rev: u64,
    /// The document to restore from, taken once by the restore.
    doc: Option<Session>,
    /// Every key the server knows: live and held panes, and tombstones.
    known: BTreeSet<u64>,
    /// Keys of panes the server holds, with whether the child still runs.
    live: BTreeMap<u64, bool>,
    /// Keys the server has a tombstone for (D-SS-53), with how the pane ended.
    ended: BTreeMap<u64, Option<i32>>,
    /// The server's sidebar status of each pane it holds (D-SS-76), taken once by the restore.
    status: BTreeMap<u64, inkterm_workspace::StatusSnapshot>,
    /// Keys a restore attached to: the rest of `live` are orphans (D-SS-10).
    claimed: BTreeSet<u64>,
    /// The agent notes of the document's rows (FR-SS-7), taken by the cold start of each row;
    /// empty with `session.resume_agents = "off"`.
    agents: BTreeMap<u64, inkterm_mux::model::AgentRow>,
}

static MODEL: Mutex<Option<ModelState>> = Mutex::new(None);

/// `session.resume_agents` of this run (D-SS-38); read at each attach.
static RESUME_AGENTS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Sets `session.resume_agents` for this run (launch only).
pub(crate) fn set_resume_agents(on: bool) {
    RESUME_AGENTS.store(on, std::sync::atomic::Ordering::Release);
}

/// The agent resume of the row `key`, taken once (D-SS-38, D-SS-65).
fn take_resume(key: u64) -> Option<inkterm_mux_proto::Resume> {
    let row = MODEL.lock().ok()?.as_mut()?.agents.remove(&key)?;
    Some(inkterm_mux_proto::Resume {
        agent: row.name,
        session_id: row.session_id,
        cwd: row.cwd,
    })
}

/// How the next pane spawn on this thread is made (restore and orphan tabs, D-SS-10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Plan {
    /// Attach to the server's pane (live, held, or a tombstone: the mirror then reports the end
    /// and the GUI applies its on-exit rule, AC-2.5).
    Attach(u64),
    /// A row the server does not know (a new server after a reboot or crash): started cold
    /// under its old key (D-SS-35).
    Cold(u64),
    /// A row whose pane ended (a tombstone): no child, the end is reported with this code
    /// (D-SS-80).
    Ended(Option<i32>),
    /// The start-up pane of a window whose restored layout replaces it: no child at all.
    Placeholder,
}

thread_local! {
    static NEXT: Cell<Option<Plan>> = const { Cell::new(None) };
}

/// Sets how the next [`spawn_terminal`] on this thread makes its pane, from a restored row's
/// key (`None`: a new pane). Returns whether a plan was set.
pub(crate) fn plan_for(key: Option<u64>) -> bool {
    let plan = key.and_then(|k| {
        let mut m = MODEL.lock().ok()?;
        let m = m.as_mut()?;
        if m.live.contains_key(&k) {
            m.claimed.insert(k);
            Some(Plan::Attach(k))
        } else if let Some(&code) = m.ended.get(&k) {
            Some(Plan::Ended(code))
        } else {
            Some(Plan::Cold(k))
        }
    });
    NEXT.with(|n| n.set(plan));
    plan.is_some()
}

/// As [`plan_for`] for a host pane (FR-HOST-10): it attaches to a live pane, and in every other case
/// starts nothing. Returns whether it attaches.
pub(crate) fn plan_host(key: Option<u64>) -> bool {
    plan_for(key);
    NEXT.with(|n| {
        let live = matches!(n.get(), Some(Plan::Attach(_)));
        if !live {
            n.set(Some(Plan::Placeholder));
        }
        live
    })
}

/// The next spawn attaches to the live pane `key` (an orphan, D-SS-10).
pub(crate) fn plan_attach(key: u64) {
    if let Ok(mut m) = MODEL.lock()
        && let Some(m) = m.as_mut()
    {
        m.claimed.insert(key);
    }
    NEXT.with(|n| n.set(Some(Plan::Attach(key))));
}

/// The next spawn is the start-up pane of a restored window: it starts nothing (D-SS-10).
pub(crate) fn plan_placeholder() {
    if model_in_server() {
        NEXT.with(|n| n.set(Some(Plan::Placeholder)));
    }
}

/// Tells the server the GUI's sidebar marked pane `key` seen (D-SS-11): its unseen flags clear
/// and its next output is reported again.
pub(crate) fn pane_seen(key: u64) {
    if let Some(remote) = current_remote() {
        remote
            .control()
            .send_request(|id| Control::PaneSeen { id, key });
    }
}

/// Drops a plan no spawn used (the spawn site failed before it started a pane).
pub(crate) fn clear_plan() {
    NEXT.with(|n| n.set(None));
}

/// The server's status of pane `key` as this run found it, once (AC-2.3).
pub(crate) fn status_of(key: u64) -> Option<inkterm_workspace::StatusSnapshot> {
    MODEL.lock().ok()?.as_mut()?.status.remove(&key)
}

/// The server's document to restore, once (`None`: none, or no server).
pub(crate) fn take_restore_doc() -> Option<Session> {
    MODEL.lock().ok()?.as_mut()?.doc.take()
}

/// Whether this run keeps its model in the server (the GUI never writes the file, D-SS-33).
pub(crate) fn model_in_server() -> bool {
    MODEL.lock().is_ok_and(|m| m.is_some())
}

/// Live panes no restored row attached to: each becomes a tab of the front window (D-SS-10,
/// AC-2.4), never ended silently.
pub(crate) fn orphans() -> Vec<u64> {
    let Ok(m) = MODEL.lock() else {
        return Vec::new();
    };
    m.as_ref().map_or_else(Vec::new, |m| {
        m.live
            .iter()
            .filter(|(k, alive)| **alive && !m.claimed.contains(k))
            .map(|(k, _)| *k)
            .collect()
    })
}

/// Replaces the server's document (`Model.Put`, D-SS-10). A stale revision (a GUI before this
/// one wrote) is read again with `Model.Get` and the put repeated once.
pub(crate) fn put_model(doc: &Session) -> bool {
    let Some(remote) = current_remote() else {
        return false;
    };
    let Ok(value) = serde_json::to_value(doc) else {
        return false;
    };
    let Ok(mut guard) = MODEL.lock() else {
        return false;
    };
    let Some(model) = guard.as_mut() else {
        return false;
    };
    for _ in 0..2 {
        let rev = model.rev;
        let v = value.clone();
        match remote
            .control()
            .request(|id| Control::ModelPut { id, rev, doc: v }, MODEL_TIMEOUT)
        {
            Ok(Control::Ok { data, .. }) => {
                model.rev = data["rev"].as_u64().unwrap_or(rev + 1);
                return true;
            }
            Ok(Control::Err { code, .. }) if code == "stale_rev" => {
                match remote
                    .control()
                    .request(|id| Control::ModelGet { id }, MODEL_TIMEOUT)
                {
                    Ok(Control::Ok { data, .. }) => {
                        model.rev = data["rev"].as_u64().unwrap_or(model.rev);
                    }
                    _ => return false,
                }
            }
            other => {
                tracing::warn!("session server: Model.Put failed: {other:?}");
                return false;
            }
        }
    }
    false
}

/// Reads the server's model at attach (`Model.Get`).
fn load_model(control: &ControlClient) -> Option<ModelState> {
    let Ok(Control::Ok { data, .. }) =
        control.request(|id| Control::ModelGet { id }, MODEL_TIMEOUT)
    else {
        return None;
    };
    Some(model_from(&data))
}

/// The model state of a `Model.Get` answer: the document, and per key whether the server
/// holds the pane or only its tombstone (facts are flattened beside the key).
fn model_from(data: &serde_json::Value) -> ModelState {
    let mut m = ModelState {
        rev: data["rev"].as_u64().unwrap_or(0),
        ..ModelState::default()
    };
    if !data["doc"].is_null() {
        if RESUME_AGENTS.load(std::sync::atomic::Ordering::Acquire) {
            m.agents = inkterm_mux::model::agents_of(&data["doc"]);
        }
        match serde_json::from_value::<Session>(data["doc"].clone()) {
            Ok(s) if s.version == crate::layout::session::SESSION_VERSION => m.doc = Some(s),
            Ok(s) => tracing::warn!(
                version = s.version,
                "session server: model of another version"
            ),
            Err(e) => tracing::warn!(error = %e, "session server: unreadable model"),
        }
    }
    for f in data["facts"].as_array().into_iter().flatten() {
        let Some(key) = f["key"].as_u64() else {
            continue;
        };
        m.known.insert(key);
        // The facts are flattened beside the key. A tombstone has no status: only panes the
        // server holds carry one.
        let alive = f["alive"] == serde_json::Value::Bool(true);
        if f["status"].is_object() || alive {
            m.live.insert(key, alive);
            if let Ok(snap) = serde_json::from_value(f["status"].clone()) {
                m.status.insert(key, snap);
            }
        } else {
            // D-SS-80: a pane the GUI closed (`Pane.Kill`: hung up, no code) ends as a clean
            // exit, so the restore closes it as the user did; any other end keeps its code.
            let code = f["exit_status"]["code"]
                .as_i64()
                .and_then(|c| i32::try_from(c).ok());
            let hup = f["exit_status"]["signal"].as_i64() == Some(i64::from(libc::SIGHUP));
            m.ended
                .insert(key, if code.is_none() && hup { Some(0) } else { code });
        }
    }
    tracing::debug!(
        rev = m.rev,
        doc = m.doc.is_some(),
        known = m.known.len(),
        live = m.live.len(),
        "session server: model"
    );
    m
}

/// Set when this GUI ends the server or freezes it on its way out (WP-SS7): the connection
/// that closes next is expected, so no new server is started.
static LEAVING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether this run talks to a session server now (session mode, FR-SS-9).
pub(crate) fn connected() -> bool {
    current_remote().is_some()
}

/// The foreground program of each pane `keys` names (`Pane.Procs`, WP-SS7): `Some(name)` when
/// a program other than the shell runs. A pane the server does not know, or no answer, is left
/// out (nothing runs that the GUI could name).
pub(crate) fn pane_procs(keys: &[u64]) -> BTreeMap<u64, Option<String>> {
    let mut out = BTreeMap::new();
    let Some(remote) = current_remote() else {
        return out;
    };
    let keys = keys.to_vec();
    match remote
        .control()
        .request(|id| Control::PaneProcs { id, keys }, MODEL_TIMEOUT)
    {
        Ok(Control::Ok { data, .. }) => {
            for p in data["procs"].as_array().into_iter().flatten() {
                if let Some(key) = p["key"].as_u64() {
                    out.insert(key, p["foreground"].as_str().map(str::to_owned));
                }
            }
        }
        other => tracing::warn!("session server: Pane.Procs failed: {other:?}"),
    }
    out
}

/// "Quit and End All Sessions" (D-SS-42): `Server.Shutdown { end_sessions: true }`; the GUI
/// quits next. `true` when the server agreed.
pub(crate) fn end_all_sessions() -> bool {
    let Some(remote) = current_remote() else {
        return false;
    };
    LEAVING.store(true, std::sync::atomic::Ordering::Release);
    let reply = remote.control().request(
        |id| Control::ServerShutdown {
            id,
            end_sessions: true,
        },
        MODEL_TIMEOUT,
    );
    tracing::info!(
        ok = matches!(reply, Ok(Control::Ok { .. })),
        "session server: sessions ended"
    );
    matches!(reply, Ok(Control::Ok { .. }))
}

/// The system's quit (D-SS-45, D-SS-64): `Server.Freeze`, so the state written now is the one
/// the next launch restores; the GUI quits next. `true` when the server agreed.
pub(crate) fn freeze() -> bool {
    let Some(remote) = current_remote() else {
        return false;
    };
    LEAVING.store(true, std::sync::atomic::Ordering::Release);
    let reply = remote
        .control()
        .request(|id| Control::ServerFreeze { id }, MODEL_TIMEOUT);
    tracing::info!(
        ok = matches!(reply, Ok(Control::Ok { .. })),
        "session server: frozen"
    );
    matches!(reply, Ok(Control::Ok { .. }))
}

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
    let plan = NEXT.with(Cell::take);
    match plan {
        Some(Plan::Placeholder) => {
            let w = Arc::clone(&wakeup);
            let term = inkterm_mux::remote::inert_terminal(size, config, None, move || w());
            return Ok((term, None));
        }
        Some(Plan::Ended(code)) => {
            tracing::info!(?code, "session server: a restored pane had ended");
            let w = Arc::clone(&wakeup);
            let term = inkterm_mux::remote::inert_terminal(size, config, Some(code), move || w());
            return Ok((term, None));
        }
        _ => {}
    }
    if let Some(remote) = current_remote() {
        let w = Arc::clone(&wakeup);
        if let Some(Plan::Attach(key)) = plan {
            // Subscribed when its tab is first shown (D-SS-12, `Win::subscribe_shown`).
            let (term, pane) = remote.prepare(key, size, config, move || w());
            tracing::info!(key, "remote pane attached");
            return Ok((term, Some(pane)));
        }
        let key = match plan {
            Some(Plan::Cold(k)) => Some(k),
            _ => None,
        };
        let resume = key.and_then(take_resume);
        let w = Arc::clone(&wakeup);
        let mut started = remote.spawn_keyed(
            key,
            resume.clone(),
            size,
            config.clone(),
            options,
            move || w(),
        );
        if key.is_some() && matches!(started, Err(RemoteError::Refused(_))) {
            // The old key is taken: the row starts under a new one.
            let w = Arc::clone(&wakeup);
            started = remote.spawn_keyed(None, resume, size, config.clone(), options, move || w());
        }
        match started {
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

/// D-SS-5 notice, one per window after the panes started again.
pub(crate) const RESTARTED: &str = "The session server stopped; sessions were restarted.";
/// The banner while sessions of an older Inkterm keep running (D-SS-39, D-SS-88).
pub(crate) const OLD_SERVER: &str =
    "Sessions are running on an older Inkterm. Restart them to finish the update.";
/// Restart Sessions could not stop the older server.
pub(crate) const OLD_SERVER_STAYS: &str =
    "The older sessions could not be stopped; this window runs without them.";
/// How long Restart Sessions waits for the older server to end.
const OLD_STOP_WAIT: Duration = Duration::from_secs(5);

/// The next spawn starts the server's pane `key` cold, under its old key (D-SS-5, D-SS-35).
pub(crate) fn plan_cold(key: u64) {
    NEXT.with(|n| n.set(Some(Plan::Cold(key))));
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
    /// The server went away (D-SS-5): every window starts its server panes again in place
    /// (cold, under their keys, in a new server or in the app), then shows this notice.
    Recover(&'static str),
    /// A newer GUI took over: quit without ending anything (D-SS-54).
    Quit,
    /// A server of an older Inkterm runs (D-SS-39): nothing is ended; the app asks Restart
    /// Sessions or Later ([`Link::restart_old`]) and runs without the server meanwhile.
    OldServer,
    /// What happened to the server's pane `key` (D-SS-11): the GUI's status source.
    Pane {
        key: u64,
        event: inkterm_mux_proto::PaneEventKind,
    },
}

type Post = Arc<dyn Fn(MuxSignal) + Send + Sync>;

/// A connect result, and the condition the first window waits on.
#[derive(Default)]
struct Slot {
    result: Mutex<Option<Result<Welcomed, ConnectError>>>,
    cv: Condvar,
}

/// The link of one run.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent facts of the link (attempt running, off, replaced, lost), not a mode"
)]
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
    /// The connection to a server was lost: the next attach (or the cap) restarts the panes of
    /// every window (D-SS-5, WP-SS8).
    lost: bool,
    off: bool,
    /// The pid of a running server of an older Inkterm (D-SS-39).
    old: Option<i32>,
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
            lost: false,
            off: false,
            old: None,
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
                if let Ok(mut m) = MODEL.lock() {
                    *m = None;
                }
                if self.replaced || self.off || LEAVING.load(std::sync::atomic::Ordering::Acquire) {
                    return Outcome::None;
                }
                // D-SS-5: the server went away; a new one is started within the cap, then the
                // windows start their panes again (`Outcome::Recover`).
                tracing::warn!("session server: connection lost; reconnecting");
                self.lost = true;
                self.attempt();
                Outcome::None
            }
            MuxSignal::Push(Push::Event { key, event }) => Outcome::Pane { key, event },
            // Facts are read once at attach (`Model.Get`, WP-SS6a).
            MuxSignal::Push(Push::Facts { .. }) => Outcome::None,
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
                        let model = load_model(&c);
                        if let Ok(mut m) = MODEL.lock() {
                            *m = model;
                        }
                        let remote = Remote::new(Arc::new(c), self.ep.socket());
                        set_remote(Some(Arc::clone(&remote)));
                        self.remote = Some(remote);
                    }
                    Err(e) => {
                        tracing::warn!("session server: {e}; in-app panes for this run");
                        self.off = true;
                    }
                }
                self.recovered(Outcome::None, RESTARTED)
            }
            Err(ConnectError::OldServer { pid, proto_max }) => {
                tracing::warn!(
                    pid,
                    proto_max,
                    "session server: an older Inkterm's server runs; in-app panes until restart"
                );
                self.off = true;
                self.old = Some(pid);
                self.lost = false;
                Outcome::OldServer
            }
            Err(ConnectError::Exhausted) => {
                tracing::warn!("session server: {KEEPS_STOPPING}");
                self.off = true;
                self.recovered(Outcome::Notice(KEEPS_STOPPING), KEEPS_STOPPING)
            }
            Err(e) => {
                tracing::warn!("session server: {e}; in-app panes for this run");
                self.off = true;
                self.recovered(Outcome::None, RESTARTED)
            }
        }
    }

    /// Restart Sessions (D-SS-88): stops the older server (`SIGTERM`: its panes end, its state
    /// stays for a cold restore with agent resume) and connects again, which starts a server
    /// of this build. `false` when there was none or it did not end.
    pub(crate) fn restart_old(&mut self) -> bool {
        let Some(pid) = self.old.take() else {
            return false;
        };
        if !inkterm_mux::client::stop_old_server(pid, OLD_STOP_WAIT) {
            tracing::warn!(pid, "session server: the older server did not end");
            return false;
        }
        tracing::info!(
            pid,
            "session server: the older server ended; starting this build's"
        );
        self.off = false;
        self.attempt();
        true
    }

    /// After a lost connection the windows start their panes again, wherever this run keeps
    /// them now, and show `notice`; otherwise `plain`.
    fn recovered(&mut self, plain: Outcome, notice: &'static str) -> Outcome {
        if std::mem::take(&mut self.lost) {
            Outcome::Recover(notice)
        } else {
            plain
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WP-SS6 (D-SS-10, D-SS-80): held panes attach, tombstones end with their code (a
    /// `Pane.Kill` as a clean exit), unknown keys start cold, unreferenced live panes are
    /// orphans.
    #[test]
    fn a_model_answer_sorts_rows_into_attach_ended_and_cold() {
        let data = serde_json::json!({
            "rev": 4,
            "doc": { "version": 1, "windows": [] },
            "facts": [
                { "key": 1, "alive": true, "status": { "output_unseen": true } },
                { "key": 2, "alive": false, "exit_status": { "code": 3 }, "status": {} },
                { "key": 3, "alive": false, "exit_status": { "signal": libc::SIGHUP } },
                { "key": 4, "alive": false, "exit_status": { "code": 7 } },
                { "key": 5, "alive": true, "status": {} },
            ],
        });
        let m = model_from(&data);
        assert_eq!(m.rev, 4);
        assert!(m.doc.is_some());
        *MODEL.lock().unwrap() = Some(m);
        let plan = |k| {
            plan_for(Some(k));
            NEXT.with(Cell::take)
        };
        assert_eq!(plan(1), Some(Plan::Attach(1)));
        // Exited while detached: still held by the server, so the replay shows the end.
        assert_eq!(plan(2), Some(Plan::Attach(2)));
        assert_eq!(plan(3), Some(Plan::Ended(Some(0))));
        assert_eq!(plan(4), Some(Plan::Ended(Some(7))));
        assert_eq!(plan(9), Some(Plan::Cold(9)));
        assert!(!plan_for(None));
        assert_eq!(orphans(), vec![5]);
        // No server model (an in-app run): no plan at all.
        *MODEL.lock().unwrap() = None;
        assert_eq!(plan(1), None);
    }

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
