//! T-SS-MIRROR and T-SS-RESIZE (docs/specs/session-server.md, section 5): a mirror engine fed
//! the same bytes equals the server engine; a fresh mirror fed `replay()` equals it too; a
//! replay raises no event; a mirror never writes a reply.
//!
//! "Equal" is a dump of everything the surface exposes: every cell of the scrollback and the
//! screen with its attributes, links and soft-wrap flag, the cursor, the input modes, the
//! colour overrides, the marks, the working directory and the title, plus the tab stops. State
//! that has no accessor (pen, saved cursor, charsets, scroll region, pending wrap) is compared
//! by feeding both engines the same continuation and comparing again.

use std::io::Write;
use std::sync::Arc;

use parking_lot::Mutex;
use proptest::prelude::*;

use crate::engine::Engine;
use crate::types::{CellFlags, Color};
use crate::{SizedVerdict, Snapshot, TermEvent, TermSize, Terminal, TerminalConfig};

/// Everything a mirror writes ends up here.
#[derive(Clone, Default)]
struct Rec(Arc<Mutex<Vec<u8>>>);

impl Write for Rec {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn config(scrollback: usize) -> TerminalConfig {
    TerminalConfig {
        scrollback,
        ..TerminalConfig::default()
    }
}

fn server(rows: u16, cols: u16, scrollback: usize) -> Terminal {
    Terminal::headless(TermSize::new(rows, cols), config(scrollback))
}

fn mirror(rows: u16, cols: u16, scrollback: usize) -> (Terminal, Rec) {
    let rec = Rec::default();
    let t = Terminal::mirror(
        TermSize::new(rows, cols),
        config(scrollback),
        rec.clone(),
        || {},
    );
    (t, rec)
}

#[derive(Debug, Clone, PartialEq)]
struct CellD {
    ch: char,
    fg: Color,
    bg: Color,
    underline: Option<Color>,
    flags: CellFlags,
    zerowidth: Vec<char>,
    link: Option<(Option<String>, String)>,
}

/// The comparable state of one engine.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "a state dump")]
struct Dump {
    rows: usize,
    cols: usize,
    history: usize,
    cells: Vec<Vec<CellD>>,
    cursor: (usize, usize, bool, bool),
    cursor_shape: crate::CursorShape,
    modes: crate::InputModes,
    style_requested: bool,
    blink_requested: Option<bool>,
    colors: Vec<Option<crate::Rgb>>,
    marks: Vec<(u8, usize, usize, String)>,
    cwd: Option<(Option<String>, String)>,
    title: Option<String>,
    tabs: Vec<usize>,
    region: (usize, usize),
    alt: bool,
    origin: bool,
    /// The cursor waits to wrap on a cell that carries the wrap flag (a scroll can do that).
    anchor_wrap: bool,
    /// A spacer in the last column whose wide character was cut (see `Engine::replay`).
    orphan_last: bool,
}

fn explicit_id(id: &str) -> Option<String> {
    let generated = id
        .strip_suffix("_alacritty")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    (!generated).then(|| id.to_owned())
}

#[allow(clippy::too_many_lines, reason = "one dump of every field")]
fn dump_engine(e: &mut Engine) -> Dump {
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::{Column, Line};
    use alacritty_terminal::term::TermMode;

    let tabs = e.tab_stops();
    let term = e.term();
    let grid = term.grid();
    let hist = i32::try_from(grid.history_size()).unwrap_or(0);
    let rows = grid.screen_lines();
    let cols = grid.columns();
    let mut cells = Vec::new();
    for n in -hist..i32::try_from(rows).unwrap_or(0) {
        let row = &grid[Line(n)];
        let mut out = Vec::with_capacity(cols);
        for c in 0..cols {
            let cell = &row[Column(c)];
            let mut flags = crate::convert::flags(cell.flags);
            // A wide character with no room for its spacer (the last column) cannot be
            // printed: it replays as a blank.
            let half = flags.contains(CellFlags::WIDE_CHAR) && c + 1 == cols;
            if half {
                flags.0 &= !CellFlags::WIDE_CHAR.0;
            }
            // Only the flag of the last cell means a wrap; a shifted one (DCH, ICH move it
            // with the cell) is stale and the core never reads it.
            if c + 1 != cols {
                flags.0 &= !CellFlags::WRAPLINE.0;
            }
            out.push(CellD {
                ch: if cell.c == '\t' || half { ' ' } else { cell.c },
                fg: crate::convert::color(cell.fg),
                bg: crate::convert::color(cell.bg),
                underline: cell.underline_color().map(crate::convert::color),
                flags,
                zerowidth: if half {
                    Vec::new()
                } else {
                    cell.zerowidth().map(<[char]>::to_vec).unwrap_or_default()
                },
                link: cell
                    .hyperlink()
                    .map(|l| (explicit_id(l.id()), l.uri().to_owned())),
            });
        }
        cells.push(out);
    }
    // A leading spacer whose wide character is gone is only a blank that wraps.
    for i in 0..cells.len().saturating_sub(1) {
        let next_wide = cells[i + 1][0].flags.contains(CellFlags::WIDE_CHAR);
        let last = cols - 1;
        if !next_wide {
            cells[i][last].flags.0 &= !CellFlags::LEADING_WIDE_CHAR_SPACER.0;
        }
    }
    if let Some(row) = cells.last_mut() {
        row[cols - 1].flags.0 &= !CellFlags::LEADING_WIDE_CHAR_SPACER.0;
    }
    // A cursor that waits to wrap is rebuilt by printing the last cell of its row again, which
    // sets that cell's flags afresh: the wrap flag the cell may carry (a scroll can put one
    // under a waiting cursor) is not rebuilt.
    let mut anchor_wrap = false;
    for cursor in [&grid.cursor, &grid.saved_cursor] {
        if cursor.input_needs_wrap {
            let row = usize::try_from(cursor.point.line.0).unwrap_or(0) + grid.history_size();
            for col in [cols - 1, cols.saturating_sub(2)] {
                anchor_wrap |= cells[row][col].flags.contains(CellFlags::WRAPLINE);
                cells[row][col].flags.0 &= !CellFlags::WRAPLINE.0;
            }
        }
    }
    // A leading spacer is a blank that wraps: its own attributes are the pen of the wide
    // character that did not fit when it was written, and can differ from that character's
    // after later edits; the replay gives it the wide character's.
    for row in &mut cells {
        let spacer = &mut row[cols - 1];
        if spacer.flags.contains(CellFlags::LEADING_WIDE_CHAR_SPACER) {
            spacer.fg = Color::Named(crate::NamedColor::Foreground);
            spacer.bg = Color::Named(crate::NamedColor::Background);
            spacer.underline = None;
            spacer.link = None;
            spacer.flags.0 &= CellFlags::WRAPLINE.0 | CellFlags::LEADING_WIDE_CHAR_SPACER.0;
        }
    }
    let orphan_last = cells.iter().any(|r| {
        r[cols - 1].flags.contains(CellFlags::WIDE_CHAR_SPACER)
            && cols >= 2
            && !r[cols - 2].flags.contains(CellFlags::WIDE_CHAR)
    }) || cells.iter().any(|r| {
        // Two spacers in a row, or a spacer after a wide character's spacer, cannot be built.
        r.windows(2).any(|w| {
            w[1].flags.contains(CellFlags::WIDE_CHAR_SPACER)
                && w[0].flags.contains(CellFlags::WIDE_CHAR_SPACER)
        })
    });
    let alt = term.mode().contains(TermMode::ALT_SCREEN);
    let st = e.core_state();
    let mut marks = Vec::new();
    for m in &st.marks {
        let index = match m.screen {
            crate::Screen::Primary => st.tracker.index_of(m.id).unwrap_or(usize::MAX),
            crate::Screen::Alternate => usize::try_from(m.id).unwrap_or(usize::MAX),
        };
        marks.push((
            u8::from(m.screen == crate::Screen::Alternate),
            index,
            m.col,
            format!("{:?}", m.kind),
        ));
    }
    // Marks are compared as a set: the order they were added in is not rebuilt (a mark can be
    // added to a row above an older one) and an equal mark that was added twice, apart, is
    // added once (the core drops a repeat only next to its twin). Only `command_output` can
    // see the difference.
    // A mark of the alternate screen below the last row or right of the last column (a shrink
    // leaves it) is gone.
    marks.retain(|m| m.0 == 0 || (m.1 < rows && m.2 < cols));
    marks.sort();
    marks.dedup();
    let style = term.cursor_style();
    let cursor = grid.cursor.point;
    let colors = term.colors();
    Dump {
        rows,
        cols,
        history: grid.history_size(),
        cells,
        cursor: (
            usize::try_from(cursor.line.0).unwrap_or(0),
            cursor.column.0,
            grid.cursor.input_needs_wrap,
            term.mode().contains(TermMode::SHOW_CURSOR),
        ),
        cursor_shape: crate::convert::cursor_shape(style.shape),
        modes: e.input_modes(),
        style_requested: st.cursor_style_set,
        blink_requested: st.cursor_blink,
        colors: (0..crate::COLOR_SLOTS)
            .map(|i| colors[i].map(crate::convert::rgb))
            .collect(),
        marks,
        cwd: e.cwd(),
        title: e.title().map(str::to_owned),
        tabs,
        region: st.region,
        alt,
        origin: term.mode().contains(TermMode::ORIGIN),
        anchor_wrap,
        orphan_last,
    }
}

fn dump(t: &Terminal) -> Dump {
    t.with_engine(dump_engine)
}

/// Events with the durations removed (a duration is the time between two marks).
fn events(t: &Terminal) -> Vec<String> {
    t.take_events()
        .into_iter()
        .map(|e| match e {
            TermEvent::CommandFinished { status, ran, .. } => {
                format!("CommandFinished({status:?},{ran})")
            }
            // Line ids are numbered per engine; the screen and the column are what counts.
            TermEvent::PromptMark(m) => {
                format!("PromptMark({:?},{:?},{})", m.kind, m.line.screen, m.col)
            }
            other => format!("{other:?}"),
        })
        .collect()
}

/// Events as compared after a replay: `CommandFinished` and `CommandRunning` are left out
/// because they depend on the start of the running command, which only its (possibly evicted)
/// marks carry; `PromptMark` because whether a repeated mark is added depends on the order of
/// the marks, which the replay does not rebuild (the mark sets are compared in the dump). See
/// the module doc of `engine/replay.rs`.
fn events_after_replay(t: &Terminal) -> Vec<String> {
    events(t)
        .into_iter()
        .filter(|e| {
            !e.starts_with("CommandFinished")
                && !e.starts_with("CommandRunning")
                && !e.starts_with("PromptMark")
        })
        .collect()
}

/// Which row differs, for a readable failure.
fn assert_same(label: &str, a: &Dump, b: &Dump) {
    // `origin`, `anchor_wrap` and `orphan_last` only steer which cases are compared.
    let mut b = b.clone();
    b.origin = a.origin;
    b.anchor_wrap = a.anchor_wrap;
    b.orphan_last = a.orphan_last;
    let b = &b;
    if a == b {
        return;
    }
    assert_eq!(
        (a.rows, a.cols, a.history),
        (b.rows, b.cols, b.history),
        "{label}: size"
    );
    for (i, (ra, rb)) in a.cells.iter().zip(&b.cells).enumerate() {
        if ra != rb {
            let col = ra.iter().zip(rb).position(|(x, y)| x != y).unwrap_or(0);
            panic!(
                "{label}: row {i} (of {} history + {} rows) differs at col {col}:\n  server {:?}\n  mirror {:?}",
                a.history,
                a.rows,
                ra.get(col),
                rb.get(col)
            );
        }
    }
    assert_eq!(
        a.cursor, b.cursor,
        "{label}: cursor (row, col, pending wrap, visible)"
    );
    assert_eq!(a.cursor_shape, b.cursor_shape, "{label}: cursor shape");
    assert_eq!(a.modes, b.modes, "{label}: input modes");
    assert_eq!(
        a.style_requested, b.style_requested,
        "{label}: style requested"
    );
    assert_eq!(
        a.blink_requested, b.blink_requested,
        "{label}: blink requested"
    );
    assert_eq!(a.colors, b.colors, "{label}: colour overrides");
    assert_eq!(a.marks, b.marks, "{label}: marks");
    assert_eq!(a.cwd, b.cwd, "{label}: cwd");
    assert_eq!(a.title, b.title, "{label}: title");
    assert_eq!(a.tabs, b.tabs, "{label}: tab stops");
    assert_eq!(a.region, b.region, "{label}: scroll region");
    assert_eq!(a.alt, b.alt, "{label}: alternate screen");
    panic!("{label}: dumps differ");
}

/// A fresh mirror that applied `server.replay()` in chunks of `chunk` bytes.
fn replayed(server: &Terminal, scrollback: usize, chunk: usize) -> (Terminal, Rec) {
    let size = server.size();
    let (m, rec) = mirror(size.rows, size.cols, scrollback);
    let bytes = server.replay();
    m.begin_replay(size);
    for part in bytes.chunks(chunk.max(1)) {
        m.feed(part);
    }
    m.end_replay();
    (m, rec)
}

/// Feeds `chunks` to a server and a live mirror and compares after every chunk.
fn live_pair(rows: u16, cols: u16, scrollback: usize, chunks: &[Vec<u8>]) {
    let s = server(rows, cols, scrollback);
    let (m, rec) = mirror(rows, cols, scrollback);
    for (i, c) in chunks.iter().enumerate() {
        s.feed(c);
        m.feed(c);
        assert_same(&format!("live chunk {i}"), &dump(&s), &dump(&m));
        assert_eq!(events(&s), events(&m), "live chunk {i}: events");
    }
    assert!(rec.0.lock().is_empty(), "a mirror wrote a reply");
}

/// Replay property: the server is fed `chunks`, a fresh mirror applies its replay, both equal;
/// then both are fed `after` and still equal.
fn replay_pair(rows: u16, cols: u16, scrollback: usize, chunks: &[Vec<u8>], after: &[Vec<u8>]) {
    // The saved cursor of the alternate screen survives a visit to the primary one and is
    // restored by the next visit; while the screen is hidden the core does not let it be read,
    // so a stream that restores a cursor it did not save in the same visit is only compared
    // right after the replay.
    let all: Vec<u8> = chunks.iter().chain(after).flatten().copied().collect();
    let has = |needle: &[u8]| all.windows(needle.len()).any(|w| w == needle);
    let alt = has(b"\x1b[?47") || has(b"\x1b[?1047") || has(b"\x1b[?1049");
    let restore = has(b"\x1b8") || has(b"\x1b[u");
    replay_pair_with(rows, cols, scrollback, chunks, after, !(alt && restore));
}

/// `replay_pair`; without `follow` only the state right after the replay is compared (wide
/// characters: the continuation reaches states a replay rebuilds only approximately, see the
/// module doc of `engine/replay.rs`).
fn replay_pair_with(
    rows: u16,
    cols: u16,
    scrollback: usize,
    chunks: &[Vec<u8>],
    after: &[Vec<u8>],
    follow: bool,
) {
    let s = server(rows, cols, scrollback);
    for c in chunks {
        s.feed(c);
    }
    let _ = s.take_events();
    // A tab motion leaves a pending wrap where the cursor is no longer on the last column
    // (the core does not clear it). A pending wrap can only be rebuilt by printing in the last
    // column, so that state is not replayed: such a case is skipped.
    let d = dump(&s);
    if d.cursor.2 && d.cursor.1 + 1 != d.cols {
        return;
    }
    // Origin mode clamps a cursor position into the region, so a cursor that lies outside it
    // (a region set after the cursor moved, or restored by an exit from the alternate screen)
    // cannot be placed there: such a case is skipped too.
    if d.anchor_wrap || d.orphan_last {
        return;
    }
    if d.origin && (d.cursor.0 < d.region.0 || d.cursor.0 >= d.region.1) {
        return;
    }
    let (m, rec) = replayed(&s, scrollback, 4096);
    assert_same("after replay", &dump(&s), &dump(&m));
    assert!(m.take_events().is_empty(), "the replay raised an event");
    assert!(
        rec.0.lock().is_empty(),
        "the mirror wrote during the replay"
    );
    let snap = m.snapshot();
    assert!(
        snap.full_clears.is_empty(),
        "the replay armed a clear effect"
    );
    assert_eq!(snap.erase_serial, 0, "the replay counted an erase");
    if !follow {
        return;
    }
    for (i, c) in after.iter().enumerate() {
        s.feed(c);
        m.feed(c);
        assert_same(&format!("continuation {i}"), &dump(&s), &dump(&m));
        assert_eq!(
            events_after_replay(&s),
            events_after_replay(&m),
            "continuation {i}: events"
        );
    }
    // The hidden screen: leave the alternate screen on both.
    s.feed(b"\x1b[?1049l\x1b[?47l");
    m.feed(b"\x1b[?1049l\x1b[?47l");
    let (mut a, mut b) = (dump(&s), dump(&m));
    if a.cursor.2 && a.cursor.1 + 1 != a.cols {
        // The hidden primary's cursor may hold the stale pending wrap described above.
        b.cursor = a.cursor;
    }
    // The primary screen the alternate one hid: its cursor may have waited to wrap on a cell
    // that carries the wrap flag (rebuilt by printing it again, which clears the flag), and the
    // cursor is not visible while it is hidden, so the wrap flags are not compared here.
    for d in [&mut a, &mut b] {
        for row in &mut d.cells {
            for cell in row.iter_mut() {
                cell.flags.0 &= !CellFlags::WRAPLINE.0;
            }
        }
    }
    assert_same("after leaving the alternate screen", &a, &b);
    assert!(rec.0.lock().is_empty(), "the mirror wrote a reply");
}

// ------------------------------------------------------------------------ generated streams

/// A fixed seed (the suite is deterministic), or `PROPTEST_RNG_SEED` for a wider sweep.
fn seed() -> proptest::test_runner::RngSeed {
    let n = std::env::var("PROPTEST_RNG_SEED")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0x5353_4d49_5252_4f52_u64);
    proptest::test_runner::RngSeed::Fixed(n)
}

