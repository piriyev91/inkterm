//! T-BENCH `sb_cpu`, `sb_mem` and `sb_mem64` (FR-SB-15, FR-SB-16 R6 and R7, D264, D290). The real
//! RELEASE binary runs hidden (`--bench-hidden`, no window is ever shown) with `--no-flicker`
//! and the cargo feature `e2e-hooks`; the hook `INKTERM_SIDEBAR_E2E=script:cpu`
//! (`src/win/sidebar_e2e.rs`) builds 3 workspaces x 2 tabs x 1 pane through the real action
//! dispatch and types `sleep 120` into the shown pane of a real zsh with OSC 133 marks.
//!
//! * `sb_cpu` (CPU gate): each round starts two processes at once, one with the sidebar shown
//!   (`mode = "always"`) and one with it hidden (`mode = "never"`); the whole-process CPU over
//!   the minute after the first one (read from `ps` at the hook's `armed` and `span` lines)
//!   minus the hidden baseline is the cost. Median of 5 rounds <= 0.3% of one core (hard), and
//!   at most 2 frames over that minute in the shown run (hard).
//! * `sb_mem` (memory gate): after the minute, `phys_footprint` (`footprint -p`, D264: one sample
//!   per second, settled = two samples within 1 MB, at most 30 s) of the shown run minus the
//!   hidden one; median of 5 rounds <= 2 MB.
//! * `sb_mem64` (R6, R7): one window of 4 tabs x 16 panes (`script:bench64`, 300x100 cells) against
//!   one pane in the same window, shown. Gate: (footprint at 64 panes - footprint at 1 pane) / 63
//!   <= 40 MB per additional pane (SPEC 9 "per additional pane", the worst case that D-SB-y and
//!   FR-SB-2 size the 64-pane limit by) and 0 frames, 0 applies, 0 deadline recomputes over a
//!   30 s idle span at 64 panes.
//!
//! Run them ALONE (`just bench-sidebar`, release, `--features e2e-hooks`, needs a GUI session):
//! no parallel builds or tests, they distort the numbers. `INKTERM_SB_BENCH_SMOKE=1` shortens
//! `sb_cpu` to one round with a 10 s span and checks no gate (a smoke run of the plumbing).
//! Temporary HOME / XDG / TMPDIR / ZDOTDIR per process; no installed Inkterm is touched.

#![cfg(feature = "e2e-hooks")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead as _, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

const BIN: &str = env!("CARGO_BIN_EXE_inkterm");

/// FR-SB-15: CPU of the sidebar over the minute, share of one core.
const CPU_BUDGET: f64 = 0.003;
/// FR-SB-15: frames over the measured minute.
const FRAME_BUDGET: u64 = 2;
/// FR-SB-15 (D264): memory delta, shown minus hidden, in MB.
const MEM_BUDGET_MB: f64 = 2.0;
/// SPEC 9: memory per additional pane, in MB.
const PANE_BUDGET_MB: f64 = 40.0;
const ROUNDS: usize = 5;

/// The result of one hidden run.
struct Outcome {
    /// CPU seconds between the `armed cpu` and the `span cpu` lines.
    cpu_s: f64,
    /// Frames of the span (the hook's own count).
    frames: u64,
    /// The span line.
    span: String,
    /// Settled `phys_footprint` in MB after the span.
    footprint_mb: f64,
}

fn smoke() -> bool {
    std::env::var_os("INKTERM_SB_BENCH_SMOKE").is_some()
}

/// The measured span in seconds: a minute, 10 s in a smoke run (the hook reads the same value).
fn span_seconds() -> f64 {
    if smoke() { 10.0 } else { 60.0 }
}

/// CPU seconds of `pid` from `ps` (`[[h:]m:]s.cc`, 10 ms resolution).
fn cpu_seconds(pid: u32) -> f64 {
    let out = Command::new("/bin/ps")
        .args(["-o", "cputime=", "-p", &pid.to_string()])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .split(':')
        .fold(0.0, |acc, part| {
            acc * 60.0 + part.parse::<f64>().unwrap_or(0.0)
        })
}

/// `phys_footprint` of `pid` in MB, `None` when `footprint` has no reading.
fn footprint_mb(pid: u32) -> Option<f64> {
    let out = Command::new("/usr/bin/footprint")
        .args(["-p", &pid.to_string()])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("phys_footprint: "))?;
    let mut it = line.split_whitespace();
    let value: f64 = it.next()?.parse().ok()?;
    let unit = match it.next()? {
        "B" => 1.0 / 1_048_576.0,
        "KB" => 1.0 / 1024.0,
        "MB" => 1.0,
        "GB" => 1024.0,
        _ => return None,
    };
    Some(value * unit)
}

