//! Plain data types of the public surface (SPEC 5.3 "Public surface").
//!
//! Nothing in here refers to `alacritty_terminal`; conversions live in `convert.rs`.

use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// Minimum grid width in cells (D123, Alacritty's `MIN_COLUMNS`); the minimum height is 1.
pub const MIN_COLS: u16 = 2;

/// Grid size in cells plus the cell size in device pixels (for pixel reports and the PTY).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TermSize {
    /// Visible rows (at least 1).
    pub rows: u16,
    /// Columns (at least 2, D123).
    pub cols: u16,
    /// Cell width in pixels.
    pub cell_width: u16,
    /// Cell height in pixels.
    pub cell_height: u16,
}

impl TermSize {
    /// A size with the given rows and columns and a nominal 8 x 16 pixel cell.
    #[must_use]
    pub fn new(rows: u16, cols: u16) -> Self {
        Self {
            rows,
            cols,
            cell_width: 8,
            cell_height: 16,
        }
    }

    /// Clamps to the minimum grid of 2 columns x 1 row (D123: Alacritty's `MIN_COLUMNS`; a
    /// wide character needs two cells).
    #[must_use]
    pub fn sanitized(self) -> Self {
        Self {
            rows: self.rows.max(1),
            cols: self.cols.max(MIN_COLS),
            ..self
        }
    }
}

/// 24-bit colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

/// Named colour slots (indices match the core's colour table, see [`NamedColor::index`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NamedColor {
    Black,
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    White,
    BrightBlack,
    BrightRed,
    BrightGreen,
    BrightYellow,
    BrightBlue,
    BrightMagenta,
    BrightCyan,
    BrightWhite,
    Foreground,
    Background,
    Cursor,
    DimBlack,
    DimRed,
    DimGreen,
    DimYellow,
    DimBlue,
    DimMagenta,
    DimCyan,
    DimWhite,
    BrightForeground,
    DimForeground,
}

impl NamedColor {
    /// Index into [`Snapshot::color_overrides`] (0..16 ANSI, 256.. special slots).
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Black => 0,
            Self::Red => 1,
            Self::Green => 2,
            Self::Yellow => 3,
            Self::Blue => 4,
            Self::Magenta => 5,
            Self::Cyan => 6,
            Self::White => 7,
            Self::BrightBlack => 8,
            Self::BrightRed => 9,
            Self::BrightGreen => 10,
            Self::BrightYellow => 11,
            Self::BrightBlue => 12,
            Self::BrightMagenta => 13,
            Self::BrightCyan => 14,
            Self::BrightWhite => 15,
            Self::Foreground => 256,
            Self::Background => 257,
            Self::Cursor => 258,
            Self::DimBlack => 259,
            Self::DimRed => 260,
            Self::DimGreen => 261,
            Self::DimYellow => 262,
            Self::DimBlue => 263,
            Self::DimMagenta => 264,
            Self::DimCyan => 265,
            Self::DimWhite => 266,
            Self::BrightForeground => 267,
            Self::DimForeground => 268,
        }
    }
}

/// Number of colour slots ([`Snapshot::color_overrides`] length).
pub const COLOR_SLOTS: usize = 269;

/// Cell colour as written by the program (not yet resolved against the palette).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Color {
    Named(NamedColor),
    Indexed(u8),
    Rgb(Rgb),
}

/// Cell attribute bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct CellFlags(pub u16);

impl CellFlags {
    pub const BOLD: Self = Self(1 << 0);
    pub const DIM: Self = Self(1 << 1);
    pub const ITALIC: Self = Self(1 << 2);
    pub const UNDERLINE: Self = Self(1 << 3);
    pub const DOUBLE_UNDERLINE: Self = Self(1 << 4);
    pub const UNDERCURL: Self = Self(1 << 5);
    pub const DOTTED_UNDERLINE: Self = Self(1 << 6);
    pub const DASHED_UNDERLINE: Self = Self(1 << 7);
    pub const INVERSE: Self = Self(1 << 8);
    pub const HIDDEN: Self = Self(1 << 9);
    pub const STRIKEOUT: Self = Self(1 << 10);
    /// First cell of a double-width character.
    pub const WIDE_CHAR: Self = Self(1 << 11);
    /// Second (empty) cell of a double-width character.
    pub const WIDE_CHAR_SPACER: Self = Self(1 << 12);
    /// Empty last cell left when a wide character wrapped to the next row.
    pub const LEADING_WIDE_CHAR_SPACER: Self = Self(1 << 13);
    /// The row continues on the next row (soft wrap); set on the last cell.
    pub const WRAPLINE: Self = Self(1 << 14);