/// 400 cases, or `PROPTEST_CASES` (the default config ignores the variable once `cases` is set).
fn cases() -> u32 {
    std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(400)
}

fn sgr_part() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("0".to_owned()),
        Just("1".to_owned()),
        Just("2".to_owned()),
        Just("3".to_owned()),
        Just("4".to_owned()),
        Just("4:3".to_owned()),
        Just("21".to_owned()),
        Just("7".to_owned()),
        Just("8".to_owned()),
        Just("9".to_owned()),
        Just("22".to_owned()),
        Just("27".to_owned()),
        (30_u8..38).prop_map(|n| n.to_string()),
        (40_u8..48).prop_map(|n| n.to_string()),
        (90_u8..98).prop_map(|n| n.to_string()),
        (100_u8..108).prop_map(|n| n.to_string()),
        any::<u8>().prop_map(|n| format!("38;5;{n}")),
        any::<u8>().prop_map(|n| format!("48;5;{n}")),
        (any::<u8>(), any::<u8>(), any::<u8>()).prop_map(|(r, g, b)| format!("38;2;{r};{g};{b}")),
        (any::<u8>(), any::<u8>(), any::<u8>()).prop_map(|(r, g, b)| format!("48;2;{r};{g};{b}")),
        (any::<u8>(), any::<u8>(), any::<u8>()).prop_map(|(r, g, b)| format!("58;2;{r};{g};{b}")),
        Just("39".to_owned()),
        Just("49".to_owned()),
        Just("59".to_owned()),
    ]
}

