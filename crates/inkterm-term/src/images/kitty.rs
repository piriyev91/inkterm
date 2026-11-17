//! Kitty graphics protocol (FR-IMG-1), implemented from the public protocol description.
//!
//! The payload of an APC `G` sequence (the bytes after `G`) is fed to the [`Assembler`], which
//! parses the `key=value` control data, collects chunks (`m=1`), decodes base64, inflates
//! `o=z` data under the pixel limit and returns a [`Command`] or a protocol [`Reply`].
//! Pixel decoding of the resulting [`RawImage`] and all effects on the grid are the caller's.
//!
//! Not implemented and answered with `ENOTSUP`: animation (`a=f`, `a=a`, `a=c`), Unicode
//! placeholders (`U=1`), shared memory (`t=s`) and the delete key `f` (frames).

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use flate2::read::ZlibDecoder;

use super::decode::{Base64Stream, DecodedImage, decode_encoded, decode_raw};
use super::limits::{ImageError, ImageLimits};
use super::store::DeleteSpec;
use crate::types::LineId;

/// Longest file path accepted for `t=f` / `t=t` (decoded).
const MAX_PATH: usize = 4096;
/// Name fragment `t=t` files must carry (kitty protocol).
const TEMP_MARKER: &str = "tty-graphics-protocol";

/// Parsed control data of one APC chunk. Defaults follow the protocol description.
// One field per protocol key; the flags (`m`, `C`, `U`, `o`) cannot be folded into an enum.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Control {
    /// `a`: `t` transmit, `T` transmit and display, `p` put, `d` delete, `q` query.
    pub action: u8,
    /// `q`: 1 suppresses `OK` replies, 2 suppresses error replies too.
    pub quiet: u8,
    /// `f`: 24, 32 or 100 (PNG).
    pub format: u32,
    /// `t`: `d` direct, `f` file, `t` temporary file, `s` shared memory.
    pub medium: u8,
    /// `o=z`.
    pub zlib: bool,
    /// `s`, `v`: pixel size of raw data.
    pub width: u32,
    pub height: u32,
    /// `S`, `O`: byte count and offset for file media.
    pub size: u64,
    pub offset: u64,
    /// `m`: more chunks follow.
    pub more: bool,
    /// `i`, `I`, `p`.
    pub image_id: u32,
    pub number: u32,
    pub placement_id: u32,
    /// `x`, `y`, `w`, `h`: source rectangle (also the cell for delete by position).
    pub src_x: u32,
    pub src_y: u32,
    pub src_w: u32,
    pub src_h: u32,
    /// `c`, `r`: cell span (0 = derive).
    pub cols: u32,
    pub rows: u32,
    /// `X`, `Y`: pixel offset inside the first cell.
    pub offset_x: u32,
    pub offset_y: u32,
    /// `z`.
    pub z: i32,
    /// `C=1`: do not move the cursor after placing.
    pub keep_cursor: bool,
    /// `U=1`: Unicode placeholder placement.
    pub unicode: bool,
    /// `d`: delete target.
    pub delete: u8,
}

impl Default for Control {
    fn default() -> Self {
        Self {
            action: b't',
            quiet: 0,
            format: 32,
            medium: b'd',
            zlib: false,
            width: 0,
            height: 0,
            size: 0,
            offset: 0,
            more: false,
            image_id: 0,
            number: 0,
            placement_id: 0,
            src_x: 0,
            src_y: 0,
            src_w: 0,
            src_h: 0,
            cols: 0,
            rows: 0,
            offset_x: 0,
            offset_y: 0,
            z: 0,
            keep_cursor: false,
            unicode: false,
            delete: b'a',
        }
    }
}

fn parse_num<T: std::str::FromStr>(v: &[u8]) -> Option<T> {
    std::str::from_utf8(v).ok()?.parse().ok()
}

