//! Tooling behind the `trim-sounds` bin (SPEC sound-pack 4, D173): stroke detection and
//! classification for the recorded source (`--propose`), and the cut / trim / normalise step
//! that turns a checked-in cut list into the committed `mech_*.wav` files.
//!
//! All positions are sample indices of the converted source (mono, 16-bit, 48 kHz, as
//! `tools/sounds/import-mechanical.sh` writes it). Nothing here touches the network or the
//! audio device.

use std::f64::consts::TAU;
use std::fmt::Write as _;

use crate::bank::MechClass;
use crate::dsp;
use crate::wav;

/// Sample rate of the source and of every output.
pub const RATE: u32 = 48_000;
/// Onset level: -40 dBFS as a linear fraction of full scale.
pub const ONSET_LEVEL: f32 = 0.01;
/// Tail level: -60 dBFS.
pub const TAIL_LEVEL: f32 = 0.001;
/// Samples in 2 ms: the onset must be at most this far from the start of a file.
pub const ONSET_WITHIN: usize = 96;
/// Samples kept before the first sample above -40 dBFS (faded in, so the file starts clean).
pub const LEAD_IN: usize = 16;
/// Linear fade-out at the end of every file: 5 ms.
pub const FADE_OUT: usize = 240;
/// Peak of the loudest down of each class, in dBFS.
pub const PEAK_TARGET_DB: f32 = -3.0;
/// Fewest and most variants per class and direction.
pub const MIN_VARIANTS: usize = 3;
/// See [`MIN_VARIANTS`].
pub const MAX_VARIANTS: usize = 5;
/// The expander threshold sits this far above the measured noise floor (D176).
pub const GATE_ABOVE_FLOOR_DB: f32 = 10.0;
/// Budget for all `mech_*.wav` together (SPEC 4): 768 KiB.
pub const BUDGET_BYTES: usize = 768 * 1024;
/// Shortest and longest gap, in milliseconds, between a down and the transient taken as its up.
pub const UP_GAP_MS: (f32, f32) = (30.0, 200.0);
/// An up is at least this much quieter than its down, in dB (otherwise the transient is taken
/// to be the next key's down).
pub const UP_QUIETER_DB: f32 = 3.0;

fn ms(samples: usize) -> f32 {
    samples as f32 * 1000.0 / RATE as f32
}

fn to_samples(ms: f32) -> usize {
    (ms * RATE as f32 / 1000.0) as usize
}

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

// ---------------------------------------------------------------- cut list

/// One cut: a range of the source that becomes `mech_<class>_<down|up>_<n>.wav`.
#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    /// Key class.
    pub class: MechClass,
    /// Release instead of press.
    pub up: bool,
    /// Variant number.
    pub n: usize,
    /// First sample of the range.
    pub start: usize,
    /// One past the last sample of the range.
    pub end: usize,
    /// Pitch factor of the resampler (D176): 0.84 plays lower and longer; 1.0 is untouched.
    pub pitch: f32,
    /// Gain in dB applied after the class normalisation (D176); 0.0 is untouched.
    pub gain_db: f32,
}

impl Cut {
    /// A cut without pitch change or extra gain.
    #[must_use]
    pub fn plain(class: MechClass, up: bool, n: usize, start: usize, end: usize) -> Self {
        Cut {
            class,
            up,
            n,
            start,
            end,
            pitch: 1.0,
            gain_db: 0.0,
        }
    }

    /// Output file name.
    #[must_use]
    pub fn file_name(&self) -> String {
        self.class.file_name(self.up, self.n)
    }
}

/// Parsed `mechanical-cuts.toml`.
#[derive(Debug, Clone, PartialEq)]
pub struct CutFile {
    /// File name of the source recording the ranges refer to.
    pub source: String,
    /// The cuts, in file order.
    pub cuts: Vec<Cut>,
}

/// Parse the cut list.
///
/// ```toml
/// source = "400167__majod__mechanical-keyboard-cherry-mx-brown.flac"
/// [[cut]]
/// class = "alpha"      # alpha | space | enter | backspace | modifier
/// dir = "down"         # down | up
/// n = 0
/// start = 1200         # samples of the converted 48 kHz mono source
/// end = 6900
/// pitch = 1.0          # optional: resampler pitch factor (D176)
/// gain_db = 0.0        # optional: gain after the class normalisation (D176)
/// ```
///
/// # Errors
/// A human-readable message for malformed TOML, unknown classes or directions, missing or
/// non-integer fields, a `pitch` outside 0.5..=2.0, a `gain_db` outside -24..=12 (both
/// optional, default 1.0 and 0.0) and duplicate `(class, dir, n)` entries.
pub fn parse_cuts(text: &str) -> Result<CutFile, String> {
    let table: toml::Table = text.parse().map_err(|e| format!("cut list: {e}"))?;
    let source = table
        .get("source")
        .and_then(toml::Value::as_str)
        .ok_or("cut list: missing string `source`")?
        .to_owned();
    let entries = table
        .get("cut")
        .and_then(toml::Value::as_array)
        .ok_or("cut list: missing [[cut]] entries")?;
    let mut cuts: Vec<Cut> = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        let t = e
            .as_table()
            .ok_or_else(|| format!("cut #{i}: not a table"))?;
        let class_name = t
            .get("class")
            .and_then(toml::Value::as_str)
            .ok_or_else(|| format!("cut #{i}: missing string `class`"))?;
        let class = MechClass::from_stem(class_name)
            .ok_or_else(|| format!("cut #{i}: unknown class `{class_name}`"))?;
        let up = match t.get("dir").and_then(toml::Value::as_str) {
            Some("down") => false,
            Some("up") => true,
            other => return Err(format!("cut #{i}: `dir` must be down or up, got {other:?}")),
        };
        let int = |key: &str| -> Result<usize, String> {
            t.get(key)
                .and_then(toml::Value::as_integer)
                .and_then(|v| usize::try_from(v).ok())
                .ok_or_else(|| format!("cut #{i}: `{key}` must be a non-negative integer"))
        };
        let float = |key: &str, default: f64, range: (f64, f64)| -> Result<f32, String> {
            let Some(v) = t.get(key) else {
                return Ok(default as f32);
            };
            v.as_float()
                .or_else(|| v.as_integer().map(|i| i as f64))
                .filter(|f| (range.0..=range.1).contains(f))
                .map(|f| f as f32)
                .ok_or_else(|| format!("cut #{i}: `{key}` must be a number in {range:?}"))
        };
        let cut = Cut {
            class,
            up,
            n: int("n")?,
            start: int("start")?,
            end: int("end")?,
            pitch: float("pitch", 1.0, (0.5, 2.0))?,
            gain_db: float("gain_db", 0.0, (-24.0, 12.0))?,
        };
        if cuts
            .iter()
            .any(|c| c.class == cut.class && c.up == cut.up && c.n == cut.n)
        {
            return Err(format!("cut #{i}: duplicate {}", cut.file_name()));
        }
        cuts.push(cut);
    }
    Ok(CutFile { source, cuts })
}

