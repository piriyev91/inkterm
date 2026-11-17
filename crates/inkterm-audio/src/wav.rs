//! Minimal RIFF/WAVE reader and writer: mono, 16-bit PCM only (what `gen-sounds` writes).

use std::fmt;

/// Size of the canonical header written by [`encode`].
const HEADER_LEN: usize = 44;

/// Decoded mono 16-bit PCM audio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wav {
    /// Sample rate in Hz.
    pub sample_rate: u32,
    /// Samples, one per frame.
    pub samples: Vec<i16>,
}

impl Wav {
    /// Samples converted to `f32` in -1.0..1.0.
    #[must_use]
    pub fn to_f32(&self) -> Vec<f32> {
        self.samples
            .iter()
            .map(|&s| f32::from(s) / 32768.0)
            .collect()
    }
}

/// Why a WAV file was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WavError {
    /// Missing or wrong RIFF/WAVE signature.
    NotWave,
    /// A chunk header or body runs past the end of the data.
    Truncated,
    /// No `fmt ` chunk before the data chunk.
    MissingFormat,
    /// No `data` chunk.
    MissingData,
    /// Not mono 16-bit integer PCM.
    Unsupported,
}

impl fmt::Display for WavError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotWave => "not a RIFF/WAVE file",
            Self::Truncated => "truncated WAV chunk",
            Self::MissingFormat => "no fmt chunk",
            Self::MissingData => "no data chunk",
            Self::Unsupported => "only mono 16-bit PCM is supported",
        })
    }
}

impl std::error::Error for WavError {}

/// Encode mono 16-bit PCM as a canonical 44-byte-header WAV file.
///
/// Data beyond 4 GiB is not representable in WAV and gives a header that saturates.
#[must_use]
pub fn encode(sample_rate: u32, samples: &[i16]) -> Vec<u8> {
    let data_len = u32::try_from(samples.len() * 2).unwrap_or(u32::MAX);
    let mut out = Vec::with_capacity(HEADER_LEN + samples.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// Decode a mono 16-bit PCM WAV file. Unknown chunks are skipped.
///
/// # Errors
/// Returns a [`WavError`] when the data is not a well-formed mono 16-bit PCM WAV.
pub fn decode(bytes: &[u8]) -> Result<Wav, WavError> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(WavError::NotWave);
    }
    let mut pos = 12;
    let mut sample_rate = None;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let len = u32_at(bytes, pos + 4).ok_or(WavError::Truncated)? as usize;
        let body = pos + 8;
        let end = body.checked_add(len).ok_or(WavError::Truncated)?;
        if end > bytes.len() {
            return Err(WavError::Truncated);
        }
        if id == b"fmt " {
            let tag = u16_at(bytes, body).ok_or(WavError::Truncated)?;
            let channels = u16_at(bytes, body + 2).ok_or(WavError::Truncated)?;
            let rate = u32_at(bytes, body + 4).ok_or(WavError::Truncated)?;
            let bits = u16_at(bytes, body + 14).ok_or(WavError::Truncated)?;
            if tag != 1 || channels != 1 || bits != 16 || rate == 0 {
                return Err(WavError::Unsupported);
            }
            sample_rate = Some(rate);
        } else if id == b"data" {
            let sample_rate = sample_rate.ok_or(WavError::MissingFormat)?;
            let samples = bytes[body..end]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| i16::from_le_bytes(*c))
                .collect();
            return Ok(Wav {
                sample_rate,
                samples,
            });
        }
        pos = end + (len & 1); // chunks are word aligned
    }
    Err(WavError::MissingData)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let samples: Vec<i16> = (0..1000).map(|i| (i * 37 - 18_000) as i16).collect();
        let bytes = encode(48_000, &samples);
        assert_eq!(bytes.len(), 44 + 2000);
        let w = decode(&bytes).unwrap();
        assert_eq!(w.sample_rate, 48_000);
        assert_eq!(w.samples, samples);
        assert!((w.to_f32()[0] + 18_000.0 / 32768.0).abs() < 1e-6);
    }

    #[test]
    fn skips_unknown_chunks_and_rejects_bad_input() {
        let mut bytes = encode(44_100, &[1, 2, 3]);
        // Insert an odd-sized LIST chunk (with pad byte) before the data chunk.
        let extra = [b"LIST".as_slice(), &3u32.to_le_bytes(), &[9, 9, 9, 0]].concat();
        bytes.splice(36..36, extra);
        assert_eq!(decode(&bytes).unwrap().samples, vec![1, 2, 3]);

        assert_eq!(decode(b"nope").unwrap_err(), WavError::NotWave);
        let good = encode(48_000, &[1, 2, 3, 4]);
        assert_eq!(
            decode(&good[..good.len() - 3]).unwrap_err(),
            WavError::Truncated
        );
        let mut stereo = good.clone();
        stereo[22] = 2;
        assert_eq!(decode(&stereo).unwrap_err(), WavError::Unsupported);
        let mut float = good;
        float[20] = 3;
        assert_eq!(decode(&float).unwrap_err(), WavError::Unsupported);
        assert_eq!(
            decode(&good_header_only()).unwrap_err(),
            WavError::MissingData
        );
    }

    fn good_header_only() -> Vec<u8> {
        encode(48_000, &[])[..36].to_vec()
    }
}