/// Parses the control data (the part before `;`). Unknown keys are ignored. The flag is
/// false when a known key had an invalid value; the returned control then still carries the
/// ids that were readable, for the error reply.
pub fn parse_control(ctl: &[u8]) -> (Control, bool) {
    let mut c = Control::default();
    let mut ok = true;
    for pair in ctl.split(|b| *b == b',') {
        if pair.is_empty() {
            continue;
        }
        let Some(eq) = pair.iter().position(|b| *b == b'=') else {
            ok = false;
            continue;
        };
        let (key, val) = (&pair[..eq], &pair[eq + 1..]);
        let [key] = key else {
            continue;
        };
        macro_rules! letter {
            ($dst:expr) => {
                match val {
                    [b] if b.is_ascii_alphabetic() => $dst = *b,
                    _ => ok = false,
                }
            };
        }
        macro_rules! num {
            ($dst:expr) => {
                match parse_num(val) {
                    Some(n) => $dst = n,
                    None => ok = false,
                }
            };
        }
        match key {
            b'a' => letter!(c.action),
            b't' => letter!(c.medium),
            b'd' => letter!(c.delete),
            b'o' => match val {
                [b'z'] => c.zlib = true,
                _ => ok = false,
            },
            b'q' => match parse_num::<u8>(val) {
                Some(n @ 0..=2) => c.quiet = n,
                _ => ok = false,
            },
            b'f' => num!(c.format),
            b's' => num!(c.width),
            b'v' => num!(c.height),
            b'S' => num!(c.size),
            b'O' => num!(c.offset),
            b'm' => match val {
                [b'0'] => c.more = false,
                [b'1'] => c.more = true,
                _ => ok = false,
            },
            b'i' => num!(c.image_id),
            b'I' => num!(c.number),
            b'p' => num!(c.placement_id),
            b'x' => num!(c.src_x),
            b'y' => num!(c.src_y),
            b'w' => num!(c.src_w),
            b'h' => num!(c.src_h),
            b'c' => num!(c.cols),
            b'r' => num!(c.rows),
            b'X' => num!(c.offset_x),
            b'Y' => num!(c.offset_y),
            b'z' => num!(c.z),
            b'C' => match val {
                [b'0'] => c.keep_cursor = false,
                [b'1'] => c.keep_cursor = true,
                _ => ok = false,
            },
            b'U' => match val {
                [b'0'] => c.unicode = false,
                [b'1'] => c.unicode = true,
                _ => ok = false,
            },
            _ => {}
        }
    }
    (c, ok)
}

/// A reply to the application: `ESC _ G <ids> ; <OK|CODE:message> ESC \`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub image_id: u32,
    pub number: u32,
    pub placement_id: u32,
    /// `None` is `OK`; otherwise the error code (`ENOENT`, `EINVAL`, ...) and a message.
    pub error: Option<(&'static str, &'static str)>,
}

impl Reply {
    /// The bytes to write to the PTY.
    pub fn encode(&self) -> Vec<u8> {
        let mut keys = Vec::new();
        if self.image_id != 0 {
            keys.push(format!("i={}", self.image_id));
        }
        if self.number != 0 {
            keys.push(format!("I={}", self.number));
        }
        if self.placement_id != 0 {
            keys.push(format!("p={}", self.placement_id));
        }
        let msg = match self.error {
            None => "OK".to_owned(),
            Some((code, text)) => format!("{code}:{text}"),
        };
        format!("\x1b_G{};{msg}\x1b\\", keys.join(",")).into_bytes()
    }

    pub fn is_ok(&self) -> bool {
        self.error.is_none()
    }
}

/// Error code and message of an [`ImageError`] on the wire.
pub fn error_code(e: ImageError) -> (&'static str, &'static str) {
    match e {
        ImageError::TooLarge => ("EFBIG", "Image too large"),
        ImageError::Invalid => ("EINVAL", "Invalid graphics command"),
        ImageError::Unsupported => ("ENOTSUP", "Not supported"),
        ImageError::NotFound => ("ENOENT", "Image not found"),
        ImageError::Timeout => ("ETIMEDOUT", "Decoding timed out"),
        ImageError::Busy => ("EBUSY", "Too many pending images"),
    }
}

impl Control {
    fn reply(&self, error: Option<(&'static str, &'static str)>) -> Option<Reply> {
        // Without an id or number the application cannot match a reply: none is sent.
        if self.image_id == 0 && self.number == 0 {
            return None;
        }
        Some(Reply {
            image_id: self.image_id,
            number: self.number,
            placement_id: self.placement_id,
            error,
        })
    }

    /// `OK` reply, honouring `q`.
    pub fn reply_ok(&self) -> Option<Reply> {
        if self.quiet >= 1 {
            return None;
        }
        self.reply(None)
    }

    /// Error reply, honouring `q`.
    pub fn reply_err(&self, e: ImageError) -> Option<Reply> {
        if self.quiet >= 2 {
            return None;
        }
        self.reply(Some(error_code(e)))
    }

