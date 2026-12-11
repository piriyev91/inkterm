//! T-BENCH `ss_resize` (WP-SS5c, docs/specs/session-server.md D-SS-69, D-SS-70, D-SS-73 d,
//! D-SS-79): a live drag under an output flood, session mode against monolithic, on the real
//! client path minus the window. Session mode is a remote pane of an in-process server reached
//! over its socket (`inkterm_mux::remote`, the GUI's own code); monolithic is a PTY pane of this
//! process. Both children print the same coloured lines without end.
//!
//! Per step the "GUI" calls `Terminal::resize` (what a window resize does) and, as the frame
//! thread, takes a snapshot; both are timed. Gates, printed and never failing:
//! - flood resize: session p95 <= mono p95 + 2.0 ms and <= 8.3 ms absolute (median of rounds);
//! - resync (D-SS-70): the session frame (snapshot) p95 <= 16.7 ms while resyncs happen, which
//!   is what a resync costs the frame thread (the replay is built off the frame engine).
//!
//! Rounds alternate the order (A/B, B/A) and print the 1-minute load and the core count. The
//! owner decided (2026-12-03) not to wait for a quiet machine: every round counts, the load is
//! recorded, and the verdict is NOT VERIFIED when the load was at or above half the cores.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::cast_precision_loss)]

use std::fmt::Write as _;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use inkterm_mux::client::{ControlClient, handshake};
use inkterm_mux::remote::Remote;
use inkterm_mux::{Config, Start, start, sys};
use inkterm_mux_proto::ClientKind;
use inkterm_term::{PtyOptions, Snapshot, TermSize, Terminal, TerminalConfig};

const ROUNDS: usize = 6;
const STEPS: usize = 150;
const STEP_GAP: Duration = Duration::from_millis(4);
const ROWS: u16 = 40;
const FLOOD_DELTA_US: u64 = 2_000;
const FLOOD_ABS_US: u64 = 8_300;
const FRAME_US: u64 = 16_700;

fn load1() -> f64 {
    let mut l = [0.0_f64; 3];
    // SAFETY: `l` is a valid array of 3 doubles, which is what getloadavg(3) writes into.
    let n = unsafe { libc::getloadavg(l.as_mut_ptr(), 3) };
    if n >= 1 { l[0] } else { f64::NAN }
}

fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZero::get)
}

fn p95(mut v: Vec<u64>) -> u64 {
    v.sort_unstable();
    let i = (v.len() * 95).div_ceil(100).clamp(1, v.len()) - 1;
    v[i]
}

fn median(mut v: Vec<u64>) -> u64 {
    v.sort_unstable();
    v[v.len() / 2]
}

fn config() -> TerminalConfig {
    TerminalConfig {
        scrollback: 10_000,
        ..TerminalConfig::default()
    }
}

fn flood_options(file: &Path, cwd: &Path) -> PtyOptions {
    PtyOptions {
        command: Some(vec![
            "/bin/sh".into(),
            "-c".into(),
            format!("while :; do cat '{}'; done", file.display()),
        ]),
        cwd: Some(cwd.to_path_buf()),
        ..PtyOptions::default()
    }
}

/// Resize and frame costs (us) of one drag, and how many frames had new content; the step
/// sizes walk 100..140 columns and back.
fn drag(t: &Terminal) -> (Vec<u64>, Vec<u64>, usize) {
    let mut snap = Snapshot::default();
    let (mut resize, mut frame, mut changed) = (Vec::new(), Vec::new(), 0);
    std::thread::sleep(Duration::from_millis(300));
    for i in 0..STEPS {
        let k = u16::try_from(i % 80).unwrap();
        let cols = 100 + if k < 40 { k } else { 80 - k };
        let t0 = Instant::now();
        t.resize(TermSize::new(ROWS, cols));
        resize.push(u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX));
        let t1 = Instant::now();
        changed += usize::from(t.snapshot_into(&mut snap));
        frame.push(u64::try_from(t1.elapsed().as_micros()).unwrap_or(u64::MAX));
        std::thread::sleep(STEP_GAP);
    }
    (resize, frame, changed)
}

struct Round {
    mono: (u64, u64, usize),
    session: (u64, u64, usize),
    resyncs: u32,
    load: (f64, f64),
}