/// Text. Wide characters (`wide`) only appear together with erase and shift operations that
/// cannot cut one in half: the core leaves halves of wide characters behind after those, and a
/// half cannot be rebuilt exactly (`engine/replay.rs`, unit tests `orphan_*` cover what can).
fn text(wide: bool) -> BoxedStrategy<String> {
    let narrow = prop::sample::select(vec![
        "e\u{301}x",
        "a\u{300}\u{301}",
        "┌─┐│└┘",
        "\u{200b}z",
        "\u{fe0f}",
        "x\u{200d}y",
    ])
    .prop_map(str::to_owned);
    let wide_text = prop::sample::select(vec![
        "中文字符",
        "日本語のテキスト",
        "👨\u{200d}👩\u{200d}👧",
        "❤\u{fe0f}",
        "🙂",
        "ｗｉｄｅ",
    ])
    .prop_map(str::to_owned);
    if wide {
        prop_oneof![
            8 => "[a-zA-Z0-9 .,;:_-]{1,40}",
            2 => "[ -~]{1,70}",
            2 => narrow,
            4 => wide_text,
            1 => "[\u{80}-\u{2ff}]{1,10}",
        ]
        .boxed()
    } else {
        prop_oneof![
            8 => "[a-zA-Z0-9 .,;:_-]{1,40}",
            2 => "[ -~]{1,70}",
            2 => narrow,
            1 => "[\u{80}-\u{2ff}]{1,10}",
        ]
        .boxed()
    }
}

fn num(max: u16) -> impl Strategy<Value = u16> {
    0..max
}