    /// Reply for a finished operation.
    pub fn reply_for(&self, result: Result<(), ImageError>) -> Option<Reply> {
        match result {
            Ok(()) => self.reply_ok(),
            Err(e) => self.reply_err(e),
        }
    }
}

/// Pixel payload of a transmission, ready for decoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RawImage {
    /// `f=24` / `f=32`: exactly `width * height * (3 or 4)` bytes.
    Pixels {
        data: Vec<u8>,
        width: u32,
        height: u32,
        alpha: bool,
    },
    /// `f=100`: an encoded image file (PNG, or any format the decoder accepts).
    Encoded(Vec<u8>),
}

impl RawImage {
    /// Decodes synchronously (tests; the engine uses the decode pool).
    pub fn decode(&self, limits: &ImageLimits) -> Result<DecodedImage, ImageError> {
        match self {
            Self::Pixels {
                data,
                width,
                height,
                alpha,
            } => decode_raw(data, *width, *height, *alpha, limits),
            Self::Encoded(bytes) => decode_encoded(bytes, limits),
        }
    }
}

/// What a delete command targets (`d` key). Upper-case keys also free image data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteTarget {
    All,
    Id {
        id: u32,
        placement: u32,
    },
    /// `d=r`: image ids `lo..=hi`.
    IdRange {
        lo: u32,
        hi: u32,
    },
    Number {
        number: u32,
        placement: u32,
    },
    AtCursor,
    /// 1-based viewport cell.
    Cell {
        x: u32,
        y: u32,
        z: Option<i32>,
    },
    Column {
        x: u32,
    },
    Row {
        y: u32,
    },
    Z {
        z: i32,
    },
}

impl DeleteTarget {
    /// Resolves to a store operation. `cursor` is the cursor cell as line id and column;
    /// `row_line` maps a 1-based viewport row to its line id.
    pub fn to_spec(
        &self,
        free: bool,
        cursor: (LineId, usize),
        row_line: impl Fn(u32) -> Option<LineId>,
    ) -> Option<DeleteSpec> {
        Some(match *self {
            Self::All => DeleteSpec::All { free },
            Self::Id { id, placement } => DeleteSpec::Id {
                id,
                placement: (placement != 0).then_some(placement),
                free,
            },
            Self::IdRange { lo, hi } => DeleteSpec::IdRange { lo, hi, free },
            Self::Number { number, placement } => DeleteSpec::Number {
                number,
                placement: (placement != 0).then_some(placement),
                free,
            },
            Self::AtCursor => DeleteSpec::Cell {
                line: cursor.0,
                col: cursor.1,
                z: None,
                free,
            },
            Self::Cell { x, y, z } => DeleteSpec::Cell {
                line: row_line(y)?,
                col: x.saturating_sub(1) as usize,
                z,
                free,
            },
            Self::Column { x } => DeleteSpec::Column {
                col: x.saturating_sub(1) as usize,
                free,
            },
            Self::Row { y } => DeleteSpec::Row {
                line: row_line(y)?,
                free,
            },
            Self::Z { z } => DeleteSpec::Z { z, free },
        })
    }
}

/// A parsed command, ready to be applied by the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// `a=t` (`display == false`) or `a=T` (`display == true`, place after storing).
    Transmit {
        ctl: Control,
        data: RawImage,
        display: bool,
    },
    /// `a=p`.
    Put { ctl: Control },
    /// `a=d`; `free` for upper-case keys.
    Delete {
        ctl: Control,
        target: DeleteTarget,
        free: bool,
    },
    /// `a=q`: reply `OK` if the data would be accepted, without storing it.
    Query { ctl: Control, data: RawImage },
}

/// Result of feeding one APC payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// A non-final chunk was absorbed.
    Pending,
    Command(Command),
    /// A protocol error answered right away.
    Reply(Reply),
    /// Nothing to do and nothing to say (error with no id, or quiet).
    Ignored,
}

#[derive(Debug)]
struct Partial {
    ctl: Control,
    data: Vec<u8>,
    b64: Base64Stream,
    cap: usize,
}

/// Per-pane kitty protocol state: chunk assembly and the file-transfer policy.
#[derive(Debug)]
pub struct Assembler {
    limits: ImageLimits,
    temp_dir: PathBuf,
    partial: Option<Partial>,
}

