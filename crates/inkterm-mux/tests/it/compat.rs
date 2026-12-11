//! Versions after an update (FR-SS-8, WP-SS10): recorded protocol-1 transcripts replay against
//! the current server and parse in the current client (AC-8.1, T-SS-COMPAT); a server of an
//! older protocol is named with its pid, and Restart Sessions stops it so a new one can start
//! (D-SS-39, D-SS-88).
// Test code: a failed expectation is the failure (`clippy.toml` exempts unit tests only).
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::io::{Read as _, Write as _};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::common::*;
use inkterm_mux::client::{ConnectError, Endpoint, StartBudget, connect, stop_old_server};
use inkterm_mux_proto::{Control, Decoder, FrameType, Incoming, decode_control, encode_frame};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/it/fixtures")
        .join(name)
}

fn frame(payload: &[u8]) -> Vec<u8> {
    let mut buf = Vec::new();
    encode_frame(FrameType::Control, payload, &mut buf).unwrap();
    buf
}

/// Raw control payloads until a reply with request `id` (or the end of the stream).
fn read_until(stream: &mut UnixStream, dec: &mut Decoder, id: Option<u64>) -> Vec<Vec<u8>> {
    let mut seen = Vec::new();
    loop {
        while let Ok(Some(f)) = dec.next_frame() {
            let reply_id = match decode_control(&f.payload) {
                Ok(Incoming::Message(m)) => m.id(),
                _ => None,
            };
            let done = id.is_none() || reply_id == id;
            seen.push(f.payload);
            if done
                && !matches!(
                    decode_control(seen.last().unwrap()),
                    Ok(Incoming::Message(
                        Control::PaneEvent { .. } | Control::PaneFacts { .. }
                    ))
                )
            {
                return seen;
            }
        }
        let mut buf = [0u8; 16 * 1024];
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => return seen,
            Ok(n) => dec.push(&buf[..n]),
        }
    }
}

/// AC-8.1, client side: the GUI's requests of protocol 1, frozen as bytes (a `Pane.Spawn`
/// without `resume`, a request kind this build does not know), replay against this server:
/// every request is answered, and none with an error but the unknown kind. The server side of
/// the same session parses in this client (`proto1-server.jsonl`, recorded once with
/// `INKTERM_RECORD_FIXTURES=1`).
#[test]
fn a_recorded_protocol_1_session_replays_against_this_server() {
    let dir = TestDir::new();
    let _server = start_inproc(dir.path());
    let mut stream = UnixStream::connect(dir.sock()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut dec = Decoder::new();
    let mut answers = Vec::new();
    let lines = std::fs::read_to_string(fixture("proto1-gui.jsonl")).unwrap();
    for line in lines.lines().filter(|l| !l.trim().is_empty()) {
        let sent: serde_json::Value = serde_json::from_str(line).unwrap();
        let id = sent["id"].as_u64();
        stream.write_all(&frame(line.as_bytes())).unwrap();
        let got = read_until(&mut stream, &mut dec, id);
        let last = got.last().map(|p| decode_control(p).unwrap());
        match (sent["msg"].as_str().unwrap(), &last) {
            ("Hello", Some(Incoming::Message(Control::Welcome { proto, .. }))) => {
                assert_eq!(*proto, 1);
            }
            ("Some.FutureRequest", Some(Incoming::Message(Control::Err { code, .. }))) => {
                assert_eq!(code, "unsupported", "{line}");
            }
            (_, Some(Incoming::Message(Control::Ok { .. }))) | ("Server.Shutdown", None) => {}
            (msg, other) => panic!("{msg}: {other:?}\n{line}"),
        }
        answers.extend(got);
    }
    // What the server sent after the last reply (pane events), up to its close.
    loop {
        let mut buf = [0u8; 16 * 1024];
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => dec.push(&buf[..n]),
        }
    }
    while let Ok(Some(f)) = dec.next_frame() {
        answers.push(f.payload);
    }
    let recorded = fixture("proto1-server.jsonl");
    if std::env::var_os("INKTERM_RECORD_FIXTURES").is_some() {
        let mut out = String::new();
        for a in &answers {
            out.push_str(std::str::from_utf8(a).unwrap());
            out.push('\n');
        }
        std::fs::write(&recorded, out).unwrap();
    }
    // AC-8.1, server side: every recorded server message parses in this client.
    let text = std::fs::read_to_string(&recorded).expect("proto1-server.jsonl is recorded");
    let mut kinds = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        match decode_control(line.as_bytes()) {
            Ok(Incoming::Message(m)) => kinds.push(
                format!("{m:?}")
                    .split([' ', '{'])
                    .next()
                    .unwrap_or("")
                    .to_owned(),
            ),
            other => panic!("recorded server message does not parse: {other:?}\n{line}"),
        }
    }
    for k in ["Welcome", "Ok", "Err", "Bye"] {
        assert!(
            kinds.iter().any(|x| x == k),
            "no {k} in the recording: {kinds:?}"
        );
    }
}

