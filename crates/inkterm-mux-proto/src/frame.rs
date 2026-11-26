//! Frame codec (D-SS-16).
//!
//! Wire form: `length: u32 BE` | `type: u8` | `payload`. `length` counts the type byte and the
//! payload, so the smallest legal value is 1 (an empty payload) and `0` is malformed. The
//! payload cap is per frame type: [`MAX_CONTROL_PAYLOAD`] for control frames,
//! [`MAX_DATA_PAYLOAD`] for every data frame.
//!
//! The decoder validates the header before it buffers a body: an oversized or unknown frame
//! is rejected from its first five bytes and nothing is allocated for it. Any error is sticky
//! (the spec closes the connection).

use std::fmt;

/// Control payload cap: the session file cap (`layout/session.rs:29`).
pub const MAX_CONTROL_PAYLOAD: usize = 4 * 1024 * 1024;
/// Data payload cap: the PTY read chunk (`pane.rs:23`).
pub const MAX_DATA_PAYLOAD: usize = 64 * 1024;
/// Length prefix plus type byte.
pub const HEADER_LEN: usize = 5;

/// The 1-byte frame type. Values are part of the wire format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum FrameType {
    /// JSON control message.
    Control = 0x01,
    /// Data: first frame of a data connection (JSON).
    Subscribe = 0x02,
    /// Data: size the following bytes were produced for (JSON).
    Sized = 0x03,
    /// Data: attach image chunk (raw).
    Replay = 0x04,
    /// Data: end of the attach image (empty).
    Live = 0x05,
    /// Data: PTY output (raw).
    Bytes = 0x06,
    /// Data: the child ended (JSON).
    Exit = 0x07,
    /// Data: keys, paste, mouse reports (raw).
    Input = 0x08,
    /// Data: size request (JSON).
    Resize = 0x09,
    /// Data: focus report (JSON).
    Focus = 0x0A,
    /// Data: request a resync, C -> S (empty, D-SS-73).
    Resync = 0x0B,
}

impl FrameType {
    /// Maps a wire byte to a type; `None` for an unknown value.
    #[must_use]
    pub fn from_byte(byte: u8) -> Option<Self> {
        Some(match byte {
            0x01 => Self::Control,
            0x02 => Self::Subscribe,
            0x03 => Self::Sized,
            0x04 => Self::Replay,
            0x05 => Self::Live,
            0x06 => Self::Bytes,
            0x07 => Self::Exit,
            0x08 => Self::Input,
            0x09 => Self::Resize,
            0x0A => Self::Focus,
            0x0B => Self::Resync,
            _ => return None,
        })
    }

    /// The wire byte.
    #[must_use]
    pub fn byte(self) -> u8 {
        self as u8
    }

    /// Payload cap of this type.
    #[must_use]
    pub fn cap(self) -> usize {
        match self {
            Self::Control => MAX_CONTROL_PAYLOAD,
            _ => MAX_DATA_PAYLOAD,
        }
    }
}

/// Why a frame was refused. Every error closes that connection only (D-SS-16).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// Declared payload is larger than the cap of its type (or of any type, when the type
    /// byte has not arrived yet).
    Oversized {
        /// Declared payload length.
        len: usize,
        /// The cap that applies.
        cap: usize,
    },
    /// The type byte is not assigned.
    UnknownType(u8),
    /// The input ends inside a frame (only reported by [`decode_frame`] and
    /// [`Decoder::finish`]).
    Truncated,
    /// A declared length of 0: the type byte is mandatory.
    Empty,
    /// The payload does not parse (invalid JSON, wrong shape). Carries no detail on purpose:
    /// parser messages can quote the offending value.
    BadPayload,
    /// A control frame where a data frame was expected, or the reverse.
    WrongType,
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Oversized { len, cap } => write!(f, "oversized frame: {len} bytes, cap {cap}"),
            Self::UnknownType(b) => write!(f, "unknown frame type 0x{b:02x}"),
            Self::Truncated => f.write_str("truncated frame"),
            Self::Empty => f.write_str("empty frame (length 0)"),
            Self::BadPayload => f.write_str("malformed frame payload"),
            Self::WrongType => f.write_str("frame type not allowed here"),
        }
    }
}

impl std::error::Error for FrameError {}

/// One decoded frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    /// The type byte.
    pub ty: FrameType,
    /// The payload (without length and type).
    pub payload: Vec<u8>,
}

impl Frame {
    /// Appends the wire form of this frame to `out`.
    ///
    /// # Errors
    /// [`FrameError::Oversized`] when the payload exceeds the cap of its type; `out` is
    /// unchanged then.
    pub fn encode(&self, out: &mut Vec<u8>) -> Result<(), FrameError> {
        encode_frame(self.ty, &self.payload, out)
    }
}