impl Assembler {
    pub fn new(limits: ImageLimits) -> Self {
        Self::with_temp_dir(limits, std::env::temp_dir())
    }

    /// Uses `temp_dir` as the only place `t=t` files may live (tests).
    pub fn with_temp_dir(limits: ImageLimits, temp_dir: PathBuf) -> Self {
        Self {
            limits,
            temp_dir,
            partial: None,
        }
    }

    pub fn set_limits(&mut self, limits: ImageLimits) {
        self.limits = limits;
    }

    /// True while chunks of a transmission are being collected.
    pub fn is_pending(&self) -> bool {
        self.partial.is_some()
    }

    /// Drops a half-received transmission (reset, interrupted stream).
    pub fn reset(&mut self) {
        self.partial = None;
    }

    fn fail(ctl: &Control, e: ImageError) -> Outcome {
        ctl.reply_err(e).map_or(Outcome::Ignored, Outcome::Reply)
    }

    /// Feeds the payload of one APC `G` sequence (everything after the `G`).
    pub fn feed(&mut self, apc: &[u8]) -> Outcome {
        let (control, payload) = match apc.iter().position(|b| *b == b';') {
            Some(i) => (&apc[..i], &apc[i + 1..]),
            None => (apc, &apc[apc.len()..]),
        };
        let (ctl, ok) = parse_control(control);

        if let Some(mut part) = self.partial.take() {
            // Continuation chunk: only `m` (and `q`) matter, the first chunk rules the rest.
            if let Err(e) = part.b64.push(payload, &mut part.data, part.cap) {
                return Self::fail(&part.ctl, e);
            }
            if ctl.more && ok {
                self.partial = Some(part);
                return Outcome::Pending;
            }
            return self.finish(part.ctl, part.data);
        }

        if !ok {
            return Self::fail(&ctl, ImageError::Invalid);
        }
        match ctl.action {
            b't' | b'T' | b'q' => self.start_transmit(ctl, payload),
            b'p' => {
                if ctl.unicode {
                    return Self::fail(&ctl, ImageError::Unsupported);
                }
                if ctl.image_id == 0 && ctl.number == 0 {
                    return Self::fail(&ctl, ImageError::Invalid);
                }
                Outcome::Command(Command::Put { ctl })
            }
            b'd' => match delete_target(&ctl) {
                Ok((target, free)) => Outcome::Command(Command::Delete { ctl, target, free }),
                Err(e) => Self::fail(&ctl, e),
            },
            b'f' | b'a' | b'c' => Self::fail(&ctl, ImageError::Unsupported),
            _ => Self::fail(&ctl, ImageError::Invalid),
        }
    }

    /// Byte cap of the decoded payload of a transmission.
    fn payload_cap(&self, ctl: &Control) -> Result<usize, ImageError> {
        if ctl.medium != b'd' {
            return Ok(MAX_PATH);
        }
        match ctl.format {
            100 => Ok(self.limits.max_payload_bytes()),
            24 | 32 => {
                // The size is declared up front: refuse before collecting any data.
                self.limits.check_dims(ctl.width, ctl.height)?;
                let bpp = if ctl.format == 24 { 3 } else { 4 };
                let raw = ctl.width as usize * ctl.height as usize * bpp;
                // The decoded image (RGBA) must fit the pane's memory limit at all.
                if ctl.width as usize * ctl.height as usize * 4 > self.limits.memory_limit {
                    return Err(ImageError::TooLarge);
                }
                Ok(if ctl.zlib {
                    // Deflate bound: input is never much larger than the data it encodes.
                    (raw + raw / 1000 + 1024).min(self.limits.max_payload_bytes())
                } else {
                    raw
                })
            }
            _ => Err(ImageError::Invalid),
        }
    }

