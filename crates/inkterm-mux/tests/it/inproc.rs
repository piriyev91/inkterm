//! Server tests with the server in this process: real PTYs and real Unix sockets, but the
//! server's engine can be read directly. Covers the PTY output tap (AC-3.2), backpressure
//! (AC-3.3), in-stream resize, input and fault injection (AC-3.7).
// Test code: a failed expectation is the failure (`clippy.toml` exempts unit tests only).
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::common::*;
use inkterm_mux::{Config, Start, start, sys};
use inkterm_mux_proto::{Control, DataFrame, PaneEventKind, Px, Resize};
use inkterm_term::Terminal;
use serde_json::json;

/// AC-3.2: attach during a flood. Many clients attach at different moments while a numbered
/// stream is being produced; once the stream ends every mirror equals the server's engine, so no
/// byte was lost or doubled around the attach point (the output tap and `replay_with` register a
/// subscriber at the exact position).
#[test]
fn attaching_during_a_flood_loses_and_doubles_no_byte() {
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc(td.path());
    let mut ctl = Ctl::gui(h.socket_path());
    // Scrollback larger than the output, so every number stays visible to the comparison.
    let script = "i=1; while [ $i -le 30000 ]; do echo $i; i=$((i+1)); done; echo FLOOD-END";
    let key = ctl.spawn_cfg(sh(script, &work), json!({ "scrollback": 100_000 }), 20, 10);

    let sock = h.socket_path().to_path_buf();
    let mut threads = Vec::new();
    for n in 0..14u64 {
        let sock = sock.clone();
        threads.push(std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(12 * n));
            let mut c = DataClient::subscribe_scrollback(&sock, key, 20, 10, 100_000);
            c.pump_until_exit();
            let attached_mid_flood =
                !String::from_utf8_lossy(&c.image).contains("FLOOD-END") && c.image.len() > 1500;
            (c.text(), attached_mid_flood, c.resyncs)
        }));
    }
    let results: Vec<_> = threads
        .into_iter()
        .map(|t| t.join().expect("client thread"))
        .collect();
    let pane = h.pane(key).expect("the pane is held after its exit");
    let server_text = rows_text(pane.terminal());
    assert!(server_text.contains("FLOOD-END"));
    let numbers: Vec<&str> = server_text
        .lines()
        .filter(|l| l.trim().parse::<u32>().is_ok())
        .collect();
    assert_eq!(numbers.len(), 30000, "the server lost output");
    for (i, (text, _, _)) in results.iter().enumerate() {
        assert!(
            text == &server_text,
            "client {i} differs from the server engine: {}",
            first_diff(text, &server_text)
        );
    }
    let mid = results.iter().filter(|r| r.1).count();
    assert!(
        mid >= 3,
        "only {mid} clients attached during the flood; the test did not exercise the attach point"
    );
}

/// AC-3.3 (scaled to 12.8 MB / a few seconds from 100 MB / 10 s): a client that stops reading does
/// not slow the PTY down, and after it reads again it ends on the final screen after a resync.
#[test]
fn a_client_that_stops_reading_never_slows_the_pty_and_resyncs_once_it_reads() {
    backpressure_case(1_800_000, Duration::ZERO);
}

/// AC-3.3 at full scale: 100 MB, the client silent for at least 10 s. Run once, in release:
/// `cargo test --release -p inkterm-mux --test inproc -- --ignored --nocapture ac_3_3`.
#[test]
#[ignore = "full scale (100 MB, 10 s); run in release, see the doc comment"]
fn ac_3_3_full_scale() {
    backpressure_case(9_000_000, Duration::from_secs(10));
}