// ---------------------------------------------------------------- cutting

/// One finished output file.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    /// File name, `mech_<class>_<down|up>_<n>.wav`.
    pub name: String,
    /// Resampler pitch factor of the cut.
    pub pitch: f32,
    /// Gain in dB of the cut.
    pub gain_db: f32,
    /// WAV bytes.
    pub bytes: Vec<u8>,
    /// Cut range start (samples of the source).
    pub start: usize,
    /// Cut range end.
    pub end: usize,
}

/// Cut, gate, trim, resample and fade one range (SPEC 4 step 3, D176): the range passes the
/// downward expander (threshold `threshold_db`), everything but [`LEAD_IN`] samples before the
/// first sample above -40 dBFS is dropped, the tail is cut where the gated envelope stays below
/// -60 dBFS for 5 ms, the result is resampled by `cut.pitch`, the lead-in is faded in and a 5 ms
/// linear fade-out is applied.
///
/// # Errors
/// An empty or out-of-range cut, a range without a gated sample above -40 dBFS, or a result
/// longer than the class cap.
pub fn trim_one(src: &[i16], cut: &Cut, threshold_db: f32) -> Result<Vec<f32>, String> {
    let name = cut.file_name();
    if cut.start >= cut.end || cut.end > src.len() {
        return Err(format!(
            "{name}: cut {}..{} is empty or outside the source (0..{})",
            cut.start,
            cut.end,
            src.len()
        ));
    }
    // Warm the expander's envelope up on the 50 ms before the cut, then drop that part.
    let warm = cut.start.saturating_sub(to_samples(50.0));
    let raw: Vec<f32> = src[warm..cut.end]
        .iter()
        .map(|&s| f32::from(s) / 32768.0)
        .collect();
    let gated = dsp::expand(&raw, threshold_db);
    let x = &gated[cut.start - warm..];
    let onset = x
        .iter()
        .position(|s| s.abs() >= ONSET_LEVEL)
        .ok_or_else(|| format!("{name}: no sample above -40 dBFS in the gated cut"))?;
    let from = onset.saturating_sub(LEAD_IN);
    let lead = onset - from;
    // Tail: the first 1 ms block after the onset that starts 5 ms of gated silence.
    let quiet: Vec<bool> = x
        .chunks(BLOCK)
        .map(|c| c.iter().all(|s| s.abs() < TAIL_LEVEL))
        .collect();
    let first_block = onset / BLOCK + 1;
    let tail = (first_block..quiet.len())
        .find(|&b| {
            quiet[b..quiet.len().min(b + 5)].len() == 5 && quiet[b..b + 5].iter().all(|&q| q)
        })
        .map_or(x.len(), |b| (b * BLOCK).max(onset + 1));
    let mut y = dsp::resample(&x[from..tail], cut.pitch);
    let cap = to_samples(cut.class.max_ms(cut.up) as f32);
    if y.len() > cap {
        return Err(format!(
            "{name}: {:.1} ms is over the {} ms cap; shorten the cut",
            ms(y.len()),
            cut.class.max_ms(cut.up)
        ));
    }
    for (i, s) in y.iter_mut().take(lead).enumerate() {
        *s *= i as f32 / lead as f32;
    }
    let fade = FADE_OUT.min(y.len());
    let len = y.len();
    for (i, s) in y[len - fade..].iter_mut().enumerate() {
        *s *= 1.0 - (i + 1) as f32 / fade as f32;
    }
    Ok(y)
}

/// Result of [`render_cuts`].
#[derive(Debug, Clone, PartialEq)]
pub struct Rendered {
    /// Measured noise floor of the source in dBFS (median 1 ms peak).
    pub floor_db: f32,
    /// Expander threshold: the floor plus [`GATE_ABOVE_FLOOR_DB`].
    pub threshold_db: f32,
    /// Finished files, class by class (downs then ups).
    pub files: Vec<Output>,
    /// Classes without any cut: nothing is written for them and the engine stays silent for
    /// those keys until cuts exist. A class with some cuts must be complete.
    pub missing: Vec<MechClass>,
}