    fn start_transmit(&mut self, ctl: Control, payload: &[u8]) -> Outcome {
        if ctl.unicode {
            return Self::fail(&ctl, ImageError::Unsupported);
        }
        if !matches!(ctl.medium, b'd' | b'f' | b't' | b's') {
            return Self::fail(&ctl, ImageError::Invalid);
        }
        if ctl.medium != b'd' {
            if !self.limits.kitty_file_transfer || ctl.medium == b's' {
                return Self::fail(&ctl, ImageError::Unsupported);
            }
            if ctl.more {
                return Self::fail(&ctl, ImageError::Invalid);
            }
        }
        let cap = match self.payload_cap(&ctl) {
            Ok(c) => c,
            Err(e) => return Self::fail(&ctl, e),
        };
        let mut part = Partial {
            data: Vec::with_capacity(payload.len().min(1 << 20)),
            b64: Base64Stream::default(),
            cap,
            ctl,
        };
        if let Err(e) = part.b64.push(payload, &mut part.data, part.cap) {
            return Self::fail(&part.ctl, e);
        }
        if part.ctl.more {
            self.partial = Some(part);
            return Outcome::Pending;
        }
        self.finish(part.ctl, part.data)
    }

    fn finish(&self, ctl: Control, data: Vec<u8>) -> Outcome {
        match self.assemble(&ctl, data) {
            Ok(raw) => Outcome::Command(match ctl.action {
                b'q' => Command::Query { ctl, data: raw },
                action => Command::Transmit {
                    display: action == b'T',
                    ctl,
                    data: raw,
                },
            }),
            Err(e) => Self::fail(&ctl, e),
        }
    }

    fn assemble(&self, ctl: &Control, data: Vec<u8>) -> Result<RawImage, ImageError> {
        let bytes = if ctl.medium == b'd' {
            data
        } else {
            read_file(ctl, &data, &self.limits, &self.temp_dir)?
        };
        let (raw_len, is_png) = match ctl.format {
            100 => (None, true),
            24 | 32 => {
                self.limits.check_dims(ctl.width, ctl.height)?;
                let bpp = if ctl.format == 24 { 3 } else { 4 };
                (Some(ctl.width as usize * ctl.height as usize * bpp), false)
            }
            _ => return Err(ImageError::Invalid),
        };
        let bytes = if ctl.zlib {
            // Output cap: the pixel limit x 4 bytes (raw data: exactly the declared size).
            let cap = raw_len.unwrap_or_else(|| self.limits.max_payload_bytes());
            inflate(&bytes, cap.min(self.limits.max_payload_bytes()))?
        } else {
            bytes
        };
        if is_png {
            return Ok(RawImage::Encoded(bytes));
        }
        if raw_len != Some(bytes.len()) {
            return Err(ImageError::Invalid);
        }
        Ok(RawImage::Pixels {
            data: bytes,
            width: ctl.width,
            height: ctl.height,
            alpha: ctl.format == 32,
        })
    }
}

fn delete_target(ctl: &Control) -> Result<(DeleteTarget, bool), ImageError> {
    let key = ctl.delete;
    let free = key.is_ascii_uppercase();
    let target = match key.to_ascii_lowercase() {
        b'a' => DeleteTarget::All,
        b'i' => DeleteTarget::Id {
            id: ctl.image_id,
            placement: ctl.placement_id,
        },
        b'n' => DeleteTarget::Number {
            number: ctl.number,
            placement: ctl.placement_id,
        },
        b'c' => DeleteTarget::AtCursor,
        b'p' => DeleteTarget::Cell {
            x: ctl.src_x,
            y: ctl.src_y,
            z: None,
        },
        b'q' => DeleteTarget::Cell {
            x: ctl.src_x,
            y: ctl.src_y,
            z: Some(ctl.z),
        },
        b'x' => DeleteTarget::Column { x: ctl.src_x },
        b'y' => DeleteTarget::Row { y: ctl.src_y },
        b'z' => DeleteTarget::Z { z: ctl.z },
        b'r' if ctl.src_x <= ctl.src_y => DeleteTarget::IdRange {
            lo: ctl.src_x,
            hi: ctl.src_y,
        },
        b'f' => return Err(ImageError::Unsupported),
        _ => return Err(ImageError::Invalid),
    };
    Ok((target, free))
}

/// Inflates zlib data, refusing output beyond `cap` bytes (zlib bombs).
pub fn inflate(data: &[u8], cap: usize) -> Result<Vec<u8>, ImageError> {
    let mut out = Vec::new();
    let mut dec = ZlibDecoder::new(data).take(cap as u64 + 1);
    dec.read_to_end(&mut out).map_err(|_| ImageError::Invalid)?;
    if out.len() > cap {
        return Err(ImageError::TooLarge);
    }
    Ok(out)
}

/// Path prefixes that are never read (SEC-5: no device files, no kernel interfaces).
const DENIED_PREFIXES: [&str; 3] = ["/proc", "/dev", "/sys"];

