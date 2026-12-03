//! T-BENCH `mark_cost` (FR-MARK-9, D241): the whole-window CPU one OK mark costs. The real RELEASE
//! binary runs hidden (`--bench-hidden`, no window is ever shown) once per round with a shell
//! that prints OSC 133 `D;0` after one second, and once more with the same shell without the
//! `D` as the baseline. The difference of user + sys CPU (the children's `getrusage`) is the
//! cost; five rounds, every round plus the median reported, the MEDIAN checked against the
//! 150 ms target of D241 (pass A/B and present included).
//!
//! Run it ALONE (`just bench-mark`, release, `--features e2e-hooks`, needs a GUI session):
//! no parallel builds or tests, they distort the CPU times. Temporary HOME / XDG / TMPDIR; no
//! installed Inkterm is touched.

#![cfg(feature = "e2e-hooks")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::process::Command;

/// Target: CPU seconds of one OK mark (D241).
const TARGET_S: f64 = 0.150;
const ROUNDS: usize = 5;

fn cpu_children() -> f64 {
    // SAFETY: `getrusage` fills the zeroed struct it is given; no other memory is touched.
    let ru = unsafe {
        let mut ru: libc::rusage = std::mem::zeroed();
        assert_eq!(
            libc::getrusage(libc::RUSAGE_CHILDREN, std::ptr::addr_of_mut!(ru)),
            0
        );
        ru
    };
    let secs = |t: libc::timeval| t.tv_sec as f64 + f64::from(t.tv_usec) / 1e6;
    secs(ru.ru_utime) + secs(ru.ru_stime)
}

/// CPU seconds of one hidden run of 5 s, with or without the mark.
fn run(mark: bool, tag: &str) -> f64 {
    let tmp = tempfile::Builder::new()
        .prefix(&format!("ik-mark-cpu-{tag}-"))
        .tempdir()
        .unwrap();
    let dir = tmp.path();
    for sub in ["home", "config", "state", "tmp"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    let d = if mark { "\\033]133;D;0\\007" } else { "" };
    let script =
        format!("sleep 1; printf '\\033]133;A\\007\\033]133;B\\007\\033]133;C\\007{d}'; sleep 20");
    let before = cpu_children();
    let out = Command::new(env!("CARGO_BIN_EXE_inkterm"))
        .env("HOME", dir.join("home"))
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("TMPDIR", dir.join("tmp"))
        .env("INKTERM_MARK_E2E", "1")
        .args([
            "--bench-hidden",
            "--exit-after",
            "5000",
            "--no-flicker",
            "--cursor-blink",
            "off",
            "-e",
            "/bin/sh",
            "-c",
            &script,
        ])
        .output()
        .expect("start inkterm");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.code() == Some(0), "inkterm failed\n{stderr}");
    if mark {
        assert!(stderr.contains("mark e2e: ended"), "no mark ran\n{stderr}");
    }
    cpu_children() - before
}

#[test]
#[ignore = "release measurement, needs a GUI session: just bench-mark"]
fn mark_cost() {
    if cfg!(debug_assertions) {
        eprintln!("skipped: measure the release build (just bench-mark)");
        return;
    }
    let mut costs = Vec::new();
    for round in 0..ROUNDS {
        let base = run(false, &format!("b{round}"));
        let with = run(true, &format!("m{round}"));
        let cost = with - base;
        eprintln!(
            "mark cpu round {round}: baseline {base:.3} s, with mark {with:.3} s, cost {:.1} ms",
            cost * 1e3
        );
        costs.push(cost);
    }
    costs.sort_by(f64::total_cmp);
    let median = costs[costs.len() / 2];
    eprintln!(
        "mark cpu over {ROUNDS} rounds: median {:.1} ms per OK mark (target {:.0} ms)",
        median * 1e3,
        TARGET_S * 1e3
    );
    assert!(
        median <= TARGET_S,
        "median {:.1} ms per OK mark > {:.0} ms",
        median * 1e3,
        TARGET_S * 1e3
    );
}
