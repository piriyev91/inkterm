//! Version negotiation (D-SS-17, D-SS-39).
//!
//! `proto` is one integer raised only for incompatible changes. Each build speaks its own
//! protocol and the one before it (`N` and `N-1`, D-SS-39). Two ranges overlap when
//! `max(mins) <= min(maxes)`; the chosen protocol is `min(maxes)`.

use crate::control::{ClientKind, Control};

/// Lowest protocol this build speaks.
pub const PROTO_MIN: u32 = 1;
/// Highest protocol this build speaks.
pub const PROTO_MAX: u32 = 1;

/// Why a `Hello` is refused (the `Refuse.reason` strings).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefuseReason {
    /// The ranges do not overlap.
    NoCommonProtocol,
    /// A range with `min > max`.
    InvalidRange,
    /// `kind = attach` is reserved and not served yet.
    AttachUnsupported,
}

impl RefuseReason {
    /// The wire string.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoCommonProtocol => "no_common_protocol",
            Self::InvalidRange => "invalid_range",
            Self::AttachUnsupported => "attach_unsupported",
        }
    }
}

/// The protocol to speak, or why there is none.
///
/// # Errors
/// [`RefuseReason::InvalidRange`] when either range is inverted,
/// [`RefuseReason::NoCommonProtocol`] when `max(mins) > min(maxes)`.
pub fn negotiate(
    client_min: u32,
    client_max: u32,
    server_min: u32,
    server_max: u32,
) -> Result<u32, RefuseReason> {
    if client_min > client_max || server_min > server_max {
        return Err(RefuseReason::InvalidRange);
    }
    let top = client_max.min(server_max);
    if client_min.max(server_min) <= top {
        Ok(top)
    } else {
        Err(RefuseReason::NoCommonProtocol)
    }
}

/// The server's answer to a `Hello`: `Welcome` or `Refuse` (and nothing else follows a
/// `Refuse`, AC-3.5). `kind = attach` is parsed but refused. A `hello` that is not a
/// `Control::Hello` is a caller bug; it is answered with `Refuse { invalid_range }` rather than
/// a panic.
#[must_use]
pub fn answer_hello(
    hello: &Control,
    server_min: u32,
    server_max: u32,
    build: &str,
    server_pid: u32,
    started: u64,
    caps: &[&str],
) -> Control {
    let refuse = |reason: RefuseReason| Control::Refuse {
        reason: reason.as_str().to_owned(),
        proto_min: server_min,
        proto_max: server_max,
    };
    let Control::Hello {
        proto_min,
        proto_max,
        kind,
        ..
    } = hello
    else {
        return refuse(RefuseReason::InvalidRange);
    };
    if *kind == ClientKind::Attach {
        return refuse(RefuseReason::AttachUnsupported);
    }
    match negotiate(*proto_min, *proto_max, server_min, server_max) {
        Ok(proto) => Control::Welcome {
            proto,
            build: build.to_owned(),
            server_pid,
            started,
            caps: caps.iter().map(|c| (*c).to_owned()).collect(),
        },
        Err(reason) => refuse(reason),
    }
}