/// Render every cut: trim each range, normalise per class (the loudest **down** of a class
/// reaches [`PEAK_TARGET_DB`], the same gain applies to the class's downs and ups), and encode.
///
/// # Errors
/// Any [`trim_one`] error, a class that has cuts but fewer than [`MIN_VARIANTS`] or more than
/// [`MAX_VARIANTS`] variants in a direction or gaps in `n`, or a total over [`BUDGET_BYTES`].
pub fn render_cuts(src: &[i16], cuts: &[Cut]) -> Result<Rendered, String> {
    let mut missing = Vec::new();
    for class in MechClass::ALL {
        if !cuts.iter().any(|c| c.class == class) {
            missing.push(class);
            continue;
        }
        for up in [false, true] {
            let mut ns: Vec<usize> = cuts
                .iter()
                .filter(|c| c.class == class && c.up == up)
                .map(|c| c.n)
                .collect();
            ns.sort_unstable();
            let dir = if up { "up" } else { "down" };
            if !(MIN_VARIANTS..=MAX_VARIANTS).contains(&ns.len()) {
                return Err(format!(
                    "{} {dir}: {} variants, need {MIN_VARIANTS}..={MAX_VARIANTS}",
                    class.stem(),
                    ns.len()
                ));
            }
            if ns.iter().enumerate().any(|(i, &n)| i != n) {
                return Err(format!(
                    "{} {dir}: variant numbers must be 0..{} without gaps, got {ns:?}",
                    class.stem(),
                    ns.len()
                ));
            }
        }
    }
    let floor_db = dsp::noise_floor_db(src);
    let threshold_db = floor_db + GATE_ABOVE_FLOOR_DB;
    let mut trimmed = Vec::with_capacity(cuts.len());
    for cut in cuts {
        trimmed.push((cut, trim_one(src, cut, threshold_db)?));
    }
    let peak = |y: &[f32]| y.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    let target = 10f32.powf(PEAK_TARGET_DB / 20.0);
    let mut files = Vec::with_capacity(cuts.len());
    let mut total = 0;
    for class in MechClass::ALL.into_iter().filter(|c| !missing.contains(c)) {
        let loudest = trimmed
            .iter()
            .filter(|(c, _)| c.class == class && !c.up)
            .map(|(_, y)| peak(y))
            .fold(0.0f32, f32::max);
        if loudest <= 0.0 {
            return Err(format!("{}: silent downs", class.stem()));
        }
        let gain = target / loudest;
        for up in [false, true] {
            let mut group: Vec<_> = trimmed
                .iter()
                .filter(|(c, _)| c.class == class && c.up == up)
                .collect();
            group.sort_by_key(|(c, _)| c.n);
            for (cut, y) in group {
                let extra = 10f32.powf(cut.gain_db / 20.0);
                let pcm: Vec<i16> = y
                    .iter()
                    .map(|&s| {
                        (s * gain * extra * 32768.0)
                            .round()
                            .clamp(-32768.0, 32767.0) as i16
                    })
                    .collect();
                let bytes = wav::encode(RATE, &pcm);
                total += bytes.len();
                files.push(Output {
                    name: cut.file_name(),
                    pitch: cut.pitch,
                    gain_db: cut.gain_db,
                    bytes,
                    start: cut.start,
                    end: cut.end,
                });
            }
        }
    }
    if total > BUDGET_BYTES {
        return Err(format!(
            "{total} bytes is over the {BUDGET_BYTES} byte budget"
        ));
    }
    Ok(Rendered {
        floor_db,
        threshold_db,
        files,
        missing,
    })
}

// ---------------------------------------------------------------- analysis

/// Samples per envelope block: 1 ms.
const BLOCK: usize = 48;
/// FFT size for the spectral centroid (about 43 ms).
const FFT_N: usize = 2048;

/// Peak (linear, 0..1) of every 1 ms block.
#[must_use]
pub fn block_peaks(x: &[i16]) -> Vec<f32> {
    x.chunks(BLOCK)
        .map(|c| c.iter().map(|&s| f32::from(s).abs()).fold(0.0, f32::max) / 32768.0)
        .collect()
}

/// Onsets: block starts (sample indices) where the 1 ms peak reaches -40 dBFS and at least
/// doubles the loudest of the previous 6 ms, after a refractory pause of 15 ms.
#[must_use]
pub fn detect_onsets(x: &[i16]) -> Vec<usize> {
    let p = block_peaks(x);
    let mut out: Vec<usize> = Vec::new();
    let mut last: Option<usize> = None;
    for b in 6..p.len() {
        let before = p[b - 6..b].iter().copied().fold(0.0f32, f32::max);
        if p[b] >= ONSET_LEVEL && p[b] >= 2.0 * before && last.is_none_or(|l| b - l >= 15) {
            out.push(b * BLOCK);
            last = Some(b);
        }
    }
    out
}

/// Measured features of one stroke.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Features {
    /// Peak level in dBFS within the first 60 ms.
    pub peak_db: f32,
    /// Spectral centroid in Hz of the first 10..43 ms (up to the next onset; 150 Hz to 12 kHz).
    pub centroid_hz: f32,
    /// Share of the spectral energy (150 Hz to 12 kHz) below 800 Hz.
    pub low_ratio: f32,
    /// Milliseconds from the peak until the 1 ms envelope falls 20 dB, capped at the room
    /// before the next onset.
    pub decay_ms: f32,
    /// Quiet room before this onset, in milliseconds (since the previous onset).
    pub gap_before_ms: f32,
    /// Room after this onset until the next one, in milliseconds.
    pub gap_after_ms: f32,
}

fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -TAU / len as f64;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (ang * k as f64).sin_cos();
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
}

/// Spectral centroid (Hz) of the `len` samples (at most 2048) from `x[at..]` over 150 Hz to
/// 12 kHz with a Hann window.
#[must_use]
pub fn centroid(x: &[i16], at: usize, len: usize) -> (f32, f32) {
    let len = len.clamp(2, FFT_N);
    let mut re = vec![0.0f64; FFT_N];
    let mut im = vec![0.0f64; FFT_N];
    for (i, r) in re.iter_mut().take(len).enumerate() {
        let s = x.get(at + i).copied().unwrap_or(0);
        let w = 0.5 - 0.5 * (TAU * i as f64 / (len - 1) as f64).cos();
        *r = f64::from(s) / 32768.0 * w;
    }
    fft(&mut re, &mut im);
    let bin_hz = f64::from(RATE) / FFT_N as f64;
    let (mut num, mut den) = (0.0f64, 0.0f64);
    let (mut low, mut all) = (0.0f64, 0.0f64);
    for k in 1..FFT_N / 2 {
        let f = k as f64 * bin_hz;
        if !(150.0..=12_000.0).contains(&f) {
            continue;
        }
        let m = re[k].hypot(im[k]);
        num += f * m;
        den += m;
        all += m * m;
        if f <= 800.0 {
            low += m * m;
        }
    }
    if den > 0.0 {
        ((num / den) as f32, (low / all) as f32)
    } else {
        (0.0, 0.0)
    }
}