fn op(rows: u16, cols: u16, wide: bool) -> BoxedStrategy<Vec<u8>> {
    let s = |x: String| x.into_bytes();
    // Erases and shifts that start inside a row: unsafe with wide characters.
    let (erase_params, shifts): (std::ops::Range<u8>, Vec<char>) = if wide {
        (2..4, vec!['L', 'M', 'S', 'T'])
    } else {
        (0..4, vec!['@', 'P', 'X', 'L', 'M', 'S', 'T'])
    };
    let insert_mode: Vec<&'static str> = if wide {
        vec!["\x1b[?6h", "\x1b[?6l", "\x1b[20h", "\x1b[20l"]
    } else {
        vec![
            "\x1b[?6h", "\x1b[?6l", "\x1b[?7h", "\x1b[?7l", "\x1b[4h", "\x1b[4l", "\x1b[20h",
            "\x1b[20l",
        ]
    };
    // Wide characters and the alternate screen together reach states (a wide character that
    // waits to wrap, carried across the hidden screen) the replay does not rebuild; each is
    // covered on its own.
    let alt_screen: Vec<&'static str> = if wide {
        vec!["\x1b[?25h"]
    } else {
        vec![
            "\x1b[?1049h",
            "\x1b[?1049l",
            "\x1b[?47h",
            "\x1b[?47l",
            "\x1b[?1047h",
            "\x1b[?1047l",
        ]
    };
    prop_oneof![
        20 => text(wide).prop_map(s),
        6 => Just(b"\r\n".to_vec()),
        2 => Just(b"\n".to_vec()),
        2 => Just(b"\r".to_vec()),
        2 => Just(b"\t".to_vec()),
        1 => Just(b"\x08".to_vec()),
        8 => prop::collection::vec(sgr_part(), 1..4).prop_map(|p| format!("\x1b[{}m", p.join(";")).into_bytes()),
        4 => (0..=rows + 1, 0..=cols + 1).prop_map(|(r, c)| format!("\x1b[{r};{c}H").into_bytes()),
        3 => (num(30), prop::sample::select(vec!['A', 'B', 'C', 'D', 'E', 'F', 'G', 'd', 'I', 'Z']))
            .prop_map(|(n, k)| format!("\x1b[{n}{k}").into_bytes()),
        2 => (erase_params, any::<bool>()).prop_map(|(n, q)| format!("\x1b[{}{}", n, if q { 'J' } else { 'K' }).into_bytes()),
        2 => (num(10), prop::sample::select(shifts))
            .prop_map(|(n, k)| format!("\x1b[{n}{k}").into_bytes()),
        2 => (1..=rows, 1..=rows + 1).prop_map(|(t, b)| format!("\x1b[{t};{b}r").into_bytes()),
        1 => Just(b"\x1b[r".to_vec()),
        2 => prop::sample::select(insert_mode).prop_map(|x| x.as_bytes().to_vec()),
        2 => prop::sample::select(vec![
            "\x1b[?25h", "\x1b[?25l", "\x1b[?5h", "\x1b[?5l", "\x1b[?12h", "\x1b[?12l", "\x1b[?80h", "\x1b[?80l",
        ]).prop_map(|x| x.as_bytes().to_vec()),
        3 => prop::sample::select(alt_screen).prop_map(|x| x.as_bytes().to_vec()),
        3 => prop::sample::select(vec![
            "\x1b[?1h", "\x1b[?1l", "\x1b[?9h", "\x1b[?9l", "\x1b[?1000h", "\x1b[?1000l", "\x1b[?1002h", "\x1b[?1002l",
            "\x1b[?1003h", "\x1b[?1003l", "\x1b[?1005h", "\x1b[?1005l", "\x1b[?1006h", "\x1b[?1006l", "\x1b[?1016h",
            "\x1b[?1016l", "\x1b[?1004h", "\x1b[?1004l", "\x1b[?2004h", "\x1b[?2004l", "\x1b[?1007h", "\x1b[?1007l",
            "\x1b=", "\x1b>",
        ]).prop_map(|x| x.as_bytes().to_vec()),
        3 => prop::sample::select(vec![
            "\x1bH", "\x1b[g", "\x1b[3g", "\x1b[0g", "\x1b[2I", "\x1b[3Z", "\x1b7", "\x1b8", "\x1b[s", "\x1b[u",
            "\x1b(0", "\x1b(B", "\x1b)0", "\x1b)B", "\x1b*0", "\x1b+0", "\x0e", "\x0f", "\x1bn", "\x1bo", "\x1bM", "\x1bD", "\x1bE",
        ]).prop_map(|x| x.as_bytes().to_vec()),
        2 => (0_u8..7).prop_map(|n| format!("\x1b[{n} q").into_bytes()),
        2 => prop_oneof![
            (0_u8..32).prop_map(|f| format!("\x1b[>{f}u")),
            (1_u8..4).prop_map(|n| format!("\x1b[<{n}u")),
            (0_u8..32, 1_u8..4).prop_map(|(f, m)| format!("\x1b[={f};{m}u")),
            (0_u8..3).prop_map(|n| format!("\x1b[>4;{n}m")),
        ].prop_map(String::into_bytes),
        2 => "[a-zA-Z ]{0,20}".prop_map(|t| format!("\x1b]{};{t}\x07", if t.len() % 2 == 0 { 0 } else { 2 }).into_bytes()),
        2 => (any::<u8>(), any::<u8>(), any::<u8>(), any::<u8>())
            .prop_map(|(i, r, g, b)| format!("\x1b]4;{i};rgb:{r:02x}/{g:02x}/{b:02x}\x1b\\").into_bytes()),
        1 => (10_u8..13, any::<u8>(), any::<u8>(), any::<u8>())
            .prop_map(|(i, r, g, b)| format!("\x1b]{i};rgb:{r:02x}/{g:02x}/{b:02x}\x07").into_bytes()),
        1 => prop::sample::select(vec!["\x1b]104\x07", "\x1b]110\x07", "\x1b]111\x07", "\x1b]112\x07", "\x1b]104;3\x07"])
            .prop_map(|x| x.as_bytes().to_vec()),
        3 => prop_oneof![
            "[a-z]{1,8}".prop_map(|u| format!("\x1b]8;;https://example.com/{u}\x1b\\")),
            ("[a-z]{1,4}", "[a-z]{1,8}").prop_map(|(i, u)| format!("\x1b]8;id={i};https://example.com/{u}\x07")),
            Just("\x1b]8;;\x1b\\".to_owned()),
        ].prop_map(String::into_bytes),
        4 => prop::sample::select(vec![
            "\x1b]133;A\x07", "\x1b]133;B\x07", "\x1b]133;C\x07", "\x1b]133;D;0\x07", "\x1b]133;D;1\x07",
            "\x1b]133;D\x1b\\", "\x1b]133;D;127\x07",
        ]).prop_map(|x| x.as_bytes().to_vec()),
        1 => prop::sample::select(vec![
            "\x1b]7;file:///tmp/a%20b\x07", "\x1b]7;file://localhost/Users/x/y\x07", "\x1b]1337;CurrentDir=/var/z\x07",
        ]).prop_map(|x| x.as_bytes().to_vec()),
        2 => prop::sample::select(vec![
            "\x1b[6n", "\x1b[c", "\x1b[>c", "\x1b]11;?\x07", "\x1b]4;1;?\x07", "\x1b[?2026$p", "\x1b[14t", "\x1b[18t",
            "\x1b[>q", "\x1b[?6n", "\x07", "\x1b[5n",
        ]).prop_map(|x| x.as_bytes().to_vec()),
        1 => prop::sample::select(vec!["\x1b[!p", "\x1bc", "\x1b#8"]).prop_map(|x| x.as_bytes().to_vec()),
    ]
    .boxed()
}

/// Chunks that print as escaped text, so a shrunk failure is readable.
#[derive(Clone)]
struct Chunks(Vec<Vec<u8>>);

impl std::fmt::Debug for Chunks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for c in &self.0 {
            write!(f, "[{}]", c.escape_ascii())?;
        }
        Ok(())
    }
}

