//! The clips of the AI status actor (docs/specs/ai-motion.md sections 3 and 4, D357): 62 Google
//! Noto animated emoji (CC BY 4.0) as animated WebP files of 96 px, made by
//! `scripts/noto-motion.py`. A clip is decoded whole when it is picked, into the encoding of the
//! figure atlas (premultiplied LINEAR RGBA8, as the wanderer's bitmap); the application chooses
//! frames and hands them to [`crate::gpu::Renderer::set_actors`].

use std::io::Cursor;

use image::AnimationDecoder;
use image::codecs::webp::WebPDecoder;

use crate::wanderer::raster::srgb_to_linear;

/// Side of every shipped frame, px: the 48 pt box at 2x.
pub const CLIP_PX: u32 = 96;

/// What a clip is shown for (FR-ACT-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    Working,
    Blocked,
    Done,
    Error,
    Mood,
}

/// One shipped file of `assets/motion/`; the application reads it from its bundle.
#[derive(Debug)]
pub struct ClipFile {
    /// File name without extension; the value of the pin keys in the config file.
    pub name: &'static str,
    pub group: Group,
}

impl ClipFile {
    #[must_use]
    pub fn file_name(&self) -> String {
        format!("{}.webp", self.name)
    }
}

macro_rules! clip {
    ($group:ident, $name:literal) => {
        ClipFile {
            name: $name,
            group: Group::$group,
        }
    };
}

/// Every shipped clip, group by group (`scripts/noto-motion.tsv`).
pub static CLIPS: [ClipFile; 62] = [
    clip!(Working, "thinking-face"),
    clip!(Working, "brain"),
    clip!(Working, "robot"),
    clip!(Working, "monocle"),
    clip!(Working, "nerd-face"),
    clip!(Working, "writing-hand"),
    clip!(Working, "laptop"),
    clip!(Working, "gear"),
    clip!(Working, "hourglass"),
    clip!(Working, "light-bulb"),
    clip!(Working, "crystal-ball"),
    clip!(Working, "magic-wand"),
    clip!(Working, "sparkles"),
    clip!(Working, "magnifying-glass"),
    clip!(Working, "eyes"),
    clip!(Working, "speech-bubble"),
    clip!(Working, "books"),
    clip!(Working, "cooking"),
    clip!(Working, "snail"),
    clip!(Blocked, "bellhop-bell"),
    clip!(Blocked, "bell"),
    clip!(Blocked, "wave"),
    clip!(Blocked, "raised-eyebrow"),
    clip!(Blocked, "locked"),
    clip!(Blocked, "warning"),
    clip!(Blocked, "folded-hands"),
    clip!(Done, "check-mark"),
    clip!(Done, "party-popper"),
    clip!(Done, "confetti-ball"),
    clip!(Done, "partying-face"),
    clip!(Done, "rocket"),
    clip!(Done, "trophy"),
    clip!(Done, "100"),
    clip!(Done, "clap"),
    clip!(Done, "thumbs-up"),
    clip!(Done, "salute"),
    clip!(Done, "direct-hit"),
    clip!(Done, "fireworks"),
    clip!(Done, "star-struck"),
    clip!(Done, "sunglasses"),
    clip!(Done, "heart-eyes-cat"),
    clip!(Error, "cross-mark"),
    clip!(Error, "skull"),
    clip!(Error, "x-eyes"),
    clip!(Error, "melting"),
    clip!(Error, "mind-blown"),
    clip!(Error, "collision"),
    clip!(Error, "bomb"),
    clip!(Error, "bug"),
    clip!(Error, "fire"),
    clip!(Error, "broken-chain"),
    clip!(Error, "sweat"),
    clip!(Error, "rolling-eyes"),
    clip!(Error, "scream-cat"),
    clip!(Mood, "coffee"),
    clip!(Mood, "yawn"),
    clip!(Mood, "sleep"),
    clip!(Mood, "ghost"),
    clip!(Mood, "owl"),
    clip!(Mood, "smiley-cat"),
    clip!(Mood, "hatching-chick"),
    clip!(Mood, "plant"),
];

/// The clips of `group`, in catalog order.
pub fn clips_of(group: Group) -> impl Iterator<Item = &'static ClipFile> {
    CLIPS.iter().filter(move |c| c.group == group)
}

