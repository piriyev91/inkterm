//! Control messages (D-SS-16, D-SS-17, FR-SS-3 table).
//!
//! JSON, one object per control frame. The message name is the `msg` member (the spec's
//! `kind` is taken by `Hello.kind`, which is the client kind). Unknown members are ignored; an
//! unknown `msg` is answered with `Err { code: "unsupported" }` and is never fatal
//! ([`decode_control`]). Requests carry an `id`; the reply is `Ok { id }` or `Err { id, code }`.
//!
//! The model document and the pane spawn inputs stay opaque (`serde_json::Value`): they live in
//! `inkterm-app` and `inkterm-term` (wire forms of `PtyOptions` / `TerminalConfig` are WP-SS2).

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::frame::{Frame, FrameError, FrameType, MAX_CONTROL_PAYLOAD};
use crate::secret::Redacted;

/// Who is connecting (D-SS-17).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClientKind {
    /// The GUI; the newest one takes over (D-SS-54).
    Gui,
    /// The agent note shim: `Agent.Note` only (FR-SS-7).
    Note,
    /// Reserved for `inkterm attach` (S4); parsed, refused by negotiation.
    Attach,
}

/// A terminal size in cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
    /// Columns.
    pub cols: u16,
    /// Rows.
    pub rows: u16,
}

/// How a child ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExitStatus {
    /// Exit code, when it exited normally.
    #[serde(default)]
    pub code: Option<i32>,
    /// Terminating signal, when it was killed.
    #[serde(default)]
    pub signal: Option<i32>,
}

/// Environment additions of a pane (D-SS-46). It carries `INKTERM_PANE_TOKEN`, so `Debug`
/// prints the names only.
///
/// `PartialEq` is plain (not constant time): only [`Redacted`] holds the token as a secret to
/// compare, the map is compared by tests and bookkeeping only.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Env(pub BTreeMap<String, String>);

impl fmt::Debug for Env {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
    }
}

/// Agent resume info of a cold row (D-SS-38, D-SS-50, D-SS-52).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resume {
    /// Agent name from the built-in table.
    pub agent: String,
    /// Session id (validated by the server, D-SS-52).
    pub session_id: String,
    /// Folder to resume in.
    #[serde(default)]
    pub cwd: Option<String>,
}

/// Pane facts that changed or are known (all optional so the set can grow).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facts {
    /// The child is running.
    #[serde(default)]
    pub alive: Option<bool>,
    /// How it ended, when it did.
    #[serde(default)]
    pub exit_status: Option<ExitStatus>,
    /// Working directory.
    #[serde(default)]
    pub cwd: Option<String>,
    /// Foreground program name.
    #[serde(default)]
    pub foreground: Option<String>,
    /// An agent note is present.
    #[serde(default)]
    pub agent_note: Option<bool>,
    /// The server's status of the pane: `inkterm_workspace::StatusSnapshot` in JSON (D-SS-11),
    /// opaque here so the protocol crate stays serde-only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Value>,
}

/// Facts of one pane.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyedFacts {
    /// Pane key.
    pub key: u64,
    /// Its facts.
    #[serde(flatten)]
    pub facts: Facts,
}

/// The `data` of the `Ok` reply to `Model.Get`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelSnapshot {
    /// Document revision.
    pub rev: u64,
    /// The opaque session document.
    pub doc: Value,
    /// Facts for every pane.
    #[serde(default)]
    pub facts: Vec<KeyedFacts>,
}

/// What happened to a pane (`PaneEvent`, D-SS-58).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum PaneEventKind {
    /// Title changed.
    Title {
        /// New title.
        title: String,
    },
    /// Working directory reported.
    Cwd {
        /// New directory.
        cwd: String,
    },
    /// Bell.
    Bell,
    /// A command started or the prompt returned.
    CommandRunning {
        /// Whether a command runs.
        running: bool,
    },
    /// A command finished.
    CommandFinished {
        /// Its exit code when known.
        #[serde(default)]
        exit: Option<i32>,
        /// Whether this closes a command that ran (D197); an older server omits it: `true`.
        #[serde(default = "yes")]
        ran: bool,
        /// How long the command ran, in ms (the GUI's notification policy, WP-SS6b); an older
        /// server omits it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u64>,
    },
    /// First output since `Pane.Seen` (edge-triggered).
    Output,
    /// The child ended.
    Exit {
        /// How.
        status: ExitStatus,
    },
    /// Spawn failure or contained panic; fixed code, never free text.
    Fault {
        /// One of the `ErrCode::FAULT_*` codes.
        code: String,
    },
    /// A one-line notice for the pane's window; fixed code, never free text (WP-SS9b).
    Notice {
        /// One of the `ErrCode::NOTICE_*` codes.
        code: String,
    },
    /// An event kind of a newer peer: ignored (additive protocol, D-SS-17).
    #[serde(other)]
    Other,
}

