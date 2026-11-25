//! The live-settings perf gate (P-5, `e2e-hooks` only). With `INKTERM_PERF_SETTINGS_BURST=<key>`
//! the app opens its Settings window (built, never shown, in a `--bench-hidden` run), drags the
//! key through [`TICKS`] values over 1.0 s at 16.7 ms intervals through the window's own drag
//! path ([`super::SettingsWindow::e2e_drag`]), releases it (one commit), and prints
//! `bench-settings-<key> ...` to stderr. The app drives the steps (`App::burst_poll`) and records
//! the main-thread time of its events and frames; this module keeps the schedule and the report.

use std::time::{Duration, Instant};

use inkterm_config::rows::{self, Control};
use inkterm_config::schema::Val;
use inkterm_config::settings::stepped;

use crate::win::perf_counts;

/// Preview values in one burst (P-5).
const TICKS: usize = 60;
/// Spacing of the preview values: one display frame.
const TICK: Duration = Duration::from_micros(16_667);
/// The Settings window is opened this long after the burst is created.
const WARM: Duration = Duration::from_millis(500);
/// A drain (release to the end of the preview) longer than this fails the run.
const DRAIN_LIMIT: Duration = Duration::from_secs(10);

/// One step the app performs for the burst.
pub(crate) enum Act {
    /// Open the Settings window.
    Open,
    /// The burst starts: the counters are zeroed.
    Start,
    /// One drag step: a preview, or the release (`final_step`).
    Drag { value: Val, final_step: bool },
    /// The drain did not end in time.
    Timeout,
}

#[derive(PartialEq, Eq)]
enum Phase {
    Warm,
    Opening,
    Ticking,
    Draining,
    Done,
}

pub(crate) struct Burst {
    key: String,
    values: Vec<Val>,
    phase: Phase,
    created: Instant,
    t0: Instant,
    sent: usize,
    released: Option<Instant>,
    /// The look applies and the applied previews at the release: the release's own reload is
    /// not a preview, so the ratio is taken over the previews only.
    at_release: Option<(u64, u64)>,
    tick_ms: Vec<f64>,
    frames: Vec<BurstFrame>,
}

/// One rendered frame of the burst: its time, the drag step it started in, and its phase.
struct BurstFrame {
    ms: f64,
    step: usize,
    phase: &'static str,
}

impl Burst {
    /// The burst of `INKTERM_PERF_SETTINGS_BURST`, when it is set. An unknown key or a control
    /// that is not a slider or a colour is an error of the run (exit 2).
    pub(crate) fn from_env(now: Instant) -> Option<Self> {
        let key = std::env::var("INKTERM_PERF_SETTINGS_BURST").ok()?;
        let Some(values) = values_for(&key) else {
            eprintln!("bench-settings-{key} error=unsupported-key");
            std::process::exit(2);
        };
        Some(Self {
            key,
            values,
            phase: Phase::Warm,
            created: now,
            t0: now,
            sent: 0,
            released: None,
            at_release: None,
            tick_ms: Vec::new(),
            frames: Vec::new(),
        })
    }

    pub(crate) fn key(&self) -> &str {
        &self.key
    }

    /// The steps due at `now`. `settings_open`: the Settings window exists.
    pub(crate) fn poll(&mut self, now: Instant, settings_open: bool) -> Vec<Act> {
        let mut acts = Vec::new();
        match self.phase {
            Phase::Warm => {
                if now.duration_since(self.created) >= WARM {
                    self.phase = Phase::Opening;
                    acts.push(Act::Open);
                }
            }
            Phase::Opening => {
                if settings_open {
                    self.phase = Phase::Ticking;
                    self.t0 = now;
                    acts.push(Act::Start);
                }
            }
            Phase::Ticking => {
                while self.sent < TICKS && now >= self.t0 + TICK * self.sent as u32 {
                    acts.push(Act::Drag {
                        value: self.values[self.sent].clone(),
                        final_step: false,
                    });
                    self.sent += 1;
                }
                if self.sent == TICKS && now >= self.t0 + TICK * TICKS as u32 {
                    self.released = Some(now);
                    self.at_release = Some((
                        perf_counts::get(&perf_counts::APPLY_LOOK),
                        perf_counts::get(&perf_counts::PREVIEW_APPLIED),
                    ));
                    self.phase = Phase::Draining;
                    acts.push(Act::Drag {
                        value: self.values[TICKS - 1].clone(),
                        final_step: true,
                    });
                }
            }
            Phase::Draining => {
                if self
                    .released
                    .is_some_and(|r| now.duration_since(r) > DRAIN_LIMIT)
                {
                    self.phase = Phase::Done;
                    acts.push(Act::Timeout);
                }
            }
            Phase::Done => {}
        }
        acts
    }