/// A server message of a newer protocol step (an unknown event type, an unknown field)
/// parses: the event as `Other`, the field ignored (D-SS-17, D-SS-86).
#[test]
fn newer_server_messages_parse_in_this_client() {
    let ev = br#"{"msg":"PaneEvent","key":3,"event":{"type":"SomethingNew","x":1}}"#;
    match decode_control(ev) {
        Ok(Incoming::Message(Control::PaneEvent { key: 3, event })) => {
            assert_eq!(event, inkterm_mux_proto::PaneEventKind::Other);
        }
        other => panic!("{other:?}"),
    }
    let ok = br#"{"msg":"Ok","id":4,"data":{},"later":"field"}"#;
    assert!(matches!(
        decode_control(ok),
        Ok(Incoming::Message(Control::Ok { id: 4, .. }))
    ));
}

/// D-SS-39 / D-SS-88: a running server of an older protocol refuses this build; the client
/// names it with its pid instead of a plain refusal. Restart Sessions stops it (`SIGTERM`), and
/// the next connect starts a server of this build.
#[test]
fn an_older_server_is_named_by_pid_and_restart_replaces_it() {
    let dir = TestDir::new();
    let mut old = ServerProc::start(dir.path(), &[("INKTERM_MUX_TEST_PROTO", "0")]);
    let ep = Endpoint::resolve(
        PathBuf::from(env!("CARGO_BIN_EXE_inkterm-mux")),
        Some(dir.path().to_path_buf()),
    )
    .unwrap();
    let mut budget = StartBudget::default();
    let pid = match connect(&ep, &mut budget, "test") {
        Err(ConnectError::OldServer { pid, proto_max }) => {
            assert_eq!(proto_max, 0);
            pid
        }
        other => panic!("expected OldServer, got {other:?}"),
    };
    let old_pid = old.pid();
    assert_eq!(u32::try_from(pid).unwrap(), old_pid);
    // The refusal ended nothing: the old server still runs.
    assert!(old.child.try_wait().unwrap().is_none());
    // A real server is detached (launchd reaps it); this one is our child, so it is reaped
    // here, or it would stay a zombie that `kill(pid, 0)` still finds.
    let reaped = std::thread::spawn(move || old.wait_exit(patience()).is_some());
    assert!(stop_old_server(pid, patience()));
    assert!(reaped.join().unwrap(), "the old server did not end");
    let w = connect(&ep, &mut budget, "test").expect("a new server");
    assert_eq!(w.welcome.proto, inkterm_mux_proto::PROTO_MAX);
    assert_ne!(w.welcome.server_pid, old_pid);
    kill_pid(w.welcome.server_pid);
    // Never a stray signal: no pid, this process and init are refused.
    assert!(!stop_old_server(0, Duration::ZERO));
    assert!(!stop_old_server(1, Duration::ZERO));
    let me = i32::try_from(std::process::id()).unwrap();
    assert!(!stop_old_server(me, Duration::ZERO));
}

/// Only no argument and `--detach` start a server: `--version` prints the build, anything else
/// prints the usage and exits 2, and neither creates a socket (an argument run by hand never
/// starts a server in the user's directory).
#[test]
fn only_the_server_arguments_start_a_server() {
    let dir = TestDir::new();
    let run = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_inkterm-mux"))
            .args(args)
            .env_clear()
            .env("INKTERM_MUX_DIR", dir.path())
            .output()
            .unwrap()
    };
    let v = run(&["--version"]);
    assert!(v.status.success());
    assert!(String::from_utf8_lossy(&v.stdout).starts_with("inkterm-mux "));
    for bad in [
        &["--help"][..],
        &["--bogus"],
        &["--detach", "x"],
        &["serve"],
    ] {
        let o = run(bad);
        assert_eq!(o.status.code(), Some(2), "{bad:?}");
        assert!(String::from_utf8_lossy(&o.stderr).contains("usage: inkterm-mux"));
    }
    // A non-UTF-8 argument is not "no argument".
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_inkterm-mux"))
        .arg(<std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(b"\xff"))
        .env_clear()
        .env("INKTERM_MUX_DIR", dir.path())
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(!dir.sock().exists(), "a server started");
    assert!(!dir.path().join("mux.lock").exists(), "a server started");
}

/// Restart Sessions signals only an `inkterm-mux`: a pid that went to another program since the
/// refused handshake is left alone.
#[test]
fn restart_never_signals_a_reused_pid() {
    let mut other = std::process::Command::new("/bin/sleep")
        .arg("30")
        .spawn()
        .unwrap();
    let pid = i32::try_from(other.id()).unwrap();
    let gone = inkterm_mux::client::stop_old_server(pid, std::time::Duration::from_millis(200));
    let alive = other.try_wait().unwrap().is_none();
    let _ = other.kill();
    let _ = other.wait();
    assert!(alive, "a foreign process got SIGTERM");
    assert!(gone, "the old server (not this pid's program) is gone");
}