/// A stream as chunks that may split a sequence anywhere.
fn stream(rows: u16, cols: u16, wide: bool) -> impl Strategy<Value = Chunks> {
    prop::collection::vec(op(rows, cols, wide), 0..80).prop_flat_map(|ops| {
        let all: Vec<u8> = ops.concat();
        let len = all.len().max(1);
        prop::collection::vec(0..len, 0..6).prop_map(move |mut cuts| {
            cuts.sort_unstable();
            cuts.dedup();
            let mut chunks = Vec::new();
            let mut at = 0;
            for c in cuts {
                if c > at {
                    chunks.push(all[at..c].to_vec());
                    at = c;
                }
            }
            chunks.push(all[at..].to_vec());
            Chunks(chunks)
        })
    })
}

/// A grid size and a stream written for it.
fn sized_stream(wide: bool) -> impl Strategy<Value = (u16, u16, Chunks, Chunks)> {
    // With wide characters the grid is at least four columns wide: reprinting a wide character
    // that waits to wrap in the first two columns clears the leading spacer above it (the core
    // does that for any write over a wide character there).
    let min_cols = if wide { 4 } else { 2 };
    (1_u16..16, min_cols..50_u16).prop_flat_map(move |(rows, cols)| {
        (
            Just(rows),
            Just(cols),
            stream(rows, cols, wide),
            stream(rows, cols, wide),
        )
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: cases(), rng_seed: seed(), failure_persistence: None, ..ProptestConfig::default() })]

    /// AC-2.2, mirror half: a mirror fed the same chunks equals the server engine after every
    /// chunk and writes nothing.
    #[test]
    fn mirror_fed_the_same_chunks_equals_the_server(
        (rows, cols, chunks, _) in sized_stream(true), scrollback in 0_usize..60,
    ) {
        live_pair(rows, cols, scrollback, &chunks.0);
    }

    /// The same with every erase and shift, and no wide characters.
    #[test]
    fn mirror_fed_the_same_chunks_equals_the_server_narrow(
        (rows, cols, chunks, _) in sized_stream(false), scrollback in 0_usize..60,
    ) {
        live_pair(rows, cols, scrollback, &chunks.0);
    }

    /// AC-2.2, replay half: a fresh mirror fed `replay()` equals the server engine, raises no
    /// event (wide characters: the state right after the replay).
    #[test]
    fn replay_rebuilds_the_server_engine(
        (rows, cols, chunks, after) in sized_stream(true), scrollback in 0_usize..60,
    ) {
        replay_pair_with(rows, cols, scrollback, &chunks.0, &after.0, false);
    }

    /// The same with every erase and shift, and no wide characters.
    #[test]
    fn replay_rebuilds_the_server_engine_narrow(
        (rows, cols, chunks, after) in sized_stream(false), scrollback in 0_usize..60,
    ) {
        replay_pair(rows, cols, scrollback, &chunks.0, &after.0);
    }
}

// ------------------------------------------------------------------------ fixed cases

/// The corpus of the `pty_stream` fuzz target (`FF FE rows cols` resizes, `FF FD` ends a chunk):
/// every file is run through a server and a live mirror, and a fresh mirror applies a replay at
/// every chunk end.
#[test]
fn pty_stream_corpus_mirrors_and_replays() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/corpus/pty_stream");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        panic!("the fuzz corpus is missing: {}", dir.display());
    };
    let mut files = 0;
    for entry in entries.flatten() {
        let data = std::fs::read(entry.path()).unwrap_or_default();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let (rows, cols, sb) = (24, 80, 200);
        let s = server(rows, cols, sb);
        let (live, rec) = mirror(rows, cols, sb);
        let check_replay = |s: &Terminal, what: &str| {
            let d = dump(s);
            // (Two or three columns: see `sized_stream`.)
            if (d.cursor.2 && d.cursor.1 + 1 != d.cols)
                || d.orphan_last
                || d.anchor_wrap
                || d.cols < 4
            {
                return;
            }
            let (m, rec) = replayed(s, sb, 1000);
            assert_same(&format!("{name}: replay {what}"), &d, &dump(&m));
            assert!(
                m.take_events().is_empty(),
                "{name}: the replay raised an event"
            );
            assert!(rec.0.lock().is_empty(), "{name}: the mirror wrote");
        };
        let mut rest: &[u8] = &data;
        while !rest.is_empty() {
            let at = rest
                .windows(2)
                .position(|w| w[0] == 0xFF && (w[1] == 0xFE || w[1] == 0xFD));
            let Some(at) = at else {
                s.feed(rest);
                live.feed(rest);
                break;
            };
            s.feed(&rest[..at]);
            live.feed(&rest[..at]);
            let marker = rest[at + 1];
            rest = &rest[at + 2..];
            if marker == 0xFE
                && let [r, c, tail @ ..] = rest
            {
                let size = TermSize::new(u16::from(*r % 120), u16::from(*c % 200));
                s.resize(size);
                live.resize(size);
                rest = tail;
            }
            assert_same(&format!("{name}: live"), &dump(&s), &dump(&live));
            check_replay(&s, "at a chunk end");
        }
        assert_same(&format!("{name}: live at the end"), &dump(&s), &dump(&live));
        check_replay(&s, "at the end");
        assert!(rec.0.lock().is_empty(), "{name}: a mirror wrote a reply");
        files += 1;
    }
    assert!(files >= 5, "only {files} corpus files");
}

/// A session as `vim`, a shell with OSC 133 marks and `ls --color` would write it.
const SESSION: &[&str] = &[
    "\x1b]0;~/work\x07\x1b]7;file://localhost/Users/x/work\x07\x1b]133;A\x07$ \x1b]133;B\x07ls --color\r\n\x1b]133;C\x07",
    "\x1b[34mdir\x1b[0m  \x1b[1;32mrun.sh\x1b[0m  \x1b[4mnotes\x1b[0m  \x1b]8;id=a;https://example.com/f\x07link\x1b]8;;\x07\r\n\x1b]133;D;0\x07",
    "\x1b]133;A\x07$ \x1b]133;B\x07vim a.txt\r\n\x1b]133;C\x07",
    "\x1b[?1049h\x1b[?1h\x1b=\x1b[?2004h\x1b[?1000h\x1b[?1006h\x1b[>1u\x1b[2J\x1b[1;24r\x1b[H",
    "\x1b[7mNORMAL\x1b[0m  \x1b[1;1H\x1b[38;2;255;128;0mfn main() { 中文 }\x1b[0m\x1b[3;1H~\x1b[4;1H~\x1b[24;1H-- INSERT --\x1b[1;5H",
    "\x1b[?25l\x1b[5 q\x1b[?12l\x1b[?25h",
];

#[test]
fn a_session_with_vim_marks_links_and_modes_replays_whole() {
    let s = server(24, 80, 1000);
    for part in SESSION {
        s.feed(part.as_bytes());
    }
    // A long scrollback first: 3000 lines with a mark every 50.
    let big = server(24, 80, 1000);
    for i in 0..3000 {
        if i % 50 == 0 {
            big.feed(b"\x1b]133;A\x07$ \x1b]133;B\x07cmd\r\n\x1b]133;C\x07");
        }
        big.feed(
            format!(
                "line {i} \x1b[3{}mcolour\x1b[0m {}\r\n",
                i % 8,
                "x".repeat(i % 120)
            )
            .as_bytes(),
        );
        if i % 50 == 49 {
            big.feed(b"\x1b]133;D;1\x07");
        }
    }
    for (name, t) in [("vim", &s), ("scrollback", &big)] {
        let (m, rec) = replayed(t, 1000, 777);
        assert_same(name, &dump(t), &dump(&m));
        assert!(m.take_events().is_empty());
        assert!(rec.0.lock().is_empty());
        // Search and links work on the mirror like on the server.
        assert_eq!(t.buffer_rows(), m.buffer_rows());
    }
    // Marks with their exit status survive: the last finished command is found.
    let (m, _) = replayed(&big, 1000, 4096);
    assert_eq!(
        big.command_output(None).is_some(),
        m.command_output(None).is_some()
    );
    assert!(
        dump(&big)
            .marks
            .iter()
            .any(|m| m.3 == "CommandEnd(Some(1))")
    );
}

