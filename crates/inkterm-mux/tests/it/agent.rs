//! WP-SS9a: agent notes (FR-SS-7) and the note shim (D-SS-49) against a real server and real
//! PTYs: the file keeps a pane's note, bad notes are rejected with one warning (AC-7.4), a clear
//! waits for liveness evidence (D-SS-44), the shim outside Inkterm is silent and fast (AC-7.5),
//! and it talks only to the socket it resolves itself (AC-5.6).
// Test code: a failed expectation is the failure (`clippy.toml` exempts unit tests only).
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::io::Write;
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::common::*;
use inkterm_mux_proto::{ClientKind, Control, ErrCode, Redacted};
use serde_json::{Value, json};

const ID: &str = "0123abcd-0000-4000-8000-00000000beef";
const BIN: &str = env!("CARGO_BIN_EXE_inkterm-mux");

fn file(dir: &Path) -> Option<Value> {
    std::fs::read(dir.join("session.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
}

/// The `agent` member of the single pane row of the file, `Null` when absent.
fn file_agent(dir: &Path) -> Value {
    file(dir).map_or(Value::Null, |f| {
        f["windows"][0]["tabs"][0]["layout"]
            .get("agent")
            .cloned()
            .unwrap_or(Value::Null)
    })
}

fn doc(key: u64, marker: u64) -> Value {
    json!({ "version": 1, "marker": marker,
            "windows": [{ "tabs": [{ "layout": { "type": "pane", "key": key } }] }] })
}

/// Puts `doc(key, marker)` and waits until the file shows that marker (a write happened).
fn put_and_wait(ctl: &mut Ctl, dir: &Path, key: u64, marker: u64) {
    let rev = match ctl.request(|id| Control::ModelGet { id }) {
        Control::Ok { data, .. } => data["rev"].as_u64().unwrap(),
        other => panic!("{other:?}"),
    };
    let reply = ctl.request(|id| Control::ModelPut {
        id,
        rev,
        doc: doc(key, marker),
    });
    assert!(matches!(reply, Control::Ok { .. }), "{reply:?}");
    assert!(
        wait_for(Duration::from_secs(5), || file(dir)
            .is_some_and(|f| f["marker"] == json!(marker))),
        "the state file was not written"
    );
}

fn token_of(data: &mut DataClient) -> String {
    data.input("echo TOK=$INKTERM_PANE_TOKEN END\n");
    assert!(data.pump_until(|c| {
        c.text()
            .lines()
            .any(|l| l.starts_with("TOK=") && l.contains(" END"))
    }));
    data.text()
        .lines()
        .find_map(|l| {
            l.strip_prefix("TOK=")
                .and_then(|r| r.split_whitespace().next().map(str::to_owned))
        })
        .expect("token")
}

fn note(
    n: &mut Ctl,
    pane: u64,
    token: &str,
    agent: &str,
    event: &str,
    id: &str,
    cwd: &str,
) -> Control {
    n.request(|rid| Control::AgentNote {
        id: rid,
        pane,
        token: Redacted::new(token.to_owned()),
        agent: agent.into(),
        event: event.into(),
        session_id: Some(id.into()),
        cwd: Some(cwd.into()),
    })
}

fn bad(reply: &Control) -> bool {
    matches!(reply, Control::Err { code, .. } if code == ErrCode::BAD_REQUEST)
}

/// AC-7.4 (note side), AC-5.3, D-SS-28: a good note reaches the file; a bad id, an unknown agent
/// or a bad folder is rejected with one warning each, by outcome only, and changes nothing.
#[test]
fn a_note_reaches_the_file_and_bad_notes_are_rejected_with_one_warning() {
    let td = TestDir::new();
    let work = td.scratch();
    let w = work.to_string_lossy().into_owned();
    let h = start_inproc_state(td.path());
    let mut gui = Ctl::gui(h.socket_path());
    let key = gui.spawn(shell(&work), 120, 24);
    let mut data = DataClient::subscribe(h.socket_path(), key, 120, 24);
    let token = token_of(&mut data);
    put_and_wait(&mut gui, td.path(), key, 1);
    assert_eq!(file_agent(td.path()), Value::Null);

    let (mut n, _) = Ctl::welcome(h.socket_path(), ClientKind::Note);
    let ok = note(&mut n, key, &token, "claude", "SessionStart", ID, &w);
    assert!(matches!(ok, Control::Ok { .. }), "{ok:?}");
    let want = json!({ "name": "claude", "session_id": ID, "cwd": w });
    assert!(
        wait_for(Duration::from_secs(5), || file_agent(td.path()) == want),
        "the note never reached the file: {}",
        file_agent(td.path())
    );

    let long = format!("{ID}0");
    for id in [ID.to_uppercase().as_str(), "'; rm -rf ~; '", long.as_str()] {
        assert!(
            bad(&note(&mut n, key, &token, "claude", "SessionStart", id, &w)),
            "{id}"
        );
    }
    assert!(bad(&note(
        &mut n,
        key,
        &token,
        "codex",
        "SessionStart",
        ID,
        &w
    )));
    assert!(bad(&note(
        &mut n,
        key,
        &token,
        "claude",
        "SessionStart",
        ID,
        "work"
    )));
    assert!(bad(&note(
        &mut n,
        key,
        &token,
        "claude",
        "SessionStart",
        ID,
        "/no/such/dir"
    )));
    put_and_wait(&mut gui, td.path(), key, 2);
    assert_eq!(
        file_agent(td.path()),
        want,
        "a rejected note changed the file"
    );

    let log = std::fs::read_to_string(td.path().join("mux.log")).unwrap();
    assert_eq!(log.matches("agent note rejected: id").count(), 3, "{log}");
    assert_eq!(log.matches("agent note rejected: agent").count(), 1);
    assert_eq!(log.matches("agent note rejected: cwd").count(), 2);
    assert!(
        !log.contains(ID) && !log.contains(&token) && !log.contains(&w),
        "{log}"
    );
}

/// D-SS-37, D-SS-44, AC-7.3 (server side): a session end, or the shell taking the foreground
/// back (OSC 133 `D`), clears the note in memory only; the file keeps it through later writes
/// until the user goes on in that pane (input, or the next command's `C`).
#[test]
fn a_cleared_note_stays_in_the_file_until_the_user_goes_on_in_the_pane() {
    let td = TestDir::new();
    let work = td.scratch();
    let w = work.to_string_lossy().into_owned();
    let h = start_inproc_state(td.path());
    let mut gui = Ctl::gui(h.socket_path());
    let key = gui.spawn(shell(&work), 200, 24);
    let mut data = DataClient::subscribe(h.socket_path(), key, 200, 24);
    let token = token_of(&mut data);
    let (mut n, _) = Ctl::welcome(h.socket_path(), ClientKind::Note);
    let want = json!({ "name": "claude", "session_id": ID, "cwd": w });

    // Session end, then input.
    assert!(matches!(
        note(&mut n, key, &token, "claude", "SessionStart", ID, &w),
        Control::Ok { .. }
    ));
    put_and_wait(&mut gui, td.path(), key, 1);
    assert_eq!(file_agent(td.path()), want);
    assert!(matches!(
        note(&mut n, key, &token, "claude", "SessionEnd", ID, &w),
        Control::Ok { .. }
    ));
    put_and_wait(&mut gui, td.path(), key, 2);
    assert_eq!(
        file_agent(td.path()),
        want,
        "a session end alone cleared the file"
    );
    data.input("true\n");
    assert!(
        wait_for(Duration::from_secs(5), || file_agent(td.path()).is_null()),
        "input after the session end did not clear the note"
    );

    // The shell's `D` (foreground back), then the next command's `C` with no input between.
    assert!(matches!(
        note(&mut n, key, &token, "claude", "SessionStart", ID, &w),
        Control::Ok { .. }
    ));
    assert!(wait_for(Duration::from_secs(5), || file_agent(td.path()) == want));
    let go = work.join("go");
    data.input(&format!(
        "printf '\\033]133;D\\a'; while [ ! -e '{}' ]; do sleep 0.05; done; printf '\\033]133;C\\a'; echo C-SENT\n",
        go.display()
    ));
    std::thread::sleep(Duration::from_millis(300));
    put_and_wait(&mut gui, td.path(), key, 3);
    assert_eq!(
        file_agent(td.path()),
        want,
        "the shell's D alone cleared the file"
    );
    std::fs::write(&go, b"").unwrap();
    assert!(data.pump_until_text("C-SENT"));
    assert!(
        wait_for(Duration::from_secs(5), || file_agent(td.path()).is_null()),
        "the next command's C did not clear the note"
    );
}

fn run_shim(
    args: &[&str],
    env: &[(&str, &str)],
    argv0: Option<&Path>,
) -> (Duration, std::process::Output) {
    let mut cmd = Command::new(argv0.unwrap_or(Path::new(BIN)));
    cmd.args(args)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let started = Instant::now();
    let mut child = cmd.spawn().expect("shim");
    let input = format!(r#"{{"session_id":"{ID}","hook_event_name":"SessionStart","cwd":"/"}}"#);
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    let out = child.wait_with_output().expect("wait");
    (started.elapsed(), out)
}

/// AC-7.5: outside an Inkterm pane the shim exits 0 in under 50 ms and prints nothing, as
/// `inkterm-mux note` and as the installed `inkterm-note` copy.
#[test]
fn the_shim_outside_inkterm_exits_zero_fast_and_prints_nothing() {
    let td = TestDir::new();
    let copy = td.path().join("inkterm-note");
    std::fs::copy(BIN, &copy).unwrap();
    for (args, argv0) in [
        (&["note", "--agent", "claude"][..], None),
        (&["--agent", "claude"][..], Some(copy.as_path())),
    ] {
        // Best of three: the bound is on the shim, not on a loaded machine's process start.
        let mut best = Duration::MAX;
        for _ in 0..3 {
            let (took, out) = run_shim(args, &[], argv0);
            assert!(out.status.success(), "{:?}", out.status);
            assert!(out.stdout.is_empty() && out.stderr.is_empty(), "{out:?}");
            best = best.min(took);
        }
        assert!(best < Duration::from_millis(50), "took {best:?}");
    }
}

/// AC-5.6, D-SS-49: with `INKTERM_MUX_SOCKET` (and `INKTERM_MUX_BIN`) pointing at a fake, the
/// shim runs nothing and connects to nothing: it compares the told socket with the one it
/// resolves itself, and they differ.
#[test]
fn the_shim_talks_only_to_the_socket_it_resolves_itself() {
    let td = TestDir::new();
    let real = td.path().join("real");
    let fake = td.path().join("fake");
    for d in [&real, &fake] {
        std::fs::create_dir_all(d).unwrap();
        std::fs::set_permissions(d, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    }
    let fake_sock = fake.join("mux.sock");
    let listener = UnixListener::bind(&fake_sock).unwrap();
    listener.set_nonblocking(true).unwrap();
    let marker = td.path().join("ran");
    let fake_bin = td.path().join("fake-mux");
    std::fs::write(
        &fake_bin,
        format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
    )
    .unwrap();
    std::fs::set_permissions(
        &fake_bin,
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .unwrap();
    let (_, out) = run_shim(
        &["note", "--agent", "claude"],
        &[
            ("INKTERM_PANE_ID", "1"),
            ("INKTERM_PANE_TOKEN", "00000000000000000000000000000000"),
            ("INKTERM_MUX_SOCKET", fake_sock.to_str().unwrap()),
            ("INKTERM_MUX_BIN", fake_bin.to_str().unwrap()),
            ("INKTERM_MUX_DIR", real.to_str().unwrap()),
        ],
        None,
    );
    assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty());
    assert!(
        matches!(listener.accept(), Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock),
        "the shim connected to the told socket"
    );
    assert!(
        !marker.exists(),
        "the shim ran a program from the environment"
    );
}

/// D-SS-36, D-SS-49: the real shim, run from inside a pane of the real server binary the way a
/// hook runs it, sets the pane's note.
#[test]
fn the_shim_in_a_pane_sets_the_note() {
    let td = TestDir::new();
    let work = td.scratch();
    let w = work.to_string_lossy().into_owned();
    let _server = ServerProc::start(td.path(), &[]);
    let mut gui = Ctl::gui(&td.sock());
    let key = gui.spawn(shell(&work), 250, 24);
    put_and_wait(&mut gui, td.path(), key, 1);
    let mut data = DataClient::subscribe(&td.sock(), key, 250, 24);
    data.input(&format!(
        "printf '%s' '{{\"session_id\":\"{ID}\",\"hook_event_name\":\"SessionStart\",\"cwd\":\"{w}\"}}' | INKTERM_MUX_DIR='{}' '{BIN}' note --agent claude; echo SHIM-$?-DONE\n",
        td.path().display()
    ));
    assert!(data.pump_until_text("SHIM-0-DONE"));
    let want = json!({ "name": "claude", "session_id": ID, "cwd": w });
    assert!(
        wait_for(Duration::from_secs(5), || file_agent(td.path()) == want),
        "the shim's note never reached the file: {}",
        file_agent(td.path())
    );
}

// ---- WP-SS9b: resume on restore (D-SS-38, D-SS-51, D-SS-65) ----

/// A stub `claude` on `PATH` (AC-7.1): logs its arguments, folder and pid, reports itself
/// through the real shim (session start; session end on `SIGTERM`), then prints an OSC 7 for
/// another folder, which the resume must ignore (D-SS-50).
struct Stub {
    dir: std::path::PathBuf,
    log: std::path::PathBuf,
}

impl Stub {
    fn new(td: &TestDir) -> Self {
        let dir = td.path().join("bin");
        std::fs::create_dir_all(&dir).unwrap();
        let log = td.path().join("stub.log");
        let script = format!(
            r#"#!/bin/sh
echo "ARGS=$*|CWD=$(pwd)|PID=$$" >> '{log}'
hook() {{ printf '{{"session_id":"{ID}","hook_event_name":"%s","cwd":"%s"}}' "$1" "$(pwd)" | INKTERM_MUX_DIR='{mux}' '{BIN}' note --agent claude; }}
trap 'hook SessionEnd; exit 0' TERM
hook SessionStart
printf '\033]7;file://localhost/usr\a'
echo "READY $$" >> '{log}.ready'
while :; do sleep 0.05; done
"#,
            log = log.display(),
            mux = td.path().display(),
        );
        let path = dir.join("claude");
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        Self { dir, log }
    }

    fn lines(&self) -> Vec<String> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// Runs whose start hook has returned.
    fn ready(&self) -> usize {
        std::fs::read_to_string(self.log.with_extension("log.ready"))
            .map_or(0, |s| s.lines().count())
    }

    /// The pid of the stub's `n`th run.
    fn pid(&self, n: usize) -> i32 {
        self.lines()[n]
            .rsplit("PID=")
            .next()
            .unwrap()
            .parse()
            .unwrap()
    }

    /// The pane environment: the stub first on `PATH`, and a prompt with the OSC 133 `A`
    /// mark (the shell integration the resume waits for).
    fn env(&self, marks: bool) -> Vec<(String, String)> {
        let mut env = vec![(
            "PATH".to_owned(),
            format!("{}:/usr/bin:/bin", self.dir.display()),
        )];
        env.push((
            "PS1".to_owned(),
            if marks { "\x1b]133;A\x07$ " } else { "$ " }.to_owned(),
        ));
        env
    }
}

fn spawn_with(
    ctl: &mut Ctl,
    key: Option<u64>,
    cwd: &Path,
    env: &[(String, String)],
    resume: Option<inkterm_mux_proto::Resume>,
) -> u64 {
    let reply = ctl.request(|id| Control::PaneSpawn {
        id,
        key,
        options: json!({ "command": ["/bin/sh", "-i"], "cwd": cwd }),
        env: inkterm_mux_proto::Env(env.iter().cloned().collect()),
        config: Value::Null,
        size: inkterm_mux_proto::Size {
            cols: 200,
            rows: 24,
        },
        resume,
    });
    match reply {
        Control::Ok { data, .. } => data["key"].as_u64().unwrap(),
        other => panic!("spawn: {other:?}"),
    }
}

fn get_doc(ctl: &mut Ctl) -> Value {
    match ctl.request(|id| Control::ModelGet { id }) {
        Control::Ok { data, .. } => data["doc"].clone(),
        other => panic!("{other:?}"),
    }
}

fn put_keys(ctl: &mut Ctl, dir: &Path, keys: &[u64]) {
    let rev = match ctl.request(|id| Control::ModelGet { id }) {
        Control::Ok { data, .. } => data["rev"].as_u64().unwrap(),
        other => panic!("{other:?}"),
    };
    let tabs: Vec<Value> = keys
        .iter()
        .map(|k| json!({ "layout": { "type": "pane", "key": k } }))
        .collect();
    let reply = ctl.request(|id| Control::ModelPut {
        id,
        rev,
        doc: json!({ "version": 1, "windows": [{ "tabs": tabs }] }),
    });
    assert!(matches!(reply, Control::Ok { .. }), "{reply:?}");
    let n = keys.len();
    assert!(wait_for(Duration::from_secs(5), || file(dir).is_some_and(
        |f| f["windows"][0]["tabs"]
            .as_array()
            .is_some_and(|t| t.len() == n)
    )));
}

fn resume_of(doc: &Value, key: u64) -> Option<inkterm_mux_proto::Resume> {
    inkterm_mux::model::agent_of(doc, key).map(|a| inkterm_mux_proto::Resume {
        agent: a.name,
        session_id: a.session_id,
        cwd: a.cwd,
    })
}

fn sigterm(pid: i32) {
    let _ = rustix::process::kill_process(
        rustix::process::Pid::from_raw(pid).unwrap(),
        rustix::process::Signal::TERM,
    );
}

/// AC-7.1, AC-7.3, D-SS-38, D-SS-50: an agent pane comes back after the reboot simulation with
/// the stub run once more as `claude --resume <id>` in the hook's folder (not the later OSC 7
/// folder); a plain pane and a pane whose agent exited before the user typed run nothing.
#[test]
fn a_reboot_resumes_the_agent_in_its_folder_and_nothing_else() {
    let td = TestDir::new();
    let work = td.scratch();
    let proj = work.join("proj");
    std::fs::create_dir_all(&proj).unwrap();
    let stub = Stub::new(&td);
    let env = stub.env(true);
    let h = start_inproc_state(td.path());
    let mut gui = Ctl::gui(h.socket_path());
    let agent = spawn_with(&mut gui, None, &work, &env, None);
    let plain = spawn_with(&mut gui, None, &work, &env, None);
    let exited = spawn_with(&mut gui, None, &work, &env, None);
    put_keys(&mut gui, td.path(), &[agent, plain, exited]);
    let mut da = DataClient::subscribe(h.socket_path(), agent, 200, 24);
    da.input(&format!("cd '{}' && claude\n", proj.display()));
    let mut de = DataClient::subscribe(h.socket_path(), exited, 200, 24);
    assert!(wait_for(Duration::from_secs(10), || stub.lines().len() == 1));
    de.input("claude\n");
    assert!(wait_for(Duration::from_secs(10), || stub.lines().len() == 2));
    // The second agent ends (its session-end hook runs), then the user types in that shell.
    assert!(wait_for(Duration::from_secs(10), || stub.ready() == 2));
    let pid = stub.pid(1);
    sigterm(pid);
    assert!(wait_for(Duration::from_secs(10), || !alive(
        u32::try_from(pid).unwrap()
    )));
    std::thread::sleep(Duration::from_millis(300));
    de.input("echo typed\n");
    assert!(de.pump_until_text("typed"));
    let want = json!({ "name": "claude", "session_id": ID, "cwd": proj.to_string_lossy() });
    assert!(
        wait_for(Duration::from_secs(5), || {
            let f = file(td.path()).unwrap_or_default();
            inkterm_mux::model::agent_of(&f, agent).is_some()
                && inkterm_mux::model::agent_of(&f, exited).is_none()
        }),
        "notes in the file: {}\nlog: {}",
        file(td.path()).unwrap_or_default(),
        std::fs::read_to_string(td.path().join("mux.log")).unwrap_or_default()
    );
    assert_eq!(
        serde_json::to_value(inkterm_mux::model::agent_of(
            &file(td.path()).unwrap(),
            agent
        ))
        .unwrap(),
        want
    );
    drop((da, de));
    drop(gui);
    h.shutdown();
    let _ = h.wait();

    // The reboot: a new server from the file; the GUI starts every row cold with its resume.
    let before = stub.lines().len();
    let h = start_inproc_state(td.path());
    let mut gui = Ctl::gui(h.socket_path());
    let doc = get_doc(&mut gui);
    assert!(resume_of(&doc, plain).is_none() && resume_of(&doc, exited).is_none());
    let r = resume_of(&doc, agent).expect("the agent row's note");
    for (key, resume) in [(agent, Some(r)), (plain, None), (exited, None)] {
        assert_eq!(spawn_with(&mut gui, Some(key), &work, &env, resume), key);
    }
    assert!(
        wait_for(Duration::from_secs(10), || stub.lines().len() == before + 1),
        "the agent was not resumed: {:?}",
        stub.lines()
    );
    std::thread::sleep(Duration::from_millis(500));
    let lines = stub.lines();
    assert_eq!(lines.len(), before + 1, "{lines:?}");
    let cwd = lines[before]
        .split("|CWD=")
        .nth(1)
        .and_then(|r| r.split('|').next())
        .unwrap();
    assert!(
        lines[before].starts_with(&format!("ARGS=--resume {ID}|"))
            && Path::new(cwd).canonicalize().unwrap() == proj.canonicalize().unwrap(),
        "{}",
        lines[before]
    );
    let log = std::fs::read_to_string(td.path().join("mux.log")).unwrap();
    assert_eq!(log.matches("agent resumed key=").count(), 1, "{log}");
}

/// AC-7.4 (restore side), D-SS-52: a hand-edited note with a bad id is rejected with one
/// warning; the pane is a plain shell and nothing is typed.
#[test]
fn a_hand_edited_bad_id_is_not_resumed() {
    let td = TestDir::new();
    let work = td.scratch();
    let stub = Stub::new(&td);
    let h = start_inproc_state(td.path());
    let mut gui = Ctl::gui(h.socket_path());
    let resume = inkterm_mux_proto::Resume {
        agent: "claude".into(),
        session_id: "x'; touch pwned; '".into(),
        cwd: Some(work.to_string_lossy().into_owned()),
    };
    let key = spawn_with(&mut gui, Some(5), &work, &stub.env(true), Some(resume));
    let mut d = DataClient::subscribe(h.socket_path(), key, 200, 24);
    d.input("echo ALIVE\n");
    assert!(d.pump_until_text("ALIVE"));
    std::thread::sleep(Duration::from_millis(300));
    assert!(stub.lines().is_empty() && !work.join("pwned").exists());
    let log = std::fs::read_to_string(td.path().join("mux.log")).unwrap();
    assert_eq!(log.matches("agent resume rejected: id").count(), 1, "{log}");
}

/// AC-7.8, D-SS-51: without OSC 133 nothing is typed; after the wait the GUI gets the notice,
/// and keys sent meanwhile arrive in order after it.
#[test]
fn no_prompt_mark_means_nothing_typed_a_notice_and_held_keys_in_order() {
    let td = TestDir::new();
    let work = td.scratch();
    let stub = Stub::new(&td);
    let h = start_inproc_state(td.path());
    let mut gui = Ctl::gui(h.socket_path());
    let resume = inkterm_mux_proto::Resume {
        agent: "claude".into(),
        session_id: ID.into(),
        cwd: Some(work.to_string_lossy().into_owned()),
    };
    let started = Instant::now();
    let key = spawn_with(&mut gui, None, &work, &stub.env(false), Some(resume));
    let mut d = DataClient::subscribe(h.socket_path(), key, 200, 24);
    for word in ["one", "two", "three"] {
        d.input(&format!("echo HELD-{word}\n"));
    }
    std::thread::sleep(Duration::from_millis(1000));
    assert!(
        !d.text().contains("HELD-one"),
        "input passed a waiting resume"
    );
    let ev = gui.wait_event(|e| matches!(e, inkterm_mux_proto::PaneEventKind::Notice { .. }));
    assert!(
        matches!(&ev, inkterm_mux_proto::PaneEventKind::Notice { code } if code == ErrCode::NOTICE_RESUME_NO_PROMPT),
        "{ev:?}"
    );
    assert!(started.elapsed() >= Duration::from_secs(5));
    assert!(d.pump_until_text("HELD-three"));
    let text = d.text();
    let pos = |w: &str| text.rfind(&format!("HELD-{w}")).unwrap();
    assert!(
        pos("one") < pos("two") && pos("two") < pos("three"),
        "{text}"
    );
    assert!(stub.lines().is_empty(), "the resume line was typed");
}

/// AC-7.7, D-SS-44, D-SS-45: in every logout order the next start still has the agent's note:
/// (a) freeze, agent ended (its hook clears), server stopped; (b) server stopped while the agent
/// runs; (c) no freeze, agent ended, server stopped with no input or command in between.
#[test]
fn every_logout_order_keeps_the_note_for_the_next_start() {
    let td = TestDir::new();
    let work = td.scratch();
    let stub = Stub::new(&td);
    let env = stub.env(true);

    // (b) and (c) in one run: pane B's agent runs at the stop; pane C's ended without input.
    let h = start_inproc_state(td.path());
    let mut gui = Ctl::gui(h.socket_path());
    let b = spawn_with(&mut gui, None, &work, &env, None);
    let c = spawn_with(&mut gui, None, &work, &env, None);
    put_keys(&mut gui, td.path(), &[b, c]);
    let mut db = DataClient::subscribe(h.socket_path(), b, 200, 24);
    let mut dc = DataClient::subscribe(h.socket_path(), c, 200, 24);
    db.input("claude\n");
    assert!(wait_for(Duration::from_secs(10), || stub.lines().len() == 1));
    dc.input("claude\n");
    assert!(wait_for(Duration::from_secs(10), || stub.ready() == 2));
    let both = || {
        file(td.path()).is_some_and(|f| {
            inkterm_mux::model::agent_of(&f, b).is_some()
                && inkterm_mux::model::agent_of(&f, c).is_some()
        })
    };
    assert!(wait_for(Duration::from_secs(5), both));
    sigterm(stub.pid(1));
    assert!(wait_for(Duration::from_secs(5), || {
        std::fs::read_to_string(td.path().join("mux.log"))
            .is_ok_and(|l| l.matches("agent note key=").count() >= 3)
    }));
    drop((db, dc));
    drop(gui);
    h.shutdown();
    let _ = h.wait();
    assert!(both(), "(b)/(c): {}", file(td.path()).unwrap_or_default());

    // (a): a fresh run, freeze first, then the agent ends, then the server stops.
    std::fs::remove_file(td.path().join("session.json")).unwrap();
    let h = start_inproc_state(td.path());
    let mut gui = Ctl::gui(h.socket_path());
    let a = spawn_with(&mut gui, None, &work, &env, None);
    put_keys(&mut gui, td.path(), &[a]);
    let mut da = DataClient::subscribe(h.socket_path(), a, 200, 24);
    let n = stub.lines().len();
    da.input("claude\n");
    assert!(wait_for(Duration::from_secs(10), || stub.ready() == n + 1));
    assert!(wait_for(Duration::from_secs(5), || file(td.path())
        .is_some_and(|f| inkterm_mux::model::agent_of(&f, a).is_some())));
    assert!(matches!(
        gui.request(|id| Control::ServerFreeze { id }),
        Control::Ok { .. }
    ));
    sigterm(stub.pid(n));
    std::thread::sleep(Duration::from_millis(500));
    drop(da);
    drop(gui);
    h.shutdown();
    let _ = h.wait();
    let f = file(td.path()).unwrap();
    assert!(inkterm_mux::model::agent_of(&f, a).is_some(), "(a): {f}");
}