/// A decoded clip.
pub struct Clip {
    /// `CLIP_PX` square, premultiplied linear RGBA8, row-major.
    frames: Vec<Vec<u8>>,
    /// When each frame ends, s from the start of the clip.
    ends: Vec<f64>,
}

impl std::fmt::Debug for Clip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Clip")
            .field("frames", &self.frames.len())
            .field("seconds", &self.seconds())
            .finish_non_exhaustive()
    }
}

impl Clip {
    /// Decodes every frame of an animated WebP file of `CLIP_PX` square.
    ///
    /// # Errors
    /// When the bytes are not such a file.
    pub fn decode(webp: &[u8]) -> Result<Self, String> {
        let linear: Vec<f32> = (0..=255).map(srgb_to_linear).collect();
        let decoder = WebPDecoder::new(Cursor::new(webp)).map_err(|e| e.to_string())?;
        let (mut frames, mut ends, mut at) = (Vec::new(), Vec::new(), 0.0);
        for frame in decoder.into_frames() {
            let frame = frame.map_err(|e| e.to_string())?;
            let (ms, per) = frame.delay().numer_denom_ms();
            at += f64::from(ms) / f64::from(per.max(1)) / 1000.0;
            let mut px = frame.into_buffer();
            if px.dimensions() != (CLIP_PX, CLIP_PX) {
                return Err(format!("frame of {:?} px", px.dimensions()));
            }
            for p in px.pixels_mut() {
                let a = f32::from(p.0[3]);
                for c in &mut p.0[..3] {
                    *c = (linear[usize::from(*c)] * a + 0.5) as u8;
                }
            }
            frames.push(px.into_raw());
            ends.push(at);
        }
        if frames.is_empty() || at <= 0.0 {
            return Err("no frames".to_owned());
        }
        Ok(Self { frames, ends })
    }

    #[must_use]
    pub fn frames(&self) -> usize {
        self.frames.len()
    }

    /// Length of one play, s.
    #[must_use]
    pub fn seconds(&self) -> f64 {
        self.ends.last().copied().unwrap_or(0.0)
    }

    /// The frame shown `t` seconds after the start (the clip repeats) and how long it still
    /// stays, s.
    #[must_use]
    pub fn frame_at(&self, t: f64) -> (usize, f64) {
        let t = t.max(0.0) % self.seconds();
        let k = self
            .ends
            .partition_point(|&end| end <= t)
            .min(self.ends.len() - 1);
        (k, self.ends[k] - t)
    }

