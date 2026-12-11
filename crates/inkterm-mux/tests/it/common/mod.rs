//! Test client of the session server: a control connection, a data connection and a mirror
//! that applies the stream the way the GUI will (D-SS-18, D-SS-69). Shared by every test file.
#![allow(dead_code, clippy::expect_used, clippy::unwrap_used)]

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use inkterm_mux::{Config, Handle, Start, start, sys};
use inkterm_mux_proto::{
    ClientKind, Control, DataFrame, Decoder, ExitStatus, Frame, FrameType, Incoming, PROTO_MAX,
    PROTO_MIN, Size, Subscribe, decode_control,
};
use inkterm_term::{TermSize, Terminal, TerminalConfig};
use serde_json::{Value, json};

/// Every read in a test gives up after this long instead of hanging.
/// How long a real-PTY read waits before the test calls it a hang. A shared CI runner runs the
/// whole workspace suite at once, so the wait is longer there; locally 40 s keeps a real hang
/// visible.
#[must_use]
pub fn patience() -> Duration {
    if std::env::var_os("CI").is_some() {
        Duration::from_secs(120)
    } else {
        Duration::from_secs(40)
    }
}

/// A private directory with a short path (the socket path limit is 103 bytes).
pub struct TestDir {
    pub dir: tempfile::TempDir,
}

impl TestDir {
    pub fn new() -> Self {
        let dir = tempfile::Builder::new()
            .prefix("mx")
            .tempdir()
            .expect("temp dir");
        let sock = dir.path().join("mux.sock");
        assert!(
            sock.as_os_str().len() <= 103,
            "test socket path too long: {}",
            sock.display()
        );
        Self { dir }
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    pub fn sock(&self) -> PathBuf {
        self.path().join("mux.sock")
    }

    /// A scratch folder inside, for pane cwd and marker files.
    pub fn scratch(&self) -> PathBuf {
        let p = self.path().join("work");
        std::fs::create_dir_all(&p).expect("scratch");
        p
    }
}

/// An in-process server on a real socket and real PTYs.
pub fn start_inproc(dir: &Path) -> Handle {
    start_inproc_with(dir, None)
}

/// [`start_inproc`] with the state file `<dir>/session.json` (WP-SS4).
pub fn start_inproc_state(dir: &Path) -> Handle {
    start_inproc_with(
        dir,
        Some(inkterm_mux::state::StatePaths::for_dir(dir, false)),
    )
}

#[allow(clippy::needless_pass_by_value)] // Callers hand over the paths; the retry clones.
fn start_inproc_with(dir: &Path, state: Option<inkterm_mux::state::StatePaths>) -> Handle {
    // A server of this directory that just stopped can hold its lock a moment longer: a child
    // forked by a parallel test shares the descriptor until it execs. Retry briefly.
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        match start(Config {
            dir: dir.to_path_buf(),
            allowed_uid: sys::own_uid(),
            idle_grace: inkterm_mux::server::DEFAULT_IDLE_GRACE,
            log_path: Some(dir.join("mux.log")),
            spawner: None,
            state: state.clone(),
        })
        .expect("start")
        {
            Start::Started(h) => return h,
            Start::Running if Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Start::Running => panic!("a server already holds the lock"),
        }
    }
}

/// The real `inkterm-mux` binary as a child process; killed by pid on drop.
pub struct ServerProc {
    pub child: Child,
}