    /// When the next step is due (the app's wake-up), `None` when nothing is pending.
    pub(crate) fn next_due(&self, now: Instant) -> Option<Instant> {
        match self.phase {
            Phase::Warm => Some(self.created + WARM),
            Phase::Opening => Some(now + Duration::from_millis(10)),
            Phase::Ticking if self.sent < TICKS => Some(self.t0 + TICK * self.sent as u32),
            Phase::Ticking => Some(self.t0 + TICK * TICKS as u32),
            Phase::Draining => self.released.map(|r| r + DRAIN_LIMIT),
            Phase::Done => None,
        }
    }

    /// A main-thread event of the burst took `d` (a tick of the preview or the release).
    pub(crate) fn record_tick(&mut self, d: Duration) {
        if matches!(self.phase, Phase::Ticking | Phase::Draining) {
            self.tick_ms.push(millis(d));
        }
    }

    /// The preview ended (the release is written): the report line, once.
    pub(crate) fn finish(&mut self, now: Instant) -> Option<String> {
        if self.phase != Phase::Draining {
            return None;
        }
        self.phase = Phase::Done;
        let drain = self.released.map_or(0.0, |r| millis(now.duration_since(r)));
        // The rendered frames of the burst (`Win::redraw`, GPU wait included). Each frame is
        // placed in the drag step its start falls in; a frame that starts after the release is
        // a "release" frame (the frames are taken here, so there are no post-release ones).
        self.frames = perf_counts::take_frames()
            .into_iter()
            .map(|(start, ms)| {
                let step = (start.saturating_duration_since(self.t0).as_secs_f64()
                    / TICK.as_secs_f64()) as usize;
                let phase = if self.released.is_some_and(|r| start >= r) {
                    "release"
                } else {
                    "drag"
                };
                BurstFrame {
                    ms,
                    step: step.min(TICKS - 1),
                    phase,
                }
            })
            .collect();
        // The first frame of the burst is excluded: it is the first draw after the window opened.
        let frames = self.frames.get(1..).unwrap_or_default();
        let frame_ms: Vec<f64> = frames.iter().map(|f| f.ms).collect();
        let max = frames
            .iter()
            .enumerate()
            .fold(None::<(usize, &BurstFrame)>, |best, (i, f)| match best {
                Some((_, b)) if b.ms >= f.ms => best,
                _ => Some((i, f)),
            });
        let (max_frame, max_idx, max_step, max_phase) = match max {
            Some((i, f)) => (f.ms, i + 1, f.step, f.phase),
            None => (0.0, 0, 0, "none"),
        };
        // The three slowest frames, as index:ms@step:phase (index in the burst, first excluded).
        let mut ranked: Vec<(usize, &BurstFrame)> =
            frames.iter().enumerate().map(|(i, f)| (i + 1, f)).collect();
        ranked.sort_by(|a, b| b.1.ms.total_cmp(&a.1.ms));
        // The second-highest frame: one lone spike does not decide the row (the drag budget).
        let second_frame = second_highest(&frame_ms);
        let top3 = ranked
            .iter()
            .take(3)
            .map(|(i, f)| format!("{i}:{:.2}@{}:{}", f.ms, f.step, f.phase))
            .collect::<Vec<_>>()
            .join("/");
        let (look, applied) = self.at_release.unwrap_or((
            perf_counts::get(&perf_counts::APPLY_LOOK),
            perf_counts::get(&perf_counts::PREVIEW_APPLIED),
        ));
        let applied = applied.max(1);
        Some(format!(
            "bench-settings-{} p50_tick_ms={:.2} p95_tick_ms={:.2} p50_frame_ms={:.2} p95_frame_ms={:.2} max_frame_ms={max_frame:.2} second_frame_ms={second_frame:.2} drain_ms={:.1} \
             max_frame_index={max_idx} max_frame_step={max_step} max_frame_phase={max_phase} top3_frames={top3} \
             update_all_per_commit={} fit_document_calls={} apply_look_per_preview={:.2} \
             scale_changed={} atlas_or_pipeline_creations={} file_writes={} own_write_reapply={} relayouts={} \
             previews_applied={applied} ticks={} frames={} scale_changed_frames={}",
            self.key,
            p50(&self.tick_ms),
            p95(&self.tick_ms),
            p50(&frame_ms),
            p95(&frame_ms),
            drain,
            perf_counts::get(&perf_counts::UPDATE_ALL),
            perf_counts::get(&perf_counts::FIT_DOCUMENT),
            look as f64 / applied as f64,
            perf_counts::get(&perf_counts::SCALE_CHANGED),
            inkterm_render::perf::count(),
            perf_counts::get(&perf_counts::FILE_WRITES),
            perf_counts::get(&perf_counts::OWN_WRITE_REAPPLY),
            perf_counts::get(&perf_counts::RELAYOUT),
            self.tick_ms.len(),
            self.frames.len(),
            perf_counts::get(&perf_counts::SCALE_CHANGED),
        ))
    }

    /// The failure line of a run that could not finish.
    pub(crate) fn failed(&self, reason: &str) -> String {
        format!("bench-settings-{} error={reason}", self.key)
    }
}

