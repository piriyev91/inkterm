//! PROVISIONAL session-server bench (docs/specs/session-server.md D-SS-73, T-BENCH): the trend
//! of two WP-SS2 gates in every `just ci` run. It never fails: a miss prints `WARN`, the exit
//! code is always 0. It is NOT the gate. The gates (flood resize delta, resync p95) are HARD in
//! WP-SS5c and WP-SS11, measured on the real GUI path on a quiet machine (load average < 2.0).
//! This bench is in-process at engine level, so its numbers are read only as a trend.
//!
//! (i) `replay()` serialise + apply on a mirror (`begin_replay` / feed / `end_replay`) at 100x30
//!     and 200x60 with 10 000 lines of scrollback; apply p95 against the resync limit 16.7 ms.
//! (ii) a flood-resize step (one resize + one 64 KiB output chunk) on a mirror (`resize_local`)
//!     against a monolithic `Terminal` (`resize`); median over rounds of the p95 against
//!     mono + 2.0 ms and 8.3 ms absolute.
//!
//! Every round prints the load average; a round with load >= 2.0 is marked DISCARDED and not
//! counted in the medians (D-SS-73), and when every round is discarded no verdict is given.

use std::time::Instant;

use inkterm_term::{TermSize, Terminal, TerminalConfig};

const LINES: usize = 10_000;
const REPLAY_ITERS: usize = 15;
const ROUNDS: usize = 5;
const STEPS: usize = 120;
const CHUNK: usize = 64 * 1024;
const RESYNC_LIMIT_US: u64 = 16_700;
const FLOOD_DELTA_US: u64 = 2_000;
const FLOOD_ABS_US: u64 = 8_300;
const QUIET_LOAD: f64 = 2.0;

fn load1() -> f64 {
    let mut l = [0.0_f64; 3];
    // SAFETY: `l` is a valid array of 3 doubles, which is what getloadavg(3) writes into.
    let n = unsafe { libc::getloadavg(l.as_mut_ptr(), 3) };
    if n >= 1 { l[0] } else { f64::NAN }
}

fn config() -> TerminalConfig {
    TerminalConfig {
        scrollback: LINES,
        ..TerminalConfig::default()
    }
}

/// `n` lines of coloured text, long enough to wrap at 100 columns.
fn lines(n: usize) -> Vec<u8> {
    let mut data = Vec::new();
    for i in 0..n {
        let sgr = 31 + i % 7;
        data.extend_from_slice(
            format!("\x1b[{sgr}mline {i:06} \x1b[0mthe quick brown fox jumps over the lazy dog 0123456789 abcdefghijklmnopqrstuvwxyz\r\n").as_bytes(),
        );
    }
    data
}

fn p(sorted: &[u64], q: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let i = ((sorted.len() as f64 * q).ceil() as usize).clamp(1, sorted.len()) - 1;
    sorted[i]
}

fn median(v: &mut [u64]) -> u64 {
    v.sort_unstable();
    if v.is_empty() { 0 } else { v[v.len() / 2] }
}

fn us(t: Instant) -> u64 {
    u64::try_from(t.elapsed().as_micros()).unwrap_or(u64::MAX)
}

/// Returns the number of WARN lines.
fn replay_case(cols: u16, rows: u16) -> u32 {
    let size = TermSize::new(rows, cols);
    let server = Terminal::headless(size, config());
    server.feed(&lines(LINES));
    let (mut ser, mut app) = (Vec::new(), Vec::new());
    let mut bytes = 0;
    for _ in 0..REPLAY_ITERS {
        let t = Instant::now();
        let image = server.replay();
        ser.push(us(t));
        bytes = image.len();
        let mirror = Terminal::mirror(size, config(), std::io::sink(), || {});
        let t = Instant::now();
        mirror.begin_replay(size);
        mirror.feed(&image);
        mirror.end_replay();
        app.push(us(t));
    }
    ser.sort_unstable();
    app.sort_unstable();
    let (a95, load) = (p(&app, 0.95), load1());
    let warn = a95 > RESYNC_LIMIT_US;
    println!(
        "session-prov replay {cols}x{rows} lines={LINES} bytes={bytes} serialise_us p50={} p95={} | apply_us p50={} p95={} | limit_p95_us={RESYNC_LIMIT_US} load1={load:.2} {}",
        p(&ser, 0.5),
        p(&ser, 0.95),
        p(&app, 0.5),
        a95,
        if warn { "WARN" } else { "ok" },
    );
    u32::from(warn)
}

