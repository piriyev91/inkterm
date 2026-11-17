//! iTerm2 inline images (FR-IMG-2): OSC 1337 `File=`, `MultipartFile=`, `FilePart=`,
//! `FileEnd`. The payload given to the parsers is everything after `1337;`.
//!
//! The base64 data is decoded as it arrives and refused beyond the image limits, so a
//! 1 MiB-per-chunk stream never buffers more than the payload cap. `inline=0` (download) is
//! accepted and discarded without buffering.

use super::decode::{Base64Stream, base64_decode};
use super::limits::{ImageError, ImageLimits};

/// Longest `File=` argument list (before `:`) accepted.
const MAX_HEADER: usize = 4096;

/// A `width` / `height` argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dim {
    #[default]
    Auto,
    Cells(u32),
    Pixels(u32),
    Percent(u32),
}

impl Dim {
    fn parse(v: &str) -> Option<Self> {
        if v.eq_ignore_ascii_case("auto") || v.is_empty() {
            return Some(Self::Auto);
        }
        if let Some(n) = v.strip_suffix("px") {
            return n.parse().ok().map(Self::Pixels);
        }
        if let Some(n) = v.strip_suffix('%') {
            return n.parse().ok().map(Self::Percent);
        }
        v.parse().ok().map(Self::Cells)
    }
}

/// Arguments of a `File=` / `MultipartFile=` sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileArgs {
    /// Decoded `name` (control characters removed, at most 255 bytes).
    pub name: Option<String>,
    /// Declared byte size.
    pub size: Option<u64>,
    pub width: Dim,
    pub height: Dim,
    pub preserve_aspect: bool,
    pub inline: bool,
    /// `doNotMoveCursor=1`.
    pub keep_cursor: bool,
}

impl Default for FileArgs {
    fn default() -> Self {
        Self {
            name: None,
            size: None,
            width: Dim::Auto,
            height: Dim::Auto,
            preserve_aspect: true,
            inline: false,
            keep_cursor: false,
        }
    }
}

impl FileArgs {
    /// Parses `key=value;key=value`. Unknown keys are ignored.
    pub fn parse(args: &[u8]) -> Result<Self, ImageError> {
        let text = std::str::from_utf8(args).map_err(|_| ImageError::Invalid)?;
        let mut out = Self::default();
        for pair in text.split(';') {
            let Some((k, v)) = pair.split_once('=') else {
                continue;
            };
            match k {
                "name" => {
                    let raw = base64_decode(v.as_bytes(), 1024).unwrap_or_default();
                    let mut name: String = String::from_utf8_lossy(&raw)
                        .chars()
                        .filter(|c| !c.is_control())
                        .collect();
                    while name.len() > 255 {
                        name.pop();
                    }
                    out.name = (!name.is_empty()).then_some(name);
                }
                "size" => out.size = Some(v.parse().map_err(|_| ImageError::Invalid)?),
                "width" => out.width = Dim::parse(v).ok_or(ImageError::Invalid)?,
                "height" => out.height = Dim::parse(v).ok_or(ImageError::Invalid)?,
                "preserveAspectRatio" => out.preserve_aspect = v != "0",
                "inline" => out.inline = v == "1",
                "doNotMoveCursor" => out.keep_cursor = v == "1",
                _ => {}
            }
        }
        Ok(out)
    }

    /// Cell span for an image of `img_w` x `img_h` pixels in a terminal of `term_cols` x
    /// `term_rows` cells with `cell_w` x `cell_h` pixel cells (iTerm2 semantics: a plain
    /// number is cells, `Npx` pixels, `N%` of the terminal size, `auto` the natural size).
    pub fn cell_span(
        &self,
        img_w: u32,
        img_h: u32,
        cell_w: u32,
        cell_h: u32,
        term_cols: u32,
        term_rows: u32,
    ) -> (u16, u16) {
        let (cw, ch) = (f64::from(cell_w.max(1)), f64::from(cell_h.max(1)));
        let (iw, ih) = (f64::from(img_w.max(1)), f64::from(img_h.max(1)));
        let to_px = |d: Dim, cell: f64, term: u32| match d {
            Dim::Auto => None,
            Dim::Cells(n) => Some(f64::from(n) * cell),
            Dim::Pixels(n) => Some(f64::from(n)),
            Dim::Percent(p) => Some(f64::from(term) * cell * f64::from(p) / 100.0),
        };
        let want_w = to_px(self.width, cw, term_cols).filter(|v| *v >= 1.0);
        let want_h = to_px(self.height, ch, term_rows).filter(|v| *v >= 1.0);
        let (w, h) = match (want_w, want_h) {
            (None, None) => (iw, ih),
            (Some(w), None) => (
                w,
                if self.preserve_aspect {
                    w * ih / iw
                } else {
                    ih
                },
            ),
            (None, Some(h)) => (
                if self.preserve_aspect {
                    h * iw / ih
                } else {
                    iw
                },
                h,
            ),
            (Some(w), Some(h)) if self.preserve_aspect => {
                let s = (w / iw).min(h / ih);
                (iw * s, ih * s)
            }
            (Some(w), Some(h)) => (w, h),
        };
        let cells = |px: f64, cell: f64| (px / cell).ceil().clamp(1.0, f64::from(u16::MAX)) as u16;
        (cells(w, cw), cells(h, ch))
    }
}