/// The preview values of `key`: a sweep over a slider's range, or a colour sweep. None for
/// any other control.
fn values_for(key: &str) -> Option<Vec<Val>> {
    let row = rows::row_for(key)?;
    let last = (TICKS - 1) as f32;
    match &row.control {
        // Quantised to the row's step and key type (`stepped`, as the slider does): an integer
        // key such as `sidebar.width` gets `Val::Int`; a float would not parse and the burst
        // would measure nothing.
        Control::Slider(s) => {
            let kind = row.field()?.kind;
            Some(
                (0..TICKS)
                    .map(|i| {
                        let raw = f64::from(s.min + (s.max - s.min) * i as f32 / last);
                        stepped(s, kind, raw)
                    })
                    .collect(),
            )
        }
        Control::Colour => Some(
            (0..TICKS)
                .map(|i| Val::Str(mix("#f4ecd8", "#2c2a25", i as f32 / last)))
                .collect(),
        ),
        _ => None,
    }
}

/// The `#RRGGBB` colour `f` of the way from `a` to `b` (both `#RRGGBB`).
fn mix(a: &str, b: &str, f: f32) -> String {
    let part = |s: &str, at: usize| f32::from(u8::from_str_radix(&s[at..at + 2], 16).unwrap_or(0));
    let ch = |at: usize| {
        let v = part(a, at) + (part(b, at) - part(a, at)) * f;
        v.round().clamp(0.0, 255.0) as u8
    };
    format!("#{:02x}{:02x}{:02x}", ch(1), ch(3), ch(5))
}

/// The nearest-rank percentile `pct` (0 for no samples).
fn percentile(values: &[f64], pct: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let rank = (pct * v.len() as f64).ceil() as usize;
    v[rank.clamp(1, v.len()) - 1]
}

/// The second-highest value (0 with fewer than two samples).
fn second_highest(values: &[f64]) -> f64 {
    let mut v = values.to_vec();
    v.sort_by(|a, b| b.total_cmp(a));
    v.get(1).copied().unwrap_or(0.0)
}

fn p50(values: &[f64]) -> f64 {
    percentile(values, 0.50)
}

fn p95(values: &[f64]) -> f64 {
    percentile(values, 0.95)
}

fn millis(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_colour_sweep_mixes_both_ends_and_rounds() {
        assert_eq!(mix("#000000", "#ffffff", 0.0), "#000000");
        assert_eq!(mix("#000000", "#ffffff", 0.5), "#808080");
        assert_eq!(mix("#000000", "#ffffff", 1.0), "#ffffff");
    }

    #[test]
    fn the_second_highest_frame_ignores_one_spike() {
        assert!((second_highest(&[3.0, 16.5, 9.0, 4.0]) - 9.0).abs() < f64::EPSILON);
        assert!((second_highest(&[18.0, 16.0]) - 16.0).abs() < f64::EPSILON);
        assert!((second_highest(&[18.0]) - 0.0).abs() < f64::EPSILON);
        assert!((second_highest(&[]) - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn the_percentiles_are_nearest_rank() {
        let v: Vec<f64> = (1..=20).map(f64::from).collect();
        assert!((p95(&v) - 19.0).abs() < f64::EPSILON);
        assert!((p50(&v) - 10.0).abs() < f64::EPSILON);
        assert!((p95(&[]) - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn a_slider_sweeps_its_range_and_other_controls_are_refused() {
        let Some(Val::Float(first)) =
            values_for("lamp.brightness").and_then(|v| v.first().cloned())
        else {
            panic!("lamp.brightness is a slider");
        };
        let Some(Val::Float(last)) = values_for("lamp.brightness").and_then(|v| v.last().cloned())
        else {
            panic!("lamp.brightness is a slider");
        };
        assert!((first - 0.3).abs() < 1e-4 && (last - 1.6).abs() < 1e-4);
        assert!(values_for("no.such.key").is_none());
        assert!(values_for("ink.style").is_none());
    }

    #[test]
    fn integer_sliders_sweep_integer_steps_within_their_range() {
        let vals = values_for("sidebar.width").expect("a slider");
        assert_eq!(vals.len(), TICKS);
        for v in &vals {
            let Val::Int(n) = v else {
                panic!("sidebar.width previewed as {v:?}, not an integer");
            };
            assert!((160..=400).contains(n) && n % 10 == 0, "{n}");
        }
        assert_eq!(vals.first(), Some(&Val::Int(160)));
        assert_eq!(vals.last(), Some(&Val::Int(400)));
        // Every slider whose key is an integer sweeps integers; the others sweep floats.
        for r in rows::ROWS.iter().filter(|r| r.present()) {
            let Control::Slider(_) = r.control else {
                continue;
            };
            let int = matches!(
                r.field().map(|f| f.kind),
                Some(inkterm_config::schema::Kind::Int { .. })
            );
            for v in values_for(r.key).expect("a slider") {
                assert_eq!(matches!(v, Val::Int(_)), int, "{}: {v:?}", r.key);
            }
        }
    }
}