    /// Frame `k` as a `side` px square: as it is at [`CLIP_PX`], else each pixel is the mean of
    /// the area it covers (`side` is at most `CLIP_PX`: 48 on a 1x display).
    #[must_use]
    pub fn scaled(&self, k: usize, side: u32) -> Vec<u8> {
        let src = &self.frames[k];
        let side = side.clamp(1, CLIP_PX);
        if side == CLIP_PX {
            return src.clone();
        }
        let (n, step) = (CLIP_PX as usize, CLIP_PX as f32 / side as f32);
        // Per output index: the source indices it covers and the covered part of each.
        let spans: Vec<Vec<(usize, f32)>> = (0..side)
            .map(|i| {
                let (a, b) = (i as f32 * step, (i + 1) as f32 * step);
                (a as usize..n.min(b.ceil() as usize))
                    .map(|s| (s, (b.min(s as f32 + 1.0) - a.max(s as f32)) / step))
                    .collect()
            })
            .collect();
        let mut out = Vec::with_capacity((side * side * 4) as usize);
        for rows in &spans {
            for cols in &spans {
                let mut sum = [0.0_f32; 4];
                for &(y, wy) in rows {
                    for &(x, wx) in cols {
                        for (c, v) in sum.iter_mut().enumerate() {
                            *v += f32::from(src[(y * n + x) * 4 + c]) * wy * wx;
                        }
                    }
                }
                out.extend(sum.map(|v| (v + 0.5) as u8));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (name, group, frames, milliseconds) of the ASSETS.md table.
    fn listed() -> Vec<(String, String, usize, u32)> {
        include_str!("../../../assets/ASSETS.md")
            .lines()
            .filter_map(|l| l.strip_prefix("| `motion/"))
            .map(|l| {
                let f: Vec<&str> = l.split('|').map(str::trim).collect();
                (
                    f[0].trim_end_matches(".webp`").to_owned(),
                    f[1].to_owned(),
                    f[3].parse().expect("frames"),
                    f[4].parse().expect("length"),
                )
            })
            .collect()
    }

    /// Every shipped file decodes to the frames and the length the asset list states, its
    /// corners are transparent (no frame leaves a trail) and it is credited in NOTICE.
    #[test]
    fn every_clip_decodes_as_listed() {
        let listed = listed();
        assert_eq!(listed.len(), CLIPS.len());
        let notice = include_str!("../../../NOTICE");
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/motion");
        let dir = &dir;
        std::thread::scope(|s| {
            for (chunk, rows) in CLIPS.chunks(16).zip(listed.chunks(16)) {
                s.spawn(move || {
                    for (c, (name, group, frames, ms)) in chunk.iter().zip(rows) {
                        assert_eq!(c.name, name);
                        assert_eq!(format!("{:?}", c.group).to_lowercase(), *group, "{name}");
                        let clip =
                            Clip::decode(&std::fs::read(dir.join(c.file_name())).expect(name))
                                .expect(name);
                        assert_eq!(clip.frames(), *frames, "{name}");
                        let want = f64::from(*ms) / 1000.0;
                        assert!((clip.seconds() - want).abs() < 1e-6, "{name}");
                        for k in [0, frames / 2, frames - 1] {
                            let px = clip.scaled(k, CLIP_PX);
                            assert_eq!(px[3], 0, "{name}: frame {k} corner");
                        }
                        let seen = |k| clip.scaled(k, CLIP_PX).chunks(4).any(|p| p[3] > 200);
                        assert!((0..*frames).any(seen), "{name}: empty");
                        let credit = format!("(shipped as assets/motion/{name}.webp)");
                        assert!(notice.contains(&credit), "{credit}");
                    }
                });
            }
        });
    }

    #[test]
    fn groups_and_names() {
        let count = |g| clips_of(g).count();
        assert_eq!(
            [
                Group::Working,
                Group::Blocked,
                Group::Done,
                Group::Error,
                Group::Mood
            ]
            .map(count),
            [19, 7, 15, 13, 8]
        );
        let mut names: Vec<_> = CLIPS.iter().map(|c| c.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), CLIPS.len());
        assert!(Clip::decode(b"RIFF").is_err());
    }

    /// Two frames of 0.1 s and 0.2 s, the second opaque white on its left half.
    fn clip() -> Clip {
        let n = CLIP_PX as usize;
        let half = (0..n * n)
            .flat_map(|i| [if i % n < n / 2 { 255 } else { 0 }; 4])
            .collect();
        Clip {
            frames: vec![vec![0; n * n * 4], half],
            ends: vec![0.1, 0.3],
        }
    }

    #[test]
    fn frames_follow_the_clock_and_repeat() {
        let c = clip();
        let at = |t: f64| {
            let (k, left) = c.frame_at(t);
            (k, (left * 1000.0).round() as i64)
        };
        assert_eq!(at(0.0), (0, 100));
        assert_eq!(at(0.05), (0, 50));
        assert_eq!(at(0.1), (1, 200));
        assert_eq!(at(0.35), (0, 50));
        assert_eq!(at(-1.0), (0, 100));
    }

    #[test]
    fn scaling_keeps_the_mean() {
        let c = clip();
        for side in [48_u32, 72, 1] {
            let px = c.scaled(1, side);
            assert_eq!(px.len(), (side * side * 4) as usize);
            let mean = px.iter().map(|&v| f64::from(v)).sum::<f64>() / px.len() as f64;
            assert!((mean - 127.5).abs() < 1.0, "{side}: {mean}");
        }
        assert_eq!(c.scaled(1, 48)[..4], [255; 4]);
        assert_eq!(c.scaled(1, 48)[47 * 4..48 * 4], [0; 4]);
        assert_eq!(c.scaled(1, 500).len(), (CLIP_PX * CLIP_PX * 4) as usize);
    }
}