/// The flood file: 2 000 coloured lines that wrap below 120 columns.
fn flood_file(dir: &Path) -> std::path::PathBuf {
    let file = dir.join("flood.txt");
    let mut data = String::new();
    for i in 0..2_000 {
        let sgr = 31 + i % 7;
        let _ = write!(
            data,
            "\x1b[{sgr}mline {i:06} \x1b[0mthe quick brown fox jumps over the lazy dog 0123456789 abcdefghijklmnopqrstuvwxyz\r\n"
        );
    }
    std::fs::write(&file, data).unwrap();
    file
}

fn main() {
    let dir = tempfile::Builder::new().prefix("ssr").tempdir().unwrap();
    let file = flood_file(dir.path());
    let handle = match start(Config {
        dir: dir.path().to_path_buf(),
        allowed_uid: sys::own_uid(),
        idle_grace: inkterm_mux::server::DEFAULT_IDLE_GRACE,
        log_path: Some(dir.path().join("mux.log")),
        spawner: None,
        state: None,
    })
    .unwrap()
    {
        Start::Started(h) => h,
        Start::Running => panic!("a server already holds the lock"),
    };
    let sock = dir.path().join("mux.sock");
    let w = handshake(
        UnixStream::connect(&sock).unwrap(),
        "bench",
        ClientKind::Gui,
    )
    .unwrap();
    let remote = Remote::new(Arc::new(ControlClient::new(w, |_| {}).unwrap()), sock);
    let options = flood_options(&file, dir.path());
    let size = TermSize::new(ROWS, 100);
    let mono_round = || {
        let t = Terminal::spawn(size, config(), &options, || {}).unwrap();
        let (r, f, c) = drag(&t);
        t.hangup();
        (p95(r), p95(f), c)
    };
    let session_round = || {
        let (t, pane) = remote.spawn(size, config(), &options, || {}).unwrap();
        let (r, f, c) = drag(&t);
        let resyncs = pane.resyncs();
        pane.kill();
        ((p95(r), p95(f), c), resyncs)
    };
    let mut rounds = Vec::new();
    for round in 0..ROUNDS {
        let l0 = load1();
        let (mono, (session, resyncs)) = if round % 2 == 0 {
            let m = mono_round();
            (m, session_round())
        } else {
            let s = session_round();
            (mono_round(), s)
        };
        let l1 = load1();
        println!(
            "ss_resize round {round} mono resize_p95_us={} frame_p95_us={} changed={} | session resize_p95_us={} frame_p95_us={} changed={} resyncs={resyncs} | load1={l0:.2},{l1:.2} cores={}",
            mono.0,
            mono.1,
            mono.2,
            session.0,
            session.1,
            session.2,
            cores()
        );
        rounds.push(Round {
            mono,
            session,
            resyncs,
            load: (l0, l1),
        });
    }
    let mm = median(rounds.iter().map(|r| r.mono.0).collect());
    let sm = median(rounds.iter().map(|r| r.session.0).collect());
    let fm = median(rounds.iter().map(|r| r.session.1).collect());
    let resyncs: u32 = rounds.iter().map(|r| r.resyncs).sum();
    let quiet_limit = cores() as f64 / 2.0;
    let quiet = rounds
        .iter()
        .all(|r| r.load.0 < quiet_limit && r.load.1 < quiet_limit);
    let delta = sm.saturating_sub(mm);
    let flood_ok = delta <= FLOOD_DELTA_US && sm <= FLOOD_ABS_US;
    let frame_ok = fm <= FRAME_US;
    let verified = if quiet {
        ""
    } else {
        " NOT VERIFIED (load >= cores/2)"
    };
    println!(
        "ss_resize flood median mono_p95_us={mm} session_p95_us={sm} delta_us={delta} (limit {FLOOD_DELTA_US}, abs {FLOOD_ABS_US}) {}{verified}",
        if flood_ok { "PASS" } else { "MISS" }
    );
    println!(
        "ss_resize resync frame median session_frame_p95_us={fm} (limit {FRAME_US}) resyncs_total={resyncs} {}{verified}",
        if frame_ok { "PASS" } else { "MISS" }
    );
    handle.shutdown();
    let _ = handle.wait();
}