/// Features of the stroke starting at `onset`, given every onset of the recording.
#[must_use]
pub fn features(x: &[i16], onsets: &[usize], idx: usize) -> Features {
    let onset = onsets[idx];
    let prev = idx.checked_sub(1).map(|i| onsets[i]);
    let next = onsets.get(idx + 1).copied();
    let gap_before = prev.map_or(f32::INFINITY, |p| ms(onset - p));
    let gap_after = next.map_or(f32::INFINITY, |n| ms(n - onset));
    let from = onset.min(x.len());
    let peaks = block_peaks(&x[from..x.len().min(from + to_samples(400.0))]);
    let first60 = peaks.iter().take(60);
    let (pk_i, pk) = first60
        .enumerate()
        .fold((0, 0.0f32), |m, (i, &v)| if v > m.1 { (i, v) } else { m });
    let room = if gap_after.is_finite() {
        (gap_after as usize).min(400)
    } else {
        400
    };
    let limit = pk * 0.1;
    let decay = peaks
        .iter()
        .enumerate()
        .skip(pk_i)
        .take(room.saturating_sub(pk_i).max(1))
        .find(|&(_, &v)| v < limit)
        .map_or(room.saturating_sub(pk_i), |(i, _)| i - pk_i);
    let (centroid_hz, low_ratio) = centroid(
        x,
        onset,
        next.map_or(FFT_N, |n| (n - onset).clamp(to_samples(10.0), FFT_N)),
    );
    Features {
        peak_db: db(pk),
        centroid_hz,
        low_ratio,
        decay_ms: decay as f32,
        gap_before_ms: gap_before,
        gap_after_ms: gap_after,
    }
}

/// One detected stroke: a down and, when a quieter transient follows 30..200 ms later, its up.
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    /// Onset of the down.
    pub down: usize,
    /// Features of the down.
    pub down_features: Features,
    /// Onset and features of the paired up.
    pub up: Option<(usize, Features)>,
}

/// Detect strokes in the converted source (D173).
#[must_use]
pub fn detect_strokes(x: &[i16]) -> (Vec<usize>, Vec<Stroke>) {
    let onsets = detect_onsets(x);
    let feats: Vec<Features> = (0..onsets.len()).map(|i| features(x, &onsets, i)).collect();
    let mut strokes = Vec::new();
    let mut used = vec![false; onsets.len()];
    for i in 0..onsets.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let up = onsets.get(i + 1).and_then(|&n| {
            let gap = ms(n - onsets[i]);
            (gap >= UP_GAP_MS.0
                && gap <= UP_GAP_MS.1
                && feats[i + 1].peak_db <= feats[i].peak_db - UP_QUIETER_DB)
                .then_some(i + 1)
        });
        if let Some(j) = up {
            used[j] = true;
        }
        strokes.push(Stroke {
            down: onsets[i],
            down_features: feats[i],
            up: up.map(|j| (onsets[j], feats[j])),
        });
    }
    (onsets, strokes)
}

/// Text dump of every stroke, for reading the recording by eye.
#[must_use]
pub fn dump(strokes: &[Stroke]) -> String {
    let mut s = String::new();
    for (i, k) in strokes.iter().enumerate() {
        let f = k.down_features;
        let _ = write!(
            s,
            "{i:4} down@{:8} pk {:6.1} dB cen {:6.0} Hz low {:5.3} dec {:5.0} ms before {:7.0} after {:7.0}",
            k.down,
            f.peak_db,
            f.centroid_hz,
            f.low_ratio,
            f.decay_ms,
            f.gap_before_ms,
            f.gap_after_ms
        );
        if let Some((u, g)) = k.up {
            let _ = write!(
                s,
                " | up@{u:8} +{:5.1} ms pk {:6.1} dB cen {:6.0} Hz low {:5.3} dec {:5.0}",
                ms(u - k.down),
                g.peak_db,
                g.centroid_hz,
                g.low_ratio,
                g.decay_ms
            );
        }
        s.push('\n');
    }
    s
}

// ---------------------------------------------------------------- proposal

/// Quiet room required before a down and after a stroke's onset to call it clean, in ms.
const CLEAN_BEFORE_MS: f32 = 60.0;
const CLEAN_AFTER_MS: f32 = 45.0;
/// Share of clean downs taken as the large-key group (lowest centroid, longest decay) and as
/// the modifier group (quietest).
const GROUP_SHARE: f32 = 0.15;
/// Share of clean downs taken as the modifier group (the quietest ones).
const QUIET_SHARE: f32 = 0.35;
/// Linear peak a cut must keep after the expander to count as a stroke: -34 dBFS.
const SURVIVE_PEAK: f32 = 0.02;
/// Quietest downs below this peak are noise-level, not modifier candidates.
const MIN_PEAK_DB: f32 = -30.0;

/// A proposed cut with the features that picked it.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// The cut (its `n` is the rank within class and direction).
    pub cut: Cut,
    /// Features of the stroke the cut starts on.
    pub features: Features,
}

/// Result of `--propose`.
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    /// Proposed cuts, ready to be reviewed and saved as `mechanical-cuts.toml`.
    pub cuts: Vec<Candidate>,
    /// Large-key candidates (lowest centroid, longest decay), best first; not turned into
    /// cuts because the class split of the large group is not measurable (see `summary`).
    pub large: Vec<(usize, Features)>,
    /// Human-readable measurements and the reasons for the choices.
    pub summary: String,
}

fn percentile(v: &mut [f32], q: f32) -> f32 {
    v.sort_by(f32::total_cmp);
    v.get(((v.len() as f32 - 1.0) * q) as usize)
        .copied()
        .unwrap_or(0.0)
}

fn mad(v: &[f32], median: f32) -> f32 {
    let mut d: Vec<f32> = v.iter().map(|x| (x - median).abs()).collect();
    percentile(&mut d, 0.5).max(1e-6)
}

fn cut_range(
    x_len: usize,
    onset: usize,
    next: Option<usize>,
    cap_ms: u32,
) -> Option<(usize, usize)> {
    let start = onset.saturating_sub(48);
    let cap_end = start + to_samples(cap_ms as f32) - 1;
    let end = next
        .map_or(cap_end, |n| cap_end.min(n.saturating_sub(96)))
        .min(x_len);
    (end > start + to_samples(30.0)).then_some((start, end))
}

/// A measured value of a stroke.
type Feature = fn(&Features) -> f32;

/// The clean strokes of a recording and what is needed to cut them.
struct Analysis<'a> {
    x: &'a [i16],
    onsets: Vec<usize>,
    clean: Vec<Stroke>,
    /// Every paired up of the recording (onset, features), clean or not.
    all_ups: Vec<(usize, Features)>,
    /// Expander threshold in dBFS (measured floor plus 10 dB).
    threshold_db: f32,
}

