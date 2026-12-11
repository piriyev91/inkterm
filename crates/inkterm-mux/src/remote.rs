//! Remote panes (WP-SS5b): a GUI pane whose child runs in the session server. The GUI keeps a
//! mirror [`Terminal`] (D-SS-8) and the pane's data connection: one thread applies the server's
//! frames to the mirror (`Sized`, `Replay`, `Live`, `Bytes`, `Exit`, D-SS-18..D-SS-20), one
//! thread writes the GUI's input, focus reports, resizes and resync requests. Input has its own
//! 16 MiB queue and is taken whole or not at all (D-SS-74), so the GUI thread never blocks on a
//! server that stopped reading.

use std::collections::VecDeque;
use std::fmt;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use inkterm_mux_proto::{
    Control, DataFrame, Decoder, Env, FrameType, Px, Resize, Resume, Size, Subscribe, chunked,
};
use inkterm_term::{
    MirrorFeed, PtyOptions, RemoteSink, SizedVerdict, TermSize, Terminal, TerminalConfig,
};

use crate::client::{ControlClient, RequestError};

/// Input waiting for the data connection, per pane (D-SS-74).
pub const INPUT_QUEUE_CAP: usize = 16 * 1024 * 1024;
/// How long `Pane.Spawn` may take.
pub const SPAWN_TIMEOUT: Duration = Duration::from_secs(10);

/// Why a remote pane could not be made.
#[derive(Debug)]
pub enum RemoteError {
    /// The control connection is gone or did not answer.
    Control(RequestError),
    /// The server refused the spawn (`Err { code }`).
    Refused(String),
    /// The data connection failed.
    Io(io::Error),
}

impl fmt::Display for RemoteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Control(RequestError::Closed) => write!(f, "the session server is gone"),
            Self::Control(RequestError::Timeout) => write!(f, "the session server did not answer"),
            Self::Refused(code) => write!(f, "the session server refused the pane: {code}"),
            Self::Io(e) => write!(f, "session data connection: {e}"),
        }
    }
}

impl std::error::Error for RemoteError {}

impl From<io::Error> for RemoteError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// The GUI's factory of remote panes over one control connection.
pub struct Remote {
    control: Arc<ControlClient>,
    socket: PathBuf,
    /// Every open data connection, to end them all when the control connection is lost.
    open: Mutex<Vec<UnixStream>>,
}

impl fmt::Debug for Remote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Remote")
            .field("socket", &self.socket)
            .finish_non_exhaustive()
    }
}