    #[must_use]
    pub const fn empty() -> Self {
        Self(0)
    }

    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    #[must_use]
    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }
}

impl std::ops::BitOr for CellFlags {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

/// Which screen buffer a line belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Screen {
    Primary,
    Alternate,
}

/// Absolute line id (SPEC 5.3 "Line identity").
///
/// On the primary screen the value is stable while the row exists and never reused. On the
/// alternate screen the value is the row index (its own id space).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LineId {
    pub screen: Screen,
    pub value: u64,
}

/// One rendered cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cell {
    /// Base character (`' '` for empty cells).
    pub ch: char,
    pub fg: Color,
    pub bg: Color,
    /// Underline colour (SGR 58) when set.
    pub underline_color: Option<Color>,
    pub flags: CellFlags,
    /// Hyperlink id (0 = none); resolve with [`crate::Terminal::hyperlink`].
    pub hyperlink: u32,
    /// Zero-width characters (combining marks, ZWJ, variation selectors) attached to this cell
    /// are `Snapshot::zerowidth[zw_start .. zw_start + zw_len]`.
    pub zw_start: u32,
    pub zw_len: u16,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: Color::Named(NamedColor::Foreground),
            bg: Color::Named(NamedColor::Background),
            underline_color: None,
            flags: CellFlags::empty(),
            hyperlink: 0,
            zw_start: 0,
            zw_len: 0,
        }
    }
}

/// Per viewport row metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineInfo {
    pub id: LineId,
    /// Bumped whenever the content of the row changes (SPEC 5.3 generation counter).
    pub generation: u64,
}

/// Cursor shape (DECSCUSR).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorShape {
    #[default]
    Block,
    Underline,
    Beam,
    HollowBlock,
}

/// Cursor state in viewport coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CursorState {
    /// Viewport row; `None` when the cursor is scrolled out of view.
    pub row: Option<usize>,
    pub col: usize,
    pub shape: CursorShape,
    /// DECTCEM.
    pub visible: bool,
    pub blinking: bool,
}

/// Mouse tracking mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MouseMode {
    #[default]
    None,
    /// Mode 9 (X10 compatibility, press only).
    X10,
    /// Mode 1000.
    Click,
    /// Mode 1002.
    Drag,
    /// Mode 1003.
    Motion,
}

/// Mouse report encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MouseEncoding {
    #[default]
    Default,
    /// Mode 1005.
    Utf8,
    /// Mode 1006.
    Sgr,
    /// Mode 1016.
    SgrPixels,
}

/// Modes relevant to input encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct InputModes {
    pub mouse: MouseMode,
    pub mouse_encoding: MouseEncoding,
    pub bracketed_paste: bool,
    pub focus_reporting: bool,
    pub app_cursor: bool,
    pub app_keypad: bool,
    pub alternate_scroll: bool,
    pub line_feed_new_line: bool,
    pub alt_screen: bool,
    /// DECSCNM (mode 5): the whole screen is shown in reverse video.
    pub reverse_video: bool,
    /// Kitty keyboard progressive enhancement flags (top of the active screen's stack).
    pub kitty_flags: u8,
    /// `modifyOtherKeys` level (0, 1, 2).
    pub modify_other_keys: u8,
}

/// Changed viewport rows since the previous snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Damage {
    /// Everything (first snapshot, resize, viewport scroll, screen switch, palette change).
    #[default]
    Full,
    /// Half-open row ranges, ascending, non-overlapping.
    Rows(Vec<std::ops::Range<usize>>),
}

/// A point in viewport coordinates; `row` may be negative or beyond the viewport for ranges
/// that extend out of view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ViewportPoint {
    pub row: i64,
    pub col: usize,
}

/// Selection kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionKind {
    Simple,
    Block,
    Semantic,
    Lines,
}

/// Which half of a cell a pointer is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// Selected range (inclusive) in viewport coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectionRange {
    pub start: ViewportPoint,
    pub end: ViewportPoint,
    pub block: bool,
}

/// Search direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Forward,
    Backward,
}

/// A search match (inclusive) in viewport coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchMatch {
    pub start: ViewportPoint,
    pub end: ViewportPoint,
}

/// Viewport scroll request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scroll {
    /// Positive scrolls up into history.
    Lines(i32),
    PageUp,
    PageDown,
    Top,
    Bottom,
}