impl Analysis<'_> {
    /// Whether the stroke at `onset` is still a stroke after the expander: its cut passes
    /// `trim_one` and keeps a gated peak of at least -34 dBFS.
    fn survives(&self, onset: usize, up: bool, class: MechClass, cap_ms: u32) -> bool {
        let Some((start, end)) = cut_range(self.x.len(), onset, self.next_onset(onset), cap_ms)
        else {
            return false;
        };
        let cut = Cut::plain(class, up, 0, start, end);
        trim_one(self.x, &cut, self.threshold_db)
            .is_ok_and(|y| y.iter().fold(0.0f32, |m, s| m.max(s.abs())) >= SURVIVE_PEAK)
    }

    fn next_onset(&self, at: usize) -> Option<usize> {
        self.onsets.iter().copied().find(|&o| o > at)
    }

    fn column(&self, key: Feature) -> Vec<f32> {
        self.clean.iter().map(|s| key(&s.down_features)).collect()
    }

    /// Indices of the clean downs ordered by `key`.
    fn order_by(&self, key: Feature, ascending: bool) -> Vec<usize> {
        let mut idx: Vec<usize> = (0..self.clean.len()).collect();
        idx.sort_by(|&a, &b| {
            let (p, q) = (
                key(&self.clean[a].down_features),
                key(&self.clean[b].down_features),
            );
            if ascending {
                p.total_cmp(&q)
            } else {
                q.total_cmp(&p)
            }
        });
        idx
    }

    /// Percentile table of the clean downs' features, as text.
    fn feature_table(&self) -> String {
        let mut out = String::new();
        let keys: [(&str, Feature); 4] = [
            ("peak dB", |f| f.peak_db),
            ("centroid Hz", |f| f.centroid_hz),
            ("low<800Hz share", |f| f.low_ratio),
            ("decay ms", |f| f.decay_ms),
        ];
        for (name, key) in keys {
            let mut v = self.column(key);
            let _ = writeln!(
                out,
                "clean downs {name}: p5 {:.2} p25 {:.2} p50 {:.2} p75 {:.2} p95 {:.2}",
                percentile(&mut v, 0.05),
                percentile(&mut v, 0.25),
                percentile(&mut v, 0.5),
                percentile(&mut v, 0.75),
                percentile(&mut v, 0.95)
            );
        }
        out
    }

    /// Large-key group: lowest centroid plus longest decay (D173). Returns the group's
    /// indices, the best ten as `(onset, features)` and the text on how well it separates.
    fn large_group(&self) -> (Vec<usize>, Vec<(usize, Features)>, String) {
        let n = self.clean.len();
        let mut order = self.large_order();
        let group = ((n as f32 * GROUP_SHARE) as usize).max(1);
        let best_ten = order
            .iter()
            .take(10)
            .map(|&i| (self.clean[i].down, self.clean[i].down_features))
            .collect();
        let text = order.first().map_or_else(String::new, |&i| {
            let (cens, decs) = (
                self.column(|f| f.centroid_hz),
                self.column(|f| f.decay_ms),
            );
            let (cm, dm) = (
                percentile(&mut cens.clone(), 0.5),
                percentile(&mut decs.clone(), 0.5),
            );
            let best = self.clean[i].down_features;
            format!(
                "large-key group (lowest centroid + longest decay, {group} strokes): best candidate \
                 centroid {:.0} Hz = {:+.1} MAD from the median, decay {:.0} ms = {:+.1} MAD; \
                 a separated cluster would sit beyond about -3 / +3 MAD\n",
                best.centroid_hz,
                (best.centroid_hz - cm) / mad(&cens, cm),
                best.decay_ms,
                (best.decay_ms - dm) / mad(&decs, dm)
            )
        });
        order.truncate(group);
        (order, best_ten, text)
    }

    /// Modifier group: the quietest clean downs that still stand out of the noise.
    fn quiet_group(&self) -> Vec<usize> {
        let mut quiet: Vec<usize> = self
            .order_by(|f| f.peak_db, true)
            .into_iter()
            .filter(|&i| self.clean[i].down_features.peak_db >= MIN_PEAK_DB)
            .collect();
        quiet.truncate(((self.clean.len() as f32 * QUIET_SHARE) as usize).max(1));
        quiet
    }

    /// The `MAX_VARIANTS` most typical strokes of `pool` that have a cuttable up, as cuts, and
    /// the clean-stroke indices used.
    fn pick(&self, class: MechClass, pool: &[usize]) -> (Vec<Candidate>, Vec<usize>) {
        let pool: Vec<usize> = pool
            .iter()
            .copied()
            .filter(|&i| {
                self.survives(self.clean[i].down, false, class, class.max_ms(false))
                    && self.clean[i]
                        .up
                        .is_some_and(|(at, _)| self.survives(at, true, class, class.max_ms(true)))
            })
            .collect();
        let med = |key: Feature| {
            let mut v: Vec<f32> = pool
                .iter()
                .map(|&i| key(&self.clean[i].down_features))
                .collect();
            percentile(&mut v, 0.5)
        };
        let (mc, mp) = (med(|f| f.centroid_hz), med(|f| f.peak_db));
        let distance = |i: usize| {
            let f = self.clean[i].down_features;
            (f.centroid_hz - mc).abs() / 1000.0 + (f.peak_db - mp).abs() / 6.0
        };
        let mut ranked = pool.clone();
        ranked.sort_by(|&a, &b| distance(a).total_cmp(&distance(b)));
        ranked.truncate(MAX_VARIANTS);
        let mut cuts = Vec::new();
        for (n, &i) in ranked.iter().enumerate() {
            let s = &self.clean[i];
            let Some((up_at, up_features)) = s.up else {
                continue;
            };
            for (up, at, features) in [(false, s.down, s.down_features), (true, up_at, up_features)]
            {
                if let Some((start, end)) =
                    cut_range(self.x.len(), at, self.next_onset(at), class.max_ms(up))
                {
                    cuts.push(Candidate {
                        cut: Cut::plain(class, up, n, start, end),
                        features,
                    });
                }
            }
        }
        (cuts, ranked)
    }

    /// Clean downs ordered by the large-key rank (lowest centroid + longest decay first).
    fn large_order(&self) -> Vec<usize> {
        let n = self.clean.len();
        let rank = |order: Vec<usize>| {
            let mut r = vec![0; n];
            for (pos, i) in order.into_iter().enumerate() {
                r[i] = pos;
            }
            r
        };
        let by_centroid = rank(self.order_by(|f| f.centroid_hz, true));
        let by_decay = rank(self.order_by(|f| f.decay_ms, false));
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by_key(|&i| by_centroid[i] + by_decay[i]);
        order
    }

    /// Cuts for a derived class (D176): the given clean strokes, one variant each. The up of
    /// a stroke is its own paired up when cuttable and unused, else the quietest unused up
    /// of the recording. `pitch` stretches the source ranges so the output stays inside the
    /// caps.
    fn derived(
        &self,
        class: MechClass,
        strokes: &[usize],
        pitch: f32,
        gain_db: f32,
        used_ups: &mut Vec<usize>,
    ) -> Vec<Candidate> {
        let cap = |up: bool| (class.max_ms(up) as f32 * pitch) as u32;
        let mut quietest: Vec<(usize, Features)> = self
            .all_ups
            .iter()
            .copied()
            .filter(|(at, f)| {
                f.peak_db >= MIN_PEAK_DB
                    && !used_ups.contains(at)
                    && self.survives(*at, true, class, cap(true))
            })
            .collect();
        quietest.sort_by(|a, b| a.1.peak_db.total_cmp(&b.1.peak_db));
        let mut cuts = Vec::new();
        for (n, &i) in strokes.iter().enumerate() {
            let s = &self.clean[i];
            if let Some((start, end)) =
                cut_range(self.x.len(), s.down, self.next_onset(s.down), cap(false))
            {
                cuts.push(Candidate {
                    cut: Cut {
                        pitch,
                        gain_db,
                        ..Cut::plain(class, false, n, start, end)
                    },
                    features: s.down_features,
                });
            }
            let own = s.up.filter(|(at, _)| {
                !used_ups.contains(at) && self.survives(*at, true, class, cap(true))
            });
            let up = own.or_else(|| {
                quietest
                    .iter()
                    .copied()
                    .find(|(at, _)| !used_ups.contains(at))
            });
            if let Some((at, features)) = up
                && let Some((start, end)) =
                    cut_range(self.x.len(), at, self.next_onset(at), cap(true))
            {
                used_ups.push(at);
                cuts.push(Candidate {
                    cut: Cut {
                        pitch,
                        gain_db,
                        ..Cut::plain(class, true, n, start, end)
                    },
                    features,
                });
            }
        }
        cuts
    }
}