const fn yes() -> bool {
    true
}

/// Fixed `code` strings of `Err` and `Fault`.
pub struct ErrCode;

impl ErrCode {
    /// Unknown message kind (never fatal).
    pub const UNSUPPORTED: &'static str = "unsupported";
    /// `Notice`: an agent row was not resumed because the shell showed no prompt (D-SS-51).
    pub const NOTICE_RESUME_NO_PROMPT: &'static str = "resume_no_prompt";
    /// `Model.Put` with a stale revision.
    pub const STALE_REV: &'static str = "stale_rev";
    /// No pane with that key.
    pub const NO_SUCH_PANE: &'static str = "no_such_pane";
    /// Known kind, invalid fields.
    pub const BAD_REQUEST: &'static str = "bad_request";
    /// `Fault`: the spawn failed.
    pub const FAULT_SPAWN_FAILED: &'static str = "spawn_failed";
    /// `Fault`: the working directory is unusable after fallback.
    pub const FAULT_BAD_CWD: &'static str = "bad_cwd";
    /// `Fault`: the pane thread panicked.
    pub const FAULT_PANIC: &'static str = "panic";
}

/// Every control message of the FR-SS-3 table.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "msg")]
pub enum Control {
    /// First frame, client to server.
    Hello {
        /// Lowest protocol the client speaks.
        proto_min: u32,
        /// Highest protocol the client speaks.
        proto_max: u32,
        /// Client build string.
        build: String,
        /// Client kind.
        kind: ClientKind,
    },
    /// First frame, server to client.
    Welcome {
        /// The negotiated protocol.
        proto: u32,
        /// Server build string.
        build: String,
        /// Server pid.
        server_pid: u32,
        /// Server start time, unix seconds.
        started: u64,
        /// Capability names.
        #[serde(default)]
        caps: Vec<String>,
    },
    /// Negotiation failed; nothing else follows.
    Refuse {
        /// Fixed reason string.
        reason: String,
        /// Lowest protocol the server speaks.
        proto_min: u32,
        /// Highest protocol the server speaks.
        proto_max: u32,
    },
    /// The peer is going away (`replaced` for D-SS-54).
    Bye {
        /// Reason.
        reason: String,
    },
    /// Success reply.
    Ok {
        /// Request id.
        id: u64,
        /// Reply payload (null when none).
        #[serde(default, skip_serializing_if = "Value::is_null")]
        data: Value,
    },
    /// Failure reply.
    Err {
        /// Request id.
        id: u64,
        /// Fixed code, see [`ErrCode`].
        code: String,
    },
    /// Ask for the document and pane facts.
    #[serde(rename = "Model.Get")]
    ModelGet {
        /// Request id.
        id: u64,
    },
    /// Replace the document.
    #[serde(rename = "Model.Put")]
    ModelPut {
        /// Request id.
        id: u64,
        /// Revision the client based this on.
        rev: u64,
        /// The opaque session document.
        doc: Value,
    },
    /// Start a pane.
    #[serde(rename = "Pane.Spawn")]
    PaneSpawn {
        /// Request id.
        id: u64,
        /// Key of a cold row, else a new pane.
        #[serde(default)]
        key: Option<u64>,
        /// Opaque spawn options (wire form: WP-SS2).
        #[serde(default)]
        options: Value,
        /// Complete environment additions (D-SS-46).
        #[serde(default)]
        env: Env,
        /// Opaque terminal configuration (wire form: WP-SS2).
        #[serde(default)]
        config: Value,
        /// Initial size.
        size: Size,
        /// Agent resume, for a cold agent row.
        #[serde(default)]
        resume: Option<Resume>,
    },
    /// Hang up panes.
    #[serde(rename = "Pane.Kill")]
    PaneKill {
        /// Request id.
        id: u64,
        /// Pane keys.
        keys: Vec<u64>,
    },
    /// Foreground programs, for the close dialogs.
    #[serde(rename = "Pane.Procs")]
    PaneProcs {
        /// Request id.
        id: u64,
        /// Pane keys.
        keys: Vec<u64>,
    },
    /// Palette and policy change.
    #[serde(rename = "Pane.Config")]
    PaneConfig {
        /// Request id.
        id: u64,
        /// Pane key.
        key: u64,
        /// Opaque terminal configuration.
        config: Value,
    },
    /// Clear unseen flags.
    #[serde(rename = "Pane.Seen")]
    PaneSeen {
        /// Request id.
        id: u64,
        /// Pane key.
        key: u64,
    },
    /// "Quit and End All Sessions" and the version banner's restart.
    #[serde(rename = "Server.Shutdown")]
    ServerShutdown {
        /// Request id.
        id: u64,
        /// End every pane first.
        end_sessions: bool,
    },
    /// Logout, restart, shutdown (D-SS-45).
    #[serde(rename = "Server.Freeze")]
    ServerFreeze {
        /// Request id.
        id: u64,
    },
    /// From `kind = note` only (FR-SS-7).
    #[serde(rename = "Agent.Note")]
    AgentNote {
        /// Request id.
        id: u64,
        /// Pane key.
        pane: u64,
        /// The pane's token (D-SS-27); never printed.
        token: Redacted<String>,
        /// Agent name.
        agent: String,
        /// Hook event name.
        event: String,
        /// Agent session id.
        #[serde(default)]
        session_id: Option<String>,
        /// Folder the agent runs in.
        #[serde(default)]
        cwd: Option<String>,
    },
    /// Server push: something happened to a pane.
    PaneEvent {
        /// Pane key.
        key: u64,
        /// What.
        event: PaneEventKind,
    },
    /// Server push: changed facts.
    PaneFacts {
        /// Pane key.
        key: u64,
        /// The facts.
        #[serde(flatten)]
        facts: Facts,
    },
}

