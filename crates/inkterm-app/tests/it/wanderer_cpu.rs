//! T-BENCH `wan_cpu` (FR-WAN-8): the CPU the wanderer costs over one appearance. The real
//! RELEASE binary runs hidden (`--bench-hidden`, no window is ever shown) with the e2e hook, once
//! per round, and once more without the hook as the baseline (same run length, no appearance).
//! The difference of user + sys CPU (the children's `getrusage`) over the appearance's 13.1 s is
//! the cost; five rounds, every round plus the median and the mean reported, the MEDIAN checked
//! against the two budgets of D192: at most 12% of one core averaged over the appearance, and the
//! appearance's CPU seconds divided by 60 s (the app-wide minimum between starts, D195) at most
//! 1.5% of one core. The 60 s row is the HARD gate (energy); it binds first (0.9 s = 6.9% over
//! the 13.1 s appearance).
//!
//! `INKTERM_BENCH_VISITOR=<name>` (`just bench-wanderer duck`) measures another visitor
//! (FR-VIS-8) over its own length.
//!
//! Run it ALONE (`just bench-wanderer`, release, `--features e2e-hooks`, needs a GUI session for
//! the hidden window): no parallel builds or tests, they distort the CPU times. Temporary HOME /
//! XDG / TMPDIR; no installed Inkterm is touched.

#![cfg(feature = "e2e-hooks")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use inkterm_render::visitor::Visitor;
use std::process::Command;

/// Budget: share of one core averaged over the appearance (D192).
const BUDGET: f64 = 0.12;
/// Budget: the appearance's CPU seconds over a 60 s window, share of one core (D192, D195).
const BUDGET_60: f64 = 0.015;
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

/// CPU seconds of one hidden run of 21 s, with the hook for a visitor or without it.
fn run(hook: Option<&str>, tag: &str) -> f64 {
    let tmp = tempfile::Builder::new()
        .prefix(&format!("ik-wan-cpu-{tag}-"))
        .tempdir()
        .unwrap();
    let dir = tmp.path();
    for sub in ["home", "config", "state", "tmp"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    let before = cpu_children();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_inkterm"));
    cmd.env("HOME", dir.join("home"))
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("TMPDIR", dir.join("tmp"))
        .args([
            "--bench-hidden",
            "--exit-after",
            "21000",
            "--no-flicker",
            "--cursor-blink",
            "off",
            "-e",
            "/bin/sh",
            "-c",
            // Enough text for the hunter's letters.
            "i=0; while [ $i -lt 20 ]; do \
             echo \"row $i sphinx of black quartz judge my vow and pack my box with five dozen jugs\"; \
             i=$((i+1)); done; sleep 30",
        ]);
    if let Some(who) = hook {
        cmd.env("INKTERM_WANDERER_E2E", who);
    }
    let out = cmd.output().expect("start inkterm");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.code() == Some(0), "inkterm failed\n{stderr}");
    if hook.is_some() {
        assert!(
            stderr.contains("wanderer e2e: ended"),
            "no appearance ran\n{stderr}"
        );
    }
    cpu_children() - before
}

#[test]
#[ignore = "release measurement, needs a GUI session: just bench-wanderer"]
fn wan_cpu() {
    if cfg!(debug_assertions) {
        eprintln!("skipped: measure the release build (just bench-wanderer)");
        return;
    }
    let who = std::env::var("INKTERM_BENCH_VISITOR").unwrap_or_else(|_| "father_frost".to_owned());
    let secs = Visitor::ALL
        .into_iter()
        .find(|v| v.name() == who)
        .unwrap_or_else(|| panic!("no visitor {who:?}"))
        .duration();
    let mut costs = Vec::new();
    for round in 0..ROUNDS {
        let base = run(None, &format!("b{round}"));
        let with = run(Some(&who), &format!("h{round}"));
        let cost = with - base;
        eprintln!(
            "wan cpu {who} round {round}: baseline {base:.3} s, with appearance {with:.3} s, \
             cost {cost:.3} s = {:.2}% of one core over {secs} s, {:.2}% over 60 s",
            cost / secs * 100.0,
            cost / 60.0 * 100.0
        );
        costs.push(cost);
    }
    let mean = costs.iter().sum::<f64>() / costs.len() as f64;
    let mut sorted = costs.clone();
    sorted.sort_by(f64::total_cmp);
    let median = sorted[sorted.len() / 2];
    let (share, share_60) = (median / secs, median / 60.0);
    eprintln!(
        "wan cpu {who} over {ROUNDS} rounds: median {median:.3} s = {:.2}% of one core over the \
         appearance, {:.2}% over a 60 s window; mean {mean:.3} s = {:.2}% / {:.2}%",
        share * 100.0,
        share_60 * 100.0,
        mean / secs * 100.0,
        mean / 60.0 * 100.0
    );
    assert!(
        share <= BUDGET,
        "median {:.2}% of one core over the appearance > {:.0}%",
        share * 100.0,
        BUDGET * 100.0
    );
    assert!(
        share_60 <= BUDGET_60,
        "median {:.2}% of one core over 60 s > {:.1}%",
        share_60 * 100.0,
        BUDGET_60 * 100.0
    );
}