/// Pitch factors of the derived large-key classes (D176).
const LARGE_PITCH: [(MechClass, f32); 3] = [
    (MechClass::Space, 0.84),
    (MechClass::Enter, 0.88),
    (MechClass::Backspace, 0.92),
];
/// Gain of the modifier class in dB (D176).
const MODIFIER_GAIN_DB: f32 = -3.0;

/// Analyse the converted source and propose cuts (D173): clean strokes only (60 ms of room
/// before, 45 ms after), classes by measured features, the most typical strokes per class.
/// `alpha` is cut from typical strokes; space, enter, backspace and modifier are derived from
/// strokes alpha does not use (D176).
#[must_use]
pub fn propose(x: &[i16]) -> Proposal {
    let (onsets, strokes) = detect_strokes(x);
    let total = (onsets.len(), strokes.len());
    let paired = strokes.iter().filter(|s| s.up.is_some()).count();
    let strokes_ups: Vec<(usize, Features)> = strokes.iter().filter_map(|s| s.up).collect();
    let clean: Vec<Stroke> = strokes
        .into_iter()
        .filter(|s| {
            let f = s.down_features;
            f.gap_before_ms >= CLEAN_BEFORE_MS && f.gap_after_ms >= CLEAN_AFTER_MS
        })
        .collect();
    let all_ups = strokes_ups;
    let a = Analysis {
        x,
        onsets,
        clean,
        all_ups,
        threshold_db: dsp::noise_floor_db(x) + GATE_ABOVE_FLOOR_DB,
    };
    let mut summary = format!(
        "{} onsets, {} strokes, {paired} with a paired up, {} clean (room >= {CLEAN_BEFORE_MS} ms \
         before, >= {CLEAN_AFTER_MS} ms after)\n",
        total.0,
        total.1,
        a.clean.len()
    );
    let _ = writeln!(
        summary,
        "noise floor (median 1 ms peak) {:.1} dBFS, expander threshold {:.1} dBFS",
        a.threshold_db - GATE_ABOVE_FLOOR_DB,
        a.threshold_db
    );
    summary.push_str(&a.feature_table());
    let (large_set, large, large_text) = a.large_group();
    summary.push_str(&large_text);
    let quiet_set = a.quiet_group();
    let alpha_pool: Vec<usize> = (0..a.clean.len())
        .filter(|i| !large_set.contains(i) && !quiet_set.contains(i))
        .collect();
    let (mut cuts, alpha_used) = a.pick(MechClass::Alpha, &alpha_pool);
    let mut used_ups: Vec<usize> = alpha_used
        .iter()
        .filter_map(|&i| a.clean[i].up.map(|(at, _)| at))
        .collect();
    // D176: the 15 lowest-centroid / longest-decay strokes alpha does not use, 5 per class.
    let big: Vec<usize> = a
        .large_order()
        .into_iter()
        .filter(|i| {
            !alpha_used.contains(i)
                && a.clean[*i].down_features.peak_db >= MIN_PEAK_DB
                && a.survives(a.clean[*i].down, false, MechClass::Space, 120)
        })
        .take(5 * LARGE_PITCH.len())
        .collect();
    for ((class, pitch), strokes) in LARGE_PITCH
        .into_iter()
        .zip(big.chunks(MAX_VARIANTS).chain(std::iter::repeat(&[][..])))
    {
        if strokes.len() < MAX_VARIANTS {
            let _ = writeln!(
                summary,
                "SHORTFALL: class {} gets {} of {MAX_VARIANTS} large-key strokes",
                class.stem(),
                strokes.len()
            );
        }
        if !strokes.is_empty() {
            cuts.extend(a.derived(class, strokes, pitch, 0.0, &mut used_ups));
        }
    }
    // D176: the 5 quietest downs (noise-level ones excluded) that alpha and the large keys skip.
    let quiet: Vec<usize> = a
        .order_by(|f| f.peak_db, true)
        .into_iter()
        .filter(|i| {
            !alpha_used.contains(i)
                && !big.contains(i)
                && a.clean[*i].down_features.peak_db >= MIN_PEAK_DB
                && a.survives(a.clean[*i].down, false, MechClass::Modifier, 120)
        })
        .take(MAX_VARIANTS)
        .collect();
    cuts.extend(a.derived(
        MechClass::Modifier,
        &quiet,
        1.0,
        MODIFIER_GAIN_DB,
        &mut used_ups,
    ));
    Proposal {
        cuts,
        large,
        summary,
    }
}