/// Shell integration prompt mark kind (OSC 133).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptMarkKind {
    /// `A`: prompt start.
    PromptStart,
    /// `B`: command input start.
    CommandStart,
    /// `C`: command output start.
    OutputStart,
    /// `D`: command finished, with the exit status if given.
    CommandEnd(Option<i32>),
}

/// A prompt mark anchored at a line id and column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PromptMark {
    pub kind: PromptMarkKind,
    pub line: LineId,
    pub col: usize,
}

/// A prompt mark on a viewport row, for the gutter mark of the renderer (FR-SH-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PromptRowMark {
    /// Viewport row.
    pub row: usize,
    /// The row's mark kind (when several marks share a row: `A`, then `C`, `B`, `D`).
    pub kind: PromptMarkKind,
    /// The command this mark belongs to finished with a non-zero exit status.
    pub failed: bool,
}

/// Source rectangle of an image, in image pixels (never empty, always inside the image).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageCrop {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// One image placement as seen by the renderer (SPEC 4.8, FR-IMG-4). This is the render
/// contract of the image layer (frozen in M5, WP3):
///
/// - `image_id` + `generation` identify the pixel data: the renderer keys its texture cache
///   by the pair. The id is unique per pane and never reused while the image is stored;
///   `generation` increases when the pixels behind an id are replaced.
/// - `pixels` is the whole image, RGBA8, **premultiplied** alpha, row-major, exactly
///   `width * height * 4` bytes. The handle is shared with the store; cloning is cheap.
/// - The placement is anchored to the cell `(line, col)`; it scrolls with that line. The
///   anchor line may be above the viewport (partly visible images) or in scrollback.
/// - `cols` x `rows` is the cell span the image is stretched to (always at least 1x1).
///   `offset_x` / `offset_y` shift the image inside its first cell in pixels (kitty `X`,
///   `Y`).
/// - `crop` is the source rectangle in image pixels that fills the destination.
/// - `dest_w` x `dest_h` is the destination size in device pixels the crop is stretched to,
///   anchored at the first cell plus the offsets: the natural size of the crop for kitty
///   without `c`/`r`, sixel and iTerm2 `auto`; the span in cell pixels when `c`/`r` or
///   explicit iTerm2 cells were given. The image may be smaller than `cols` x `rows` cells
///   (the span covers the cells it touches), so the renderer sizes the quad from `dest_*`.
/// - `z` orders placements; negative values draw below the text, others above it.
#[derive(Debug, Clone, PartialEq)]
pub struct ImagePlacement {
    pub image_id: u32,
    pub generation: u32,
    pub pixels: Arc<[u8]>,
    pub width: u32,
    pub height: u32,
    pub line: LineId,
    pub col: usize,
    pub cols: u16,
    pub rows: u16,
    pub offset_x: u32,
    pub offset_y: u32,
    pub crop: ImageCrop,
    pub dest_w: u32,
    pub dest_h: u32,
    /// Explicit span in cells `(cols, rows)` when the placement was sized in cells (kitty
    /// `c`/`r`, iTerm2 `width`/`height` in cells or `%`, D97): the app re-measures the
    /// destination as `cols * cell_w` by `rows * cell_h` with the live cell size. `None` for
    /// natural-size placements, whose `dest_*` are image pixels.
    pub span: Option<(u16, u16)>,
    /// With a span: aspect-fit the image inside the span box, as large as fits, never
    /// stretched, anchored top-left (iTerm2 `preserveAspectRatio=1`); otherwise it fills the
    /// box (kitty `c`/`r`, `preserveAspectRatio=0`). Ignored without a span.
    pub preserve_aspect: bool,
    pub z: i32,
}

/// Image protocol whose data was recognised and discarded (M1: images arrive in M5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageProtocol {
    Kitty,
    Sixel,
    Iterm2,
}

/// Clipboard selector of OSC 52. SEC-2 maps `c`, `p` and `s` to the system clipboard, so
/// events always carry `Clipboard`; `Selection` is kept for API compatibility only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardKind {
    Clipboard,
    Selection,
}

