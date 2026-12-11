//! Remote panes (WP-SS5b) against an in-process server on real PTYs and real sockets: the GUI's
//! mirror gets the child's output, sends input, focus reports, resizes and configuration, sees
//! the exit, and `Pane.Kill` / detach behave as the close paths need.
// Test code: a failed expectation is the failure (`clippy.toml` exempts unit tests only).
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::os::unix::net::UnixStream;
use std::sync::Arc;

use crate::common::*;
use inkterm_mux::client::{ControlClient, handshake};
use inkterm_mux::remote::{INPUT_QUEUE_CAP, Remote};
use inkterm_mux_proto::{ClientKind, Control};
use inkterm_term::{PtyOptions, TermEvent, TermSize, Terminal, TerminalConfig};
use serde_json::json;

fn remote(sock: &std::path::Path) -> Arc<Remote> {
    let w = handshake(UnixStream::connect(sock).unwrap(), "test", ClientKind::Gui).unwrap();
    let control = Arc::new(ControlClient::new(w, |_| {}).unwrap());
    Remote::new(control, sock.to_path_buf())
}

fn sh_options(script: &str, cwd: &std::path::Path) -> PtyOptions {
    PtyOptions {
        command: Some(vec!["/bin/sh".into(), "-c".into(), script.into()]),
        cwd: Some(cwd.to_path_buf()),
        ..PtyOptions::default()
    }
}

fn shows(t: &Terminal, needle: &str) -> bool {
    wait_for(patience(), || rows_text(t).contains(needle))
}

/// The `ChildExit` the mirror posts; `Err` if none came.
fn exit_of(t: &Terminal) -> Result<Option<i32>, &'static str> {
    let mut code = None;
    wait_for(patience(), || {
        for e in t.take_events() {
            if let TermEvent::ChildExit(c) = e {
                code = Some(c);
            }
        }
        code.is_some()
    });
    code.ok_or("no ChildExit")
}

#[test]
fn a_remote_pane_shows_output_takes_input_and_reports_the_exit() {
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc(td.path());
    let r = remote(h.socket_path());
    let (t, pane) = r
        .spawn(
            TermSize::new(24, 80),
            TerminalConfig::default(),
            &sh_options("echo READY; read line; echo got-$line; exit 3", &work),
            || {},
        )
        .expect("spawn");
    assert!(shows(&t, "READY"), "{}", rows_text(&t));
    t.write_input(b"abc\n").unwrap();
    assert!(shows(&t, "got-abc"), "{}", rows_text(&t));
    assert_eq!(exit_of(&t), Ok(Some(3)));
    assert!(!t.is_alive());
    // The exited pane stays in the server until the GUI kills it (D-SS-74.18).
    assert!(h.pane(pane.key()).is_some());
    pane.kill();
    assert!(wait_for(patience(), || h.pane(pane.key()).is_none()));
}

#[test]
fn focus_reports_and_resizes_reach_the_child() {
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc(td.path());
    let r = remote(h.socket_path());
    let (t, pane) = r
        .spawn(
            TermSize::new(24, 80),
            TerminalConfig::default(),
            &sh_options(
                "printf '\\033[?1004h'; echo ARMED; while read l; do stty size; done",
                &work,
            ),
            || {},
        )
        .expect("spawn");
    assert!(shows(&t, "ARMED"));
    t.focus_changed(true);
    // The server writes CSI I into the PTY; the line discipline echoes it back as ^[[I.
    assert!(shows(&t, "^[[I"), "{}", rows_text(&t));
    t.resize(TermSize::new(30, 100));
    assert_eq!(
        (t.size().rows, t.size().cols),
        (30, 100),
        "the mirror reflows at once"
    );
    t.write_input(b"\n").unwrap();
    assert!(shows(&t, "30 100"), "{}", rows_text(&t));
    let server = h.pane(pane.key()).unwrap();
    assert_eq!(
        (server.terminal().size().rows, server.terminal().size().cols),
        (30, 100)
    );
    pane.kill();
}

/// Input over the 16 MiB queue is refused whole (D-SS-74); the GUI shows the banner.
#[test]
fn a_paste_that_would_overflow_the_input_queue_is_refused_whole() {
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc(td.path());
    let r = remote(h.socket_path());
    // A child that never reads its input, so nothing drains past the server's own queue.
    let (t, pane) = r
        .spawn(
            TermSize::new(24, 80),
            TerminalConfig::default(),
            &sh_options("echo HUNG; sleep 600", &work),
            || {},
        )
        .expect("spawn");
    assert!(shows(&t, "HUNG"));
    assert!(t.write_input(&vec![b'x'; INPUT_QUEUE_CAP + 1]).is_err());
    pane.kill();
}