impl Remote {
    /// A factory for the server behind `control`, whose data connections go to `socket`.
    #[must_use]
    pub fn new(control: Arc<ControlClient>, socket: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            control,
            socket,
            open: Mutex::new(Vec::new()),
        })
    }

    /// The control connection.
    #[must_use]
    pub fn control(&self) -> &Arc<ControlClient> {
        &self.control
    }

    /// Starts a pane in the server (`Pane.Spawn`) and attaches a mirror to it. `wakeup` is the
    /// pane's wakeup, as for [`Terminal::spawn`].
    ///
    /// # Errors
    /// See [`RemoteError`].
    pub fn spawn(
        self: &Arc<Self>,
        size: TermSize,
        config: TerminalConfig,
        options: &PtyOptions,
        wakeup: impl Fn() + Send + Sync + 'static,
    ) -> Result<(Terminal, RemotePane), RemoteError> {
        self.spawn_keyed(None, None, size, config, options, wakeup)
    }

    /// [`Remote::spawn`] under a chosen key (a cold restore keeps a row's key, D-SS-35);
    /// `None` lets the server pick one. `resume` restarts the row's agent (D-SS-38).
    ///
    /// # Errors
    /// See [`RemoteError`].
    pub fn spawn_keyed(
        self: &Arc<Self>,
        key: Option<u64>,
        resume: Option<Resume>,
        size: TermSize,
        config: TerminalConfig,
        options: &PtyOptions,
        wakeup: impl Fn() + Send + Sync + 'static,
    ) -> Result<(Terminal, RemotePane), RemoteError> {
        let options = serde_json::to_value(options)
            .map_err(|e| RemoteError::Io(io::Error::other(e.to_string())))?;
        let wire_config = serde_json::to_value(&config)
            .map_err(|e| RemoteError::Io(io::Error::other(e.to_string())))?;
        let size = size.sanitized();
        let reply = self
            .control
            .request(
                |id| Control::PaneSpawn {
                    id,
                    key,
                    options,
                    env: Env::default(),
                    config: wire_config,
                    size: Size {
                        cols: size.cols,
                        rows: size.rows,
                    },
                    resume,
                },
                SPAWN_TIMEOUT,
            )
            .map_err(RemoteError::Control)?;
        let key = match reply {
            Control::Ok { data, .. } => data["key"]
                .as_u64()
                .ok_or_else(|| RemoteError::Refused("no key".into()))?,
            Control::Err { code, .. } => return Err(RemoteError::Refused(code)),
            other => return Err(RemoteError::Refused(format!("{other:?}"))),
        };
        match self.attach(key, size, config, wakeup) {
            Ok(pane) => Ok(pane),
            Err(e) => {
                // Nobody would ever see or end it.
                self.control.send_request(|id| Control::PaneKill {
                    id,
                    keys: vec![key],
                });
                Err(e.into())
            }
        }
    }

    /// Attaches a mirror to the server's pane `key` (a new pane, or one that outlived the GUI).
    ///
    /// # Errors
    /// The data connection could not be opened.
    pub fn attach(
        self: &Arc<Self>,
        key: u64,
        size: TermSize,
        config: TerminalConfig,
        wakeup: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<(Terminal, RemotePane)> {
        let size = size.sanitized();
        let (term, pane) = self.prepare(key, size, config, wakeup);
        pane.subscribe(size)?;
        Ok((term, pane))
    }

    /// A mirror of the server's pane `key` that is not subscribed yet (D-SS-12, lazy mirrors):
    /// no data connection and no replay until [`RemotePane::subscribe`]. Input, focus and resizes
    /// made before then wait in its queue.
    #[must_use]
    pub fn prepare(
        self: &Arc<Self>,
        key: u64,
        size: TermSize,
        config: TerminalConfig,
        wakeup: impl Fn() + Send + Sync + 'static,
    ) -> (Terminal, RemotePane) {
        let outbox = Arc::new(Outbox::default());
        let sink = Arc::new(DataSink {
            key,
            outbox: Arc::clone(&outbox),
            control: Arc::clone(&self.control),
        });
        let term = Terminal::remote(size.sanitized(), config, sink, wakeup);
        let feed = term.mirror_feed();
        (
            term,
            RemotePane {
                key,
                remote: Arc::clone(self),
                stream: Mutex::new(None),
                pending: Mutex::new(feed.map(|feed| Pending { feed, outbox })),
                subscribed: AtomicBool::new(false),
                resyncs: Arc::new(AtomicU32::new(0)),
                lost: Arc::new(AtomicBool::new(false)),
            },
        )
    }

    /// Attaches to a pane that outlived an earlier GUI and asks for this window's size at once:
    /// the replay comes at the server's size and is reflowed to `size` when it ends (D-SS-69).
    ///
    /// # Errors
    /// The data connection could not be opened.
    pub fn reattach(
        self: &Arc<Self>,
        key: u64,
        size: TermSize,
        config: TerminalConfig,
        wakeup: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<(Terminal, RemotePane)> {
        let (term, pane) = self.attach(key, size, config, wakeup)?;
        term.resize(size);
        Ok((term, pane))
    }

    fn track(&self, stream: &UnixStream) -> io::Result<()> {
        if let Ok(mut open) = self.open.lock() {
            open.retain(|s| s.peer_addr().is_ok());
            open.push(stream.try_clone()?);
        }
        Ok(())
    }

    /// Ends every data connection (the control connection was lost): their threads stop and
    /// their mirrors report the end.
    pub fn close_all(&self) {
        if let Ok(mut open) = self.open.lock() {
            for s in open.drain(..) {
                let _ = s.shutdown(std::net::Shutdown::Both);
            }
        }
    }
}

/// The GUI's handle of one remote pane. Dropping it closes the data connection and leaves the
/// pane running in the server (detach); [`RemotePane::kill`] ends it.
pub struct RemotePane {
    key: u64,
    remote: Arc<Remote>,
    /// The data connection, once subscribed.
    stream: Mutex<Option<UnixStream>>,
    /// The mirror's feed and queue until the first subscribe (D-SS-12).
    pending: Mutex<Option<Pending>>,
    /// Set once the first subscribe took the pending feed (read per frame without a lock).
    subscribed: AtomicBool,
    resyncs: Arc<AtomicU32>,
    /// The data connection ended without the pane's `Exit` (the server went away, D-SS-5).
    lost: Arc<AtomicBool>,
}

/// What a prepared pane needs to subscribe.
struct Pending {
    feed: MirrorFeed,
    outbox: Arc<Outbox>,
}

/// Mirrors subscribed in this process (the `mirrors` hook counter of AC-2.3).
static SUBSCRIBED: AtomicU32 = AtomicU32::new(0);

/// How many mirrors this process has subscribed (D-SS-12, AC-2.3).
#[must_use]
pub fn mirrors_subscribed() -> u32 {
    SUBSCRIBED.load(Ordering::Relaxed)
}

impl fmt::Debug for RemotePane {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemotePane")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

impl RemotePane {
    /// Whether the data connection ended without the pane's `Exit`: the server went away, so
    /// the end the mirror reports is not the pane's (D-SS-5, WP-SS8).
    #[must_use]
    pub fn lost(&self) -> bool {
        self.lost.load(Ordering::Acquire)
    }

    /// The server's key of the pane.
    #[must_use]
    pub fn key(&self) -> u64 {
        self.key
    }

    /// How many resync images this pane received after the first attach (D-SS-70; logged and
    /// measured, D-SS-79).
    #[must_use]
    pub fn resyncs(&self) -> u32 {
        self.resyncs.load(Ordering::Relaxed)
    }

    /// Hangs the pane up in the server (`Pane.Kill`): the explicit close paths, and every exited
    /// pane the GUI drops (it stays in the server's map until killed, D-SS-74.18).
    pub fn kill(&self) {
        self.remote.control.send_request(|id| Control::PaneKill {
            id,
            keys: vec![self.key],
        });
    }

    /// Whether the mirror is subscribed (or its subscribe failed and it reported the end).
    #[must_use]
    pub fn is_subscribed(&self) -> bool {
        self.subscribed.load(Ordering::Acquire)
    }

    /// Opens the data connection at `size`: the server answers with `Sized` and the replay
    /// (D-SS-18). Returns `true` when this call subscribed, `false` when it already was. A
    /// connection that cannot be opened reports the pane as ended.
    ///
    /// # Errors
    /// The data connection could not be opened.
    pub fn subscribe(&self, size: TermSize) -> io::Result<bool> {
        let Some(Pending { feed, outbox }) = self.pending.lock().ok().and_then(|mut p| p.take())
        else {
            return Ok(false);
        };
        self.subscribed.store(true, Ordering::Release);
        let size = size.sanitized();
        let key = self.key;
        let open = || -> io::Result<UnixStream> {
            let mut stream = UnixStream::connect(&self.remote.socket)?;
            write_data(
                &mut stream,
                &DataFrame::Subscribe(Subscribe {
                    key,
                    cols: size.cols,
                    rows: size.rows,
                }),
            )?;
            self.remote.track(&stream)?;
            Ok(stream)
        };
        let stream = match open() {
            Ok(s) => s,
            Err(e) => {
                feed.exited(None);
                return Err(e);
            }
        };
        let writer = stream.try_clone()?;
        let reader = stream.try_clone()?;
        let out = Arc::clone(&outbox);
        std::thread::Builder::new()
            .name(format!("mux-in-{key}"))
            .spawn(move || write_loop(writer, &out))?;
        let count = Arc::clone(&self.resyncs);
        let lost = Arc::clone(&self.lost);
        std::thread::Builder::new()
            .name(format!("mux-out-{key}"))
            .spawn(move || read_loop(reader, &feed, &outbox, &count, &lost))?;
        if let Ok(mut s) = self.stream.lock() {
            *s = Some(stream);
        }
        SUBSCRIBED.fetch_add(1, Ordering::Relaxed);
        Ok(true)
    }
}

impl Drop for RemotePane {
    fn drop(&mut self) {
        if let Some(s) = self.stream.lock().ok().and_then(|mut s| s.take()) {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
        // A pane never subscribed: its queue is closed so nothing waits on it.
        if let Some(p) = self.pending.lock().ok().and_then(|mut p| p.take()) {
            p.outbox.close();
        }
    }
}

/// What the writer thread sends.
#[derive(Debug)]
enum Out {
    Input(Vec<u8>),
    Focus(bool),
    Resize(Resize),
    Resync,
}

#[derive(Debug, Default)]
struct Queue {
    items: VecDeque<Out>,
    input_bytes: usize,
    closed: bool,
}

#[derive(Debug, Default)]
struct Outbox {
    q: Mutex<Queue>,
    cv: Condvar,
}

impl Outbox {
    fn push(&self, out: Out) {
        if let Ok(mut q) = self.q.lock()
            && !q.closed
        {
            q.items.push_back(out);
            self.cv.notify_one();
        }
    }

    /// A resize; merged into the last queued item when that is a resize not sent yet (a live
    /// drag sends only the newest size, D-SS-79). `true` when it is a new frame.
    fn resize(&self, r: Resize) -> bool {
        let Ok(mut q) = self.q.lock() else {
            return false;
        };
        if q.closed {
            return false;
        }
        if let Some(Out::Resize(last)) = q.items.back_mut() {
            *last = r;
            return false;
        }
        q.items.push_back(Out::Resize(r));
        self.cv.notify_one();
        true
    }

    /// Input, whole or not at all. A closed connection takes it (the pane is gone; there is
    /// nothing to report as full).
    fn input(&self, bytes: &[u8]) -> bool {
        let Ok(mut q) = self.q.lock() else {
            return true;
        };
        if q.closed {
            return true;
        }
        if q.input_bytes + bytes.len() > INPUT_QUEUE_CAP {
            return false;
        }
        q.input_bytes += bytes.len();
        q.items.push_back(Out::Input(bytes.to_vec()));
        self.cv.notify_one();
        true
    }

    fn close(&self) {
        if let Ok(mut q) = self.q.lock() {
            q.closed = true;
            q.items.clear();
            q.input_bytes = 0;
            self.cv.notify_all();
        }
    }

    /// The next item; `None` once closed.
    fn next(&self) -> Option<Out> {
        let mut q = self.q.lock().ok()?;
        loop {
            if q.closed {
                return None;
            }
            if let Some(out) = q.items.pop_front() {
                if let Out::Input(b) = &out {
                    q.input_bytes = q.input_bytes.saturating_sub(b.len());
                }
                return Some(out);
            }
            q = self.cv.wait(q).ok()?;
        }
    }
}

struct DataSink {
    key: u64,
    outbox: Arc<Outbox>,
    control: Arc<ControlClient>,
}

impl RemoteSink for DataSink {
    fn input(&self, bytes: &[u8]) -> bool {
        self.outbox.input(bytes)
    }

    fn focus(&self, focused: bool) {
        self.outbox.push(Out::Focus(focused));
    }

    fn resize(&self, size: TermSize) -> bool {
        let px = Px {
            w: u32::from(size.cols) * u32::from(size.cell_width),
            h: u32::from(size.rows) * u32::from(size.cell_height),
        };
        self.outbox.resize(Resize {
            cols: size.cols,
            rows: size.rows,
            px: Some(px),
        })
    }

    fn config(&self, config: &TerminalConfig) {
        if let Ok(config) = serde_json::to_value(config) {
            let key = self.key;
            self.control
                .send_request(|id| Control::PaneConfig { id, key, config });
        }
    }
}

fn write_data(stream: &mut UnixStream, frame: &DataFrame) -> io::Result<()> {
    let mut buf = Vec::new();
    frame
        .to_frame()
        .and_then(|f| f.encode(&mut buf))
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    stream.write_all(&buf)
}

fn write_loop(mut stream: UnixStream, outbox: &Outbox) {
    while let Some(out) = outbox.next() {
        let sent = match out {
            Out::Input(bytes) => {
                let mut buf = Vec::with_capacity(bytes.len() + 64);
                let encoded =
                    chunked(FrameType::Input, &bytes).try_for_each(|f| f.encode(&mut buf));
                encoded.is_ok() && stream.write_all(&buf).is_ok()
            }
            Out::Focus(focused) => write_data(&mut stream, &DataFrame::Focus { focused }).is_ok(),
            Out::Resize(r) => write_data(&mut stream, &DataFrame::Resize(r)).is_ok(),
            Out::Resync => write_data(&mut stream, &DataFrame::Resync).is_ok(),
        };
        if !sent {
            break;
        }
    }
    outbox.close();
    let _ = stream.shutdown(std::net::Shutdown::Both);
}

/// A sink with no server behind it: input is refused, the rest is dropped.
struct NoSink;

impl RemoteSink for NoSink {
    fn input(&self, _: &[u8]) -> bool {
        false
    }
    fn focus(&self, _: bool) {}
    fn resize(&self, _: TermSize) -> bool {
        false
    }
    fn config(&self, _: &TerminalConfig) {}
}

/// A terminal with no child and no server: the start-up pane of a window whose restored layout
/// replaces it at once, or (`ended`) a restored row whose pane already ended, which reports the
/// end with that exit code so the GUI applies its on-exit rule (D-SS-10, D-SS-80).
#[must_use]
pub fn inert_terminal(
    size: TermSize,
    config: TerminalConfig,
    ended: Option<Option<i32>>,
    wakeup: impl Fn() + Send + Sync + 'static,
) -> Terminal {
    let term = Terminal::remote(size.sanitized(), config, Arc::new(NoSink), wakeup);
    if let (Some(code), Some(feed)) = (ended, term.mirror_feed()) {
        feed.exited(code);
    }
    term
}

/// Applies the server's frames to the mirror until the connection ends. After `Exit` it keeps
/// reading: a later resize still brings `Sized` or a resync (WP-SS5b).
fn read_loop(
    mut stream: UnixStream,
    feed: &MirrorFeed,
    outbox: &Outbox,
    resyncs: &AtomicU32,
    lost: &AtomicBool,
) {
    let mut dec = Decoder::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut started = false;
    let mut exited = false;
    'conn: loop {
        loop {
            match dec.next_frame() {
                Ok(Some(frame)) => {
                    let Ok(data) = DataFrame::from_frame(&frame) else {
                        break 'conn;
                    };
                    exited |= matches!(data, DataFrame::Exit(_));
                    apply(data, feed, outbox, &mut started, resyncs);
                }
                Ok(None) => break,
                Err(_) => break 'conn,
            }
        }
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => dec.push(&buf[..n]),
        }
    }
    outbox.close();
    let _ = stream.shutdown(std::net::Shutdown::Both);
    // A connection that ends without `Exit` (server gone, detach) shows the pane as ended; the
    // GUI learns from `lost` that the end is the connection's, not the pane's.
    if !exited {
        lost.store(true, Ordering::Release);
    }
    feed.exited(None);
}

fn apply(
    data: DataFrame,
    feed: &MirrorFeed,
    outbox: &Outbox,
    started: &mut bool,
    resyncs: &AtomicU32,
) {
    match data {
        DataFrame::Sized(s) => {
            if s.resync {
                resyncs.fetch_add(1, Ordering::Relaxed);
            }
            if !*started || s.resync {
                *started = true;
                feed.begin_replay(TermSize::new(s.rows, s.cols));
            } else if feed.sized(s.cols, s.rows, s.digest) == SizedVerdict::Resync {
                outbox.push(Out::Resync);
            }
        }
        DataFrame::Replay(bytes) | DataFrame::Bytes(bytes) => feed.feed(&bytes),
        DataFrame::Live => feed.end_replay(),
        DataFrame::Exit(status) => feed.exited(status.code),
        // Client-to-server frames never come this way.
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_is_taken_whole_up_to_the_cap_and_freed_as_it_is_sent() {
        let o = Outbox::default();
        assert!(o.input(&vec![b'a'; INPUT_QUEUE_CAP - 10]));
        assert!(
            !o.input(&[b'b'; 11]),
            "a paste that would overflow is refused whole"
        );
        assert!(o.input(&[b'c'; 10]));
        assert!(matches!(o.next(), Some(Out::Input(b)) if b.len() == INPUT_QUEUE_CAP - 10));
        assert!(o.input(&[b'd'; 11]));
        o.close();
        assert!(o.next().is_none());
        assert!(
            o.input(b"after"),
            "a closed pane swallows input instead of reporting full"
        );
    }
}
