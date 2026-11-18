//! T-SOAK driver (SPEC 10, D112, D134): behind the `soak` Cargo feature (off by default, never in
//! `just bundle` / `just dist`), the running app scripts the soak workload on its first window
//! and samples its own `phys_footprint` (the leak gate, D134), RSS (`ps`, information), thread and
//! descriptor counts into a CSV.
//!
//! Workload (SPEC T-SOAK): 4 panes of one tab with continuous output (the pane command is an
//! endless writer, `tests/tools/soak-output.sh`; the output also churns the scrollback), a
//! periodic window resize, and a periodic tab open / close. The hotkey show / hide is not part
//! of SPEC T-SOAK and a hidden run registers no hotkey (D133), so it is not driven.
//!
//! Activation is by environment only (`INKTERM_SOAK_SECS` plus the `--exit-after` safety cap of
//! the caller); see `tests/tools/soak.sh`. At the end the criteria are judged ([`evaluate`]),
//! printed, appended to the CSV as `#` lines, and a failed verdict sets the exit code to 1.

use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use inkterm_config::keys::Action;
use winit::dpi::PhysicalSize;

use crate::win::Win;

/// Soak length in seconds; its presence turns the driver on.
pub(crate) const SECS_ENV: &str = "INKTERM_SOAK_SECS";
/// CSV output path (required).
pub(crate) const CSV_ENV: &str = "INKTERM_SOAK_CSV";
/// Seconds between samples (default 10).
const SAMPLE_ENV: &str = "INKTERM_SOAK_SAMPLE_SECS";
/// Warm-up in seconds before the RSS growth is judged (default 3600: SPEC "after the first hour").
const WARMUP_ENV: &str = "INKTERM_SOAK_WARMUP_SECS";

/// SPEC T-SOAK: RSS growth after the warm-up must stay below this fraction.
const MAX_RSS_GROWTH: f64 = 0.05;
/// Samples averaged (median) at the start and at the end of the judged span.
const EDGE_SAMPLES: usize = 5;
/// Allowed growth of the thread and descriptor medians (SPEC gives no number; tab open / close
/// makes single samples jump, the medians must not drift).
const THREAD_SLACK: i64 = 2;
const FD_SLACK: i64 = 4;
/// Driver cadence.
const TICK: Duration = Duration::from_millis(250);
const RESIZE_EVERY: Duration = Duration::from_secs(10);
const TAB_EVERY: Duration = Duration::from_secs(30);
const TAB_OPEN_FOR: Duration = Duration::from_secs(5);
/// A gate sample is taken this long after the window is back at full size (D134).
const SETTLE: Duration = Duration::from_secs(3);

static PANICS: AtomicU64 = AtomicU64::new(0);

/// One CSV sample.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Sample {
    /// Seconds since the first window.
    pub t: f64,
    pub rss_kb: u64,
    /// `phys_footprint` in KiB: the leak gate (D134).
    pub foot_kb: u64,
    pub threads: u32,
    pub fds: u32,
    /// A phase-aligned gate sample (D134); the others are information.
    pub aligned: bool,
}

/// The judged result.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Verdict {
    pub pass: bool,
    pub lines: Vec<String>,
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    match v.len() {
        0 => 0.0,
        n if n % 2 == 1 => v[n / 2],
        n => f64::midpoint(v[n / 2 - 1], v[n / 2]),
    }
}

/// Least-squares slope of `(t seconds, value)` points, per hour.
fn slope_per_hour(points: &[(f64, f64)]) -> f64 {
    let n = points.len() as f64;
    if points.len() < 2 {
        return 0.0;
    }
    let (sx, sy) = points
        .iter()
        .fold((0.0, 0.0), |(a, b), (x, y)| (a + x, b + y));
    let (mx, my) = (sx / n, sy / n);
    let num: f64 = points.iter().map(|(x, y)| (x - mx) * (y - my)).sum();
    let den: f64 = points.iter().map(|(x, _)| (x - mx) * (x - mx)).sum();
    if den == 0.0 { 0.0 } else { num / den * 3600.0 }
}