/// Dropping the GUI's handle detaches: the pane keeps running, and a new mirror attached to the
/// same key sees what it printed meanwhile.
#[test]
fn a_dropped_handle_detaches_and_a_new_mirror_finds_the_pane() {
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc(td.path());
    let r = remote(h.socket_path());
    let (t, pane) = r
        .spawn(
            TermSize::new(24, 80),
            TerminalConfig::default(),
            &sh_options("echo FIRST; read l; echo SECOND-$l; sleep 600", &work),
            || {},
        )
        .expect("spawn");
    assert!(shows(&t, "FIRST"));
    let key = pane.key();
    drop(pane);
    drop(t);
    assert!(h.pane(key).is_some());
    let (t2, pane2) = r
        .attach(key, TermSize::new(24, 80), TerminalConfig::default(), || {})
        .expect("attach");
    assert!(shows(&t2, "FIRST"), "{}", rows_text(&t2));
    t2.write_input(b"again\n").unwrap();
    assert!(shows(&t2, "SECOND-again"), "{}", rows_text(&t2));
    pane2.kill();
}

/// D-SS-12 (WP-SS6b): a prepared mirror opens no data connection and shows nothing until it
/// subscribes; input typed before then waits in its queue; the subscribe replays what the pane
/// wrote meanwhile.
#[test]
fn a_prepared_mirror_subscribes_only_when_asked() {
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc(td.path());
    let r = remote(h.socket_path());
    let (t, pane) = r
        .spawn(
            TermSize::new(24, 80),
            TerminalConfig::default(),
            &sh_options("echo EARLY; read l; echo LATE-$l; sleep 600", &work),
            || {},
        )
        .expect("spawn");
    assert!(shows(&t, "EARLY"));
    let key = pane.key();
    drop(pane);
    drop(t);
    // A process-wide counter: other tests subscribe too, so only its growth is checked.
    let before = inkterm_mux::remote::mirrors_subscribed();
    let (t2, pane2) = r.prepare(key, TermSize::new(24, 80), TerminalConfig::default(), || {});
    assert!(!pane2.is_subscribed());
    t2.write_input(b"queued\n").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(!rows_text(&t2).contains("EARLY"), "{}", rows_text(&t2));
    assert!(pane2.subscribe(TermSize::new(24, 80)).unwrap());
    assert!(pane2.is_subscribed());
    assert!(
        !pane2.subscribe(TermSize::new(24, 80)).unwrap(),
        "only once"
    );
    assert!(shows(&t2, "EARLY"), "{}", rows_text(&t2));
    assert!(shows(&t2, "LATE-queued"), "{}", rows_text(&t2));
    assert!(inkterm_mux::remote::mirrors_subscribed() > before);
    pane2.kill();
}

/// `Pane.Config` (deferred from WP-SS3): answered for a live pane, refused for an unknown one
/// or a malformed configuration.
#[test]
fn pane_config_is_applied_or_refused() {
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc(td.path());
    let mut ctl = Ctl::gui(h.socket_path());
    let key = ctl.spawn(shell(&work), 80, 24);
    let ask = |ctl: &mut Ctl, key: u64, config: serde_json::Value| {
        ctl.request(|id| Control::PaneConfig { id, key, config })
    };
    assert!(matches!(
        ask(&mut ctl, key, json!({ "scrollback": 50 })),
        Control::Ok { .. }
    ));
    assert!(matches!(
        ask(&mut ctl, 999, json!({})),
        Control::Err { code, .. } if code == "no_such_pane"
    ));
    assert!(matches!(
        ask(&mut ctl, key, json!({ "scrollback": "lots" })),
        Control::Err { code, .. } if code == "bad_request"
    ));
}

/// A server whose socket file was removed (temp-dir clean-up) still stops on `SIGTERM`: its
/// accept loop is polled, not only woken by a connect to the socket (found by the WP-SS5b
/// e2e runs, where such servers stayed behind).
#[test]
fn a_server_without_its_socket_file_still_stops() {
    let td = TestDir::new();
    let h = start_inproc(td.path());
    std::fs::remove_file(h.socket_path()).unwrap();
    h.shutdown();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(h.wait()).unwrap());
    assert!(
        rx.recv_timeout(std::time::Duration::from_secs(5)).is_ok(),
        "the server never stopped"
    );
}

/// WP-SS5c (D-SS-79, AC-3.4 through the client): a live drag of an idle pane is coalesced and
/// every answer is confirmed by the grid digest, so it ends at the last size without a resync,
/// with the server's grid equal to the mirror's.
#[test]
fn a_drag_ends_at_the_last_size_without_a_resync() {
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc(td.path());
    let r = remote(h.socket_path());
    let (t, pane) = r
        .spawn(
            TermSize::new(24, 80),
            TerminalConfig::default(),
            &sh_options(
                "i=0; while [ $i -lt 40 ]; do echo line-$i-of-a-text-long-enough-to-wrap-when-the-window-gets-narrow; i=$((i+1)); done; echo DONE; sleep 600",
                &work,
            ),
            || {},
        )
        .expect("spawn");
    assert!(shows(&t, "DONE"));
    for cols in (40..=100).chain((60..100).rev()) {
        t.resize(TermSize::new(24, cols));
    }
    let server = h.pane(pane.key()).unwrap();
    assert!(wait_for(patience(), || {
        let s = server.terminal().size();
        (s.cols, s.rows) == (60, 24)
    }));
    // The last `Sized` is read and checked.
    assert!(wait_for(patience(), || t.grid_digest()
        == server.terminal().grid_digest()));
    assert_eq!(pane.resyncs(), 0, "a resync during an idle drag");
    pane.kill();
}