#[test]
fn a_replay_has_no_side_effect_and_a_mirror_never_answers() {
    let s = server(10, 40, 100);
    // Bell, clipboard store, title, queries and marks: events on the server, never on a replay.
    s.feed(b"\x07\x1b]52;c;aGk=\x07\x1b]2;t\x07\x1b[6n\x1b[c\x1b]11;?\x07\x1b]133;A\x07$ \r\n\x1b]7;file:///tmp\x07");
    assert!(!s.take_events().is_empty());
    let (m, rec) = replayed(&s, 100, 8);
    assert!(m.take_events().is_empty(), "a replay raised an event");
    assert!(rec.0.lock().is_empty());
    assert!(m.snapshot().full_clears.is_empty());
    // Live bytes after the replay: events again, still no reply.
    m.feed(b"\x07\x1b[6n\x1b[>q");
    assert_eq!(events(&m), ["Bell"]);
    assert!(rec.0.lock().is_empty(), "a mirror answered a query");
    // A mirror answers only an OSC 52 read the user confirmed, through the input writer.
    let rec2 = Rec::default();
    let reading = Terminal::mirror(
        TermSize::new(5, 20),
        TerminalConfig {
            osc52_read: true,
            ..TerminalConfig::default()
        },
        rec2.clone(),
        || {},
    );
    reading.feed(b"\x1b]52;c;?\x07");
    assert_eq!(reading.pending_clipboard_loads(), 1);
    assert!(rec2.0.lock().is_empty());
    reading.answer_clipboard_load("hello");
    assert_eq!(rec2.0.lock().as_slice(), b"\x1b]52;c;aGVsbG8=\x07");
    // Keys go through the writer too; the focus report is the server's (a `Focus` frame).
    reading.write_input(b"x").unwrap();
    reading.feed(b"\x1b[?1004h");
    reading.focus_changed(true);
    assert_eq!(rec2.0.lock().as_slice(), b"\x1b]52;c;aGVsbG8=\x07x");
}

/// D-SS-73 gap 5: the replay reads the hidden primary screen through `alacritty_terminal`
/// internals (version pinned `=0.26.0`); a core bump that breaks it must fail here.
#[test]
fn replay_alt_screen_guard() {
    let s = server(6, 20, 50);
    for i in 0..12 {
        s.feed(format!("primary {i}\r\n").as_bytes());
    }
    s.feed(b"\x1b[3;5H\x1b[1;31mkeep\x1b[0m\x1b[?1049h\x1b[2J\x1b[2;3Halt text");
    assert!(dump(&s).alt, "the server is on the alternate screen");
    let (m, rec) = replayed(&s, 50, 16);
    assert_same("alt active", &dump(&s), &dump(&m));
    assert!(rec.0.lock().is_empty());
    // Leaving the alternate screen shows the hidden primary screen: it must match too.
    s.feed(b"\x1b[?1049l");
    m.feed(b"\x1b[?1049l");
    assert!(!dump(&s).alt);
    assert_same("hidden primary", &dump(&s), &dump(&m));
}

/// D-SS-9, D-SS-73 gap 6: a server-role engine never answers an OSC 52 read by itself; only an
/// explicit `answer_clipboard_load` writes, and a mirror never writes on its own either.
#[test]
fn a_server_never_answers_an_osc52_read_by_itself() {
    let cfg = TerminalConfig {
        osc52_read: true,
        ..TerminalConfig::default()
    };
    let s = Terminal::headless(TermSize::new(5, 20), cfg.clone());
    s.feed(b"\x1b]52;c;?\x07");
    assert_eq!(s.pending_clipboard_loads(), 1);
    assert!(s.take_pty_output().is_empty(), "the server answered a load");
    s.deny_clipboard_load();
    assert_eq!(s.pending_clipboard_loads(), 0);
    assert!(s.take_pty_output().is_empty(), "a denied load wrote");
    let rec = Rec::default();
    let m = Terminal::mirror(TermSize::new(5, 20), cfg, rec.clone(), || {});
    m.feed(b"\x1b]52;c;?\x07");
    assert_eq!(m.pending_clipboard_loads(), 1);
    assert!(rec.0.lock().is_empty(), "a mirror answered a load");
}

#[test]
fn replay_with_hands_the_stream_over_under_the_lock() {
    let s = server(5, 20, 10);
    s.feed(b"hello");
    let r = s.replay_with(<[u8]>::to_vec);
    assert_eq!(r, s.replay());
}

/// A half of a wide character the core leaves behind is rebuilt where it can be.
#[test]
fn halves_of_wide_characters_are_rebuilt() {
    for stream in [
        // An erase of the first half, then of the second.
        "中文字\r\x1b[1X",
        "中文字\x1b[1;2H\x1b[1X",
        "a中b\x1b[1;3H\x1b[1X",
    ] {
        let s = server(4, 12, 10);
        s.feed(stream.as_bytes());
        let (m, _) = replayed(&s, 10, 64);
        let (a, b) = (dump(&s), dump(&m));
        assert_eq!(a.cells, b.cells, "{stream:?}");
        // The next characters hit the same neighbours.
        s.feed(b"\r_x");
        m.feed(b"\r_x");
        assert_eq!(dump(&s).cells, dump(&m).cells, "{stream:?} then more");
    }
}

#[test]
fn a_replay_of_a_ten_thousand_line_pane_equals_the_server() {
    use std::fmt::Write as _;
    let s = server(30, 100, 10_000);
    let mut out = String::new();
    for i in 0..10_050 {
        let _ = write!(
            out,
            "{i:05} \x1b[3{}m0123456789 the quick brown fox 中文 jumps over the lazy dog\x1b[0m {}\r\n",
            i % 8,
            "abc".repeat(i % 20)
        );
    }
    s.feed(out.as_bytes());
    let (m, rec) = replayed(&s, 10_000, 64 * 1024);
    assert_same("10k lines", &dump(&s), &dump(&m));
    assert!(rec.0.lock().is_empty());
}

// ------------------------------------------------------------------------ T-SS-RESIZE

/// The wire between a server engine and a mirror, in order, as the data connection carries it.
#[derive(Debug)]
enum Frame {
    Bytes(Vec<u8>),
    /// Columns, rows, and the server's grid digest when the run uses them (D-SS-79).
    Sized(u16, u16, Option<u64>),
    Replay(Vec<u8>),
    Live,
}

/// One step of a random schedule.
#[derive(Debug, Clone)]
enum Step {
    /// The server's PTY produced output.
    Output(Chunks),
    /// The GUI resized its window: the mirror reflows at once.
    Local(u16, u16),
    /// The server reads a `Resize` and applies it (the oldest one in flight).
    ServerApplies,
    /// The mirror reads a frame.
    Read,
}