/// Judges the samples against the SPEC T-SOAK criteria (D114: RSS). `warmup_s` is the span
/// excluded from the growth check; `panics` the panics seen. A run that crashes never reaches
/// this function (the caller finds no summary).
pub(crate) fn evaluate(samples: &[Sample], warmup_s: f64, panics: u64) -> Verdict {
    let mut lines = Vec::new();
    let mut pass = true;
    let mb = |kb: f64| kb / 1024.0;
    let first = samples.first();
    let last = samples.last();
    let max = samples.iter().map(|s| s.rss_kb).max().unwrap_or(0);
    let fmax = samples.iter().map(|s| s.foot_kb).max().unwrap_or(0);
    lines.push(format!(
        "samples={} span_s={:.0} footprint_start_mb={:.1} footprint_end_mb={:.1} footprint_max_mb={:.1} (gate); rss_start_mb={:.1} rss_end_mb={:.1} rss_max_mb={:.1} (info)",
        samples.len(),
        last.map_or(0.0, |l| l.t) - first.map_or(0.0, |f| f.t),
        mb(first.map_or(0.0, |s| s.foot_kb as f64)),
        mb(last.map_or(0.0, |s| s.foot_kb as f64)),
        mb(fmax as f64),
        mb(first.map_or(0.0, |s| s.rss_kb as f64)),
        mb(last.map_or(0.0, |s| s.rss_kb as f64)),
        mb(max as f64),
    ));
    let judged: Vec<&Sample> = samples
        .iter()
        .filter(|s| s.aligned && s.t >= warmup_s)
        .collect();
    lines.push(format!(
        "aligned_footprint_mb(t>=warmup)={}",
        judged
            .iter()
            .map(|s| format!("{:.0}", mb(s.foot_kb as f64)))
            .collect::<Vec<_>>()
            .join(",")
    ));
    if judged.len() < 2 * EDGE_SAMPLES {
        lines.push(format!(
            "footprint_growth: NOT EVALUATED ({} samples after the {warmup_s:.0} s warm-up (aligned only), need {})",
            judged.len(),
            2 * EDGE_SAMPLES
        ));
        pass = false;
    } else {
        let med =
            |part: &[&Sample], f: fn(&Sample) -> f64| median(part.iter().map(|s| f(s)).collect());
        let (head, tail) = (
            &judged[..EDGE_SAMPLES],
            &judged[judged.len() - EDGE_SAMPLES..],
        );
        let (b, e) = (
            med(head, |s| s.foot_kb as f64),
            med(tail, |s| s.foot_kb as f64),
        );
        let growth = (e - b) / b;
        let ok = growth < MAX_RSS_GROWTH;
        pass &= ok;
        let pts: Vec<(f64, f64)> = judged.iter().map(|s| (s.t, mb(s.foot_kb as f64))).collect();
        lines.push(format!(
            "footprint_growth: baseline_mb={:.1} end_mb={:.1} growth={:.2}% limit={:.0}% slope_mb_per_h={:.2} {}",
            mb(b),
            mb(e),
            growth * 100.0,
            MAX_RSS_GROWTH * 100.0,
            slope_per_hour(&pts),
            if ok { "PASS" } else { "FAIL" }
        ));
        for (name, f, slack) in [
            (
                "threads",
                (|s: &Sample| f64::from(s.threads)) as fn(&Sample) -> f64,
                THREAD_SLACK,
            ),
            ("handles", |s: &Sample| f64::from(s.fds), FD_SLACK),
        ] {
            let (b, e) = (med(head, f), med(tail, f));
            let ok = e - b <= slack as f64;
            pass &= ok;
            lines.push(format!(
                "{name}: baseline={b:.0} end={e:.0} max={:.0} allowed_growth={slack} {}",
                judged.iter().map(|s| f(s)).fold(0.0, f64::max),
                if ok { "PASS" } else { "FAIL" }
            ));
        }
    }
    let ok = panics == 0;
    pass &= ok;
    lines.push(format!(
        "panics={panics} {}",
        if ok { "PASS" } else { "FAIL" }
    ));
    lines.push(format!("verdict: {}", if pass { "PASS" } else { "FAIL" }));
    Verdict { pass, lines }
}

/// `phys_footprint` of this process in KiB: `proc_pid_rusage(RUSAGE_INFO_V2)` (D134). Counts
/// compressed and swapped pages, which RSS leaves out.
fn footprint_kb(pid: u32) -> Option<u64> {
    let pid = libc::c_int::try_from(pid).ok()?;
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v2>::zeroed();
    // SAFETY: `info` is a zeroed, writable `rusage_info_v2`, the buffer `proc_pid_rusage` fills
    // for flavor `RUSAGE_INFO_V2`; the call only writes inside it.
    let rc = unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, info.as_mut_ptr().cast()) };
    if rc != 0 {
        return None;
    }
    // SAFETY: the call succeeded, so the kernel filled the struct (all fields are plain u64).
    let info = unsafe { info.assume_init() };
    Some(info.ri_phys_footprint / 1024)
}