/// The `msg` names this build knows; used to tell "unknown kind" from "bad fields".
const KNOWN_KINDS: &[&str] = &[
    "Hello",
    "Welcome",
    "Refuse",
    "Bye",
    "Ok",
    "Err",
    "Model.Get",
    "Model.Put",
    "Pane.Spawn",
    "Pane.Kill",
    "Pane.Procs",
    "Pane.Config",
    "Pane.Seen",
    "Server.Shutdown",
    "Server.Freeze",
    "Agent.Note",
    "PaneEvent",
    "PaneFacts",
];

impl Control {
    /// The request id, for messages that carry one.
    #[must_use]
    pub fn id(&self) -> Option<u64> {
        match self {
            Self::Ok { id, .. }
            | Self::Err { id, .. }
            | Self::ModelGet { id }
            | Self::ModelPut { id, .. }
            | Self::PaneSpawn { id, .. }
            | Self::PaneKill { id, .. }
            | Self::PaneProcs { id, .. }
            | Self::PaneConfig { id, .. }
            | Self::PaneSeen { id, .. }
            | Self::ServerShutdown { id, .. }
            | Self::ServerFreeze { id }
            | Self::AgentNote { id, .. } => Some(*id),
            _ => None,
        }
    }

    /// The `Err { code: "unsupported" }` answer for a request id.
    #[must_use]
    pub fn unsupported(id: u64) -> Self {
        Self::Err {
            id,
            code: ErrCode::UNSUPPORTED.to_owned(),
        }
    }

    /// Serialises into a control frame.
    ///
    /// # Errors
    /// [`FrameError::Oversized`] when the JSON exceeds the 4 MiB control cap,
    /// [`FrameError::BadPayload`] when it cannot be serialised.
    pub fn to_frame(&self) -> Result<Frame, FrameError> {
        let payload = serde_json::to_vec(self).map_err(|_| FrameError::BadPayload)?;
        if payload.len() > MAX_CONTROL_PAYLOAD {
            return Err(FrameError::Oversized {
                len: payload.len(),
                cap: MAX_CONTROL_PAYLOAD,
            });
        }
        Ok(Frame {
            ty: FrameType::Control,
            payload,
        })
    }
}

/// Result of decoding a control payload.
#[derive(Clone, Debug, PartialEq)]
pub enum Incoming {
    /// A message this build knows.
    Message(Control),
    /// A well-formed object whose `msg` this build does not know. Answer
    /// [`Control::unsupported`] when `id` is present; never close the connection.
    Unsupported {
        /// The request id, when the object had one.
        id: Option<u64>,
        /// The unknown name, cut to 64 characters.
        kind: String,
    },
}

/// Decodes the payload of a control frame. Unknown members are ignored.
///
/// The 4 MiB control cap is enforced by the frame layer ([`crate::Decoder`],
/// [`crate::decode_frame`]) before a payload reaches this function; it does not re-check it.
///
/// # Errors
/// [`FrameError::BadPayload`] for invalid JSON, a non-object, a missing `msg`, or a known
/// `msg` with invalid fields (the connection closes, D-SS-16).
pub fn decode_control(payload: &[u8]) -> Result<Incoming, FrameError> {
    let value: Value = serde_json::from_slice(payload).map_err(|_| FrameError::BadPayload)?;
    let kind = value
        .get("msg")
        .and_then(Value::as_str)
        .ok_or(FrameError::BadPayload)?
        .to_owned();
    if !KNOWN_KINDS.contains(&kind.as_str()) {
        return Ok(Incoming::Unsupported {
            id: value.get("id").and_then(Value::as_u64),
            kind: kind.chars().take(64).collect(),
        });
    }
    serde_json::from_value(value)
        .map(Incoming::Message)
        .map_err(|_| FrameError::BadPayload)
}