/// Appends one frame to `out`.
///
/// # Errors
/// [`FrameError::Oversized`] when `payload` exceeds the cap of `ty`.
pub fn encode_frame(ty: FrameType, payload: &[u8], out: &mut Vec<u8>) -> Result<(), FrameError> {
    let cap = ty.cap();
    if payload.len() > cap {
        return Err(FrameError::Oversized {
            len: payload.len(),
            cap,
        });
    }
    // Bounded by the cap (4 MiB + 1), far inside u32.
    let declared = u32::try_from(payload.len() + 1).map_err(|_| FrameError::Oversized {
        len: payload.len(),
        cap,
    })?;
    out.reserve(HEADER_LEN + payload.len());
    out.extend_from_slice(&declared.to_be_bytes());
    out.push(ty.byte());
    out.extend_from_slice(payload);
    Ok(())
}

/// Parses the first frame of `buf`. `Ok(None)` means more bytes are needed.
fn parse(buf: &[u8]) -> Result<Option<(Frame, usize)>, FrameError> {
    let Some(head) = buf.first_chunk::<4>() else {
        return Ok(None);
    };
    let declared = usize::try_from(u32::from_be_bytes(*head)).unwrap_or(usize::MAX);
    if declared == 0 {
        return Err(FrameError::Empty);
    }
    let payload_len = declared - 1;
    let Some(&type_byte) = buf.get(4) else {
        // The largest cap applies until the type is known; reject early if even that is hit.
        if payload_len > MAX_CONTROL_PAYLOAD {
            return Err(FrameError::Oversized {
                len: payload_len,
                cap: MAX_CONTROL_PAYLOAD,
            });
        }
        return Ok(None);
    };
    let ty = FrameType::from_byte(type_byte).ok_or(FrameError::UnknownType(type_byte))?;
    if payload_len > ty.cap() {
        return Err(FrameError::Oversized {
            len: payload_len,
            cap: ty.cap(),
        });
    }
    let total = 4 + declared;
    if buf.len() < total {
        return Ok(None);
    }
    let frame = Frame {
        ty,
        payload: buf[HEADER_LEN..total].to_vec(),
    };
    Ok(Some((frame, total)))
}

/// Decodes exactly the first frame of `buf`; returns it and the bytes consumed.
///
/// # Errors
/// [`FrameError::Truncated`] when `buf` ends inside the frame, otherwise the header errors of
/// [`Decoder::next_frame`].
pub fn decode_frame(buf: &[u8]) -> Result<(Frame, usize), FrameError> {
    parse(buf)?.ok_or(FrameError::Truncated)
}

/// Incremental decoder for a byte stream: `push` what a read returned, then call
/// [`Decoder::next_frame`] until it returns `Ok(None)`.
///
/// Memory is bounded by what the caller pushed: the decoder never reserves space from a
/// declared length. After an error it stays failed (the connection is to be closed).
#[derive(Debug, Default)]
pub struct Decoder {
    buf: Vec<u8>,
    pos: usize,
    failed: Option<FrameError>,
}

impl Decoder {
    /// An empty decoder.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends stream bytes. Ignored once the decoder has failed.
    pub fn push(&mut self, data: &[u8]) {
        if self.failed.is_none() {
            self.buf.extend_from_slice(data);
        }
    }

    /// Bytes pushed but not yet returned as frames.
    #[must_use]
    pub fn buffered(&self) -> usize {
        self.buf.len() - self.pos
    }

    /// The next complete frame, `Ok(None)` when more bytes are needed.
    ///
    /// # Errors
    /// The header errors [`FrameError::Oversized`], [`FrameError::UnknownType`] and
    /// [`FrameError::Empty`]; the same error is returned on every later call.
    pub fn next_frame(&mut self) -> Result<Option<Frame>, FrameError> {
        if let Some(err) = &self.failed {
            return Err(err.clone());
        }
        match parse(&self.buf[self.pos..]) {
            Ok(Some((frame, used))) => {
                self.pos += used;
                if self.pos == self.buf.len() {
                    self.buf.clear();
                    self.pos = 0;
                } else if self.pos >= 64 * 1024 {
                    self.buf.drain(..self.pos);
                    self.pos = 0;
                }
                Ok(Some(frame))
            }
            Ok(None) => Ok(None),
            Err(err) => {
                self.failed = Some(err.clone());
                self.buf = Vec::new();
                self.pos = 0;
                Err(err)
            }
        }
    }

    /// Call at end of stream.
    ///
    /// # Errors
    /// [`FrameError::Truncated`] when a partial frame is buffered, or the sticky error.
    pub fn finish(&self) -> Result<(), FrameError> {
        if let Some(err) = &self.failed {
            return Err(err.clone());
        }
        if self.buffered() == 0 {
            Ok(())
        } else {
            Err(FrameError::Truncated)
        }
    }
}