fn backpressure_case(lines: u32, stall_min: Duration) {
    let td = TestDir::new();
    let work = td.scratch();
    let big = work.join("big.txt");
    {
        let out = std::process::Command::new("/usr/bin/seq")
            .args(["1", &lines.to_string()])
            .output()
            .expect("seq");
        std::fs::write(&big, out.stdout).expect("write big file");
    }
    let size = std::fs::metadata(&big).expect("meta").len();
    let h = start_inproc(td.path());
    let mut ctl = Ctl::gui(h.socket_path());
    let script = |done: &str| {
        format!(
            "cat '{}'; echo FINAL-LINE; touch '{}'",
            big.display(),
            work.join(done).display()
        )
    };

    // Baseline: the same cat with nobody subscribed.
    let t0 = Instant::now();
    ctl.spawn(sh(&script("done0"), &work), 80, 24);
    assert!(
        wait_for(Duration::from_secs(300), || work.join("done0").exists()),
        "baseline never finished"
    );
    let baseline = t0.elapsed();

    // The client subscribes and then does not read a single byte for `stall_min` and until the
    // cat is over.
    let key = ctl.spawn(sh(&script("done1"), &work), 80, 24);
    let mut stalled = DataClient::subscribe(h.socket_path(), key, 80, 24);
    let t1 = Instant::now();
    assert!(
        wait_for(Duration::from_secs(300), || work.join("done1").exists()),
        "the stalled client blocked the PTY"
    );
    let with_client = t1.elapsed();
    eprintln!(
        "AC-3.3: {size} bytes, cat {baseline:?} without a client, {with_client:?} with a stalled one"
    );
    // The timing claim (the stalled client costs the PTY nothing) is gated in WP-SS11 on a quiet
    // machine; here only a warning, because a loaded machine makes it meaningless. The hard
    // assertions below are about correctness.
    if with_client > baseline * 2 + Duration::from_secs(3) {
        eprintln!("WARN: cat took {with_client:?} with a stalled client, {baseline:?} without");
    }
    std::thread::sleep(stall_min.saturating_sub(t1.elapsed()));
    eprintln!("AC-3.3: client silent for {:?}", t1.elapsed());
    eprintln!("AC-3.3: file {size} bytes");

    // Now it reads: the stream ends on the final screen, after at least one resync.
    stalled.pump_until_exit();
    eprintln!("AC-3.3: resyncs seen by the client: {}", stalled.resyncs);
    assert!(
        stalled.resyncs >= 1,
        "a dropped queue must be followed by a resync"
    );
    let server_text = rows_text(h.pane(key).expect("pane").terminal());
    assert!(server_text.contains("FINAL-LINE"));
    assert!(
        stalled.text() == server_text,
        "the mirror does not show the final screen"
    );
}