/// One flood step cost list (us) for `steps` resizes; `mirror` selects the mirror path.
fn flood(mirror: bool, chunk: &[u8]) -> Vec<u64> {
    let start = TermSize::new(40, 100);
    let t = if mirror {
        let m = Terminal::mirror(start, config(), std::io::sink(), || {});
        m.begin_replay(start);
        m.end_replay();
        m
    } else {
        Terminal::headless(start, config())
    };
    t.feed(&lines(LINES));
    let mut costs = Vec::with_capacity(STEPS);
    for i in 0..STEPS {
        // A drag: columns sweep 100 -> 60 -> 100, rows stay nearly constant.
        let cols = 100 - u16::try_from((i % 40).min(40 - i % 40)).unwrap_or(0);
        let size = TermSize::new(40 + u16::try_from(i % 3).unwrap_or(0), cols);
        let s = Instant::now();
        if mirror {
            t.resize_local(size);
        } else {
            t.resize(size);
        }
        t.feed(chunk);
        costs.push(us(s));
    }
    costs.sort_unstable();
    costs
}

fn main() {
    let mut warns = 0;
    let load_start = load1();
    println!(
        "session-prov: PROVISIONAL, never fails; trend only (D-SS-73); load1 at start {load_start:.2}"
    );
    warns += replay_case(100, 30);
    warns += replay_case(200, 60);

    let chunk = lines(CHUNK / 100);
    let (mut mono, mut sess, mut delta) = (Vec::new(), Vec::new(), Vec::new());
    let (mut all_sess, mut all_delta) = (Vec::new(), Vec::new());
    let mut discarded = 0;
    for round in 1..=ROUNDS {
        let l0 = load1();
        let m = p(&flood(false, &chunk), 0.95);
        let s = p(&flood(true, &chunk), 0.95);
        let l1 = load1();
        let load = l0.max(l1);
        let keep = load < QUIET_LOAD;
        println!(
            "session-prov flood round {round} mono_p95_us={m} session_p95_us={s} delta_us={} load1={l0:.2},{l1:.2} {}",
            i128::from(s) - i128::from(m),
            if keep {
                "counted"
            } else {
                "DISCARDED (load >= 2.0)"
            },
        );
        all_sess.push(s);
        all_delta.push(s.saturating_sub(m));
        if keep {
            mono.push(m);
            sess.push(s);
            delta.push(s.saturating_sub(m));
        } else {
            discarded += 1;
        }
    }
    let load_end = load1();
    // The trend line: every round, load-unfiltered, never a verdict.
    println!(
        "session-prov flood trend (all {ROUNDS} rounds, load not filtered, no verdict) session_p95_us={} delta_us={}",
        median(&mut all_sess),
        median(&mut all_delta),
    );
    if sess.is_empty() {
        println!(
            "session-prov flood: no verdict, every round had load >= {QUIET_LOAD} (discarded={discarded})"
        );
    } else {
        let (md, ms, mm) = (median(&mut delta), median(&mut sess), median(&mut mono));
        let warn = md > FLOOD_DELTA_US || ms > FLOOD_ABS_US;
        warns += u32::from(warn);
        println!(
            "session-prov flood median mono_p95_us={mm} session_p95_us={ms} delta_us={md} (limit {FLOOD_DELTA_US}) abs_limit_us={FLOOD_ABS_US} counted={} discarded={discarded} {}",
            sess.len(),
            if warn { "WARN" } else { "ok" },
        );
    }
    // The ci driver reads this line (scripts/ci/run.sh, kind provbench).
    println!(
        "bench-session-prov: PROVISIONAL warn={warns} discarded={discarded} loadavg={load_start:.2},{load_end:.2}"
    );
}