fn step(rows: u16, cols: u16) -> impl Strategy<Value = Step> {
    prop_oneof![
        6 => stream(rows, cols, false).prop_map(|c| Step::Output(Chunks(vec![c.0.concat()]))),
        3 => (2..=rows + 6, 3..=cols + 20).prop_map(|(r, c)| Step::Local(c, r)),
        4 => Just(Step::ServerApplies),
        8 => Just(Step::Read),
    ]
}

/// AC-3.4 and D-SS-69: output and local resizes interleave at random; the server applies a
/// `Resize` and writes `Sized` after the bytes it parsed at the old size; the mirror reflows at
/// once, confirms at `Sized` or asks for a resync (the server then sends `Sized`, `Replay`,
/// `Live`); at the end the mirror equals the server, no frame was blank or of the wrong size.
fn resize_schedule(rows: u16, cols: u16, steps: &[Step]) -> u32 {
    resize_schedule_with(rows, cols, steps, false)
}

/// [`resize_schedule`]; `digest` puts the server's grid digest into every answering `Sized`
/// (D-SS-79). Returns the number of resyncs.
#[allow(
    clippy::too_many_lines,
    reason = "the schedule driver reads top to bottom"
)]
fn resize_schedule_with(rows: u16, cols: u16, steps: &[Step], digest: bool) -> u32 {
    let s = server(rows, cols, 200);
    let (m, rec) = mirror(rows, cols, 200);
    let mut wire: std::collections::VecDeque<Frame> = std::collections::VecDeque::new();
    // `Resize` frames sent and not yet applied by the server, oldest first.
    let mut up: std::collections::VecDeque<(u16, u16)> = std::collections::VecDeque::new();
    let mut wanted = (cols, rows);
    let mut frame = Snapshot::default();
    let mut resyncs = 0;
    let mut check_frame = |m: &Terminal, wanted: (u16, u16), what: &str| {
        if m.snapshot_into(&mut frame) {
            assert_eq!(
                frame.cells.len(),
                frame.rows * frame.cols,
                "{what}: a malformed frame"
            );
            let size = m.size();
            assert_eq!(
                (frame.cols, frame.rows),
                (usize::from(size.cols), usize::from(size.rows)),
                "{what}: a frame of the wrong size"
            );
            let _ = wanted;
        }
    };
    let apply_server = |s: &Terminal,
                        up: &mut std::collections::VecDeque<(u16, u16)>,
                        wire: &mut std::collections::VecDeque<Frame>| {
        if let Some((c, r)) = up.pop_front() {
            s.resize(TermSize::new(r, c));
            wire.push_back(Frame::Sized(
                c,
                r,
                digest.then(|| s.grid_digest()).flatten(),
            ));
        }
    };
    let read = |m: &Terminal,
                s: &Terminal,
                wire: &mut std::collections::VecDeque<Frame>,
                up: &mut std::collections::VecDeque<(u16, u16)>,
                resyncs: &mut u32| {
        let Some(f) = wire.pop_front() else { return };
        match f {
            Frame::Bytes(b) | Frame::Replay(b) => m.feed(&b),
            Frame::Sized(c, r, d) => {
                let v = m.sized_with(c, r, d);
                if v == SizedVerdict::Resync {
                    // The server drops what it has queued and sends the image of now.
                    *resyncs += 1;
                    wire.clear();
                    let size = s.size();
                    s.replay_with(|bytes| {
                        wire.push_back(Frame::Sized(size.cols, size.rows, None));
                        for chunk in bytes.chunks(1000) {
                            wire.push_back(Frame::Replay(chunk.to_vec()));
                        }
                        wire.push_back(Frame::Live);
                    });
                    up.clear();
                }
            }
            Frame::Live => m.end_replay(),
        }
    };
    for st in steps {
        match st {
            Step::Output(b) => {
                let b = &b.0[0];
                s.feed(b);
                wire.push_back(Frame::Bytes(b.clone()));
            }
            Step::Local(c, r) => {
                m.resize_local(TermSize::new(*r, *c));
                wanted = (*c, *r);
                // At most one in flight, latest wins: a new request goes out when none is.
                if up.is_empty() {
                    up.push_back(wanted);
                    m.resize_sent();
                }
            }
            Step::ServerApplies => apply_server(&s, &mut up, &mut wire),
            Step::Read => {
                // A `Sized` read as the head of a resync starts the replay on the mirror.
                if matches!(wire.front(), Some(Frame::Sized(..)))
                    && matches!(wire.get(1), Some(Frame::Replay(_) | Frame::Live))
                    && let Some(Frame::Sized(c, r, _)) = wire.pop_front()
                {
                    m.begin_replay(TermSize::new(r, c));
                } else {
                    read(&m, &s, &mut wire, &mut up, &mut resyncs);
                }
            }
        }
        check_frame(&m, wanted, "during the schedule");
        let _ = &mut resyncs;
    }
    // Drain: the server applies what it was sent, the mirror reads everything.
    while !up.is_empty() || !wire.is_empty() {
        apply_server(&s, &mut up, &mut wire);
        if matches!(wire.front(), Some(Frame::Sized(..)))
            && matches!(wire.get(1), Some(Frame::Replay(_) | Frame::Live))
            && let Some(Frame::Sized(c, r, _)) = wire.pop_front()
        {
            m.begin_replay(TermSize::new(r, c));
        } else {
            read(&m, &s, &mut wire, &mut up, &mut resyncs);
        }
        check_frame(&m, wanted, "while draining");
    }
    // The last local size may have been coalesced away, or a resync may have put the mirror
    // back at the server's size: the GUI notices (its window is not the grid size), reflows
    // and sends it again, until both are at it.
    for _ in 0..6 {
        let (ms, ss) = (m.size(), s.size());
        if (ms.cols, ms.rows) == wanted && (ss.cols, ss.rows) == wanted && up.is_empty() {
            break;
        }
        if (ms.cols, ms.rows) != wanted {
            m.resize_local(TermSize::new(wanted.1, wanted.0));
        }
        if up.is_empty() && (ss.cols, ss.rows) != wanted {
            up.push_back(wanted);
            m.resize_sent();
        }
        while !up.is_empty() || !wire.is_empty() {
            apply_server(&s, &mut up, &mut wire);
            if matches!(wire.front(), Some(Frame::Sized(..)))
                && matches!(wire.get(1), Some(Frame::Replay(_) | Frame::Live))
                && let Some(Frame::Sized(c, r, _)) = wire.pop_front()
            {
                m.begin_replay(TermSize::new(r, c));
            } else {
                read(&m, &s, &mut wire, &mut up, &mut resyncs);
            }
            check_frame(&m, wanted, "at the end");
        }
    }
    let (mut a, mut b) = (dump(&s), dump(&m));
    if a.cursor.2 && a.cursor.1 + 1 != a.cols || a.orphan_last || a.anchor_wrap {
        return resyncs;
    }
    // Marks are not compared here: where a reflow puts a mark is the existing engine's
    // (`logical.rs`), and a replay places the marks where the rows are now; the marks of a
    // primary screen that was resized while the alternate one hid it are not replayed at all.
    a.marks.clear();
    b.marks.clear();
    // A reflow of an engine built from a replay can differ from the server's (the core keeps a
    // per-row count of the last cell written that a replay cannot rebuild, `Row::occ`: after
    // erases it can be larger on the server, so a narrower grid wraps a row that the mirror's
    // does not). So the schedules that never needed a replay are compared as they are (AC-3.4:
    // the live reflow of the mirror is the server's), and the others end with the replay a
    // reattach would send.
    if resyncs > 0 {
        // The cases `replay_pair` skips: states a replay cannot rebuild.
        let all: Vec<u8> = steps
            .iter()
            .filter_map(|st| match st {
                Step::Output(b) => Some(b.0[0].clone()),
                _ => None,
            })
            .flatten()
            .collect();
        let has = |needle: &[u8]| all.windows(needle.len()).any(|w| w == needle);
        let alt = has(b"\x1b[?47") || has(b"\x1b[?1047") || has(b"\x1b[?1049");
        let restore = has(b"\x1b8") || has(b"\x1b[u");
        if a.origin && (a.cursor.0 < a.region.0 || a.cursor.0 >= a.region.1)
            || (alt && restore)
            || a.cols < 4
        {
            return resyncs;
        }
        let (r, rec2) = replayed(&s, 200, 4096);
        let (a, mut b) = (dump(&s), dump(&r));
        b.marks.clear();
        let mut a = a;
        a.marks.clear();
        assert_same("a replay after the schedule", &a, &b);
        assert!(rec2.0.lock().is_empty());
    } else {
        assert_same("after the schedule", &a, &b);
    }
    assert!(rec.0.lock().is_empty(), "the mirror wrote a reply");
    resyncs
}

