//! Pre-parser: the protocol layer above the VT core (SPEC 5.4).
//!
//! A streaming tokeniser that sees every byte before `vte` does. It recognises complete OSC,
//! DCS, APC/SOS/PM strings and CSI sequences (ST and BEL termination, CAN/SUB aborts, splits
//! across reads) and either forwards a sequence byte-identical or consumes it into a
//! [`PreEvent`]. Only the 7-bit introducers are recognised: bytes `0x80..=0x9F` are never C1
//! controls (they are UTF-8 continuation bytes), so the stream is UTF-8 safe by construction.
//!
//! The state machine mirrors `vte`'s transitions for the states it tracks (C0 controls inside
//! an escape or CSI are executed by `vte` in place, an ESC inside a string terminates it, CAN
//! and SUB abort), so the forwarded stream drives `vte` exactly as the raw stream would have.
//!
//! Consume list (SPEC 5.4 as adjusted by the M0 audit, docs/STACK.md):
//! `CSI ? 2026 h/l` (also inside combined mode lists), legacy `DCS = 1 s` / `DCS = 2 s`,
//! `CSI ? 2026 $ p`, `CSI > q` (XTVERSION), `CSI 16 t`, DECRQSS, XTGETTCAP, OSC 7, OSC 133,
//! OSC 1337, kitty graphics APC and sixel DCS (discarded until M5), DECRQCRA only with the
//! `esctest-harness` feature. Every other DCS and every SOS/PM/APC string is discarded as
//! well: the core has no DCS or APC handling at all, and dropping them keeps `vte` from ever
//! seeing the byte `0x9C` as an 8-bit ST inside DCS (docs/DEVIATIONS.md D18).

use crate::types::ImageProtocol;

/// SEC-6: OSC payload limit.
pub(crate) const OSC_MAX: usize = 1 << 20;
/// SEC-6: title limit.
pub(crate) const TITLE_MAX: usize = 4096;
/// SEC-6: hyperlink URI limit.
pub(crate) const HYPERLINK_URI_MAX: usize = 2083;
/// SEC-6: hyperlink id limit.
pub(crate) const HYPERLINK_ID_MAX: usize = 250;
/// Longest CSI buffered for classification; longer ones are passed through unbuffered.
const CSI_MAX: usize = 256;
/// Longest DCS header (parameters, intermediates, final).
const DCS_HEADER_MAX: usize = 64;
/// DECRQSS request text limit.
const DECRQSS_MAX: usize = 64;
/// XTGETTCAP request limit.
const XTGETTCAP_MAX: usize = 4096;
/// OSC 7 / `CurrentDir=` limit (a percent-encoded `PATH_MAX` path plus host).
pub(crate) const CWD_MAX: usize = 8192;
/// OSC 133 limit.
const OSC133_MAX: usize = 4096;
/// OSC 7501 payload limit: the protocol allows 4096 bytes from `ESC ]` through ST.
const OSC7501_MAX: usize = 4096 - b"\x1b]7501;\x1b\\".len();
/// Room for `52;` and the selector characters on top of the base64 payload.
const OSC52_SELECTOR_ROOM: usize = 16;
/// Longest OSC command number / OSC 1337 key looked at for classification.
const OSC_PREFIX_MAX: usize = 32;

const ESC: u8 = 0x1B;
const BEL: u8 = 0x07;
const CAN: u8 = 0x18;
const SUB: u8 = 0x1A;
const REPLACEMENT: &[u8] = "\u{FFFD}".as_bytes();

/// Which OSC 1337 file sub-command a stream belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ItermKind {
    File,
    MultipartFile,
    FilePart,
    FileEnd,
}

/// Streamed OSC 1337 file data, in stream order: `Begin`, any number of `Data`, `End`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ItermEv {
    Begin(ItermKind),
    /// Payload bytes after the `=` of the sub-command.
    Data(Vec<u8>),
    End,
}

/// Streamed sixel data: `Begin` (DCS parameters), `Data`, then `End` or `Abort` (CAN / SUB).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SixelEv {
    Begin { p1: u32, p2: u32 },
    Data(Vec<u8>),
    End,
    Abort,
}

/// Which image streams the pre-parser hands on instead of discarding (SEC-6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct ImageStreams {
    pub(crate) kitty: bool,
    pub(crate) iterm: bool,
    pub(crate) sixel: bool,
    /// Longest kitty APC payload buffered (bytes, base64 included).
    pub(crate) max_apc: usize,
}

/// A consumed sequence, applied by the engine at its exact stream position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PreEvent {
    /// Synchronized output begin (`true`) / end (`false`).
    Sync(bool),
    /// DECRQM for mode 2026.
    SyncQuery,
    /// `CSI > q`.
    XtVersion,
    /// `CSI 16 t`.
    CellSizeReport,
    /// `CSI ! p` (DECSTR soft reset; not dispatched by `vte` at all).
    SoftReset,
    /// `CSI ? 6 n` (DECXCPR; not dispatched by `vte`).
    ExtendedCursorReport,
    /// DECRQSS request text (never echoed; `None` when over the limit).
    Decrqss(Option<Vec<u8>>),
    /// XTGETTCAP request (hex names separated by `;`; `None` when over the limit).
    XtGetTcap(Option<Vec<u8>>),
    /// OSC 7 payload (the URL).
    Osc7(Vec<u8>),
    /// OSC 133 payload after `133;`.
    Osc133(Vec<u8>),
    /// OSC 7501 payload (program status).
    Osc7501(Vec<u8>),
    /// OSC 1337 `CurrentDir=` value.
    CurrentDir(Vec<u8>),
    /// Image data recognised and discarded (images off).
    ImageDiscarded(ImageProtocol),
    /// One complete kitty graphics APC payload (everything after the `G`).
    Kitty(Vec<u8>),
    /// A kitty APC over the size limit was dropped.
    KittyOverflow,
    /// Streamed OSC 1337 file data.
    Iterm(ItermEv),
    /// Streamed sixel data.
    Sixel(SixelEv),
    /// DECRQCRA parameters (`esctest-harness` only).
    #[cfg_attr(not(feature = "esctest-harness"), allow(dead_code))]
    Decrqcra(Vec<u16>),
}

