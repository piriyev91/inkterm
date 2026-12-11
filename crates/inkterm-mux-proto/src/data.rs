//! Data-connection frames (D-SS-15, D-SS-18..D-SS-20): output down, input up, one connection
//! per subscribed pane.

use serde::{Deserialize, Serialize};

use crate::control::ExitStatus;
use crate::frame::{Frame, FrameError, FrameType, MAX_DATA_PAYLOAD};

/// First frame of a data connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subscribe {
    /// Pane key.
    pub key: u64,
    /// Client columns.
    pub cols: u16,
    /// Client rows.
    pub rows: u16,
}

/// Pixel size of the pane, for pixel-size reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Px {
    /// Width.
    pub w: u32,
    /// Height.
    pub h: u32,
}

/// `Resize` request (D-SS-19).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resize {
    /// Requested columns.
    pub cols: u16,
    /// Requested rows.
    pub rows: u16,
    /// Pixel size, when known.
    #[serde(default)]
    pub px: Option<Px>,
}

/// Body of the `Sized` frame (D-SS-19, D-SS-69, D-SS-73): the size the following bytes were produced for.
///
/// `resync` marks the leading `Sized` of a resync (`Sized` + `Replay` + `Live`, D-SS-20), so the
/// client needs no lookahead. Encoding: `resync` is skipped when `false` (the old form
/// `{"cols":..,"rows":..}` stays byte-identical) and written as `"resync":true` otherwise;
/// decoding defaults a missing field to `false`. `digest` (D-SS-79) is the server's grid digest
/// at this stream position, on a `Sized` that answers a `Resize`; skipped when absent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SizedMarker {
    /// Columns.
    pub cols: u16,
    /// Rows.
    pub rows: u16,
    /// Whether this `Sized` starts a resync.
    #[serde(default, skip_serializing_if = "is_false")]
    pub resync: bool,
    /// The server's grid digest after this resize (D-SS-79).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<u64>,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde's `skip_serializing_if` passes a reference
fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Serialize, Deserialize)]
struct FocusBody {
    focused: bool,
}

/// A typed data frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataFrame {
    /// C -> S, first frame.
    Subscribe(Subscribe),
    /// S -> C: the size the following bytes were produced for.
    Sized(SizedMarker),
    /// S -> C: one chunk of the attach image (raw, at most 64 KiB, repeated).
    Replay(Vec<u8>),
    /// S -> C: end of the attach image; live `Bytes` follow.
    Live,
    /// S -> C: PTY output (raw).
    Bytes(Vec<u8>),
    /// S -> C: the child ended.
    Exit(ExitStatus),
    /// C -> S: keys, paste, mouse reports (raw).
    Input(Vec<u8>),
    /// C -> S: size request.
    Resize(Resize),
    /// C -> S: focus report (mode 1004).
    Focus {
        /// Whether the pane has focus.
        focused: bool,
    },
    /// C -> S: ask for a resync (D-SS-73). The payload is empty.
    Resync,
}

fn json<T: Serialize>(ty: FrameType, body: &T) -> Result<Frame, FrameError> {
    let payload = serde_json::to_vec(body).map_err(|_| FrameError::BadPayload)?;
    Ok(Frame { ty, payload })
}

fn parse<'a, T: Deserialize<'a>>(payload: &'a [u8]) -> Result<T, FrameError> {
    serde_json::from_slice(payload).map_err(|_| FrameError::BadPayload)
}

impl DataFrame {
    /// Builds the wire frame.
    ///
    /// # Errors
    /// [`FrameError::Oversized`] when a raw payload exceeds 64 KiB (chunk it with
    /// [`chunked`]).
    pub fn to_frame(&self) -> Result<Frame, FrameError> {
        let raw = |ty: FrameType, data: &[u8]| {
            if data.len() > MAX_DATA_PAYLOAD {
                Err(FrameError::Oversized {
                    len: data.len(),
                    cap: MAX_DATA_PAYLOAD,
                })
            } else {
                Ok(Frame {
                    ty,
                    payload: data.to_vec(),
                })
            }
        };
        match self {
            Self::Subscribe(b) => json(FrameType::Subscribe, b),
            Self::Sized(b) => json(FrameType::Sized, b),
            Self::Replay(d) => raw(FrameType::Replay, d),
            Self::Live => Ok(Frame {
                ty: FrameType::Live,
                payload: Vec::new(),
            }),
            Self::Bytes(d) => raw(FrameType::Bytes, d),
            Self::Exit(b) => json(FrameType::Exit, b),
            Self::Input(d) => raw(FrameType::Input, d),
            Self::Resize(b) => json(FrameType::Resize, b),
            Self::Focus { focused } => json(FrameType::Focus, &FocusBody { focused: *focused }),
            Self::Resync => Ok(Frame {
                ty: FrameType::Resync,
                payload: Vec::new(),
            }),
        }
    }

    /// Interprets a decoded frame. Unknown JSON members are ignored; a `Live` payload is
    /// ignored; a `Resync` payload must be empty.
    ///
    /// # Errors
    /// [`FrameError::WrongType`] for a control frame, [`FrameError::BadPayload`] for invalid
    /// JSON.
    pub fn from_frame(frame: &Frame) -> Result<Self, FrameError> {
        let p = frame.payload.as_slice();
        Ok(match frame.ty {
            FrameType::Control => return Err(FrameError::WrongType),
            FrameType::Subscribe => Self::Subscribe(parse(p)?),
            FrameType::Sized => Self::Sized(parse(p)?),
            FrameType::Replay => Self::Replay(p.to_vec()),
            FrameType::Live => Self::Live,
            FrameType::Bytes => Self::Bytes(p.to_vec()),
            FrameType::Exit => Self::Exit(parse(p)?),
            FrameType::Input => Self::Input(p.to_vec()),
            FrameType::Resize => Self::Resize(parse(p)?),
            FrameType::Focus => Self::Focus {
                focused: parse::<FocusBody>(p)?.focused,
            },
            FrameType::Resync if p.is_empty() => Self::Resync,
            FrameType::Resync => return Err(FrameError::BadPayload),
        })
    }
}

/// Splits `data` into consecutive frames of type `ty` of at most 64 KiB each (no frame for
/// empty `data`). `ty` must be a raw type (`Replay`, `Bytes`, `Input`).
pub fn chunked(ty: FrameType, data: &[u8]) -> impl Iterator<Item = Frame> + '_ {
    debug_assert!(
        matches!(ty, FrameType::Replay | FrameType::Bytes | FrameType::Input),
        "chunked is for raw frame types only"
    );
    data.chunks(MAX_DATA_PAYLOAD).map(move |c| Frame {
        ty,
        payload: c.to_vec(),
    })
}

/// Appends the whole attach image to `out`: `image` as consecutive `Replay` frames, then one
/// `Live` frame that marks its end (D-SS-18, D-SS-20 resync).
///
/// # Errors
/// Never fails in practice (chunks are within the cap); the signature mirrors
/// [`crate::encode_frame`].
pub fn encode_replay(image: &[u8], out: &mut Vec<u8>) -> Result<(), FrameError> {
    for frame in chunked(FrameType::Replay, image) {
        frame.encode(out)?;
    }
    Frame {
        ty: FrameType::Live,
        payload: Vec::new(),
    }
    .encode(out)
}