/// A finished transfer: the encoded image file and its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItermImage {
    pub args: FileArgs,
    /// Decoded file bytes (PNG, JPEG, GIF, WebP, BMP; decoded by [`super::decode`]).
    pub data: Vec<u8>,
}

#[derive(Debug)]
enum Phase {
    Header(Vec<u8>),
    Data,
}

/// Streaming receiver of one `File=` payload or one multipart transfer.
#[derive(Debug)]
pub struct FileStream {
    cap: usize,
    phase: Phase,
    args: FileArgs,
    b64: Base64Stream,
    data: Vec<u8>,
}

impl FileStream {
    /// Starts a single `File=` transfer; feed it everything after `File=`.
    pub fn new(limits: &ImageLimits) -> Self {
        Self {
            cap: limits.max_payload_bytes(),
            phase: Phase::Header(Vec::new()),
            args: FileArgs::default(),
            b64: Base64Stream::default(),
            data: Vec::new(),
        }
    }

    /// Starts a multipart transfer from the `MultipartFile=` arguments (no data yet).
    pub fn multipart(limits: &ImageLimits, args: &[u8]) -> Result<Self, ImageError> {
        let mut s = Self::new(limits);
        s.set_args(FileArgs::parse(args)?)?;
        Ok(s)
    }

    fn set_args(&mut self, args: FileArgs) -> Result<(), ImageError> {
        if args.size.is_some_and(|s| s > self.cap as u64) {
            return Err(ImageError::TooLarge);
        }
        self.args = args;
        self.phase = Phase::Data;
        Ok(())
    }

    /// Feeds payload bytes. Errors end the transfer; drop the stream afterwards.
    pub fn push(&mut self, bytes: &[u8]) -> Result<(), ImageError> {
        let mut rest = bytes;
        if let Phase::Header(buf) = &mut self.phase {
            let Some(i) = rest.iter().position(|b| *b == b':') else {
                if buf.len() + rest.len() > MAX_HEADER {
                    return Err(ImageError::Invalid);
                }
                buf.extend_from_slice(rest);
                return Ok(());
            };
            buf.extend_from_slice(&rest[..i]);
            rest = &rest[i + 1..];
            let args = FileArgs::parse(buf)?;
            self.set_args(args)?;
        }
        if !self.args.inline {
            // Downloads are ignored: skip the data without buffering it.
            return Ok(());
        }
        let cap = self
            .args
            .size
            .map_or(self.cap, |s| (s as usize).min(self.cap));
        self.b64.push(rest, &mut self.data, cap)
    }

    /// Ends the transfer. `None` for `inline=0` transfers (ignored) and empty data.
    pub fn finish(self) -> Result<Option<ItermImage>, ImageError> {
        if matches!(self.phase, Phase::Header(_)) {
            return Err(ImageError::Invalid);
        }
        if !self.args.inline || self.data.is_empty() {
            return Ok(None);
        }
        Ok(Some(ItermImage {
            args: self.args,
            data: self.data,
        }))
    }
}

/// Per-pane OSC 1337 file state (multipart transfers span several sequences).
#[derive(Debug)]
pub struct Assembler {
    limits: ImageLimits,
    multi: Option<FileStream>,
}

impl Assembler {
    pub fn new(limits: ImageLimits) -> Self {
        Self {
            limits,
            multi: None,
        }
    }

    pub fn set_limits(&mut self, limits: ImageLimits) {
        self.limits = limits;
    }

    pub fn is_pending(&self) -> bool {
        self.multi.is_some()
    }

    pub fn reset(&mut self) {
        self.multi = None;
    }

    /// Feeds one complete OSC 1337 payload (after `1337;`). Returns the finished image, if
    /// this sequence completed one. Other 1337 sub-commands are ignored.
    pub fn feed(&mut self, payload: &[u8]) -> Result<Option<ItermImage>, ImageError> {
        if let Some(rest) = payload.strip_prefix(b"File=") {
            self.multi = None;
            let mut s = FileStream::new(&self.limits);
            s.push(rest)?;
            return s.finish();
        }
        if let Some(args) = payload.strip_prefix(b"MultipartFile=") {
            self.multi = Some(FileStream::multipart(&self.limits, args)?);
            return Ok(None);
        }
        if let Some(part) = payload.strip_prefix(b"FilePart=") {
            let Some(s) = self.multi.as_mut() else {
                return Ok(None);
            };
            if let Err(e) = s.push(part) {
                self.multi = None;
                return Err(e);
            }
            return Ok(None);
        }
        if payload == b"FileEnd" {
            return match self.multi.take() {
                Some(s) => s.finish(),
                None => Ok(None),
            };
        }
        Ok(None)
    }
}
