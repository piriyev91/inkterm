//! Session server wire protocol (`docs/specs/session-server.md`, FR-SS-3, D-SS-15..D-SS-20,
//! D-SS-54, D-SS-58).
//!
//! Pure and synchronous: this crate reads and writes byte slices, never a socket, so it
//! depends on no network, GUI or terminal crate (D-SS-1, D-SS-25).
//!
//! - [`frame`]: the frame codec (4-byte big-endian length, 1-byte type, payload), the caps and
//!   the incremental [`Decoder`].
//! - [`control`]: typed control messages (JSON) and the `Unsupported` rule for unknown kinds.
//! - [`data`]: the data-connection frames and the replay chunking helper.
//! - [`version`]: `Hello` negotiation.
//! - [`secret`]: [`Redacted`] and the constant-time compare for the pane token (D-SS-27).
#![forbid(unsafe_code)]

pub mod control;
pub mod data;
pub mod frame;
pub mod secret;
pub mod version;

pub use control::{
    ClientKind, Control, Env, ErrCode, ExitStatus, Facts, Incoming, KeyedFacts, ModelSnapshot,
    PaneEventKind, Resume, Size, decode_control,
};
pub use data::{DataFrame, Px, Resize, SizedMarker, Subscribe, chunked, encode_replay};
pub use frame::{
    Decoder, Frame, FrameError, FrameType, HEADER_LEN, MAX_CONTROL_PAYLOAD, MAX_DATA_PAYLOAD,
    decode_frame, encode_frame,
};
pub use secret::{Redacted, ct_eq};
pub use version::{PROTO_MAX, PROTO_MIN, RefuseReason, answer_hello, negotiate};