/// Events from the pane, in stream order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TermEvent {
    Title(String),
    ResetTitle,
    Bell,
    /// OSC 52 write.
    ClipboardStore(ClipboardKind, String),
    /// OSC 52 read request (only when reading is enabled, SEC-2).
    ClipboardLoadRequest(ClipboardKind),
    /// Working directory from OSC 7 or OSC 1337 `CurrentDir=`.
    Cwd {
        host: Option<String>,
        path: String,
    },
    PromptMark(PromptMark),
    /// A command finished (OSC 133 `D`): the exit status if the shell gave one, and the time
    /// since its output started (`C`, else `B`). Not sent for a `D` without a start. `ran` is
    /// true exactly when a `C` arrived since the latest `A` (FR-MARK-1); only the result mark
    /// needs it.
    CommandFinished {
        status: Option<i32>,
        ran: bool,
        duration: std::time::Duration,
    },
    /// The shell's command is running (`true` on OSC 133 `C`) or no longer is (`false` on `D`,
    /// or on an `A` that clears a pending `C`). Sent whether or not `prompt_marks` is on and
    /// never de-duplicated, unlike [`TermEvent::PromptMark`] (FR-SB-7, D294).
    CommandRunning {
        running: bool,
    },
    CursorBlinkingChange,
    MouseCursorDirty,
    ImageDiscarded(ImageProtocol),
    /// The status the pane's programs report (OSC 7501) changed: the most demanding record, or
    /// `None` when there is none (docs/specs/ai-motion.md FR-PS-2).
    ProgramStatus(Option<ProgramStatus>),
    /// The child exited (`None`: status unknown, e.g. killed by a signal).
    ChildExit(Option<i32>),
    /// The pane stopped because of an internal fault (SEC-6); the message is for display.
    Fault(String),
}

/// What a program says it is doing (OSC 7501 `state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProgramState {
    /// At rest, waiting for the next instruction.
    Idle,
    Working,
    /// Finished a piece of work nobody looked at yet.
    Done,
    /// Cannot go on until the user does something.
    Blocked,
    Error,
}

/// Why a program is [`ProgramState::Blocked`] (OSC 7501 `kind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProgramKind {
    Permission,
    Question,
    Auth,
}

/// The status record a pane shows (OSC 7501).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramStatus {
    pub state: ProgramState,
    pub kind: Option<ProgramKind>,
    /// The program's own identifier, e.g. `claude-code` (`A-Z a-z 0-9 _ . + -`, 32 at most).
    pub app: Option<String>,
    /// Grows with every report of the pane: the same state reported again has a new one.
    pub serial: u64,
    /// Known from a replay (a mirror attached), not reported just now.
    pub replayed: bool,
}

/// Effective palette used to answer colour queries (OSC 4/10/11/12) with the exact-mode colour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Palette {
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
    /// ANSI 0..15.
    pub ansi: [Rgb; 16],
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            foreground: Rgb::new(0x2b, 0x25, 0x20),
            background: Rgb::new(0xf2, 0xe8, 0xd5),
            cursor: Rgb::new(0x2b, 0x25, 0x20),
            ansi: [
                Rgb::new(0x00, 0x00, 0x00),
                Rgb::new(0xcd, 0x00, 0x00),
                Rgb::new(0x00, 0xcd, 0x00),
                Rgb::new(0xcd, 0xcd, 0x00),
                Rgb::new(0x00, 0x00, 0xee),
                Rgb::new(0xcd, 0x00, 0xcd),
                Rgb::new(0x00, 0xcd, 0xcd),
                Rgb::new(0xe5, 0xe5, 0xe5),
                Rgb::new(0x7f, 0x7f, 0x7f),
                Rgb::new(0xff, 0x00, 0x00),
                Rgb::new(0x00, 0xff, 0x00),
                Rgb::new(0xff, 0xff, 0x00),
                Rgb::new(0x5c, 0x5c, 0xff),
                Rgb::new(0xff, 0x00, 0xff),
                Rgb::new(0x00, 0xff, 0xff),
                Rgb::new(0xff, 0xff, 0xff),
            ],
        }
    }
}

impl Palette {
    /// Colour of slot `index` (0..256 indexed, 256 fg, 257 bg, 258 cursor, others derived).
    #[must_use]
    pub fn slot(&self, index: usize) -> Rgb {
        match index {
            0..=15 => self.ansi[index],
            16..=231 => {
                let i = index - 16;
                let level = |v: usize| -> u8 {
                    if v == 0 {
                        0
                    } else {
                        u8::try_from(55 + v * 40).unwrap_or(u8::MAX)
                    }
                };
                Rgb::new(level(i / 36), level((i / 6) % 6), level(i % 6))
            }
            232..=255 => {
                let v = u8::try_from(8 + (index - 232) * 10).unwrap_or(u8::MAX);
                Rgb::new(v, v, v)
            }
            257 => self.background,
            258 => self.cursor,
            259..=266 => self.ansi[index - 259],
            // 256 foreground, 267 bright foreground, 268 dim foreground, out of range.
            _ => self.foreground,
        }
    }
}