/// Render a proposal as a cut list with the measurements as comments.
#[must_use]
pub fn proposal_toml(source: &str, p: &Proposal) -> String {
    let mut s =
        String::from("# Proposed by `trim-sounds --propose` (D173, D176); review before use.\n");
    for l in p.summary.lines() {
        let _ = writeln!(s, "# {l}");
    }
    let _ = writeln!(s, "#\n# Best large-key candidates by the D173 rank:");
    for (at, f) in &p.large {
        let _ = writeln!(
            s,
            "#   onset {at}: peak {:.1} dB, centroid {:.0} Hz, low {:.2}, decay {:.0} ms",
            f.peak_db, f.centroid_hz, f.low_ratio, f.decay_ms
        );
    }
    let _ = writeln!(s, "\nsource = {}", toml::Value::String(source.to_owned()));
    for c in &p.cuts {
        let f = c.features;
        let _ = write!(
            s,
            "\n[[cut]] # peak {:.1} dB, centroid {:.0} Hz, low {:.2}, decay {:.0} ms\nclass = \"{}\"\ndir = \"{}\"\nn = {}\nstart = {}\nend = {}\npitch = {:.2}\ngain_db = {:.1}\n",
            f.peak_db,
            f.centroid_hz,
            f.low_ratio,
            f.decay_ms,
            c.cut.class.stem(),
            if c.cut.up { "up" } else { "down" },
            c.cut.n,
            c.cut.start,
            c.cut.end,
            c.cut.pitch,
            c.cut.gain_db
        );
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Silence with decaying clicks (alternating sign) of the given peak starting at each
    /// position.
    fn clicks(len: usize, at: &[(usize, i16)]) -> Vec<i16> {
        let mut x = vec![0i16; len];
        for &(pos, peak) in at {
            for i in 0..2400 {
                let env = f32::from(peak) * (-(i as f32) / 300.0).exp();
                if let Some(s) = x.get_mut(pos + i) {
                    *s = s.saturating_add((env * if i % 2 == 0 { 1.0 } else { -1.0 }) as i16);
                }
            }
        }
        x
    }

    fn cut(class: MechClass, up: bool, n: usize, start: usize, end: usize) -> Cut {
        Cut::plain(class, up, n, start, end)
    }

    #[test]
    fn parses_a_cut_list_and_rejects_bad_ones() {
        let ok = "source = \"s.flac\"\n[[cut]]\nclass = \"enter\"\ndir = \"up\"\nn = 2\nstart = 10\nend = 20\n";
        let f = parse_cuts(ok).unwrap();
        assert_eq!(f.source, "s.flac");
        assert_eq!(f.cuts, vec![cut(MechClass::Enter, true, 2, 10, 20)]);
        let tuned = ok.replace("end = 20\n", "end = 20\npitch = 0.88\ngain_db = -3\n");
        let c = &parse_cuts(&tuned).unwrap().cuts[0];
        assert!((c.pitch - 0.88).abs() < 1e-6 && (c.gain_db + 3.0).abs() < 1e-6);
        assert!(parse_cuts(&ok.replace("end = 20\n", "end = 20\npitch = 9.0\n")).is_err());
        assert!(parse_cuts(&ok.replace("end = 20\n", "end = 20\ngain_db = \"x\"\n")).is_err());
        for (bad, why) in [
            (ok.replace("enter", "tab"), "unknown class"),
            (ok.replace("\"up\"", "\"sideways\""), "bad dir"),
            (ok.replace("start = 10", "start = -1"), "negative"),
            (
                format!("{ok}{}", &ok[ok.find("[[cut]]").unwrap()..]),
                "duplicate",
            ),
            ("source = 1".to_owned(), "not a string"),
            ("not toml [".to_owned(), "syntax"),
        ] {
            assert!(parse_cuts(&bad).is_err(), "{why} must be rejected");
        }
    }

    #[test]
    fn trim_rejects_out_of_range_empty_silent_and_over_cap_cuts() {
        let x = clicks(20_000, &[(1000, 20_000)]);
        let alpha = |s, e| cut(MechClass::Alpha, false, 0, s, e);
        assert!(
            trim_one(&x, &alpha(0, 20_001), -90.0)
                .unwrap_err()
                .contains("outside")
        );
        assert!(
            trim_one(&x, &alpha(500, 500), -90.0)
                .unwrap_err()
                .contains("empty")
        );
        assert!(
            trim_one(&x, &alpha(15_000, 19_000), -90.0)
                .unwrap_err()
                .contains("no sample")
        );
        // 120 ms = 5760 samples is the alpha down cap; the decay never reaches -60 dBFS inside
        // a longer cut only when it is noisy, so a 10000-sample click tail is over the cap.
        let noisy: Vec<i16> = (0..20_000)
            .map(|i| if i % 2 == 0 { 400 } else { -400 })
            .collect();
        assert!(
            trim_one(&noisy, &alpha(0, 8000), -90.0)
                .unwrap_err()
                .contains("cap")
        );
        assert!(trim_one(&noisy, &alpha(0, 5000), -90.0).is_ok());
    }

    #[test]
    fn trim_keeps_a_short_lead_in_cuts_the_tail_and_fades_both_ends() {
        let x = clicks(20_000, &[(1000, 20_000)]);
        let y = trim_one(&x, &cut(MechClass::Alpha, false, 0, 0, 12_000), -90.0).unwrap();
        // Starts LEAD_IN samples before the onset (the onset is the first sample at 1000).
        assert!(y[0].abs() < f32::EPSILON);
        let first = y.iter().position(|s| s.abs() >= ONSET_LEVEL).unwrap();
        assert_eq!(first, LEAD_IN);
        // The tail below -60 dBFS is gone: the 300-sample time constant crosses it well
        // before 2400 samples.
        assert!(y.len() < 2400 + LEAD_IN, "{}", y.len());
        assert!(y.len() > 1000);
        assert!(
            y.last().unwrap().abs() < f32::EPSILON,
            "fade-out ends at zero"
        );
    }

    #[test]
    fn render_normalises_per_class_with_one_gain_for_downs_and_ups() {
        let mut x = clicks(60_000, &[]);
        let mut cuts = Vec::new();
        // Alpha only: three downs and three ups of different loudness (ups quieter).
        for up in [false, true] {
            for n in 0..3 {
                let pos = 2000 + 8000 * (n + 3 * usize::from(up));
                let peak = 8000 / (1 + i16::from(up)) / (1 + i16::from(n % 2 == 1));
                let c = clicks(60_000, &[(pos, peak)]);
                for (a, b) in x.iter_mut().zip(&c) {
                    *a = a.saturating_add(*b);
                }
                cuts.push(cut(MechClass::Alpha, up, n, pos - 100, pos + 3000));
            }
        }
        // The classes without cuts are reported as missing, not an error.
        let r = render_cuts(&x, &cuts).unwrap();
        assert_eq!(
            r.missing,
            vec![
                MechClass::Space,
                MechClass::Enter,
                MechClass::Backspace,
                MechClass::Modifier
            ]
        );
        assert_eq!(r.files.len(), 6);
        let peaks: Vec<(String, i16)> = r
            .files
            .iter()
            .map(|f| {
                let w = wav::decode(&f.bytes).unwrap();
                (
                    f.name.clone(),
                    w.samples.iter().map(|s| s.abs()).max().unwrap(),
                )
            })
            .collect();
        let target = (32768.0 * 10f32.powf(PEAK_TARGET_DB / 20.0)) as i16;
        let loudest_down = peaks
            .iter()
            .filter(|(n, _)| n.contains("down"))
            .map(|p| p.1)
            .max()
            .unwrap();
        assert!(
            (loudest_down - target).abs() <= 2,
            "{loudest_down} vs {target}"
        );
        assert!(
            peaks
                .iter()
                .filter(|(n, _)| n.contains("up"))
                .all(|p| p.1 < loudest_down)
        );
        // Output names and the cut ranges are reported for ASSETS.md.
        assert_eq!(r.files[0].name, "mech_alpha_down_0.wav");
        assert_eq!(r.files[0].start, cuts[0].start);
    }

    #[test]
    fn render_rejects_incomplete_classes_gaps_and_the_budget() {
        let x = clicks(60_000, &[(2000, 8000), (12_000, 8000), (22_000, 8000)]);
        let mk = |n: usize, up: bool, at: usize| cut(MechClass::Alpha, up, n, at - 100, at + 3000);
        let full: Vec<Cut> = (0..3)
            .flat_map(|n| {
                [
                    mk(n, false, 2000 + n * 10_000),
                    mk(n, true, 2000 + n * 10_000),
                ]
            })
            .collect();
        assert!(render_cuts(&x, &full).is_ok());
        // Only two ups: a class with cuts must be complete.
        let mut two_ups = full.clone();
        two_ups.pop();
        assert!(render_cuts(&x, &two_ups).unwrap_err().contains("variants"));
        // Variant numbers with a gap.
        let mut gap = full.clone();
        gap[0].n = 7;
        assert!(render_cuts(&x, &gap).unwrap_err().contains("without gaps"));
        // An out-of-range cut fails the whole run.
        let mut far = full;
        far[1].end = 999_999;
        assert!(render_cuts(&x, &far).unwrap_err().contains("outside"));
    }

    #[test]
    fn detects_clicks_and_pairs_a_quieter_transient_as_the_up() {
        // Down at 0.2 s, up (-12 dB) 80 ms later, a lone down 1 s later.
        let at = [
            (9600, 20_000i16),
            (9600 + 3840, 5000),
            (9600 + 48_000, 20_000),
        ];
        let x = clicks(120_000, &at);
        let on = detect_onsets(&x);
        assert_eq!(on.len(), 3, "{on:?}");
        for (o, (p, _)) in on.iter().zip(at) {
            assert!(o.abs_diff(p) <= BLOCK, "{o} vs {p}");
        }
        let (_, strokes) = detect_strokes(&x);
        assert_eq!(strokes.len(), 2);
        assert!(strokes[0].up.is_some());
        assert!(strokes[1].up.is_none());
    }

    #[test]
    fn propose_survives_short_and_silent_input() {
        for x in [vec![], vec![0i16; 4800], clicks(4800, &[(1000, 20_000)])] {
            let p = propose(&x);
            assert!(p.cuts.len() <= 50);
        }
        // Noise of 0.1 s: far fewer than 15 large-key strokes, reported, no panic.
        let noise: Vec<i16> = (0..4800)
            .map(|i| if i % 2 == 0 { 300 } else { -300 })
            .collect();
        let p = propose(&noise);
        assert!(p.summary.contains("SHORTFALL"), "{}", p.summary);
    }

    #[test]
    fn centroid_follows_pitch() {
        let tone = |hz: f32| -> Vec<i16> {
            (0..4096)
                .map(|i| ((TAU as f32 * hz * i as f32 / RATE as f32).sin() * 10_000.0) as i16)
                .collect()
        };
        let low = centroid(&tone(400.0), 0, 2048).0;
        let high = centroid(&tone(4000.0), 0, 2048).0;
        assert!((300.0..600.0).contains(&low), "{low}");
        assert!((3500.0..4500.0).contains(&high), "{high}");
        assert!(centroid(&tone(400.0), 0, 2048).1 > 0.8);
    }
}