/// Receiver of the pre-parser output, in stream order.
pub(crate) trait Sink {
    fn forward(&mut self, bytes: &[u8]);
    fn event(&mut self, event: PreEvent);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OscKind {
    /// Command number not known yet.
    Undecided,
    /// Forwarded to the core once complete, if within `cap` bytes of payload.
    Forward {
        cap: usize,
        hyperlink: bool,
    },
    Osc7,
    Osc133,
    Osc7501,
    /// OSC 1337, key not known yet.
    Iterm,
    CurrentDir,
    /// Streaming OSC 1337 file data (the sub-command was announced by `ItermEv::Begin`).
    ItermFile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DcsKind {
    Decrqss,
    XtGetTcap,
    /// Legacy synchronized update `DCS = 1 s` (`true`) / `DCS = 2 s` (`false`).
    Sync(bool),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    Ground,
    Escape,
    Csi,
    /// A CSI longer than `CSI_MAX`: forwarded unbuffered until its final byte.
    CsiPassthrough,
    Osc(OscKind),
    DcsHeader,
    Dcs(DcsKind),
    /// Sixel data streaming to the engine.
    DcsSixel,
    /// Kitty APC payload collecting in `payload`.
    Apc,
    /// First byte of an APC string decides kitty graphics.
    ApcStart,
    /// Dropped string; `on_end` is emitted at a regular termination; `bel` ends it (OSC).
    Discard {
        on_end: Option<PreEvent>,
        bel: bool,
    },
}

/// The streaming pre-parser. One per pane.
#[derive(Debug)]
pub(crate) struct PreParser {
    state: State,
    /// Raw bytes of the sequence in progress (for byte-identical forwarding).
    pending: Vec<u8>,
    /// Leading bytes of `pending` that are an incomplete UTF-8 character cut off by the ESC.
    utf8_prefix: usize,
    /// Length of `pending` up to and including the string introducer.
    intro_len: usize,
    /// Payload of a consumed string or the DCS header.
    payload: Vec<u8>,
    /// Incomplete UTF-8 character at the end of the last ground text run.
    hold: Vec<u8>,
    /// The escape has intermediates (so it is an ESC dispatch, not an introducer).
    esc_intermediates: bool,
    /// The escape started as the terminator of a string: `Some(true)` if that string was
    /// consumed (its `ESC \` is dropped too), `Some(false)` if it was forwarded.
    after_string: Option<bool>,
    /// OSC 52 payload limit (from `clipboard.osc52_max_bytes`, never above `OSC_MAX`).
    osc52_cap: usize,
    streams: ImageStreams,
}

impl Default for PreParser {
    fn default() -> Self {
        Self::new()
    }
}

impl PreParser {
    pub(crate) fn new() -> Self {
        Self {
            state: State::Ground,
            pending: Vec::new(),
            utf8_prefix: 0,
            intro_len: 0,
            payload: Vec::new(),
            hold: Vec::new(),
            esc_intermediates: false,
            after_string: None,
            osc52_cap: OSC_MAX + OSC52_SELECTOR_ROOM,
            streams: ImageStreams::default(),
        }
    }

    /// Chooses which image protocols are streamed to the engine; the others are discarded in
    /// O(1) memory. `max_payload` is the decoded payload limit of the image limits.
    pub(crate) fn set_image_streams(
        &mut self,
        kitty: bool,
        iterm: bool,
        sixel: bool,
        max_payload: usize,
    ) {
        self.streams = ImageStreams {
            kitty,
            iterm,
            sixel,
            max_apc: max_payload
                .div_ceil(3)
                .saturating_mul(4)
                .saturating_add(4096),
        };
        if !kitty && self.state == State::Apc {
            self.payload.clear();
            self.state = State::Discard {
                on_end: None,
                bel: false,
            };
        }
    }

    /// Sets the OSC 52 limit: the base64 length of `max_decoded` bytes, capped at the SEC-6
    /// 1 MiB OSC payload, plus room for `52;` and the selector. A longer OSC 52 is dropped
    /// while it streams in (no unbounded buffering).
    pub(crate) fn set_osc52_max(&mut self, max_decoded: usize) {
        let encoded = max_decoded.div_ceil(3).saturating_mul(4).min(OSC_MAX);
        self.osc52_cap = encoded + OSC52_SELECTOR_ROOM;
    }

    /// Feeds bytes; output goes to `sink` in stream order.
    pub(crate) fn feed<S: Sink>(&mut self, mut input: &[u8], sink: &mut S) {
        while !input.is_empty() {
            if self.state == State::Ground {
                let n = self.ground(input, sink);
                input = &input[n..];
                continue;
            }
            if self.state == State::CsiPassthrough {
                let n = self.csi_passthrough(input, sink);
                input = &input[n..];
                continue;
            }
            match self.state {
                State::Apc => {
                    let n = self.apc_collect(input, sink);
                    input = &input[n..];
                    continue;
                }
                State::DcsSixel => {
                    let n = self.sixel_stream(input, sink);
                    input = &input[n..];
                    continue;
                }
                State::Osc(OscKind::ItermFile) => {
                    let n = self.iterm_stream(input, sink);
                    input = &input[n..];
                    continue;
                }
                _ => {}
            }
            if let State::Discard { .. } = self.state {
                let n = self.discard(input, sink);
                input = &input[n..];
                continue;
            }
            let byte = input[0];
            input = &input[1..];
            match self.state {
                State::Escape => self.escape(byte, sink),
                State::Csi => self.csi(byte, sink),
                State::Osc(kind) => self.osc(kind, byte, sink),
                State::DcsHeader => self.dcs_header(byte, sink),
                State::Dcs(kind) => self.dcs(kind, byte, sink),
                State::ApcStart => self.apc_start(byte, sink),
                State::Ground
                | State::CsiPassthrough
                | State::Discard { .. }
                | State::DcsSixel
                | State::Apc => {}
            }
        }
        // Release memory of a large forwarded OSC once it is done.
        if self.state == State::Ground && self.pending.capacity() > 64 * 1024 {
            self.pending = Vec::new();
        }
    }

    /// Plain text up to the next ESC; returns the number of bytes used.
    fn ground<S: Sink>(&mut self, input: &[u8], sink: &mut S) -> usize {
        let run_end = input.iter().position(|&b| b == ESC).unwrap_or(input.len());
        let mut run = &input[..run_end];

        // Complete (or give up on) a character held from the previous run.
        while !self.hold.is_empty() && !run.is_empty() {
            let b = run[0];
            if is_continuation(b) && self.hold.len() < utf8_len(self.hold[0]) {
                self.hold.push(b);
                run = &run[1..];
                if self.hold.len() == utf8_len(self.hold[0]) {
                    sink.forward(&self.hold);
                    self.hold.clear();
                }
            } else {
                // Invalid continuation: `vte` reports it; forward as is.
                sink.forward(&self.hold);
                self.hold.clear();
            }
        }

        if !run.is_empty() {
            let keep = incomplete_tail(run);
            let (text, tail) = run.split_at(run.len() - keep);
            if !text.is_empty() {
                sink.forward(text);
            }
            self.hold.extend_from_slice(tail);
        }

        if run_end < input.len() {
            // ESC: start an escape; an incomplete character before it becomes the prefix.
            self.pending.clear();
            self.utf8_prefix = self.hold.len();
            self.pending.append(&mut self.hold);
            self.pending.push(ESC);
            self.esc_intermediates = false;
            self.after_string = None;
            self.state = State::Escape;
            run_end + 1
        } else {
            run_end
        }
    }

    fn start_escape_after(&mut self, consumed_string: Option<bool>) {
        self.pending.clear();
        self.pending.push(ESC);
        self.utf8_prefix = 0;
        self.esc_intermediates = false;
        self.after_string = consumed_string;
        self.state = State::Escape;
    }

    fn forward_pending<S: Sink>(&mut self, sink: &mut S) {
        if !self.pending.is_empty() {
            sink.forward(&self.pending);
        }
        self.pending.clear();
        self.utf8_prefix = 0;
        self.intro_len = 0;
    }

    /// Drops the pending sequence; forwards what `vte` would still have acted on: a
    /// replacement character for an incomplete UTF-8 prefix and C0 controls executed inside
    /// the escape / CSI part.
    fn consume_pending<S: Sink>(&mut self, sink: &mut S, scan_len: usize) {
        if self.utf8_prefix > 0 {
            sink.forward(REPLACEMENT);
        }
        let end = scan_len.min(self.pending.len());
        let start = self.utf8_prefix.min(end);
        let c0: Vec<u8> = self.pending[start..end]
            .iter()
            .copied()
            .filter(|&b| is_executed_c0(b))
            .collect();
        if !c0.is_empty() {
            sink.forward(&c0);
        }
        self.pending.clear();
        self.utf8_prefix = 0;
        self.intro_len = 0;
    }

    fn escape<S: Sink>(&mut self, byte: u8, sink: &mut S) {
        let after_string = self.after_string.take();
        match byte {
            CAN | SUB => {
                self.pending.push(byte);
                self.forward_pending(sink);
                self.state = State::Ground;
            }
            0x20..=0x2F => {
                self.pending.push(byte);
                self.esc_intermediates = true;
            }
            0x30..=0x7E if self.esc_intermediates => {
                self.pending.push(byte);
                self.forward_pending(sink);
                self.state = State::Ground;
            }
            b'[' => {
                self.pending.push(byte);
                self.state = State::Csi;
            }
            b']' => {
                self.pending.push(byte);
                self.intro_len = self.pending.len();
                self.payload.clear();
                self.state = State::Osc(OscKind::Undecided);
            }
            b'P' => {
                let scan = self.pending.len();
                self.consume_pending(sink, scan);
                self.payload.clear();
                self.state = State::DcsHeader;
            }
            b'_' => {
                let scan = self.pending.len();
                self.consume_pending(sink, scan);
                self.state = State::ApcStart;
            }
            b'X' | b'^' => {
                let scan = self.pending.len();
                self.consume_pending(sink, scan);
                self.state = State::Discard {
                    on_end: None,
                    bel: false,
                };
            }
            b'\\' if after_string == Some(true) => {
                // ST of a consumed string: drop it as well.
                let scan = self.pending.len();
                self.consume_pending(sink, scan);
                self.state = State::Ground;
            }
            0x30..=0x7E => {
                self.pending.push(byte);
                self.forward_pending(sink);
                self.state = State::Ground;
            }
            // ESC, C0 controls (executed in place by `vte`), DEL and bytes >= 0x80 (ignored by
            // `vte` in this state) stay with the sequence.
            _ => {
                self.pending.push(byte);
                if byte == ESC {
                    self.after_string = None;
                }
            }
        }
    }

    fn csi<S: Sink>(&mut self, byte: u8, sink: &mut S) {
        match byte {
            CAN | SUB => {
                self.pending.push(byte);
                self.forward_pending(sink);
                self.state = State::Ground;
            }
            ESC => {
                self.forward_pending(sink);
                self.start_escape_after(None);
            }
            0x40..=0x7E => self.csi_final(byte, sink),
            _ => {
                self.pending.push(byte);
                if self.pending.len() > CSI_MAX {
                    self.forward_pending(sink);
                    self.state = State::CsiPassthrough;
                }
            }
        }
    }

    fn csi_passthrough<S: Sink>(&mut self, input: &[u8], sink: &mut S) -> usize {
        for (i, &b) in input.iter().enumerate() {
            match b {
                0x40..=0x7E | CAN | SUB => {
                    sink.forward(&input[..=i]);
                    self.state = State::Ground;
                    return i + 1;
                }
                ESC => {
                    if i > 0 {
                        sink.forward(&input[..i]);
                    }
                    self.start_escape_after(None);
                    return i + 1;
                }
                _ => {}
            }
        }
        sink.forward(input);
        input.len()
    }

    fn csi_final<S: Sink>(&mut self, final_byte: u8, sink: &mut S) {
        let body_start = (self.utf8_prefix + 2).min(self.pending.len());
        let csi = ParsedCsi::parse(&self.pending[body_start..], final_byte);
        let action = csi.as_ref().map_or(CsiAction::Forward, ParsedCsi::action);
        match action {
            CsiAction::Forward => {
                self.pending.push(final_byte);
                self.forward_pending(sink);
            }
            CsiAction::Consume(event) => {
                let scan = self.pending.len();
                self.consume_pending(sink, scan);
                sink.event(event);
            }
            CsiAction::SyncModes { set, rest } => {
                let scan = self.pending.len();
                self.consume_pending(sink, scan);
                if !rest.is_empty() {
                    let mut out = Vec::with_capacity(rest.len() + 4);
                    out.extend_from_slice(b"\x1b[?");
                    out.extend_from_slice(&rest);
                    out.push(final_byte);
                    sink.forward(&out);
                }
                sink.event(PreEvent::Sync(set));
            }
        }
        self.state = State::Ground;
    }

    fn osc<S: Sink>(&mut self, kind: OscKind, byte: u8, sink: &mut S) {
        match byte {
            BEL => {
                self.osc_end(kind, Some(BEL), sink);
                self.state = State::Ground;
            }
            CAN | SUB => {
                // `vte` dispatches the OSC, then executes CAN/SUB.
                self.osc_end(kind, None, sink);
                sink.forward(&[byte]);
                self.state = State::Ground;
            }
            ESC => {
                let dropped = self.osc_end(kind, None, sink);
                self.start_escape_after(Some(dropped));
            }
            _ => self.osc_byte(kind, byte, sink),
        }
    }

    fn osc_byte<S: Sink>(&mut self, kind: OscKind, byte: u8, sink: &mut S) {
        // Bytes `vte` ignores inside an OSC are not part of the payload.
        let ignored = byte < 0x20;
        match kind {
            OscKind::Undecided => {
                self.pending.push(byte);
                let prefix_len = self.pending.len() - self.intro_len;
                if byte == b';' {
                    let number = self.pending[self.intro_len..self.pending.len() - 1].to_vec();
                    self.osc_decide(&number, sink);
                } else if !byte.is_ascii_digit() || prefix_len > OSC_PREFIX_MAX {
                    // Not a numbered OSC we know: forwarded (the core ignores unknown ones).
                    self.state = State::Osc(OscKind::Forward {
                        cap: OSC_MAX,
                        hyperlink: false,
                    });
                }
            }
            OscKind::Forward { cap, .. } => {
                self.pending.push(byte);
                if self.pending.len() - self.intro_len > cap {
                    // SEC-6: over the limit, the whole sequence is dropped.
                    let scan = self.intro_len;
                    self.consume_pending(sink, scan);
                    self.state = State::Discard {
                        on_end: None,
                        bel: true,
                    };
                }
            }
            OscKind::Osc7 | OscKind::CurrentDir | OscKind::Osc133 | OscKind::Osc7501 => {
                if !ignored {
                    self.payload.push(byte);
                }
                let cap = match kind {
                    OscKind::Osc133 => OSC133_MAX,
                    OscKind::Osc7501 => OSC7501_MAX,
                    _ => CWD_MAX,
                };
                if self.payload.len() > cap {
                    self.payload.clear();
                    self.state = State::Discard {
                        on_end: None,
                        bel: true,
                    };
                }
            }
            OscKind::ItermFile => {}
            OscKind::Iterm => {
                if ignored {
                    return;
                }
                self.payload.push(byte);
                if byte == b'=' {
                    let key = &self.payload[..self.payload.len() - 1];
                    if key == b"CurrentDir" {
                        self.payload.clear();
                        self.state = State::Osc(OscKind::CurrentDir);
                    } else if self.streams.iterm
                        && matches!(key, b"File" | b"MultipartFile" | b"FilePart")
                    {
                        let kind = match key {
                            b"File" => ItermKind::File,
                            b"MultipartFile" => ItermKind::MultipartFile,
                            _ => ItermKind::FilePart,
                        };
                        self.payload.clear();
                        sink.event(PreEvent::Iterm(ItermEv::Begin(kind)));
                        self.state = State::Osc(OscKind::ItermFile);
                    } else if matches!(key, b"File" | b"MultipartFile" | b"FilePart" | b"FileEnd") {
                        self.payload.clear();
                        sink.event(PreEvent::ImageDiscarded(ImageProtocol::Iterm2));
                        self.state = State::Discard {
                            on_end: None,
                            bel: true,
                        };
                    } else {
                        self.payload.clear();
                        self.state = State::Discard {
                            on_end: None,
                            bel: true,
                        };
                    }
                } else if self.payload.len() > OSC_PREFIX_MAX {
                    self.payload.clear();
                    self.state = State::Discard {
                        on_end: None,
                        bel: true,
                    };
                }
            }
        }
    }

    /// Classifies an OSC by its command number.
    fn osc_decide<S: Sink>(&mut self, number: &[u8], sink: &mut S) {
        let scan = self.intro_len;
        let consumed = match number {
            b"7" => Some(OscKind::Osc7),
            b"133" => Some(OscKind::Osc133),
            b"1337" => Some(OscKind::Iterm),
            b"7501" => Some(OscKind::Osc7501),
            _ => None,
        };
        if let Some(kind) = consumed {
            self.consume_pending(sink, scan);
            self.payload.clear();
            self.state = State::Osc(kind);
            return;
        }
        let (cap, hyperlink) = match number {
            b"0" | b"1" | b"2" => (TITLE_MAX, false),
            b"8" => (HYPERLINK_URI_MAX + HYPERLINK_ID_MAX + 512, true),
            b"52" => (self.osc52_cap, false),
            _ => (OSC_MAX, false),
        };
        self.state = State::Osc(OscKind::Forward { cap, hyperlink });
    }

    /// Completes an OSC at its terminator (`bel` is appended to forwarded sequences).
    /// Returns `true` if the sequence was consumed or dropped, `false` if it was forwarded.
    fn osc_end<S: Sink>(&mut self, kind: OscKind, bel: Option<u8>, sink: &mut S) -> bool {
        let kind = if kind == OscKind::Undecided {
            let number = self.pending[self.intro_len..].to_vec();
            self.osc_decide(&number, sink);
            match self.state {
                State::Osc(k) => k,
                _ => OscKind::Forward {
                    cap: OSC_MAX,
                    hyperlink: false,
                },
            }
        } else {
            kind
        };
        self.state = State::Ground;
        match kind {
            OscKind::Undecided | OscKind::Forward { .. } => {
                let hyperlink = matches!(
                    kind,
                    OscKind::Forward {
                        hyperlink: true,
                        ..
                    }
                );
                if hyperlink && !hyperlink_within_limits(&self.pending[self.intro_len..]) {
                    let scan = self.intro_len;
                    self.consume_pending(sink, scan);
                    return true;
                }
                if let Some(b) = bel {
                    self.pending.push(b);
                }
                self.forward_pending(sink);
                return false;
            }
            OscKind::Osc7 => sink.event(PreEvent::Osc7(std::mem::take(&mut self.payload))),
            OscKind::Osc133 => sink.event(PreEvent::Osc133(std::mem::take(&mut self.payload))),
            OscKind::Osc7501 => sink.event(PreEvent::Osc7501(std::mem::take(&mut self.payload))),
            OscKind::CurrentDir => {
                sink.event(PreEvent::CurrentDir(std::mem::take(&mut self.payload)));
            }
            OscKind::Iterm => {
                if self.streams.iterm && self.payload == b"FileEnd" {
                    sink.event(PreEvent::Iterm(ItermEv::Begin(ItermKind::FileEnd)));
                    sink.event(PreEvent::Iterm(ItermEv::End));
                }
                self.payload.clear();
            }
            OscKind::ItermFile => sink.event(PreEvent::Iterm(ItermEv::End)),
        }
        true
    }

    fn dcs_header<S: Sink>(&mut self, byte: u8, sink: &mut S) {
        match byte {
            CAN | SUB => {
                sink.forward(&[byte]);
                self.payload.clear();
                self.state = State::Ground;
            }
            ESC => {
                self.payload.clear();
                self.start_escape_after(Some(true));
            }
            0x20..=0x3F => {
                self.payload.push(byte);
                if self.payload.len() > DCS_HEADER_MAX {
                    self.payload.clear();
                    self.state = State::Discard {
                        on_end: None,
                        bel: false,
                    };
                }
            }
            0x40..=0x7E => {
                let header = std::mem::take(&mut self.payload);
                self.state = classify_dcs(&header, byte, self.streams.sixel, sink);
            }
            // C0, DEL and high bytes are ignored by `vte` in the DCS header.
            _ => {}
        }
    }

    fn dcs<S: Sink>(&mut self, kind: DcsKind, byte: u8, sink: &mut S) {
        match byte {
            CAN | SUB => {
                // Aborted: no reply.
                sink.forward(&[byte]);
                self.payload.clear();
                self.state = State::Ground;
            }
            ESC => {
                let payload = std::mem::take(&mut self.payload);
                match kind {
                    DcsKind::Decrqss => sink.event(PreEvent::Decrqss(Some(payload))),
                    DcsKind::XtGetTcap => sink.event(PreEvent::XtGetTcap(Some(payload))),
                    DcsKind::Sync(set) => sink.event(PreEvent::Sync(set)),
                }
                self.start_escape_after(Some(true));
            }
            _ => {
                let cap = match kind {
                    DcsKind::Decrqss => DECRQSS_MAX,
                    DcsKind::XtGetTcap => XTGETTCAP_MAX,
                    DcsKind::Sync(_) => 0,
                };
                if matches!(kind, DcsKind::Sync(_)) {
                    // Legacy sync carries no data; anything else voids it.
                    self.state = State::Discard {
                        on_end: None,
                        bel: false,
                    };
                    return;
                }
                self.payload.push(byte);
                if self.payload.len() > cap {
                    self.payload.clear();
                    let on_end = match kind {
                        DcsKind::Decrqss => Some(PreEvent::Decrqss(None)),
                        DcsKind::XtGetTcap => Some(PreEvent::XtGetTcap(None)),
                        DcsKind::Sync(_) => None,
                    };
                    self.state = State::Discard { on_end, bel: false };
                }
            }
        }
    }

    fn apc_start<S: Sink>(&mut self, byte: u8, sink: &mut S) {
        match byte {
            CAN | SUB => {
                sink.forward(&[byte]);
                self.state = State::Ground;
            }
            ESC => self.start_escape_after(Some(true)),
            b'G' if self.streams.kitty => {
                self.payload.clear();
                self.state = State::Apc;
            }
            b'G' => {
                sink.event(PreEvent::ImageDiscarded(ImageProtocol::Kitty));
                self.state = State::Discard {
                    on_end: None,
                    bel: false,
                };
            }
            _ => {
                self.state = State::Discard {
                    on_end: None,
                    bel: false,
                }
            }
        }
    }

    /// Collects a kitty APC payload up to the limit; over it the string is dropped.
    fn apc_collect<S: Sink>(&mut self, input: &[u8], sink: &mut S) -> usize {
        let end = input.iter().position(|&b| b == ESC || b == CAN || b == SUB);
        let len = end.unwrap_or(input.len());
        if self.payload.len() + len > self.streams.max_apc {
            self.payload = Vec::new();
            self.state = State::Discard {
                on_end: Some(PreEvent::KittyOverflow),
                bel: false,
            };
            return 0;
        }
        self.payload.extend_from_slice(&input[..len]);
        let Some(i) = end else { return len };
        match input[i] {
            ESC => {
                sink.event(PreEvent::Kitty(std::mem::take(&mut self.payload)));
                self.start_escape_after(Some(true));
            }
            byte => {
                self.payload = Vec::new();
                sink.forward(&[byte]);
                self.state = State::Ground;
            }
        }
        i + 1
    }

    /// Streams sixel data to the engine.
    fn sixel_stream<S: Sink>(&mut self, input: &[u8], sink: &mut S) -> usize {
        let end = input.iter().position(|&b| b == ESC || b == CAN || b == SUB);
        let len = end.unwrap_or(input.len());
        if len > 0 {
            sink.event(PreEvent::Sixel(SixelEv::Data(input[..len].to_vec())));
        }
        let Some(i) = end else { return len };
        match input[i] {
            ESC => {
                sink.event(PreEvent::Sixel(SixelEv::End));
                self.start_escape_after(Some(true));
            }
            byte => {
                sink.event(PreEvent::Sixel(SixelEv::Abort));
                sink.forward(&[byte]);
                self.state = State::Ground;
            }
        }
        i + 1
    }

    /// Streams OSC 1337 file data; the terminator goes through the regular OSC path.
    fn iterm_stream<S: Sink>(&mut self, input: &[u8], sink: &mut S) -> usize {
        let end = input
            .iter()
            .position(|&b| b == ESC || b == BEL || b == CAN || b == SUB);
        let len = end.unwrap_or(input.len());
        if len > 0 {
            // Bytes below 0x20 are ignored inside an OSC.
            let data: Vec<u8> = input[..len]
                .iter()
                .copied()
                .filter(|&b| b >= 0x20)
                .collect();
            if !data.is_empty() {
                sink.event(PreEvent::Iterm(ItermEv::Data(data)));
            }
            return len;
        }
        match end {
            Some(_) => {
                self.osc(OscKind::ItermFile, input[0], sink);
                1
            }
            None => 0,
        }
    }

    /// Drops string bytes in O(1) memory until ESC, CAN or SUB (and BEL for an OSC).
    fn discard<S: Sink>(&mut self, input: &[u8], sink: &mut S) -> usize {
        let bel_ends = matches!(self.state, State::Discard { bel: true, .. });
        let Some(i) = input
            .iter()
            .position(|&b| b == ESC || b == CAN || b == SUB || (bel_ends && b == BEL))
        else {
            return input.len();
        };
        let on_end = match std::mem::replace(&mut self.state, State::Ground) {
            State::Discard { on_end, .. } => on_end,
            _ => None,
        };
        match input[i] {
            ESC => {
                if let Some(event) = on_end {
                    sink.event(event);
                }
                self.start_escape_after(Some(true));
            }
            BEL => {}
            byte => sink.forward(&[byte]),
        }
        i + 1
    }
}

/// Classifies a DCS by its header and final byte.
fn classify_dcs<S: Sink>(header: &[u8], final_byte: u8, sixel: bool, sink: &mut S) -> State {
    let private = header
        .first()
        .copied()
        .filter(|b| (0x3C..=0x3F).contains(b));
    let rest = if private.is_some() {
        &header[1..]
    } else {
        header
    };
    let split = rest
        .iter()
        .position(|b| (0x20..=0x2F).contains(b))
        .unwrap_or(rest.len());
    let (params, intermediates) = rest.split_at(split);
    match (private, intermediates, final_byte) {
        (None, b"$", b'q') if params.is_empty() => State::Dcs(DcsKind::Decrqss),
        (None, b"+", b'q') if params.is_empty() => State::Dcs(DcsKind::XtGetTcap),
        (None, b"", b'q') if sixel => {
            let mut nums = params.split(|&b| b == b';').map(|n| {
                std::str::from_utf8(n)
                    .ok()
                    .and_then(|n| n.parse::<u32>().ok())
            });
            let p1 = nums.next().flatten().unwrap_or(0);
            let p2 = nums.next().flatten().unwrap_or(0);
            sink.event(PreEvent::Sixel(SixelEv::Begin { p1, p2 }));
            State::DcsSixel
        }
        (None, b"", b'q') => {
            sink.event(PreEvent::ImageDiscarded(ImageProtocol::Sixel));
            State::Discard {
                on_end: None,
                bel: false,
            }
        }
        (Some(b'='), b"", b's') if params == b"1" => State::Dcs(DcsKind::Sync(true)),
        (Some(b'='), b"", b's') if params == b"2" => State::Dcs(DcsKind::Sync(false)),
        _ => State::Discard {
            on_end: None,
            bel: false,
        },
    }
}

/// OSC 8 limits (SEC-6): `8;params;uri`, id at most 250 bytes, URI at most 2083 bytes.
fn hyperlink_within_limits(payload: &[u8]) -> bool {
    let mut parts = payload.splitn(3, |&b| b == b';');
    let _number = parts.next();
    let params = parts.next().unwrap_or_default();
    let uri = parts.next().unwrap_or_default();
    if uri.len() > HYPERLINK_URI_MAX {
        return false;
    }
    params.split(|&b| b == b':').all(|param| {
        param
            .strip_prefix(b"id=")
            .is_none_or(|id| id.len() <= HYPERLINK_ID_MAX)
    })
}

/// C0 controls `vte` executes inside an escape or CSI.
fn is_executed_c0(b: u8) -> bool {
    b < 0x20 && b != ESC && b != CAN && b != SUB
}

fn is_continuation(b: u8) -> bool {
    (0x80..=0xBF).contains(&b)
}

/// Length of a UTF-8 sequence from its lead byte (0 if `b` is not a lead byte).
fn utf8_len(b: u8) -> usize {
    match b {
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => 0,
    }
}

/// Number of trailing bytes that form an incomplete (so far valid-looking) UTF-8 character.
pub(crate) fn incomplete_tail(bytes: &[u8]) -> usize {
    let n = bytes.len();
    for back in 1..=n.min(3) {
        let b = bytes[n - back];
        if is_continuation(b) {
            continue;
        }
        let len = utf8_len(b);
        return if len > back { back } else { 0 };
    }
    0
}

enum CsiAction {
    Forward,
    Consume(PreEvent),
    /// `CSI ? ... 2026 ... h/l`: consume 2026, forward the remaining parameters (raw text).
    SyncModes {
        set: bool,
        rest: Vec<u8>,
    },
}

/// A tokenised CSI (parameters as raw text, private marker, intermediates, final byte).
struct ParsedCsi {
    private: Option<u8>,
    params: Vec<Vec<u8>>,
    intermediates: Vec<u8>,
    final_byte: u8,
}

impl ParsedCsi {
    /// Parses the bytes between `ESC [` and the final byte. C0 controls, DEL and high bytes
    /// (executed in place or ignored by `vte`) are skipped. Returns `None` for sequences `vte`
    /// ignores (a private marker after parameters, parameters after intermediates).
    fn parse(body: &[u8], final_byte: u8) -> Option<Self> {
        let mut private = None;
        let mut params_text = Vec::new();
        let mut intermediates = Vec::new();
        let mut first = true;
        for &b in body {
            if !(0x20..0x7F).contains(&b) {
                continue;
            }
            match b {
                0x3C..=0x3F if first => private = Some(b),
                0x3C..=0x3F => return None,
                0x30..=0x3B => {
                    if !intermediates.is_empty() {
                        return None;
                    }
                    params_text.push(b);
                }
                _ => intermediates.push(b),
            }
            first = false;
        }
        let params = if params_text.is_empty() {
            Vec::new()
        } else {
            params_text
                .split(|&b| b == b';')
                .map(<[u8]>::to_vec)
                .collect()
        };
        Some(Self {
            private,
            params,
            intermediates,
            final_byte,
        })
    }

    /// First numeric value of parameter `i` (`None` when empty or absent).
    fn value(param: &[u8]) -> Option<u16> {
        let digits = param.split(|&b| b == b':').next().unwrap_or_default();
        if digits.is_empty() {
            return None;
        }
        let mut v: u32 = 0;
        for &d in digits {
            if !d.is_ascii_digit() {
                return None;
            }
            v = (v * 10 + u32::from(d - b'0')).min(u32::from(u16::MAX));
        }
        u16::try_from(v).ok()
    }

    fn action(&self) -> CsiAction {
        let values: Vec<Option<u16>> = self.params.iter().map(|p| Self::value(p)).collect();
        let only = |v: u16| values.len() == 1 && values[0] == Some(v);
        let inter = self.intermediates.as_slice();
        match (self.private, inter, self.final_byte) {
            (Some(b'?'), b"", b'h' | b'l') if values.contains(&Some(2026)) => {
                let rest: Vec<&[u8]> = self
                    .params
                    .iter()
                    .zip(&values)
                    .filter(|(_, v)| **v != Some(2026))
                    .map(|(p, _)| p.as_slice())
                    .collect();
                CsiAction::SyncModes {
                    set: self.final_byte == b'h',
                    rest: rest.join(&b';'),
                }
            }
            (Some(b'?'), b"$", b'p') if only(2026) => CsiAction::Consume(PreEvent::SyncQuery),
            (Some(b'>'), b"", b'q') if values.is_empty() || only(0) => {
                CsiAction::Consume(PreEvent::XtVersion)
            }
            (None, b"", b't') if only(16) => CsiAction::Consume(PreEvent::CellSizeReport),
            (Some(b'?'), b"", b'n') if only(6) => {
                CsiAction::Consume(PreEvent::ExtendedCursorReport)
            }
            (None, b"!", b'p') if values.is_empty() || only(0) => {
                CsiAction::Consume(PreEvent::SoftReset)
            }
            #[cfg(feature = "esctest-harness")]
            (None, b"*", b'y') => CsiAction::Consume(PreEvent::Decrqcra(
                values.iter().map(|v| v.unwrap_or(0)).collect(),
            )),
            _ => CsiAction::Forward,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Collects output; adjacent forwards are merged so outputs compare split-independently.
    #[derive(Debug, Default, PartialEq, Eq)]
    pub(crate) struct Collect {
        pub(crate) out: Vec<Out>,
    }

    #[derive(Debug, PartialEq, Eq)]
    pub(crate) enum Out {
        Bytes(Vec<u8>),
        Event(PreEvent),
    }

    impl Sink for Collect {
        fn forward(&mut self, bytes: &[u8]) {
            if let Some(Out::Bytes(b)) = self.out.last_mut() {
                b.extend_from_slice(bytes);
            } else {
                self.out.push(Out::Bytes(bytes.to_vec()));
            }
        }

        fn event(&mut self, event: PreEvent) {
            self.out.push(Out::Event(event));
        }
    }

    pub(crate) fn run(input: &[u8]) -> Vec<Out> {
        let mut p = PreParser::new();
        let mut c = Collect::default();
        p.feed(input, &mut c);
        c.out
    }

    fn fwd(b: &[u8]) -> Out {
        Out::Bytes(b.to_vec())
    }

    #[test]
    fn plain_text_is_forwarded() {
        assert_eq!(
            run(b"hello \x1b[1mworld\x1b[0m\r\n"),
            vec![fwd(b"hello \x1b[1mworld\x1b[0m\r\n")]
        );
    }

    #[test]
    fn sync_mode_is_consumed() {
        assert_eq!(
            run(b"a\x1b[?2026hb\x1b[?2026lc"),
            vec![
                fwd(b"a"),
                Out::Event(PreEvent::Sync(true)),
                fwd(b"b"),
                Out::Event(PreEvent::Sync(false)),
                fwd(b"c")
            ]
        );
    }

    #[test]
    fn sync_mode_is_removed_from_combined_list() {
        assert_eq!(
            run(b"\x1b[?1049;2026;25h"),
            vec![fwd(b"\x1b[?1049;25h"), Out::Event(PreEvent::Sync(true))]
        );
    }

    #[test]
    fn legacy_dcs_sync() {
        assert_eq!(
            run(b"\x1bP=1s\x1b\\x\x1bP=2s\x1b\\"),
            vec![
                Out::Event(PreEvent::Sync(true)),
                fwd(b"x"),
                Out::Event(PreEvent::Sync(false))
            ]
        );
    }

    #[test]
    fn queries_are_consumed() {
        assert_eq!(run(b"\x1b[?2026$p"), vec![Out::Event(PreEvent::SyncQuery)]);
        assert_eq!(run(b"\x1b[>q"), vec![Out::Event(PreEvent::XtVersion)]);
        assert_eq!(run(b"\x1b[>0q"), vec![Out::Event(PreEvent::XtVersion)]);
        assert_eq!(run(b"\x1b[16t"), vec![Out::Event(PreEvent::CellSizeReport)]);
        assert_eq!(run(b"\x1b[!p"), vec![Out::Event(PreEvent::SoftReset)]);
        // Native reports stay with the core.
        assert_eq!(run(b"\x1b[14t\x1b[18t"), vec![fwd(b"\x1b[14t\x1b[18t")]);
        assert_eq!(run(b"\x1b[?1049$p"), vec![fwd(b"\x1b[?1049$p")]);
    }

    #[test]
    fn decrqss_and_xtgettcap() {
        assert_eq!(
            run(b"\x1bP$qm\x1b\\"),
            vec![Out::Event(PreEvent::Decrqss(Some(b"m".to_vec())))]
        );
        assert_eq!(
            run(b"\x1bP+q544e\x1b\\"),
            vec![Out::Event(PreEvent::XtGetTcap(Some(b"544e".to_vec())))]
        );
        let long = [b"\x1bP$q".as_slice(), &[b'x'; 100], b"\x1b\\"].concat();
        assert_eq!(run(&long), vec![Out::Event(PreEvent::Decrqss(None))]);
    }

    #[test]
    fn osc_cwd_and_marks() {
        assert_eq!(
            run(b"\x1b]7;file://host/tmp\x07"),
            vec![Out::Event(PreEvent::Osc7(b"file://host/tmp".to_vec()))]
        );
        assert_eq!(
            run(b"\x1b]133;D;0\x1b\\$ "),
            vec![Out::Event(PreEvent::Osc133(b"D;0".to_vec())), fwd(b"$ ")]
        );
        assert_eq!(
            run(b"\x1b]1337;CurrentDir=/x\x07"),
            vec![Out::Event(PreEvent::CurrentDir(b"/x".to_vec()))]
        );
    }

    #[test]
    fn images_are_discarded() {
        assert_eq!(
            run(b"\x1b_Gf=100;AAAA\x1b\\z"),
            vec![
                Out::Event(PreEvent::ImageDiscarded(ImageProtocol::Kitty)),
                fwd(b"z")
            ]
        );
        assert_eq!(
            run(b"\x1bP0;1;0q#0;2;0;0;0~~\x1b\\z"),
            vec![
                Out::Event(PreEvent::ImageDiscarded(ImageProtocol::Sixel)),
                fwd(b"z")
            ]
        );
        assert_eq!(
            run(b"\x1b]1337;File=inline=1:AAAA\x07z"),
            vec![
                Out::Event(PreEvent::ImageDiscarded(ImageProtocol::Iterm2)),
                fwd(b"z")
            ]
        );
    }

    #[test]
    fn other_osc_are_forwarded_byte_identical() {
        let input = b"\x1b]0;title\x07\x1b]8;id=1;http://x\x1b\\link\x1b]8;;\x1b\\";
        assert_eq!(run(input), vec![fwd(input)]);
    }

    #[test]
    fn oversized_sequences_are_dropped() {
        let title = [b"\x1b]2;".as_slice(), &vec![b'a'; TITLE_MAX + 1], b"\x07ok"].concat();
        assert_eq!(run(&title), vec![fwd(b"ok")]);
        let uri = [
            b"\x1b]8;;".as_slice(),
            &vec![b'u'; HYPERLINK_URI_MAX + 1],
            b"\x1b\\ok",
        ]
        .concat();
        assert_eq!(run(&uri), vec![fwd(b"ok")]);
        let osc = [
            b"\x1b]52;c;".as_slice(),
            &vec![b'A'; OSC_MAX + OSC52_SELECTOR_ROOM],
            b"\x07ok",
        ]
        .concat();
        assert_eq!(run(&osc), vec![fwd(b"ok")]);
    }

    #[test]
    fn can_aborts_and_is_forwarded() {
        assert_eq!(run(b"\x1b[?20\x18x"), vec![fwd(b"\x1b[?20\x18x")]);
        assert_eq!(run(b"\x1bP$qm\x18x"), vec![fwd(b"\x18x")]);
    }

    #[test]
    fn c1_bytes_are_not_controls() {
        // U+00DB = C3 9B (0x9B is 8-bit CSI), U+015D = C5 9D (OSC), U+9F90 = E9 BE 90 (DCS).
        let text = "Û ŝ 龐 \u{9c}".as_bytes();
        assert_eq!(run(text), vec![fwd(text)]);
        // Inside an OSC payload they are payload, not ST.
        let input = "\x1b]7;file:///Û\u{9c}\x07".as_bytes();
        assert_eq!(
            run(input),
            vec![Out::Event(PreEvent::Osc7(
                "file:///Û\u{9c}".as_bytes().to_vec()
            ))]
        );
    }

    #[test]
    fn utf8_cut_by_consumed_sequence_becomes_replacement() {
        assert_eq!(
            run(b"\xC3\x1b[?2026h\x9B"),
            vec![
                fwd("\u{FFFD}".as_bytes()),
                Out::Event(PreEvent::Sync(true)),
                fwd(b"\x9B")
            ]
        );
        // Forwarded sequence: byte-identical.
        assert_eq!(run(b"\xC3\x1b[1m\x9B"), vec![fwd(b"\xC3\x1b[1m\x9B")]);
    }

    #[test]
    fn c0_inside_consumed_csi_is_still_executed() {
        assert_eq!(
            run(b"\x1b[?20\n26h"),
            vec![fwd(b"\n"), Out::Event(PreEvent::Sync(true))]
        );
    }

    #[test]
    fn decrqcra_is_forwarded_without_harness() {
        if cfg!(feature = "esctest-harness") {
            assert_eq!(
                run(b"\x1b[1;1;1;1;2;2*y"),
                vec![Out::Event(PreEvent::Decrqcra(vec![1, 1, 1, 1, 2, 2]))]
            );
        } else {
            assert_eq!(run(b"\x1b[1;1;1;1;2;2*y"), vec![fwd(b"\x1b[1;1;1;1;2;2*y")]);
        }
    }
}