/// Terminal configuration (the parts the core needs). Also the wire form of the pane
/// configuration the GUI sends to the session server (FR-SS-3): JSON, every field optional on
/// read (a missing one takes its default, an unknown one is ignored), so builds a version apart
/// still understand each other.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalConfig {
    /// Scrollback lines (0..=1 000 000, FR-VT-3).
    pub scrollback: usize,
    pub palette: Palette,
    /// Allow OSC 52 reads (off by default, SEC-2). A read is only ever answered through
    /// [`crate::Terminal::answer_clipboard_load`] after the user confirmed it.
    pub osc52_read: bool,
    /// Allow OSC 52 writes (`clipboard.osc52_write`, on by default).
    pub osc52_write: bool,
    /// Largest OSC 52 write in decoded bytes (`clipboard.osc52_max_bytes`, SEC-2). The
    /// SEC-6 OSC payload limit (1 MiB of base64) applies on top, so larger values act as
    /// 786 432 (docs/DEVIATIONS.md D60).
    pub osc52_max_bytes: usize,
    /// Record and emit OSC 133 prompt marks (`shell_integration.prompt_marks`, on by
    /// default). Off: no marks are stored or reported (jump, command output and the gutter
    /// marks find nothing); [`TermEvent::CommandFinished`] is still sent.
    pub prompt_marks: bool,
    /// Inline image protocols (`[images]`, FR-IMG, SEC-5/SEC-6).
    pub images: ImageConfig,
    /// Characters that end a word for double-click selection (`selection.word_separators`).
    pub word_separators: String,
}

/// `[images]` as the terminal needs it. With `enabled = false` image sequences are discarded
/// in O(1) memory (as in M1), nothing is answered and DA1 does not advertise sixel.
// Independent switches, one per protocol.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageConfig {
    /// `images.enabled`: the master switch.
    pub enabled: bool,
    /// Kitty graphics (APC `G`); needs `enabled`.
    pub kitty: bool,
    /// iTerm2 inline images (OSC 1337); needs `enabled`.
    pub iterm2: bool,
    /// Sixel (DCS `q`); needs `enabled`.
    pub sixel: bool,
    /// Limits (pixels, dimension, memory per pane, sixel registers, kitty file transfer).
    pub limits: crate::images::ImageLimits,
}

impl Default for ImageConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            kitty: true,
            iterm2: true,
            sixel: true,
            limits: crate::images::ImageLimits::default(),
        }
    }
}

/// Default `clipboard.osc52_max_bytes`: 786 432 bytes, the most that fits in the SEC-6
/// 1 MiB OSC payload as base64 (docs/DEVIATIONS.md D60).
pub const OSC52_MAX_BYTES_DEFAULT: usize = 786_432;

impl Default for TerminalConfig {
    fn default() -> Self {
        Self {
            scrollback: 10_000,
            palette: Palette::default(),
            osc52_read: false,
            osc52_write: true,
            osc52_max_bytes: OSC52_MAX_BYTES_DEFAULT,
            prompt_marks: true,
            images: ImageConfig::default(),
            word_separators: WORD_SEPARATORS.to_owned(),
        }
    }
}

/// A cell position anchored to an absolute line id (SPEC 5.3 "Line identity"): stays valid
/// while new output scrolls the screen, until the line is evicted from history.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LinePoint {
    pub line: LineId,
    pub col: usize,
}

/// An inclusive cell range in absolute line ids (may span soft-wrapped rows).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LineRange {
    pub start: LinePoint,
    pub end: LinePoint,
}

/// Search request (FR-SEA-1).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchQuery {
    /// The text to find (a literal string unless `regex` is set).
    pub pattern: String,
    /// Interpret `pattern` as a regular expression.
    pub regex: bool,
    /// Match case exactly; otherwise case-insensitive.
    pub case_sensitive: bool,
}

/// Search counter state (FR-SEA-1 "match counter").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SearchStatus {
    /// Matches over screen and scrollback (at most [`SEARCH_COUNT_MAX`]).
    pub total: usize,
    /// More than [`SEARCH_COUNT_MAX`] matches exist; `total` is the cap.
    pub capped: bool,
    /// Zero-based index of the focused match among all matches, oldest first.
    pub focused: Option<usize>,
}

/// Most matches counted by [`crate::Terminal::search_status`].
pub const SEARCH_COUNT_MAX: usize = 10_000;