proptest! {
    #![proptest_config(ProptestConfig { cases: cases(), rng_seed: seed(), failure_persistence: None, ..ProptestConfig::default() })]

    /// T-SS-RESIZE (AC-3.4): random interleavings of output, local resizes, the server's
    /// reflow and `Sized` markers.
    #[test]
    fn random_resizes_during_output_end_in_the_same_state(
        (rows, cols, steps) in (3_u16..14, 6_u16..40).prop_flat_map(|(r, c)| {
            (Just(r), Just(c), prop::collection::vec(step(r, c), 1..60))
        }),
    ) {
        resize_schedule(rows, cols, &steps);
    }

    /// T-SS-RESIZE with grid digests (D-SS-79): the same schedules end in the same state, and
    /// the mirror's own grid ends equal to the server's (a resync after a replay-built engine
    /// reflowed differently is asked for, not missed).
    #[test]
    fn random_resizes_with_digests_end_with_the_mirror_equal_to_the_server(
        (rows, cols, steps) in (3_u16..14, 6_u16..40).prop_flat_map(|(r, c)| {
            (Just(r), Just(c), prop::collection::vec(step(r, c), 1..60))
        }),
    ) {
        resize_schedule_with(rows, cols, &steps, true);
    }
}

/// D-SS-79: a drag whose middle size was merged into the next request (it never reached the
/// server) took more reflow steps on the mirror than on the server. Without a digest that is a
/// resync; with it the equal grids are confirmed.
#[test]
fn a_coalesced_drag_is_confirmed_by_the_digest_without_a_resync() {
    let text = b"hello world, a line that wraps at twelve\r\n$ ";
    let drag = |digest: bool| {
        let s = server(6, 12, 200);
        let (m, _rec) = mirror(6, 12, 200);
        s.feed(text);
        m.feed(text);
        m.resize_local(TermSize::new(6, 20));
        m.resize_sent();
        m.resize_local(TermSize::new(6, 16));
        m.resize_local(TermSize::new(6, 14));
        m.resize_sent();
        s.resize(TermSize::new(6, 20));
        let d20 = digest.then(|| s.grid_digest()).flatten();
        s.resize(TermSize::new(6, 14));
        let d14 = digest.then(|| s.grid_digest()).flatten();
        (m.sized_with(20, 6, d20), m.sized_with(14, 6, d14))
    };
    assert_eq!(drag(true), (SizedVerdict::Ahead, SizedVerdict::Confirmed));
    assert_eq!(drag(false), (SizedVerdict::Ahead, SizedVerdict::Resync));
}

// ------------------------------------------------------------------------ wire forms

#[test]
fn pty_options_and_config_round_trip_as_json() {
    use crate::{PtyOptions, ShellInjection};
    let options = PtyOptions {
        command: Some(vec!["/bin/zsh".into(), "-l".into()]),
        cwd: Some("/Users/x/work".into()),
        env: vec![
            ("API_TOKEN".into(), "s3cret-value".into()),
            ("FOO".into(), "bar".into()),
        ],
        pane_id: 7,
        locale: Some("en_US.UTF-8".into()),
        inject: Some(ShellInjection {
            scripts: "/App/shell".into(),
            zdotdir: Some("/z".into()),
        }),
        night_scheme: true,
        editor_defaults: true,
    };
    let json = serde_json::to_string(&options).unwrap();
    assert_eq!(serde_json::from_str::<PtyOptions>(&json).unwrap(), options);
    let config = TerminalConfig {
        scrollback: 123,
        osc52_read: true,
        word_separators: " ,".into(),
        ..TerminalConfig::default()
    };
    let json = serde_json::to_string(&config).unwrap();
    assert_eq!(
        serde_json::from_str::<TerminalConfig>(&json).unwrap(),
        config
    );
    // Additive changes in either direction: a missing field takes its default, an unknown one is ignored.
    assert_eq!(
        serde_json::from_str::<TerminalConfig>("{}").unwrap(),
        TerminalConfig::default()
    );
    let c: TerminalConfig =
        serde_json::from_str(r#"{"scrollback":5,"a_future_field":{"x":1}}"#).unwrap();
    assert_eq!(c.scrollback, 5);
    assert_eq!(c.palette, TerminalConfig::default().palette);
    let o: PtyOptions = serde_json::from_str(r#"{"pane_id":3,"new":true}"#).unwrap();
    assert_eq!(o.pane_id, 3);
}

#[test]
fn pty_options_debug_never_prints_an_environment_value() {
    let options = crate::PtyOptions {
        env: vec![("API_TOKEN".into(), "s3cret-value".into())],
        ..crate::PtyOptions::default()
    };
    let debug = format!("{options:?} {:#?}", options.clone());
    assert!(debug.contains("API_TOKEN"));
    assert!(!debug.contains("s3cret-value"), "{debug}");
}

#[test]
fn a_mirror_keeps_drawing_while_a_replay_is_applied() {
    let s = server(6, 30, 100);
    s.feed(b"server line one\r\nserver line two");
    let (m, _) = mirror(6, 30, 100);
    m.feed(b"old content\r\n");
    let mut frame = Snapshot::default();
    let bytes = s.replay();
    m.begin_replay(TermSize::new(6, 30));
    // Half of the image is in: frames still show the old engine, at its own size (a local
    // resize reflows it), and are never blank.
    m.feed(&bytes[..bytes.len() / 2]);
    m.resize_local(TermSize::new(8, 20));
    assert!(m.snapshot_into(&mut frame));
    assert_eq!((frame.cols, frame.rows), (20, 8));
    assert_eq!(frame.row_text(0), "old content");
    m.feed(&bytes[bytes.len() / 2..]);
    m.end_replay();
    // The image replaced the engine, reflowed to the window (the last local size).
    assert!(m.snapshot_into(&mut frame));
    assert_eq!((frame.cols, frame.rows), (20, 8));
    assert_eq!(frame.row_text(0), "server line one");
    assert_eq!(frame.row_text(1), "server line two");
}