/// The resync limit holds on a real connection: a client that keeps asking is answered at most
/// four times in a second.
#[test]
fn resync_requests_are_answered_at_most_four_times_a_second() {
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc(td.path());
    let mut ctl = Ctl::gui(h.socket_path());
    let key = ctl.spawn(shell(&work), 80, 24);
    let mut c = DataClient::subscribe(h.socket_path(), key, 80, 24);
    assert!(c.pump_until(|c| c.live));
    let t = Instant::now();
    let mut writer = c.stream.try_clone().expect("clone");
    let asker = std::thread::spawn(move || {
        let mut buf = Vec::new();
        DataFrame::Resync
            .to_frame()
            .expect("frame")
            .encode(&mut buf)
            .expect("encode");
        for _ in 0..40 {
            if writer.write_all(&buf).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    // Count what arrives in the first second after the first request.
    let mut counted = 0;
    while t.elapsed() < Duration::from_millis(900) {
        if let Ok(Some(frame)) = c.next_frame_within(Duration::from_millis(100))
            && let DataFrame::Sized(s) = c.apply(&frame)
            && s.resync
        {
            counted += 1;
        }
    }
    asker.join().expect("asker");
    assert!(counted >= 1, "no resync at all");
    assert!(
        counted <= 4,
        "{counted} resyncs in under a second (limit 4 per second)"
    );
}

/// In-stream resize: the server resizes the PTY and its engine at one stream position and says
/// so with `Sized`; the child sees the new size.
#[test]
fn a_resize_reaches_the_pty_and_the_stream_in_order() {
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc(td.path());
    let mut ctl = Ctl::gui(h.socket_path());
    let key = ctl.spawn(shell(&work), 80, 24);
    let mut c = DataClient::subscribe(h.socket_path(), key, 80, 24);
    c.input("echo BEFORE\n");
    assert!(c.pump_until_text("BEFORE"));
    c.send(&DataFrame::Resize(Resize {
        cols: 40,
        rows: 10,
        px: Some(Px { w: 400, h: 200 }),
    }));
    assert!(c.pump_until(|c| {
        c.mirror
            .as_ref()
            .is_some_and(|m| m.size().cols == 40 && m.size().rows == 10)
    }));
    c.input("stty size\n");
    assert!(
        c.pump_until_text("10 40"),
        "the child did not see the new size:\n{}",
        c.text()
    );
    // Nonsense sizes are ignored and do not close the connection.
    c.send(&DataFrame::Resize(Resize {
        cols: 0,
        rows: 5,
        px: None,
    }));
    c.send(&DataFrame::Resize(Resize {
        cols: 60000,
        rows: 5,
        px: None,
    }));
    c.input("echo STILL-HERE\n");
    assert!(c.pump_until_text("STILL-HERE"));
    let pane = h.pane(key).expect("pane");
    assert_eq!(
        (pane.terminal().size().cols, pane.terminal().size().rows),
        (40, 10)
    );
}

/// Many random resizes while output flows (the server half of AC-3.4): after the output ends the
/// mirror equals the server engine, whether it got `Sized` in the stream or a resync.
#[test]
fn random_resizes_during_output_end_in_the_same_state() {
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc(td.path());
    let mut ctl = Ctl::gui(h.socket_path());
    let script = "i=1; while [ $i -le 12000 ]; do echo line-$i-abcdefghijklmnopqrstuvwxyz; i=$((i+1)); done; echo ALL-DONE";
    let key = ctl.spawn_cfg(sh(script, &work), json!({ "scrollback": 50_000 }), 60, 20);
    let mut c = DataClient::subscribe_scrollback(h.socket_path(), key, 60, 20, 50_000);
    let mut writer = c.stream.try_clone().expect("clone");
    let resizer = std::thread::spawn(move || {
        let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
        for _ in 0..150 {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let cols = 20 + u16::try_from((seed >> 33) % 100).unwrap_or(0);
            let rows = 5 + u16::try_from((seed >> 45) % 40).unwrap_or(0);
            let mut buf = Vec::new();
            DataFrame::Resize(Resize {
                cols,
                rows,
                px: None,
            })
            .to_frame()
            .expect("frame")
            .encode(&mut buf)
            .expect("encode");
            if writer.write_all(&buf).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
    });
    c.pump_until_exit();
    resizer.join().expect("resizer");
    let server = h.pane(key).expect("pane");
    // The child can exit before the resizer is done (in release the whole output takes about as
    // long as the 150 resizes), and a `Resize` after the exit still reflows the engine and is
    // announced with `Sized`. So the stream is drained until it is idle and both sizes agree.
    let mut idle = 0;
    while idle < 3 {
        match c.next_frame_within(Duration::from_millis(200)) {
            Ok(Some(frame)) => {
                c.apply(&frame);
                idle = 0;
            }
            Ok(None) => break,
            Err(()) => idle += 1,
        }
    }
    let size_of = |t: &Terminal| (t.size().cols, t.size().rows);
    assert_eq!(
        size_of(c.mirror.as_ref().expect("mirror")),
        size_of(server.terminal()),
        "the final Sized never reached the mirror"
    );
    let (st, ct) = (rows_text(server.terminal()), c.text());
    assert!(st == ct, "mirror differs: {}", first_diff(&ct, &st));
    let m = c.mirror.as_ref().expect("mirror");
    assert_eq!(
        (m.size().cols, m.size().rows),
        (server.terminal().size().cols, server.terminal().size().rows)
    );
}

#[test]
fn focus_reports_and_input_reach_the_child() {
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc(td.path());
    let mut ctl = Ctl::gui(h.socket_path());
    let key = ctl.spawn(
        sh("printf '\\033[?1004h'; echo READY; cat -v", &work),
        80,
        24,
    );
    let mut c = DataClient::subscribe(h.socket_path(), key, 80, 24);
    assert!(c.pump_until_text("READY"));
    c.send(&DataFrame::Focus { focused: true });
    c.input("\n");
    assert!(
        c.pump_until_text("^[[I"),
        "no focus-in report:\n{}",
        c.text()
    );
    c.send(&DataFrame::Focus { focused: false });
    c.input("\n");
    assert!(c.pump_until_text("^[[O"));
}

#[test]
fn a_failing_spawn_is_a_fault_with_a_fixed_code_and_never_a_panic() {
    // AC-3.7 with an injected spawn failure.
    let td = TestDir::new();
    let work = td.scratch();
    let calls = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let counter = Arc::clone(&calls);
    let h = match start(Config {
        dir: td.path().to_path_buf(),
        allowed_uid: sys::own_uid(),
        idle_grace: inkterm_mux::server::DEFAULT_IDLE_GRACE,
        log_path: None,
        spawner: Some(Arc::new(
            move |req: inkterm_mux::server::SpawnRequest| -> std::io::Result<Terminal> {
                if counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                    return Err(std::io::Error::other("injected: fork failed"));
                }
                Terminal::spawn_tapped(req.size, req.config, &req.options, req.wakeup, req.tap)
            },
        )),
        state: None,
    })
    .expect("start")
    {
        Start::Started(h) => h,
        Start::Running => panic!("running"),
    };
    let mut ctl = Ctl::gui(h.socket_path());
    let reply = ctl.spawn_raw(shell(&work), &[], 80, 24);
    assert!(matches!(reply, Control::Ok { .. }));
    assert!(ctl.pushed.is_empty(), "the Fault arrived before the Ok");
    let event = ctl.wait_event(|e| matches!(e, PaneEventKind::Fault { .. }));
    assert!(matches!(event, PaneEventKind::Fault { code } if code == "spawn_failed"));
    // The failed key is not a pane; the server goes on.
    let key = ctl.spawn(sh("echo recovered", &work), 80, 24);
    let mut c = DataClient::subscribe(h.socket_path(), key, 80, 24);
    assert!(c.pump_until_text("recovered"));
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[test]
fn keys_are_assigned_and_a_cold_row_key_is_honoured_once() {
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc(td.path());
    let mut ctl = Ctl::gui(h.socket_path());
    let a = ctl.spawn(shell(&work), 80, 24);
    let b = ctl.spawn(shell(&work), 80, 24);
    assert_eq!((a, b), (1, 2));
    // An explicit key (a cold row) that is free is used, and later keys continue after it.
    let reply = ctl.request(|id| Control::PaneSpawn {
        id,
        key: Some(40),
        options: shell(&work),
        env: inkterm_mux_proto::Env::default(),
        config: serde_json::Value::Null,
        size: inkterm_mux_proto::Size { cols: 80, rows: 24 },
        resume: None,
    });
    assert!(
        matches!(&reply, Control::Ok { data, .. } if data["key"] == 40),
        "{reply:?}"
    );
    assert_eq!(ctl.spawn(shell(&work), 80, 24), 41);
    // A key that is live is refused, as is a bad size.
    let dup = ctl.request(|id| Control::PaneSpawn {
        id,
        key: Some(40),
        options: shell(&work),
        env: inkterm_mux_proto::Env::default(),
        config: serde_json::Value::Null,
        size: inkterm_mux_proto::Size { cols: 80, rows: 24 },
        resume: None,
    });
    assert!(matches!(dup, Control::Err { ref code, .. } if code == "bad_request"));
    let bad = ctl.spawn_raw(shell(&work), &[], 0, 24);
    assert!(matches!(bad, Control::Err { ref code, .. } if code == "bad_request"));
    let bad_opts = ctl.spawn_raw(json!({ "command": 5 }), &[], 80, 24);
    assert!(matches!(bad_opts, Control::Err { ref code, .. } if code == "bad_request"));
}

#[test]
fn the_server_never_answers_an_osc52_read_itself() {
    // D-SS-9 / D-SS-73 gap 6: even with reading enabled in the pane's configuration, the server
    // answers nothing; the program gets no reply and the request is only declined.
    let td = TestDir::new();
    let work = td.scratch();
    let reply = work.join("osc52.bin");
    let h = start_inproc(td.path());
    let mut ctl = Ctl::gui(h.socket_path());
    let script = format!(
        "stty raw -echo; printf '\\033]52;c;?\\007'; dd bs=1 count=1 2>/dev/null > '{}'",
        reply.display()
    );
    let key = ctl.spawn_cfg(sh(&script, &work), json!({ "osc52_read": true }), 80, 24);
    let mut c = DataClient::subscribe(h.socket_path(), key, 80, 24);
    assert!(c.pump_until(|c| c.live));
    std::thread::sleep(Duration::from_millis(800));
    assert!(
        std::fs::read(&reply).map_or(true, |b| b.is_empty()),
        "the server answered an OSC 52 read"
    );
    // Release the dd and let the pane end.
    c.input("x");
    c.pump_until_exit();
}

/// D-SS-74: input is never dropped. The child does not read its tty for a while; 18 MiB of input
/// (more than the 16 MiB PTY write queue) is sent by one client. Nothing is lost once the child
/// reads, and while that connection is blocked the server still serves everyone else.
#[test]
fn input_to_a_stalled_pty_loses_no_byte_and_blocks_only_its_own_connection() {
    const N: usize = 18 << 20;
    let td = TestDir::new();
    let work = td.scratch();
    let out = work.join("in.bin");
    let h = start_inproc(td.path());
    let mut ctl = Ctl::gui(h.socket_path());
    let script = format!(
        "stty raw -echo; echo READY; sleep 2; head -c {N} > '{}'; echo FILE-DONE",
        out.display()
    );
    let key = ctl.spawn(sh(&script, &work), 80, 24);
    let mut c = DataClient::subscribe(h.socket_path(), key, 80, 24);
    assert!(c.pump_until_text("READY"));
    let pattern = |i: usize| u8::try_from(i % 251).unwrap_or(0);
    let mut writer = c.stream.try_clone().expect("clone");
    let sender = std::thread::spawn(move || {
        let data: Vec<u8> = (0..N).map(pattern).collect();
        for chunk in data.chunks(60 * 1024) {
            let mut buf = Vec::new();
            DataFrame::Input(chunk.to_vec())
                .to_frame()
                .expect("frame")
                .encode(&mut buf)
                .expect("encode");
            writer.write_all(&buf).expect("input write");
        }
    });
    // While that connection is blocked, other panes and requests stay responsive.
    std::thread::sleep(Duration::from_millis(700));
    assert!(
        !sender.is_finished(),
        "the input should still be blocked behind the stalled PTY"
    );
    let t = Instant::now();
    let other = ctl.spawn(sh("echo other-pane-alive", &work), 80, 24);
    let mut d2 = DataClient::subscribe(h.socket_path(), other, 80, 24);
    assert!(d2.pump_until_text("other-pane-alive"));
    let miss = ctl.request(|id| Control::PaneKill {
        id,
        keys: vec![9999],
    });
    assert!(matches!(miss, Control::Err { .. }));
    assert!(
        t.elapsed() < Duration::from_secs(1),
        "the server stalled behind one pane's input"
    );
    sender.join().expect("sender");
    assert!(c.pump_until_text("FILE-DONE"));
    let got = std::fs::read(&out).expect("file");
    assert_eq!(got.len(), N, "bytes lost or doubled");
    assert!(
        got.iter().enumerate().all(|(i, b)| *b == pattern(i)),
        "input bytes were reordered or corrupted"
    );
}