/// An OSC 8 hyperlink referenced by snapshot cells.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HyperlinkInfo {
    /// The number stored in [`Cell::hyperlink`].
    pub number: u32,
    /// The `id=` parameter when the program gave one (at most 250 bytes, SEC-6).
    pub id: Option<String>,
    /// The URI as sent (at most 2083 bytes, SEC-6); check it with [`crate::check_link`]
    /// before opening.
    pub uri: String,
}

/// Where a link on screen comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinkSource {
    /// OSC 8 hyperlink.
    Osc8,
    /// URL detected in the text.
    Detected,
}

/// A clickable link in the viewport (FR-LNK-1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedLink {
    /// First cell (inclusive), viewport coordinates.
    pub start: ViewportPoint,
    /// Last cell (inclusive), viewport coordinates; may be on a later row (wrapped line).
    pub end: ViewportPoint,
    /// The URI as written.
    pub uri: String,
    /// What opening it means (scheme allowed, `file://` local only).
    pub target: LinkTarget,
    pub source: LinkSource,
}

/// Link policy (`[links]`, SEC-4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkPolicy {
    /// Allowed schemes, lower case (`links.schemes`).
    pub schemes: Vec<String>,
    /// Host names accepted as "local" in `file://host/path` besides the empty host and
    /// `localhost` (the app passes the machine's host name).
    pub local_hosts: Vec<String>,
    /// Implicit URL detection in plain text (`links.detect_urls`). Explicit OSC 8 links are not
    /// affected; they stay subject to `schemes`.
    pub detect_urls: bool,
}

impl Default for LinkPolicy {
    fn default() -> Self {
        Self {
            schemes: ["http", "https", "mailto", "file"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            local_hosts: Vec::new(),
            detect_urls: true,
        }
    }
}

/// An allowed link target.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LinkTarget {
    /// A URL to hand to the system (allowed non-`file` scheme).
    Url(String),
    /// A local file (`file://` on the local host), decoded; revealed in Finder, never
    /// executed (SEC-4).
    File(PathBuf),
}

/// Characters that end a word for double-click selection (SPEC 7 `word_separators`
/// default, FR-SEL-1).
pub const WORD_SEPARATORS: &str = " \t\"'`()[]{}<>|,;:";

/// Maximum scrollback (FR-VT-3).
pub const MAX_SCROLLBACK: usize = 1_000_000;

/// How to start the child process. Also the wire form of the spawn request (FR-SS-3): JSON, every
/// field optional on read. `Debug` prints the names of the environment entries, never their values
/// (they can carry tokens).
#[derive(Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PtyOptions {
    /// Profile `command` (program and arguments); `None` runs the user's login shell (FR-PTY-1).
    pub command: Option<Vec<String>>,
    pub cwd: Option<PathBuf>,
    /// Profile `env` entries, applied last (FR-PTY-2).
    pub env: Vec<(String, String)>,
    /// Value of `INKTERM_PANE_ID`.
    pub pane_id: u64,
    /// UTF-8 locale for `LANG` when the app environment has none (e.g. `en_US.UTF-8`).
    pub locale: Option<String>,
    /// Shell integration injection (`shell_integration.inject`); `None` injects nothing.
    pub inject: Option<ShellInjection>,
    /// The colour scheme of the lamp theme is the night one: `INKTERM_SCHEME=night`, else `paper`.
    pub night_scheme: bool,
    /// `INKTERM_EDITOR_DEFAULTS=1` when set, else `0` (`shell_integration.editor_defaults`).
    pub editor_defaults: bool,
}

impl std::fmt::Debug for PtyOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self.env.iter().map(|(k, _)| k.as_str()).collect();
        f.debug_struct("PtyOptions")
            .field("command", &self.command)
            .field("cwd", &self.cwd)
            .field("env", &names)
            .field("pane_id", &self.pane_id)
            .field("locale", &self.locale)
            .field("inject", &self.inject)
            .field("night_scheme", &self.night_scheme)
            .field("editor_defaults", &self.editor_defaults)
            .finish()
    }
}

/// Where the shell integration files are, and the `ZDOTDIR` the app itself was started with.
/// The app sets both from its bundle or repository, never from the environment of the child.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ShellInjection {
    /// The folder with `inkterm.zsh`, `inkterm.bash` and the `zsh/` and `bash/` injection files.
    pub scripts: PathBuf,
    /// The app's own `ZDOTDIR`, if it has one; it becomes `INKTERM_ORIG_ZDOTDIR` for zsh.
    pub zdotdir: Option<String>,
}