/// `ps -o rss=` of this process, in KiB (information only in T-SOAK, D134; D114 for SPEC 9).
fn rss_kb(pid: u32) -> Option<u64> {
    let out = Command::new("/bin/ps")
        .args(["-o", "rss=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// Threads of this process: `ps -M` prints one line per thread after a header.
fn thread_count(pid: u32) -> Option<u32> {
    let out = Command::new("/bin/ps")
        .args(["-M", "-p", &pid.to_string()])
        .output()
        .ok()?;
    let n = String::from_utf8_lossy(&out.stdout).lines().count();
    u32::try_from(n.saturating_sub(1)).ok()
}

/// Open descriptors of this process (the directory handle of the listing itself is excluded).
fn fd_count() -> Option<u32> {
    let n = std::fs::read_dir("/dev/fd").ok()?.count();
    u32::try_from(n.saturating_sub(1)).ok()
}

/// The soak driver state.
pub(crate) struct Soak {
    secs: Duration,
    sample_every: Duration,
    warmup: f64,
    csv: File,
    /// Set on the first tick that finds a window.
    start: Option<Instant>,
    next_tick: Instant,
    next_sample: Duration,
    next_resize: Duration,
    next_tab: Duration,
    tab_close_at: Option<Duration>,
    base_size: Option<PhysicalSize<u32>>,
    shrunk: bool,
    /// Set when the window returned to full size: (time, frame count) for the gate sample.
    full_since: Option<(Duration, u64)>,
    /// Events since the last sample (written in its `event` column).
    events: Vec<&'static str>,
    built: bool,
    last_frames: u64,
    last_sample_t: Duration,
    samples: Vec<Sample>,
    pid: u32,
}

impl Soak {
    /// `Some` when `INKTERM_SOAK_SECS` is set; an unusable setting is reported and ends the process
    /// (a half-configured soak must not run as a normal session).
    pub(crate) fn from_env() -> Option<Self> {
        let secs: u64 = std::env::var(SECS_ENV).ok()?.parse().unwrap_or_else(|_| {
            eprintln!("inkterm: {SECS_ENV} must be a number of seconds");
            std::process::exit(2)
        });
        let get = |k: &str, d: u64| {
            std::env::var(k)
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(d)
        };
        let Some(path) = std::env::var_os(CSV_ENV).map(PathBuf::from) else {
            eprintln!("inkterm: {CSV_ENV} is required with {SECS_ENV}");
            std::process::exit(2)
        };
        let mut csv = match OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(f) => f,
            Err(e) => {
                eprintln!("inkterm: {CSV_ENV}: {}: {e}", path.display());
                std::process::exit(2)
            }
        };
        let _ = writeln!(
            csv,
            "t_s,footprint_kb,rss_kb,threads,fds,tabs,panes,window_px,frames,frames_per_s,panics,phase,event"
        );
        // Count every panic (also the ones SEC-6 catches around the PTY threads), then chain.
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            PANICS.fetch_add(1, Ordering::Relaxed);
            prev(info);
        }));
        let now = Instant::now();
        Some(Self {
            secs: Duration::from_secs(secs),
            sample_every: Duration::from_secs(get(SAMPLE_ENV, 10).max(1)),
            warmup: get(WARMUP_ENV, 3600) as f64,
            csv,
            start: None,
            next_tick: now,
            next_sample: Duration::ZERO,
            next_resize: RESIZE_EVERY,
            next_tab: TAB_EVERY,
            tab_close_at: None,
            base_size: None,
            shrunk: false,
            full_since: None,
            events: Vec::new(),
            built: false,
            last_frames: 0,
            last_sample_t: Duration::ZERO,
            samples: Vec::new(),
            pid: std::process::id(),
        })
    }

    pub(crate) fn deadline(&self) -> Instant {
        self.next_tick
    }

    /// One driver step on `win`; `Some` when the soak is over.
    pub(crate) fn tick(&mut self, now: Instant, win: &mut Win) -> Option<Verdict> {
        if now < self.next_tick {
            return None;
        }
        self.next_tick = now + TICK;
        let start = *self.start.get_or_insert(now);
        let t = now.saturating_duration_since(start);
        if !self.built {
            self.built = true;
            // Four panes: split right, split the new right pane down, back left, split down.
            for a in [
                Action::SplitRight,
                Action::SplitDown,
                Action::FocusPaneLeft,
                Action::SplitDown,
            ] {
                win.run_shortcut(a);
            }
            self.base_size = Some(win.window.inner_size());
            self.events.push("built");
        }
        if let Some(at) = self.tab_close_at
            && t >= at
        {
            self.tab_close_at = None;
            let id = win.model.focused();
            win.close_pane_id(id);
            self.events.push("tab_closed");
        }
        if t >= self.next_resize {
            self.next_resize = t + RESIZE_EVERY;
            if let Some(base) = self.base_size {
                self.shrunk = !self.shrunk;
                let size = if self.shrunk {
                    PhysicalSize::new(base.width * 3 / 4, base.height * 3 / 4)
                } else {
                    base
                };
                let _ = win.window.request_inner_size(size);
                // A hidden window may deliver no resize event: apply the size directly too.
                let now_size = win.window.inner_size();
                win.resized(now_size.width, now_size.height);
                self.events.push("resized");
                self.full_since = (!self.shrunk).then_some((t, win.frames));
                // The tab is only open during a shrunk phase, so a full-size phase never has one.
                if self.shrunk && t >= self.next_tab && self.tab_close_at.is_none() {
                    self.next_tab = t + TAB_EVERY;
                    win.new_tab();
                    self.tab_close_at = Some(t + TAB_OPEN_FOR);
                    self.events.push("tab_opened");
                }
            }
        }
        // Gate sample (D134): full window size, SETTLE after the resize landed, a frame
        // presented since, no tab open.
        if let Some((at, frames)) = self.full_since
            && t >= at + SETTLE
            && win.frames > frames
            && self.tab_close_at.is_none()
        {
            self.full_since = None;
            self.sample(t, win, "aligned");
        }
        let over = t >= self.secs;
        if t >= self.next_sample || over {
            self.next_sample = t + self.sample_every;
            self.sample(t, win, if self.shrunk { "shrunk" } else { "full" });
        }
        over.then(|| {
            let v = evaluate(&self.samples, self.warmup, PANICS.load(Ordering::Relaxed));
            for l in &v.lines {
                let _ = writeln!(self.csv, "# {l}");
                println!("soak: {l}");
            }
            let _ = self.csv.flush();
            v
        })
    }

    fn sample(&mut self, t: Duration, win: &Win, phase: &str) {
        let (Some(rss), Some(foot), Some(threads), Some(fds)) = (
            rss_kb(self.pid),
            footprint_kb(self.pid),
            thread_count(self.pid),
            fd_count(),
        ) else {
            return;
        };
        let frames = win.frames;
        let dt = t
            .saturating_sub(self.last_sample_t)
            .as_secs_f64()
            .max(0.001);
        let fps = frames.saturating_sub(self.last_frames) as f64 / dt;
        self.last_frames = frames;
        self.last_sample_t = t;
        let event = std::mem::take(&mut self.events).join("+");
        let s = Sample {
            t: t.as_secs_f64(),
            rss_kb: rss,
            foot_kb: foot,
            threads,
            fds,
            aligned: phase == "aligned",
        };
        self.samples.push(s);
        let size = win.window.inner_size();
        let _ = writeln!(
            self.csv,
            "{:.1},{foot},{rss},{threads},{fds},{},{},{}x{},{frames},{fps:.1},{},{phase},{event}",
            s.t,
            win.model.window.tabs().len(),
            win.model.all_panes().len(),
            size.width,
            size.height,
            PANICS.load(Ordering::Relaxed),
        );
        let _ = self.csv.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn series(rss: impl Fn(f64) -> u64, n: usize) -> Vec<Sample> {
        (0..n)
            .map(|i| {
                let t = i as f64 * 10.0;
                Sample {
                    t,
                    rss_kb: rss(t),
                    foot_kb: rss(t),
                    threads: 20,
                    fds: 40,
                    aligned: true,
                }
            })
            .collect()
    }

    #[test]
    fn flat_series_passes() {
        let v = evaluate(&series(|_| 200_000, 60), 100.0, 0);
        assert!(v.pass, "{v:?}");
    }

    #[test]
    fn growth_over_five_percent_fails() {
        let v = evaluate(&series(|t| 200_000 + (t * 40.0) as u64, 60), 100.0, 0);
        assert!(!v.pass);
        assert!(
            v.lines
                .iter()
                .any(|l| l.starts_with("footprint_growth") && l.ends_with("FAIL"))
        );
    }

    #[test]
    fn growth_inside_the_warm_up_is_ignored() {
        let v = evaluate(
            &series(
                |t| {
                    if t < 100.0 {
                        100_000 + (t * 900.0) as u64
                    } else {
                        190_000
                    }
                },
                60,
            ),
            100.0,
            0,
        );
        assert!(v.pass, "{v:?}");
    }

    #[test]
    fn a_panic_a_thread_leak_or_a_short_run_fails() {
        assert!(!evaluate(&series(|_| 200_000, 60), 100.0, 1).pass);
        let mut s = series(|_| 200_000, 60);
        for x in s.iter_mut().skip(40) {
            x.threads = 30;
        }
        assert!(!evaluate(&s, 100.0, 0).pass);
        assert!(!evaluate(&series(|_| 200_000, 6), 100.0, 0).pass);
    }

    #[test]
    fn slope_is_per_hour() {
        let pts = [(0.0, 100.0), (1800.0, 110.0), (3600.0, 120.0)];
        assert!((slope_per_hour(&pts) - 20.0).abs() < 1e-9);
    }
}