/// D264: one sample per second until two consecutive samples are within 1 MB, at most 30 s
/// (the last sample is taken then).
fn settled_footprint_mb(pid: u32) -> f64 {
    let mut prev: Option<f64> = None;
    let mut last = 0.0;
    for _ in 0..30 {
        std::thread::sleep(Duration::from_secs(1));
        let Some(now) = footprint_mb(pid) else {
            continue;
        };
        last = now;
        if prev.is_some_and(|p| (now - p).abs() <= 1.0) {
            break;
        }
        prev = Some(now);
    }
    assert!(last > 0.0, "no footprint reading for pid {pid}");
    last
}

/// A scratch HOME and the process on it.
struct Spawned {
    child: Child,
    _tmp: tempfile::TempDir,
}

fn spawn(scenario: &str, mode: &str, shell: &str, exit_after_ms: u64, grid: &[&str]) -> Spawned {
    let tmp = tempfile::Builder::new()
        .prefix(&format!("ik-sb-cpu-{scenario}-{mode}-"))
        .tempdir()
        .unwrap();
    let dir = tmp.path();
    for sub in ["home", "cfg", "state", "cache", "tmp", "zdot", "work"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/shell-integration/inkterm.zsh");
    std::fs::write(dir.join("zdot/.zshenv"), "setopt no_global_rcs\n").unwrap();
    std::fs::write(
        dir.join("zdot/.zshrc"),
        format!(
            "PS1='$ '\nHISTFILE=/dev/null\ncd '{}'\nsource '{}'\n",
            dir.join("work").display(),
            script.display()
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("cfg/inkterm.toml"),
        format!("[sidebar]\nmode = \"{mode}\"\n[shell_integration]\ninject = false\n"),
    )
    .unwrap();
    let child = Command::new(BIN)
        .current_dir(dir.join("work"))
        .env_clear()
        .env("HOME", dir.join("home"))
        .env("ZDOTDIR", dir.join("zdot"))
        .env("XDG_CONFIG_HOME", dir.join("cfg"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("XDG_CACHE_HOME", dir.join("cache"))
        .env("TMPDIR", dir.join("tmp"))
        .env("INKTERM_TEST_SHELL", shell)
        .env("INKTERM_SIDEBAR_E2E", format!("script:{scenario}"))
        .env("INKTERM_SIDEBAR_E2E_SPAN", span_seconds().to_string())
        .env("PATH", "/usr/bin:/bin:/usr/sbin")
        .arg("--config")
        .arg(dir.join("cfg/inkterm.toml"))
        .args([
            "--bench-hidden",
            "--exit-after",
            &exit_after_ms.to_string(),
            "--no-flicker",
            "--cursor-blink",
            "off",
        ])
        .args(grid)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start inkterm");
    Spawned { child, _tmp: tmp }
}

/// Reads the hook's stderr until the span `label` ends; takes CPU at the `armed` line and CPU and
/// settled memory at the `span` line.
fn measure(mut run: Spawned, label: &str) -> Outcome {
    let pid = run.child.id();
    let stderr = run.child.stderr.take().unwrap();
    let mut cpu_start = None;
    let mut done: Option<(f64, String)> = None;
    let mut log = String::new();
    let mut reader = BufReader::new(stderr).lines();
    for line in reader.by_ref() {
        let line = line.unwrap();
        log.push_str(&line);
        log.push('\n');
        if line.contains(&format!("sidebar e2e: armed {label}")) {
            cpu_start = Some(cpu_seconds(pid));
        } else if line.contains(&format!("sidebar e2e: span {label} ")) {
            let used = cpu_seconds(pid) - cpu_start.expect("span without armed");
            done = Some((used, line));
            break;
        }
    }
    let (cpu_s, span) = done.unwrap_or_else(|| panic!("no span {label} in the run\n{log}"));
    // The rest of stderr is drained, so the app never writes to a closed pipe.
    let drain = std::thread::spawn(move || reader.for_each(drop));
    let footprint = settled_footprint_mb(pid);
    // The run is over: its pid, no name lookup.
    let _ = run.child.kill();
    let _ = run.child.wait();
    let _ = drain.join();
    let frames = field(&span, "frames");
    Outcome {
        cpu_s,
        frames,
        span,
        footprint_mb: footprint,
    }
}

fn field(line: &str, name: &str) -> u64 {
    let key = format!("{name}=");
    let rest = &line[line
        .find(&key)
        .unwrap_or_else(|| panic!("no {name} in {line}"))
        + key.len()..];
    rest.chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .unwrap()
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        f64::midpoint(v[n / 2 - 1], v[n / 2])
    }
}

#[test]
#[ignore = "release measurement, needs a GUI session: just bench-sidebar"]
fn sb_cpu_and_sb_mem() {
    if cfg!(debug_assertions) {
        eprintln!("skipped: measure the release build (just bench-sidebar)");
        return;
    }
    // The hook's cpu scenario arms at 60 s and ends at 120 s after the first output.
    let (rounds, exit_ms) = if smoke() {
        (1, 70_000)
    } else {
        (ROUNDS, 170_000)
    };
    let mut cpu = Vec::new();
    let mut mem = Vec::new();
    let mut frames = Vec::new();
    for round in 0..rounds {
        // Both runs of each pair at once: same machine state, half the wall time. The CPU pair
        // runs `sleep 120`; the memory pair has no running command, so both runs draw the same
        // frames (a window that keeps drawing holds a second set of offscreen targets, with or
        // without a sidebar: 68 MB -> 140 MB of graphics, measured without a sidebar too).
        let runs = [
            ("cpu", "always"),
            ("cpu", "never"),
            ("mem", "always"),
            ("mem", "never"),
        ]
        .map(|(scenario, mode)| {
            let run = spawn(scenario, mode, "/bin/zsh", exit_ms, &[]);
            std::thread::spawn(move || measure(run, scenario))
        });
        let [s, h, ms, mh] = runs.map(|t| t.join().unwrap());
        let span_s = span_seconds();
        let delta_cpu = (s.cpu_s - h.cpu_s) / span_s;
        let delta_mem = ms.footprint_mb - mh.footprint_mb;
        eprintln!(
            "sb round {round}: shown cpu {:.3} s, hidden cpu {:.3} s over {span_s:.0} s -> {:+.3}% of a core; \
             footprint (no running command) shown {:.1} MB, hidden {:.1} MB -> {delta_mem:+.1} MB; with `sleep 120` shown {:.1} / hidden {:.1} MB; frames shown {} / hidden {}\n  {}",
            s.cpu_s,
            h.cpu_s,
            delta_cpu * 100.0,
            ms.footprint_mb,
            mh.footprint_mb,
            s.footprint_mb,
            h.footprint_mb,
            s.frames,
            h.frames,
            s.span
        );
        cpu.push(delta_cpu);
        mem.push(delta_mem);
        frames.push(s.frames);
    }
    let cpu_med = median(cpu);
    let mem_med = median(mem);
    let frames_max = frames.iter().copied().max().unwrap_or(0);
    eprintln!(
        "sb_cpu: median {:.3}% of one core (budget {:.1}%), max frames {frames_max} (budget {FRAME_BUDGET}); \
         sb_mem: median {mem_med:+.1} MB (budget {MEM_BUDGET_MB} MB)",
        cpu_med * 100.0,
        CPU_BUDGET * 100.0
    );
    if smoke() {
        eprintln!("smoke run: no gate checked");
        return;
    }
    assert!(
        cpu_med <= CPU_BUDGET,
        "sb_cpu: median {:.3}% of one core > {:.1}%",
        cpu_med * 100.0,
        CPU_BUDGET * 100.0
    );
    assert!(
        frames_max <= FRAME_BUDGET,
        "sb_cpu: {frames_max} frames in the measured minute > {FRAME_BUDGET}"
    );
    assert!(
        mem_med <= MEM_BUDGET_MB,
        "sb_mem: median {mem_med:+.1} MB > {MEM_BUDGET_MB} MB"
    );
}

#[test]
#[ignore = "release measurement, needs a GUI session: just bench-sidebar"]
fn sb_mem64() {
    if cfg!(debug_assertions) {
        eprintln!("skipped: measure the release build (just bench-sidebar)");
        return;
    }
    let grid = ["--cols", "300", "--rows", "100"];
    // One pane, the same window: the hook's `idle` scenario arms at 1 s and ends at 6 s.
    let one = measure(spawn("idle", "always", "/bin/sh", 60_000, &grid), "idle");
    // 64 panes: filled at 0.5 s, the span runs from 20 s to 50 s.
    let many = measure(
        spawn("bench64", "always", "/bin/sh", 100_000, &grid),
        "bench64",
    );
    let per_pane = (many.footprint_mb - one.footprint_mb) / 63.0;
    eprintln!(
        "sb_mem64: 1 pane {:.1} MB, 64 panes {:.1} MB -> {per_pane:.2} MB per additional pane (budget {PANE_BUDGET_MB} MB); \
         idle span at 64 panes: {}",
        one.footprint_mb, many.footprint_mb, many.span
    );
    assert!(
        per_pane <= PANE_BUDGET_MB,
        "{per_pane:.2} MB per additional pane > {PANE_BUDGET_MB} MB"
    );
    for counter in ["frames", "applies", "outputs", "recomputes"] {
        assert_eq!(
            field(&many.span, counter),
            0,
            "{counter} over the idle span at 64 panes: {}",
            many.span
        );
    }
}