/// Reads the file named by a `t=f` / `t=t` transmission under the SEC-5 rules: transfer
/// enabled in config, absolute path, regular file only (checked on the open handle), none of
/// `/proc`, `/dev`, `/sys`, size limit applied; `t=t` only inside `temp_dir`, never a
/// symlink, the name contains `tty-graphics-protocol`, and the file is deleted afterwards.
fn read_file(
    ctl: &Control,
    path_bytes: &[u8],
    limits: &ImageLimits,
    temp_dir: &Path,
) -> Result<Vec<u8>, ImageError> {
    if !limits.kitty_file_transfer || ctl.medium == b's' {
        return Err(ImageError::Unsupported);
    }
    let path = std::str::from_utf8(path_bytes).map_err(|_| ImageError::Invalid)?;
    if path.is_empty() || path.contains('\0') || !path.starts_with('/') {
        return Err(ImageError::Invalid);
    }
    let given = Path::new(path);
    let is_temp = ctl.medium == b't';
    if is_temp {
        let meta = std::fs::symlink_metadata(given).map_err(|_| ImageError::NotFound)?;
        if meta.file_type().is_symlink() {
            return Err(ImageError::Unsupported);
        }
    }
    let canon = std::fs::canonicalize(given).map_err(|_| ImageError::NotFound)?;
    let base = if is_temp {
        Some(std::fs::canonicalize(temp_dir).map_err(|_| ImageError::Unsupported)?)
    } else {
        None
    };
    check_allowed(&canon, base.as_deref())?;
    // O_NOFOLLOW: a symlink swapped in after the check is not followed. O_NONBLOCK: opening
    // a FIFO must not block; the file type is checked on the handle.
    let file: File = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&canon)
        .map_err(|_| ImageError::NotFound)?;
    // Re-check the rules on what was really opened (F_GETPATH on the descriptor).
    let opened = rustix::fs::getpath(&file).map_err(|_| ImageError::Unsupported)?;
    let opened = PathBuf::from(std::ffi::OsStr::from_bytes(opened.to_bytes()));
    check_allowed(&opened, base.as_deref())?;
    let meta = file.metadata().map_err(|_| ImageError::Invalid)?;
    let result = read_regular(file, &meta, ctl, limits);
    if is_temp {
        // Deleted whether or not decoding goes on (the sender handed the file over), but
        // only if the path still names the file that was read.
        let same = std::fs::symlink_metadata(&canon)
            .is_ok_and(|now| now.dev() == meta.dev() && now.ino() == meta.ino());
        if same {
            let _ = std::fs::remove_file(&canon);
        }
    }
    result
}

/// SEC-5 path rules on a canonical path: never `/dev`, `/proc`, `/sys`; for `t=t` (`temp`
/// is the canonical temp dir) only inside it with the protocol marker in the file name.
fn check_allowed(path: &Path, temp: Option<&Path>) -> Result<(), ImageError> {
    if DENIED_PREFIXES.iter().any(|p| path.starts_with(p)) {
        return Err(ImageError::Unsupported);
    }
    if let Some(base) = temp {
        let name_ok = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.contains(TEMP_MARKER));
        if !path.starts_with(base) || !name_ok {
            return Err(ImageError::Unsupported);
        }
    }
    Ok(())
}

fn read_regular(
    mut file: File,
    meta: &std::fs::Metadata,
    ctl: &Control,
    limits: &ImageLimits,
) -> Result<Vec<u8>, ImageError> {
    if !meta.is_file() {
        return Err(ImageError::Unsupported);
    }
    let cap = limits.max_payload_bytes() as u64;
    if meta.len() > cap {
        return Err(ImageError::TooLarge);
    }
    if ctl.offset > 0 {
        file.seek(SeekFrom::Start(ctl.offset))
            .map_err(|_| ImageError::Invalid)?;
    }
    let want = if ctl.size > 0 { ctl.size.min(cap) } else { cap };
    let mut out = Vec::new();
    file.take(want + 1)
        .read_to_end(&mut out)
        .map_err(|_| ImageError::Invalid)?;
    if out.len() as u64 > want {
        // Only possible when no explicit size was given and the file grew past the cap.
        if ctl.size == 0 {
            return Err(ImageError::TooLarge);
        }
        out.truncate(want as usize);
    }
    Ok(out)
}