impl ServerProc {
    pub fn start(dir: &Path, extra_env: &[(&str, &str)]) -> Self {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_inkterm-mux"));
        cmd.env_clear()
            .env("INKTERM_MUX_DIR", dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        for (k, v) in extra_env {
            cmd.env(k, v);
        }
        let child = cmd.spawn().expect("spawn inkterm-mux");
        let mut me = Self { child };
        me.wait_ready(dir);
        me
    }

    /// Waits for the socket to accept, polling with a growing pause for up to 60 s (a loaded
    /// machine can be slow to start a process). A server that already exited with a failure, or
    /// that never comes up, fails the test with the server log.
    fn wait_ready(&mut self, dir: &Path) {
        let sock = dir.join("mux.sock");
        let end = Instant::now() + Duration::from_secs(60);
        let mut pause = Duration::from_millis(2);
        while Instant::now() < end {
            if UnixStream::connect(&sock).is_ok() {
                return;
            }
            if let Ok(Some(status)) = self.child.try_wait() {
                // Exit 0 is the "another server runs" case and is the caller's business.
                assert!(
                    status.success(),
                    "inkterm-mux exited with {status} at start; log:\n{}",
                    server_log(dir)
                );
                return;
            }
            std::thread::sleep(pause);
            pause = (pause * 2).min(Duration::from_millis(100));
        }
        panic!(
            "server socket {} never came up; log:\n{}",
            sock.display(),
            server_log(dir)
        );
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Waits for the process to end (it must, on its own), at most `limit`.
    pub fn wait_exit(&mut self, limit: Duration) -> Option<std::process::ExitStatus> {
        let end = Instant::now() + limit;
        while Instant::now() < end {
            if let Ok(Some(st)) = self.child.try_wait() {
                return Some(st);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    }
}

impl Drop for ServerProc {
    fn drop(&mut self) {
        // By pid through the child handle, never by name.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn server_log(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("mux.log")).unwrap_or_else(|e| format!("(no log: {e})"))
}

pub fn wait_for_socket(sock: &Path) {
    let end = Instant::now() + Duration::from_secs(60);
    let mut pause = Duration::from_millis(2);
    while Instant::now() < end {
        if UnixStream::connect(sock).is_ok() {
            return;
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(100));
    }
    let log = sock.parent().map(server_log).unwrap_or_default();
    panic!(
        "server socket {} never came up; log:\n{log}",
        sock.display()
    );
}

/// A control connection.
pub struct Ctl {
    pub stream: UnixStream,
    dec: Decoder,
    next_id: u64,
    /// Server pushes seen while waiting for a reply.
    pub pushed: Vec<Control>,
}

impl Ctl {
    pub fn connect(sock: &Path) -> Self {
        let stream = UnixStream::connect(sock).expect("connect control");
        stream.set_read_timeout(Some(patience())).expect("timeout");
        Self {
            stream,
            dec: Decoder::new(),
            next_id: 1,
            pushed: Vec::new(),
        }
    }

    pub fn send(&mut self, msg: &Control) {
        let mut buf = Vec::new();
        msg.to_frame()
            .expect("frame")
            .encode(&mut buf)
            .expect("encode");
        self.stream.write_all(&buf).expect("write");
    }

    /// Like [`Self::send`] but a closed connection is not a failure.
    pub fn try_send(&mut self, msg: &Control) -> bool {
        let mut buf = Vec::new();
        msg.to_frame()
            .expect("frame")
            .encode(&mut buf)
            .expect("encode");
        self.stream.write_all(&buf).is_ok()
    }

    pub fn send_raw(&mut self, bytes: &[u8]) {
        self.stream.write_all(bytes).expect("write raw");
    }

    /// The next control message, `None` at end of stream (or on a read error).
    pub fn recv(&mut self) -> Option<Control> {
        loop {
            match self.dec.next_frame() {
                Ok(Some(f)) => match decode_control(&f.payload).expect("control json") {
                    Incoming::Message(m) => return Some(m),
                    Incoming::Unsupported { .. } => continue,
                },
                Ok(None) => {}
                Err(_) => return None,
            }
            let mut buf = [0u8; 8192];
            match self.stream.read(&mut buf) {
                Ok(0) | Err(_) => return None,
                Ok(n) => self.dec.push(&buf[..n]),
            }
        }
    }

    /// The next message that is not a server push (`PaneEvent` / `PaneFacts`).
    pub fn recv_reply(&mut self) -> Option<Control> {
        loop {
            match self.recv()? {
                Control::PaneEvent { .. } | Control::PaneFacts { .. } => {}
                m => return Some(m),
            }
        }
    }

    pub fn hello(&mut self, kind: ClientKind) -> Control {
        self.send(&Control::Hello {
            proto_min: PROTO_MIN,
            proto_max: PROTO_MAX,
            build: "test".into(),
            kind,
        });
        self.recv().expect("answer to Hello")
    }

    pub fn welcome(sock: &Path, kind: ClientKind) -> (Self, u32) {
        let mut c = Self::connect(sock);
        match c.hello(kind) {
            Control::Welcome { server_pid, .. } => (c, server_pid),
            other => panic!("expected Welcome, got {other:?}"),
        }
    }

    pub fn gui(sock: &Path) -> Self {
        Self::welcome(sock, ClientKind::Gui).0
    }

    pub fn id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Sends a request and returns its `Ok` / `Err` reply; pushes seen meanwhile are kept.
    pub fn request(&mut self, build: impl FnOnce(u64) -> Control) -> Control {
        let id = self.id();
        self.send(&build(id));
        loop {
            let m = self.recv().expect("reply to a request");
            match &m {
                Control::Ok { id: i, .. } | Control::Err { id: i, .. } if *i == id => return m,
                _ => self.pushed.push(m),
            }
        }
    }

    pub fn spawn_raw(
        &mut self,
        options: Value,
        env: &[(&str, &str)],
        cols: u16,
        rows: u16,
    ) -> Control {
        let env = inkterm_mux_proto::Env(
            env.iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        );
        self.request(|id| Control::PaneSpawn {
            id,
            key: None,
            options,
            env,
            config: Value::Null,
            size: Size { cols, rows },
            resume: None,
        })
    }

    /// Spawns a pane with a terminal configuration and returns its key.
    pub fn spawn_cfg(&mut self, options: Value, config: Value, cols: u16, rows: u16) -> u64 {
        let reply = self.request(|id| Control::PaneSpawn {
            id,
            key: None,
            options,
            env: inkterm_mux_proto::Env::default(),
            config,
            size: Size { cols, rows },
            resume: None,
        });
        match reply {
            Control::Ok { data, .. } => data["key"].as_u64().expect("key"),
            other => panic!("spawn failed: {other:?}"),
        }
    }

    /// Spawns a pane and returns its key.
    pub fn spawn(&mut self, options: Value, cols: u16, rows: u16) -> u64 {
        match self.spawn_raw(options, &[], cols, rows) {
            Control::Ok { data, .. } => data["key"].as_u64().expect("key"),
            other => panic!("spawn failed: {other:?}"),
        }
    }

    /// Waits for a pushed event of this pane that `pred` accepts.
    pub fn wait_event(
        &mut self,
        pred: impl Fn(&inkterm_mux_proto::PaneEventKind) -> bool,
    ) -> inkterm_mux_proto::PaneEventKind {
        if let Some(i) = self
            .pushed
            .iter()
            .position(|m| matches!(m, Control::PaneEvent { event, .. } if pred(event)))
            && let Control::PaneEvent { event, .. } = self.pushed.remove(i)
        {
            return event;
        }
        loop {
            match self.recv().expect("an event before the end of the stream") {
                Control::PaneEvent { event, .. } if pred(&event) => return event,
                other => self.pushed.push(other),
            }
        }
    }
}

/// `{"command": [...], "cwd": ...}` for `Pane.Spawn`.
pub fn sh(script: &str, cwd: &Path) -> Value {
    json!({ "command": ["/bin/sh", "-c", script], "cwd": cwd })
}

/// An interactive `/bin/sh` in `cwd`.
pub fn shell(cwd: &Path) -> Value {
    json!({ "command": ["/bin/sh"], "cwd": cwd })
}

/// A data connection that applies the stream to a mirror engine.
pub struct DataClient {
    pub stream: UnixStream,
    dec: Decoder,
    pub mirror: Option<Terminal>,
    pub live: bool,
    pub resyncs: usize,
    pub exit: Option<ExitStatus>,
    /// Raw `Replay` payloads of the latest image.
    pub image: Vec<u8>,
    pub frames: usize,
    /// The configuration of the mirror (the GUI uses the pane's own).
    pub config: TerminalConfig,
}

impl DataClient {
    /// Same as [`Self::subscribe`] with the pane's scrollback setting.
    pub fn subscribe_scrollback(
        sock: &Path,
        key: u64,
        cols: u16,
        rows: u16,
        scrollback: usize,
    ) -> Self {
        let mut c = Self::subscribe(sock, key, cols, rows);
        c.config.scrollback = scrollback;
        c
    }

    pub fn subscribe(sock: &Path, key: u64, cols: u16, rows: u16) -> Self {
        let mut stream = UnixStream::connect(sock).expect("connect data");
        stream.set_read_timeout(Some(patience())).expect("timeout");
        let frame = DataFrame::Subscribe(Subscribe { key, cols, rows })
            .to_frame()
            .expect("frame");
        let mut buf = Vec::new();
        frame.encode(&mut buf).expect("encode");
        stream.write_all(&buf).expect("subscribe");
        Self {
            stream,
            dec: Decoder::new(),
            mirror: None,
            live: false,
            resyncs: 0,
            exit: None,
            image: Vec::new(),
            frames: 0,
            config: TerminalConfig::default(),
        }
    }

    pub fn send(&mut self, frame: &DataFrame) {
        let mut buf = Vec::new();
        frame
            .to_frame()
            .expect("frame")
            .encode(&mut buf)
            .expect("encode");
        self.stream.write_all(&buf).expect("write data");
    }

    pub fn input(&mut self, text: &str) {
        self.send(&DataFrame::Input(text.as_bytes().to_vec()));
    }

    /// The next raw frame; `None` at end of stream.
    pub fn next_frame(&mut self) -> Option<Frame> {
        loop {
            match self.dec.next_frame() {
                Ok(Some(f)) => return Some(f),
                Ok(None) => {}
                Err(e) => panic!("bad frame from the server: {e}"),
            }
            let mut buf = vec![0u8; 256 * 1024];
            match self.stream.read(&mut buf) {
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        || e.kind() == std::io::ErrorKind::TimedOut =>
                {
                    panic!("data read timed out")
                }
                Ok(0) | Err(_) => return None,
                Ok(n) => self.dec.push(&buf[..n]),
            }
        }
    }

    /// Like [`Self::next_frame`] but gives up after `wait` with `Err(())` (nothing arrived).
    pub fn next_frame_within(&mut self, wait: Duration) -> Result<Option<Frame>, ()> {
        self.stream.set_read_timeout(Some(wait)).expect("timeout");
        let result = loop {
            match self.dec.next_frame() {
                Ok(Some(f)) => break Ok(Some(f)),
                Ok(None) => {}
                Err(e) => panic!("bad frame from the server: {e}"),
            }
            let mut buf = vec![0u8; 256 * 1024];
            match self.stream.read(&mut buf) {
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        || e.kind() == std::io::ErrorKind::TimedOut =>
                {
                    break Err(());
                }
                Ok(0) | Err(_) => break Ok(None),
                Ok(n) => self.dec.push(&buf[..n]),
            }
        };
        self.stream
            .set_read_timeout(Some(patience()))
            .expect("timeout");
        result
    }

    /// Applies one frame to the mirror; returns the typed frame.
    pub fn apply(&mut self, frame: &Frame) -> DataFrame {
        self.frames += 1;
        let data = DataFrame::from_frame(frame).expect("data frame");
        match &data {
            DataFrame::Sized(s) => {
                let size = TermSize::new(s.rows, s.cols);
                if s.resync {
                    self.resyncs += 1;
                }
                match (&self.mirror, s.resync) {
                    (None, _) => {
                        self.mirror = Some(Terminal::mirror(
                            size,
                            self.config.clone(),
                            std::io::sink(),
                            || {},
                        ));
                        self.mirror.as_ref().expect("mirror").begin_replay(size);
                        self.image.clear();
                    }
                    (Some(m), true) => {
                        m.begin_replay(size);
                        self.image.clear();
                    }
                    (Some(m), false) => m.resize(size),
                }
            }
            DataFrame::Replay(bytes) => {
                self.image.extend_from_slice(bytes);
                self.mirror.as_ref().expect("Sized first").feed(bytes);
            }
            DataFrame::Live => {
                self.mirror.as_ref().expect("Sized first").end_replay();
                self.live = true;
            }
            DataFrame::Bytes(bytes) => self.mirror.as_ref().expect("Sized first").feed(bytes),
            DataFrame::Exit(status) => self.exit = Some(*status),
            other => panic!("unexpected server frame {other:?}"),
        }
        data
    }

    /// Reads frames until `done` accepts the mirror (checked after every frame) or the stream ends.
    pub fn pump_until(&mut self, mut done: impl FnMut(&Self) -> bool) -> bool {
        loop {
            if done(self) {
                return true;
            }
            let Some(frame) = self.next_frame() else {
                return false;
            };
            self.apply(&frame);
        }
    }

    pub fn pump_until_text(&mut self, needle: &str) -> bool {
        self.pump_until(|c| c.text().contains(needle))
    }

    pub fn pump_until_exit(&mut self) -> ExitStatus {
        self.pump_until(|c| c.exit.is_some());
        self.exit.expect("Exit frame")
    }

    /// All rows of the mirror (scrollback then screen), joined.
    pub fn text(&self) -> String {
        self.mirror.as_ref().map(rows_text).unwrap_or_default()
    }
}

pub fn rows_text(t: &Terminal) -> String {
    t.buffer_rows()
        .into_iter()
        .map(|(s, _)| s)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Polls `cond` for at most `limit`.
pub fn wait_for(limit: Duration, mut cond: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + limit;
    while Instant::now() < end {
        if cond() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    cond()
}

/// Whether a process is alive (a signal-0 probe by pid; zombies count as alive, as `kill -0`).
pub fn alive(pid: u32) -> bool {
    i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
        .is_some_and(|p| rustix::process::test_kill_process(p).is_ok())
}

/// Ends a leftover test process by pid.
pub fn kill_pid(pid: u32) {
    if let Some(p) = i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    {
        let _ = rustix::process::kill_process(p, rustix::process::Signal::KILL);
    }
}

/// The text of a data stream after the first `needle`, for scraping `$$`-style markers: finds
/// `KEY=<digits>` in `text`.
pub fn find_number(text: &str, key: &str) -> Option<u32> {
    text.lines()
        .filter_map(|l| l.split(key).nth(1))
        .filter_map(|rest| {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        })
        .next_back()
}

pub fn frame_type(f: &Frame) -> FrameType {
    f.ty
}

/// A short description of the first difference of two texts (for assertion messages; the texts
/// themselves can be megabytes).
pub fn first_diff(a: &str, b: &str) -> String {
    let (la, lb): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    for i in 0..la.len().max(lb.len()) {
        if la.get(i) != lb.get(i) {
            return format!(
                "line {i} of {}/{}: {:?} vs {:?}",
                la.len(),
                lb.len(),
                la.get(i),
                lb.get(i)
            );
        }
    }
    "identical".to_owned()
}
