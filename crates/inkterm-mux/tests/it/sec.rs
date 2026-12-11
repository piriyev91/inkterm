//! T-SS-SEC (WP-SS3 part) and the AC-1.5 guard: modes, directory and peer checks, the `note`
//! client limit, hostile frames, the log, and the dependency / framework guard. The server runs
//! in this process in a private temp directory.
// Test code: a failed expectation is the failure (`clippy.toml` exempts unit tests only).
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use crate::common::*;
use inkterm_mux::dir::{DirError, ensure_dir};
use inkterm_mux::{Config, Start, start, sys};
use inkterm_mux_proto::{ClientKind, Control, ErrCode, Redacted};

fn mode(p: &Path) -> u32 {
    std::fs::metadata(p).expect("metadata").mode() & 0o777
}

#[test]
fn directory_socket_lock_and_log_are_private() {
    // AC-5.1 (the state file comes with WP-SS4). The directory exists with loose modes first.
    let td = TestDir::new();
    std::fs::set_permissions(td.path(), std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let h = start_inproc(td.path());
    let mut ctl = Ctl::gui(h.socket_path());
    ctl.spawn(shell(&td.scratch()), 80, 24);
    assert_eq!(mode(td.path()), 0o700, "directory");
    assert_eq!(mode(&td.sock()), 0o600, "socket");
    assert_eq!(mode(&td.path().join("mux.lock")), 0o600, "lock");
    assert_eq!(mode(&td.path().join("mux.log")), 0o600, "log");
}

#[test]
fn a_symlinked_or_foreign_directory_is_refused() {
    // AC-5.2, directory half.
    let td = TestDir::new();
    let real = td.path().join("real");
    std::fs::create_dir(&real).expect("mkdir");
    let link = td.path().join("link");
    symlink(&real, &link).expect("symlink");
    assert!(matches!(
        ensure_dir(&link, sys::own_uid()),
        Err(DirError::UnsafeDir(_))
    ));
    let err = start(Config {
        dir: link,
        allowed_uid: sys::own_uid(),
        idle_grace: inkterm_mux::server::DEFAULT_IDLE_GRACE,
        log_path: None,
        spawner: None,
        state: None,
    });
    assert!(
        matches!(err, Err(DirError::UnsafeDir(_))),
        "a server started in a symlinked directory"
    );
    // The uid is injected: a directory owned by someone else.
    assert!(matches!(
        ensure_dir(&real, sys::own_uid() + 1),
        Err(DirError::UnsafeDir(_))
    ));
    // A regular file in the directory's place.
    let file = td.path().join("file");
    std::fs::write(&file, b"x").expect("write");
    assert!(ensure_dir(&file, sys::own_uid()).is_err());
}

#[test]
fn a_peer_with_another_uid_is_closed_without_an_answer() {
    // AC-5.2, peer half: the allowed uid is injected, so this process is the "other" user.
    let td = TestDir::new();
    let h = match start(Config {
        dir: td.path().to_path_buf(),
        allowed_uid: sys::own_uid() + 1,
        idle_grace: inkterm_mux::server::DEFAULT_IDLE_GRACE,
        log_path: None,
        spawner: None,
        state: None,
    })
    .expect("start")
    {
        Start::Started(h) => h,
        Start::Running => panic!("running"),
    };
    let mut c = Ctl::connect(h.socket_path());
    let _ = c.try_send(&Control::Hello {
        proto_min: 1,
        proto_max: 1,
        build: "x".into(),
        kind: ClientKind::Gui,
    });
    assert!(c.recv().is_none(), "a foreign peer got an answer");
}

#[test]
fn a_new_pane_token_is_random_and_a_note_client_may_send_agent_note_only() {
    // FR-SS-5: the token is in the pane's environment; a `note` client is limited to
    // `Agent.Note` (an interface limit, D-SS-26); a wrong token is rejected (AC-5.3, token part).
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc(td.path());
    let mut gui = Ctl::gui(h.socket_path());
    let key = gui.spawn(shell(&work), 200, 24);
    let mut data = DataClient::subscribe(h.socket_path(), key, 200, 24);
    data.input("echo TOK=$INKTERM_PANE_TOKEN END\n");
    assert!(data.pump_until(|c| {
        c.text()
            .lines()
            .any(|l| l.starts_with("TOK=") && l.contains(" END"))
    }));
    let token = data
        .text()
        .lines()
        .find_map(|l| {
            l.strip_prefix("TOK=")
                .and_then(|r| r.split_whitespace().next().map(str::to_owned))
        })
        .expect("token");
    assert_eq!(token.len(), 32);
    let key2 = gui.spawn(shell(&work), 200, 24);
    let mut d2 = DataClient::subscribe(h.socket_path(), key2, 200, 24);
    d2.input("echo TOK=$INKTERM_PANE_TOKEN END\n");
    assert!(d2.pump_until(|c| {
        c.text()
            .lines()
            .any(|l| l.starts_with("TOK=") && l.contains(" END"))
    }));
    let token2 = d2
        .text()
        .lines()
        .find_map(|l| {
            l.strip_prefix("TOK=")
                .and_then(|r| r.split_whitespace().next().map(str::to_owned))
        })
        .expect("token");
    assert_ne!(token, token2, "two panes share a token");

    let folder = work.to_string_lossy().into_owned();
    let note = |c: &mut Ctl, pane: u64, token: &str| {
        c.request(|id| Control::AgentNote {
            id,
            pane,
            token: Redacted::new(token.to_owned()),
            agent: "claude".into(),
            event: "SessionStart".into(),
            session_id: Some("0123abcd-0000-4000-8000-00000000beef".into()),
            cwd: Some(folder.clone()),
        })
    };
    let (mut n, _) = Ctl::welcome(h.socket_path(), ClientKind::Note);
    // The right token is accepted (WP-SS9a); wrong tokens, the other pane's token and an
    // unknown pane are rejected.
    assert!(matches!(note(&mut n, key, &token), Control::Ok { .. }));
    assert!(
        matches!(note(&mut n, key, "0".repeat(32).as_str()), Control::Err { ref code, .. } if code == ErrCode::BAD_REQUEST)
    );
    assert!(
        matches!(note(&mut n, key, &token2), Control::Err { ref code, .. } if code == ErrCode::BAD_REQUEST)
    );
    assert!(
        matches!(note(&mut n, 999, &token), Control::Err { ref code, .. } if code == ErrCode::BAD_REQUEST)
    );
    // Anything else from a note client is refused and ends its connection.
    let reply = n.request(|id| Control::PaneKill {
        id,
        keys: vec![key],
    });
    assert!(
        matches!(reply, Control::Err { ref code, .. } if code == ErrCode::BAD_REQUEST),
        "{reply:?}"
    );
    assert!(
        n.recv().is_none(),
        "a note client sent a forbidden request and stayed connected"
    );
    let (mut n2, _) = Ctl::welcome(h.socket_path(), ClientKind::Note);
    let reply = n2.request(|id| Control::PaneSpawn {
        id,
        key: None,
        options: shell(&work),
        env: inkterm_mux_proto::Env::default(),
        config: serde_json::Value::Null,
        size: inkterm_mux_proto::Size { cols: 80, rows: 24 },
        resume: None,
    });
    assert!(matches!(reply, Control::Err { ref code, .. } if code == ErrCode::BAD_REQUEST));
    // The pane was not killed by the note client, and a GUI may not send notes.
    assert!(h.pane(key).is_some());
    let from_gui = note(&mut gui, key, &token);
    assert!(
        matches!(from_gui, Control::Err { ref code, .. } if code == ErrCode::BAD_REQUEST),
        "{from_gui:?}"
    );
}

#[test]
fn hostile_frames_close_only_their_own_connection() {
    // AC-3.1 on the server side: an oversized, unknown-typed or malformed frame ends that
    // connection and nobody else's; an unknown message kind is answered, never fatal.
    let td = TestDir::new();
    let h = start_inproc(td.path());
    let mut good = Ctl::gui(h.socket_path());

    let mut oversized = Ctl::connect(h.socket_path());
    // A control frame that declares 5 MiB, no body follows: refused from the header alone.
    oversized.send_raw(&[0x00, 0x50, 0x00, 0x00, 0x01]);
    assert!(oversized.recv().is_none());

    let mut unknown_type = Ctl::connect(h.socket_path());
    unknown_type.send_raw(&[0, 0, 0, 2, 0x7F, 0]);
    assert!(unknown_type.recv().is_none());

    let mut zero = Ctl::connect(h.socket_path());
    zero.send_raw(&[0, 0, 0, 0]);
    assert!(zero.recv().is_none());

    let mut bad_json = Ctl::connect(h.socket_path());
    let mut frame = Vec::new();
    frame.extend_from_slice(&6u32.to_be_bytes());
    frame.push(1);
    frame.extend_from_slice(b"{nope");
    bad_json.send_raw(&frame);
    assert!(bad_json.recv().is_none());

    let mut midway = Ctl::welcome(h.socket_path(), ClientKind::Note).0;
    // After the Hello a known message with nonsense fields closes this connection too.
    let mut frame = Vec::new();
    let body = br#"{"msg":"Pane.Kill","id":1,"keys":"not a list"}"#;
    frame.extend_from_slice(&u32::try_from(body.len() + 1).expect("len").to_be_bytes());
    frame.push(1);
    frame.extend_from_slice(body);
    midway.send_raw(&frame);
    assert!(midway.recv().is_none());

    // An unknown kind is answered and the connection stays.
    let mut unknown_kind = Ctl::welcome(h.socket_path(), ClientKind::Note).0;
    let body = br#"{"msg":"Future.Thing","id":77}"#;
    let mut frame = Vec::new();
    frame.extend_from_slice(&u32::try_from(body.len() + 1).expect("len").to_be_bytes());
    frame.push(1);
    frame.extend_from_slice(body);
    unknown_kind.send_raw(&frame);
    assert!(
        matches!(unknown_kind.recv(), Some(Control::Err { id: 77, ref code }) if code == "unsupported")
    );

    // The first, well-behaved client was never disturbed (it is still the GUI: no Bye).
    let key = good.spawn(shell(&td.scratch()), 80, 24);
    assert_eq!(key, 1);
}

#[test]
fn an_attach_hello_is_refused_and_a_silent_connection_is_dropped() {
    let td = TestDir::new();
    let h = start_inproc(td.path());
    let mut c = Ctl::connect(h.socket_path());
    match c.hello(ClientKind::Attach) {
        Control::Refuse { reason, .. } => assert_eq!(reason, "attach_unsupported"),
        other => panic!("{other:?}"),
    }
    assert!(c.recv().is_none());
    // Connects and says nothing: closed after the handshake time (2 s), the server is fine.
    let mut silent = UnixStream::connect(h.socket_path()).expect("connect");
    silent
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("timeout");
    let t = Instant::now();
    let mut buf = [0u8; 1];
    assert!(matches!(silent.read(&mut buf), Ok(0) | Err(_)));
    assert!(t.elapsed() < Duration::from_secs(6));
    let _alive = Ctl::welcome(h.socket_path(), ClientKind::Gui);
}

#[test]
fn the_log_holds_outcomes_only_never_a_token_or_typed_text() {
    // AC-5.5 (state file part comes with WP-SS4).
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc(td.path());
    let mut ctl = Ctl::gui(h.socket_path());
    let key = ctl.spawn(shell(&work), 200, 24);
    let mut d = DataClient::subscribe(h.socket_path(), key, 200, 24);
    d.input("echo TOK=$INKTERM_PANE_TOKEN END; echo typed-secret-phrase-7731\n");
    assert!(d.pump_until(|c| {
        c.text()
            .lines()
            .any(|l| l.starts_with("TOK=") && l.contains(" END"))
    }));
    let token = d
        .text()
        .lines()
        .find_map(|l| {
            l.strip_prefix("TOK=")
                .and_then(|r| r.split_whitespace().next().map(str::to_owned))
        })
        .expect("token");
    let _ = ctl.request(|id| Control::PaneKill {
        id,
        keys: vec![key],
    });
    drop(d);
    drop(ctl);
    let log = std::fs::read_to_string(td.path().join("mux.log")).expect("log");
    assert!(log.contains("pane spawned key=1"), "{log}");
    assert!(log.contains("client welcomed"), "{log}");
    assert!(!log.contains(&token), "the token is in the log");
    assert!(
        !log.contains("typed-secret-phrase-7731"),
        "typed text is in the log"
    );
    assert!(!log.contains("INKTERM_PANE_TOKEN"));
}

/// `cargo tree`, or `None` (with a message) when cargo cannot resolve offline, e.g. an isolated
/// run whose `HOME` hides the real cargo home. `CARGO_HOME` is taken from the environment, else
/// from the build-time one, else `<build-time HOME>/.cargo`.
fn cargo_tree() -> Option<String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let mut cmd = Command::new(cargo);
    if std::env::var_os("CARGO_HOME").is_none() {
        if let Some(home) = option_env!("CARGO_HOME") {
            cmd.env("CARGO_HOME", home);
        } else if let Some(home) = option_env!("HOME") {
            cmd.env("CARGO_HOME", Path::new(home).join(".cargo"));
        }
    }
    let out = cmd
        .args([
            "tree",
            "-p",
            "inkterm-mux",
            "--offline",
            "--locked",
            "-e",
            "normal,build,dev",
            "--prefix",
            "none",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo tree");
    if !out.status.success() {
        eprintln!(
            "SKIPPED: cargo cannot resolve offline here (isolated cargo home?): {}",
            String::from_utf8_lossy(&out.stderr)
        );
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[test]
fn the_dependency_tree_has_no_gui_stack() {
    // AC-1.5, first half: no winit, wgpu or AppKit crate anywhere in the tree (D-SS-1).
    let Some(tree) = cargo_tree() else { return };
    for forbidden in [
        "winit",
        "wgpu",
        "objc2-app-kit",
        "objc2",
        "muda",
        "metal",
        "cosmic-text",
        "tiny-skia",
        "arboard",
    ] {
        assert!(
            !tree
                .lines()
                .any(|l| l.split_whitespace().next() == Some(forbidden)),
            "{forbidden} is in the dependency tree of inkterm-mux:\n{tree}"
        );
    }
    assert!(
        tree.lines().any(|l| l.starts_with("inkterm-term ")),
        "the tree did not list inkterm-term:\n{tree}"
    );
}

#[test]
fn the_binary_links_no_appkit_metal_or_webkit_framework() {
    // AC-1.5, second half: `otool -L` of the built binary.
    let otool = Path::new("/usr/bin/otool");
    if !otool.exists() {
        eprintln!("otool not found: skipped");
        return;
    }
    let out = Command::new(otool)
        .arg("-L")
        .arg(env!("CARGO_BIN_EXE_inkterm-mux"))
        .output()
        .expect("otool");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    for forbidden in [
        "AppKit",
        "Metal",
        "WebKit",
        "QuartzCore",
        "SwiftUI",
        "Cocoa",
    ] {
        assert!(!text.contains(forbidden), "{forbidden} is linked:\n{text}");
    }
    assert!(
        text.contains("libSystem"),
        "unexpected otool output:\n{text}"
    );
}

#[test]
fn unsafe_code_is_confined_to_sys() {
    // D-SS-30: no `unsafe` outside src/sys.rs (the crate root also denies it).
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for entry in std::fs::read_dir(&src).expect("src") {
        let path = entry.expect("entry").path();
        if path.extension().is_none_or(|e| e != "rs")
            || path.file_name().is_some_and(|n| n == "sys.rs")
        {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("read");
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            assert!(
                !code.contains("unsafe ") && !code.contains("unsafe{"),
                "{}:{} uses unsafe",
                path.display(),
                n + 1
            );
        }
    }
}

#[test]
fn the_source_has_no_network_socket_and_never_answers_an_osc52_read() {
    // D-SS-25 (no AF_INET / AF_INET6) and D-SS-73 gap 6 (never `answer_clipboard_load`), as a
    // cheap source guard next to the behaviour test in `inproc.rs`.
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for entry in std::fs::read_dir(&src).expect("src") {
        let path = entry.expect("entry").path();
        if path.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("read");
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            for banned in [
                "TcpListener",
                "TcpStream",
                "UdpSocket",
                "AF_INET",
                "answer_clipboard_load(",
            ] {
                assert!(
                    !code.contains(banned),
                    "{}:{} uses {banned}",
                    path.display(),
                    n + 1
                );
            }
        }
    }
}

#[test]
fn the_server_end_of_a_data_connection_hangs_up_when_the_pane_is_unknown() {
    let td = TestDir::new();
    let h = start_inproc(td.path());
    let mut c = DataClient::subscribe(h.socket_path(), 4242, 80, 24);
    assert!(
        c.next_frame().is_none(),
        "a subscription to a pane that does not exist got data"
    );
    // A data frame sent as the very first frame of a connection that is not Subscribe or Hello.
    let mut raw = UnixStream::connect(h.socket_path()).expect("connect");
    raw.write_all(&[0, 0, 0, 1, 0x06]).expect("write");
    let mut buf = [0u8; 1];
    assert!(matches!(raw.read(&mut buf), Ok(0) | Err(_)));
}

/// D-SS-27: the server owns `INKTERM_PANE_ID`, `INKTERM_PANE_TOKEN` and `INKTERM_MUX_SOCKET`
/// also when a client puts them inside `options.env` (a profile's env).
#[test]
fn the_server_owned_variables_win_over_options_env() {
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc(td.path());
    let mut gui = Ctl::gui(h.socket_path());
    let mut opts = shell(&work);
    opts["env"] = serde_json::json!([
        ["INKTERM_PANE_ID", "999"],
        ["INKTERM_PANE_TOKEN", "00000000000000000000000000000000"],
        ["INKTERM_MUX_SOCKET", "/tmp/elsewhere.sock"],
        ["KEEP_ME", "yes"]
    ]);
    let key = gui.spawn(opts, 200, 24);
    let mut data = DataClient::subscribe(h.socket_path(), key, 200, 24);
    data.input("echo V=$INKTERM_PANE_ID:$INKTERM_PANE_TOKEN:$INKTERM_MUX_SOCKET:$KEEP_ME END\n");
    assert!(data.pump_until(|c| {
        c.text()
            .lines()
            .any(|l| l.starts_with("V=") && l.contains(" END"))
    }));
    let line = data
        .text()
        .lines()
        .find(|l| l.starts_with("V=") && l.contains(" END"))
        .unwrap()
        .trim_end()
        .to_owned();
    let v: Vec<&str> = line["V=".len()..line.len() - " END".len()]
        .split(':')
        .collect();
    assert_eq!(v[0], key.to_string(), "{line}");
    assert_ne!(v[1], "00000000000000000000000000000000", "{line}");
    assert_eq!(v[2], h.socket_path().to_str().unwrap(), "{line}");
    assert_eq!(v[3], "yes", "{line}");
}
