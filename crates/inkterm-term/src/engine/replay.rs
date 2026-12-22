//! `Engine::replay` (D-SS-18): serialises the authoritative engine into a VT byte stream that
//! rebuilds the state in an empty engine of the same size.
//!
//! Covered: the primary screen with its scrollback and the alternate screen (text, attributes,
//! wide and zero-width characters, soft-wrap flags), the cursor with its attributes, the saved
//! cursor, character sets, the scroll region, tab stops, input modes, the kitty keyboard
//! stacks, the title, OSC 4/10/11/12 overrides, OSC 8 links, OSC 133 marks with their exit
//! status and the OSC 7 working directory. Not covered: images (their cells replay blank), the
//! title stack, the selection, the search and the scroll position (all owned by the GUI).
//!
//! What a replay cannot rebuild exactly (found by the property tests, `tests/mirror.rs`; every
//! item is a state the core reaches by an unusual sequence, and each is documented there):
//!
//! - The order of the marks (only their rows, columns and kinds), and the running-command state
//!   (`CommandRunning` / `CommandFinished` after the replay) when the mark that started the
//!   command was evicted or marks are off, the marks of a primary screen that was resized while
//!   the alternate one hid it.
//! - A cursor that waits to wrap while it is not on the last column (a tab motion leaves it so),
//!   or on a cell that carries the wrap flag (a scroll can put it there): the flag is cleared by
//!   the reprint that rebuilds the wait; a cursor outside the scroll region under origin mode.
//! - Halves of wide characters: rebuilt by printing the whole character and erasing the other
//!   half, except in the last column, next to another half, or at the end of a wrapped row.
//!   Writing over a wide character in the first two columns clears the leading spacer of the
//!   row above, so grids of two or three columns are not rebuilt exactly.
//! - The attributes of a leading spacer (the pen of the character that did not fit, after later
//!   edits), the alternate screen's saved cursor while the alternate screen is hidden, and the
//!   per-row count of the last cell written (`Row::occ`) the core keeps: a reflow of a rebuilt
//!   grid can differ from the server's after heavy erasing.
//! - Pen background on scroll: a row the core creates by scrolling takes the pen's background,
//!   so the replay prints with the default pen at every line it creates (a blank for a wrap, a
//!   hand scroll for a wide character that did not fit); on a one-row screen a wide character
//!   with a background at a wrap keeps it on the blanks around it.
//!
//! Shape of the stream:
//!
//! 1. the rows of the primary screen, oldest first, as one flow of text: a soft-wrapped row is
//!    printed through its last cell and continues on the next row, any other row ends in
//!    `CR LF`. Printing `history + rows` lines into a `rows` high screen scrolls exactly
//!    `history` of them into the scrollback. OSC 133 marks are emitted at their column.
//! 2. with the alternate screen active: the primary cursor, the primary kitty stack, then
//!    `CSI ? 1049 h` and the alternate rows the same way.
//! 3. tab stops, scroll region, origin mode, the saved cursor, charsets, input modes, title,
//!    colour overrides, working directory and finally the cursor itself.

use std::io::Write;

use alacritty_terminal::grid::{Cursor, Dimensions, Grid};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::cell::{Cell as CoreCell, Flags, Hyperlink};
use alacritty_terminal::vte::ansi::{
    Color as CoreColor, CursorShape as CoreShape, Handler as _, NamedColor as CoreNamed,
    StandardCharset,
};

use super::{Engine, explicit_link_id};
use crate::handler::{StoredMark, to_i32};
use crate::types::{COLOR_SLOTS, PromptMarkKind, Screen};

/// Attribute bits a pen carries (everything else in `Flags` is structure).
fn pen_mask() -> Flags {
    Flags::BOLD
        | Flags::DIM
        | Flags::ITALIC
        | Flags::INVERSE
        | Flags::HIDDEN
        | Flags::STRIKEOUT
        | Flags::ALL_UNDERLINES
}

/// The drawing attributes of a cell or of the cursor template.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pen {
    fg: CoreColor,
    bg: CoreColor,
    flags: Flags,
    underline: Option<CoreColor>,
}

impl Pen {
    fn default_pen() -> Self {
        Self {
            fg: CoreColor::Named(CoreNamed::Foreground),
            bg: CoreColor::Named(CoreNamed::Background),
            flags: Flags::empty(),
            underline: None,
        }
    }

    fn of(cell: &CoreCell) -> Self {
        Self {
            fg: cell.fg,
            bg: cell.bg,
            flags: cell.flags & pen_mask(),
            underline: cell.underline_color(),
        }
    }
}

/// A cell that prints as nothing: a blank with the default pen, no link, no marks.
fn is_default_blank(cell: &CoreCell) -> bool {
    (cell.c == ' ' || cell.c == '\t')
        && cell.fg == CoreColor::Named(CoreNamed::Foreground)
        && cell.bg == CoreColor::Named(CoreNamed::Background)
        && (cell.flags & (pen_mask() | Flags::WIDE_CHAR | Flags::WIDE_CHAR_SPACER)).is_empty()
        && cell.extra.is_none()
}

fn is_spacer(cell: &CoreCell) -> bool {
    cell.flags
        .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
}

/// A mark to emit at a column of one row.
#[derive(Debug, Clone, Copy)]
struct RowMark {
    col: usize,
    kind: PromptMarkKind,
}

/// Escape-sequence writer that tracks the pen and the open link it has set.
struct Writer {
    out: Vec<u8>,
    pen: Pen,
    link: Option<Hyperlink>,
}

impl Writer {
    fn new() -> Self {
        Self {
            out: Vec::new(),
            pen: Pen::default_pen(),
            link: None,
        }
    }

    fn raw(&mut self, bytes: &[u8]) {
        self.out.extend_from_slice(bytes);
    }

    fn csi(&mut self, args: std::fmt::Arguments<'_>) {
        self.out.extend_from_slice(b"\x1b[");
        let _ = self.out.write_fmt(args);
    }

    fn osc(&mut self, args: std::fmt::Arguments<'_>) {
        self.out.extend_from_slice(b"\x1b]");
        let _ = self.out.write_fmt(args);
        self.out.extend_from_slice(b"\x1b\\");
    }

    fn put(&mut self, c: char) {
        let mut buf = [0_u8; 4];
        self.out
            .extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
    }

    /// Sets the pen with one absolute SGR (always starting from `0`).
    fn set_pen(&mut self, pen: &Pen) {
        if self.pen == *pen {
            return;
        }
        self.csi(format_args!("0"));
        let f = pen.flags;
        for (flag, code) in [
            (Flags::BOLD, "1"),
            (Flags::DIM, "2"),
            (Flags::ITALIC, "3"),
            (Flags::UNDERLINE, "4"),
            (Flags::DOUBLE_UNDERLINE, "4:2"),
            (Flags::UNDERCURL, "4:3"),
            (Flags::DOTTED_UNDERLINE, "4:4"),
            (Flags::DASHED_UNDERLINE, "4:5"),
            (Flags::INVERSE, "7"),
            (Flags::HIDDEN, "8"),
            (Flags::STRIKEOUT, "9"),
        ] {
            if f.contains(flag) {
                let _ = write!(self.out, ";{code}");
            }
        }
        self.color(pen.fg, 30, 90, 38);
        self.color(pen.bg, 40, 100, 48);
        if let Some(c) = pen.underline {
            self.color(c, 0, 0, 58);
        }
        self.out.push(b'm');
        self.pen = pen.clone();
    }

    fn color(&mut self, color: CoreColor, base: u8, bright: u8, extended: u8) {
        match color {
            CoreColor::Named(n) => {
                let i = n as usize;
                if base != 0 && i < 8 {
                    let _ = write!(self.out, ";{}", usize::from(base) + i);
                } else if base != 0 && (8..16).contains(&i) {
                    let _ = write!(self.out, ";{}", usize::from(bright) + i - 8);
                }
            }
            CoreColor::Indexed(i) => {
                let _ = write!(self.out, ";{extended};5;{i}");
            }
            CoreColor::Spec(c) => {
                let _ = write!(self.out, ";{extended};2;{};{};{}", c.r, c.g, c.b);
            }
        }
    }

    fn reset_pen(&mut self) {
        self.set_pen(&Pen::default_pen());
    }

    /// Opens or closes the OSC 8 link so that the next printed cell carries `link`.
    fn set_link(&mut self, link: Option<&Hyperlink>) {
        if self.link.as_ref() == link {
            return;
        }
        match link {
            Some(l) => match explicit_link_id(l.id()) {
                Some(id) => self.osc(format_args!("8;id={id};{}", l.uri())),
                None => self.osc(format_args!("8;;{}", l.uri())),
            },
            None => self.osc(format_args!("8;;")),
        }
        self.link = link.cloned();
    }

    fn cup(&mut self, row: usize, col: usize) {
        self.csi(format_args!("{};{}H", row + 1, col + 1));
    }

    fn cuf(&mut self, n: usize) {
        if n > 0 {
            self.csi(format_args!("{n}C"));
        }
    }

    fn mark(&mut self, kind: PromptMarkKind) {
        match kind {
            PromptMarkKind::PromptStart => self.osc(format_args!("133;A")),
            PromptMarkKind::CommandStart => self.osc(format_args!("133;B")),
            PromptMarkKind::OutputStart => self.osc(format_args!("133;C")),
            PromptMarkKind::CommandEnd(Some(status)) => self.osc(format_args!("133;D;{status}")),
            PromptMarkKind::CommandEnd(None) => self.osc(format_args!("133;D")),
        }
    }

    /// Prints a cell's character, then its zero-width marks.
    fn print_cell(&mut self, cell: &CoreCell) {
        self.put(if cell.c == '\t' { ' ' } else { cell.c });
        if let Some(zw) = cell.zerowidth() {
            for &z in zw {
                self.put(z);
            }
        }
    }

    /// A cell with its pen and link set, then printed.
    fn paint_cell(&mut self, cell: &CoreCell) {
        self.set_pen(&Pen::of(cell));
        self.set_link(cell.hyperlink().as_ref());
        self.print_cell(cell);
    }
}

/// Where the rows of one screen come from and what is anchored to them.
struct ScreenRows<'a> {
    grid: &'a Grid<CoreCell>,
    /// First line (negative: history) and one past the last line to print.
    first: i32,
    end: i32,
    /// Marks per printed row, indexed from `first`.
    marks: Vec<Vec<RowMark>>,
}

/// Prints the rows as one flow (see the module doc). The cursor ends on the last row.
#[allow(
    clippy::too_many_lines,
    reason = "one pass over a row with the wrap, wide-character and mark cases in order"
)]
fn paint_rows(w: &mut Writer, rows: &ScreenRows<'_>) {
    let cols = rows.grid.columns();
    let last = cols - 1;
    let mut prev_wrapped = false;
    let mut prev_leading = false;
    for (n, line) in (rows.first..rows.end).enumerate() {
        let row = &rows.grid[Line(line)];
        let marks = &rows.marks[n];
        let wrapped = row[Column(last)].flags.contains(Flags::WRAPLINE);
        // A leading spacer is made by printing the wide character that follows it; one whose
        // wide character was erased or overwritten since is just a blank that wraps.
        let leading = wrapped
            && row[Column(last)]
                .flags
                .contains(Flags::LEADING_WIDE_CHAR_SPACER)
            && line + 1 < rows.end
            && rows.grid[Line(line + 1)][Column(0)]
                .flags
                .contains(Flags::WIDE_CHAR);
        // One past the last cell to print.
        let mut limit = if wrapped {
            if leading { last } else { cols }
        } else {
            (0..cols)
                .rev()
                .find(|&c| !is_default_blank(&row[Column(c)]))
                .map_or(0, |c| c + 1)
        };
        // A wide character that ends the row reaches one cell further than its own column.
        if let Some(m) = marks.iter().map(|m| m.col).max() {
            limit = limit.max(m.min(last + 1));
        }
        // The row after a soft-wrapped one gets its flag from the first character printed on
        // it; an empty row prints a blank for that (a default cell, indistinguishable).
        let continues = prev_wrapped;
        if continues {
            limit = limit.max(1);
        }
        prev_wrapped = wrapped;
        let mut next_mark = 0;
        let mut col = 0;
        // The wrap happens with the first character printed on the row, and the scroll it
        // causes at the bottom fills the new row with the pen's background. So a wrap after a
        // row that ends in a cell the flow cannot reach is triggered by printing the wide
        // character that did not fit (once: printing a wide character over a wide character
        // at the first column clears the leading spacer above), and any other wrap by a blank
        // with the default pen, after which the cursor goes back to repaint the cell.
        if continues {
            if prev_leading {
                let cell = &row[Column(0)];
                // Past the screen height the wrap would scroll, and the new row would take the
                // pen's background: the screen is scrolled by hand (default pen) and the
                // cursor goes back up, so the wrap only moves down.
                // (A one-row screen has no row to go back up to; there the wrap scrolls.)
                if rows.end >= 2 && n >= usize::try_from(rows.end).unwrap_or(0) {
                    w.reset_pen();
                    w.set_link(None);
                    w.csi(format_args!("1S"));
                    w.csi(format_args!("1A"));
                }
                w.paint_cell(cell);
                let width = if cell.flags.contains(Flags::WIDE_CHAR) {
                    2
                } else {
                    1
                };
                let mut moved = false;
                while next_mark < marks.len() && marks[next_mark].col < width {
                    w.csi(format_args!("{}G", marks[next_mark].col + 1));
                    w.mark(marks[next_mark].kind);
                    next_mark += 1;
                    moved = true;
                }
                if moved {
                    w.csi(format_args!("{}G", width + 1));
                }
                col = width;
            } else {
                w.reset_pen();
                w.set_link(None);
                w.put(' ');
                w.csi(format_args!("1G"));
            }
        }
        prev_leading = leading;
        while col < limit {
            while next_mark < marks.len() && marks[next_mark].col <= col {
                w.mark(marks[next_mark].kind);
                next_mark += 1;
            }
            let cell = &row[Column(col)];
            // The core leaves halves of wide characters behind (an erase or a shift that cuts
            // one). Both kinds are rebuilt: the whole character is printed and the half that is
            // not wanted is erased again (`ECH` keeps the flag of the other half), then the
            // cell next to it is painted as it is. A half in the last column or at the first
            // cell cannot be: a blank keeps the cells after it in place.
            let whole_wide = cell.flags.contains(Flags::WIDE_CHAR)
                && col < last
                && row[Column(col + 1)].flags.contains(Flags::WIDE_CHAR_SPACER);
            if cell.flags.contains(Flags::WIDE_CHAR) && !whole_wide && col < last {
                // Orphan wide character: print it whole, erase its spacer.
                w.set_pen(&Pen::of(cell));
                w.set_link(cell.hyperlink().as_ref());
                w.print_cell(cell);
                w.reset_pen();
                w.csi(format_args!("{}G", col + 2));
                w.raw(b"\x1b[1X");
                col += 1;
                continue;
            }
            if cell.flags.contains(Flags::WIDE_CHAR_SPACER)
                && col > 0
                && !row[Column(col - 1)]
                    .flags
                    .intersects(Flags::WIDE_CHAR | Flags::WIDE_CHAR_SPACER)
            {
                // Orphan spacer: print a wide placeholder over the cell before it and this
                // one, erase the placeholder's first half, and paint that cell again.
                w.csi(format_args!("{col}G"));
                w.set_pen(&Pen::of(cell));
                w.set_link(cell.hyperlink().as_ref());
                w.put('\u{4e2d}');
                w.csi(format_args!("{col}G"));
                w.reset_pen();
                w.raw(b"\x1b[1X");
                w.paint_cell(&row[Column(col - 1)]);
                w.cuf(1);
                col += 1;
                continue;
            }
            if is_spacer(cell) || (cell.flags.contains(Flags::WIDE_CHAR) && !whole_wide) {
                w.set_pen(&Pen::of(cell));
                w.set_link(cell.hyperlink().as_ref());
                w.put(' ');
                col += 1;
                continue;
            }
            if marks.is_empty() && is_default_blank(cell) && !(continues && col == 0) {
                let mut end = col;
                while end < limit && is_default_blank(&row[Column(end)]) {
                    end += 1;
                }
                // A soft-wrapped row must reach its last cell by printing it.
                let skip = if end == limit && wrapped && !leading {
                    end - col - 1
                } else {
                    end - col
                };
                if skip >= 4 {
                    w.cuf(skip);
                    col += skip;
                    continue;
                }
            }
            w.paint_cell(cell);
            let wide = whole_wide;
            col += if wide { 2 } else { 1 };
            // A mark on the second cell of a wide character: the cursor steps back into it.
            if wide && next_mark < marks.len() && marks[next_mark].col == col - 1 && col - 1 <= last
            {
                let back = col <= last;
                if back {
                    w.csi(format_args!("1D"));
                }
                while next_mark < marks.len() && marks[next_mark].col == col - 1 {
                    w.mark(marks[next_mark].kind);
                    next_mark += 1;
                }
                if back {
                    w.csi(format_args!("1C"));
                }
            }
        }
        while next_mark < marks.len() {
            w.mark(marks[next_mark].kind);
            next_mark += 1;
        }
        if !wrapped && line + 1 < rows.end {
            w.reset_pen();
            w.raw(b"\r\n");
        }
    }
}

/// A soft wrap on the last screen row cannot come from the flow (the wrap would scroll the
/// screen). The core sets the flag without scrolling when the region scrolls nothing, so the
/// row is touched again under the degenerate region the core keeps for a top margin below the
/// screen (`rows..rows`: a scroll of zero rows): the last cell is printed (pending wrap), then
/// the first cell again (the wrap, which cannot move the cursor off the last row, then
/// reprints it).
fn flag_last_row_wrap(w: &mut Writer, grid: &Grid<CoreCell>, rows: usize) {
    let last = grid.columns() - 1;
    let row = &grid[Line(to_i32(rows - 1))];
    if !row[Column(last)].flags.contains(Flags::WRAPLINE) {
        return;
    }
    let at = if row[Column(last)].flags.contains(Flags::WIDE_CHAR_SPACER) {
        last - 1
    } else {
        last
    };
    w.csi(format_args!("{};{}r", rows + 1, rows + 2));
    // A leading spacer on the last row has lost its wide character (it belonged to a row below
    // the screen): the cell is a blank that wraps.
    // Printing over a wide character in the first two columns clears the leading spacer of the
    // row above, so a wide first cell is erased first.
    if row[Column(0)].flags.contains(Flags::WIDE_CHAR) {
        w.reset_pen();
        w.cup(rows - 1, 0);
        w.raw(b"\x1b[2X");
    }
    w.cup(rows - 1, at);
    w.paint_cell(&row[Column(at)]);
    w.paint_cell(&row[Column(0)]);
    w.csi(format_args!("r"));
}

/// What a screen's grid says about its cursor, copied out so the grid can go away.
struct CursorInfo {
    row: usize,
    col: usize,
    pen: Pen,
    link: Option<Hyperlink>,
    wrap: bool,
    charsets: [StandardCharset; 4],
    /// The cell a pending wrap is anchored on, and its column.
    anchor: Option<(usize, CoreCell)>,
}

impl CursorInfo {
    fn of(cursor: &Cursor<CoreCell>, grid: &Grid<CoreCell>) -> Self {
        use alacritty_terminal::vte::ansi::CharsetIndex as I;
        let row = usize::try_from(cursor.point.line.0).unwrap_or(0);
        let col = cursor.point.column.0;
        let wrap = cursor.input_needs_wrap;
        let anchor = wrap.then(|| {
            let line = &grid[Line(cursor.point.line.0)];
            let last = grid.columns() - 1;
            let at = if line[Column(last)].flags.contains(Flags::WIDE_CHAR_SPACER) {
                last - 1
            } else {
                last
            };
            (at, line[Column(at)].clone())
        });
        Self {
            row,
            col,
            pen: Pen::of(&cursor.template),
            link: cursor.template.hyperlink(),
            wrap,
            charsets: [
                cursor.charsets[I::G0],
                cursor.charsets[I::G1],
                cursor.charsets[I::G2],
                cursor.charsets[I::G3],
            ],
            anchor,
        }
    }
}

/// The tab stops of a fresh engine: a stop every eighth column (the last column is not
/// reported, see `Engine::tab_stops`).
fn default_tab_stops(cols: usize) -> Vec<usize> {
    (0..cols.saturating_sub(1)).filter(|c| c % 8 == 0).collect()
}

impl Engine {
    /// The marks of one screen as per-row lists, in stream order.
    fn row_marks(&self, screen: Screen, first: i32, end: i32) -> Vec<Vec<RowMark>> {
        let n = usize::try_from(end - first).unwrap_or(0);
        let mut rows = vec![Vec::new(); n];
        for m in self.st.marks.iter().filter(|m| m.screen == screen) {
            let StoredMark { kind, id, col, .. } = *m;
            let index = match screen {
                Screen::Primary => self.st.tracker.index_of(id),
                Screen::Alternate => usize::try_from(id).ok(),
            };
            if let Some(i) = index
                && let Some(row) = rows.get_mut(i)
            {
                row.push(RowMark { col, kind });
            }
        }
        // Several marks in one row are emitted in column order; equal columns keep their
        // stream order (the sort is stable).
        for row in &mut rows {
            row.sort_by_key(|m| m.col);
        }
        rows
    }

    /// Tab stops of the grid width, read by moving the cursor (`CHT` and `CBT` only move the
    /// cursor): forward one tab from the column before, and backward one tab from the second
    /// column for the first. A stop at the last column changes no movement (every forward tab
    /// ends there anyway, a backward tab never targets the column it starts on) and is not
    /// reported.
    pub(crate) fn tab_stops(&mut self) -> Vec<usize> {
        let cols = self.term.columns();
        let col = self.term.grid().cursor.point.column;
        let mut stops = Vec::new();
        if cols >= 2 {
            self.term.grid_mut().cursor.point.column = Column(1);
            self.term.move_backward_tabs(1);
            if self.term.grid().cursor.point.column.0 == 0 {
                stops.push(0);
            }
        }
        for c in 1..cols.saturating_sub(1) {
            self.term.grid_mut().cursor.point.column = Column(c - 1);
            self.term.move_forward_tabs(1);
            if self.term.grid().cursor.point.column.0 == c {
                stops.push(c);
            }
        }
        self.term.grid_mut().cursor.point.column = col;
        stops
    }

    /// Serialises the engine into a VT stream that rebuilds it in an empty engine of the same
    /// size and configuration (D-SS-18). Takes the grid lock of the caller: the cost is
    /// proportional to the buffer (`ss_replay`).
    pub(crate) fn replay(&mut self) -> Vec<u8> {
        let alt = self.alt();
        let rows = self.term.screen_lines();
        let mut w = Writer::new();
        // A mirror is reset before it applies a replay; these make the stream independent of
        // what an engine did before: autowrap on, insert and origin off, home position.
        w.raw(b"\x1b[0m\x1b[?7h\x1b[4l\x1b[?6l\x1b[20l\x1b[H");

        if alt {
            // The alternate screen first, while its grid is the active one.
            let alt_part = {
                let grid = self.term.grid();
                let marks = self.row_marks(Screen::Alternate, 0, to_i32(rows));
                let mut aw = Writer::new();
                // Entering the screen filled it with the cursor's background (the core resets
                // the new screen with the cursor template): erase it with the default pen.
                // The new screen starts from the primary cursor, charsets included.
                aw.raw(b"\x1b[0m\x1b]8;;\x1b\\\x1b(B\x1b)B\x1b*B\x1b+B\x0f");
                for row in 0..rows {
                    aw.cup(row, 0);
                    aw.raw(b"\x1b[2K");
                }
                aw.raw(b"\x1b[H");
                paint_rows(
                    &mut aw,
                    &ScreenRows {
                        grid,
                        first: 0,
                        end: to_i32(rows),
                        marks,
                    },
                );
                flag_last_row_wrap(&mut aw, grid, rows);
                (
                    CursorInfo::of(&grid.cursor, grid),
                    CursorInfo::of(&grid.saved_cursor, grid),
                    aw,
                )
            };
            let (alt_cursor, alt_saved, aw) = alt_part;
            let (primary_cursor, _) = self.paint_hidden_primary(&mut w);
            // The primary cursor goes in first: entering the alternate screen saves it and
            // starts the alternate cursor from it (the core does that for every way in).
            self.kitty_stack_pushes(&mut w, false);
            w.reset_pen();
            w.set_link(None);
            place_cursor(&mut w, &primary_cursor, 0, true);
            self.set_charsets(&mut w, &primary_cursor);
            w.raw(b"\x1b[?1049h");
            w.raw(&aw.out);
            w.pen = aw.pen;
            w.link = aw.link;
            self.kitty_stack_pushes(&mut w, true);
            self.epilogue(&mut w, &alt_cursor, &alt_saved, true);
        } else {
            let (cursor, saved) = {
                let grid = self.term.grid();
                let hist = to_i32(grid.history_size());
                let end = to_i32(rows);
                let marks = self.row_marks(Screen::Primary, -hist, end);
                paint_rows(
                    &mut w,
                    &ScreenRows {
                        grid,
                        first: -hist,
                        end,
                        marks,
                    },
                );
                flag_last_row_wrap(&mut w, grid, rows);
                (
                    CursorInfo::of(&grid.cursor, grid),
                    CursorInfo::of(&grid.saved_cursor, grid),
                )
            };
            self.epilogue(&mut w, &cursor, &saved, false);
        }
        // Last: an OSC 133 `A` of the image would end what is running.
        w.raw(&self.st.status.replay());
        w.out
    }

    /// Prints the primary screen while the alternate one is active: the core only reaches the
    /// hidden grid by swapping, and entering the alternate screen again clears it, so the
    /// active (alternate) grid is parked in a placeholder while the primary is read. The swap
    /// back runs the core's "enter" path, which sets the primary's saved cursor to its cursor
    /// (it does so on every entry, so that is what a hidden primary holds) and clears the
    /// placeholder; the parked grid then replaces the placeholder and the state is as before.
    fn paint_hidden_primary(&mut self, w: &mut Writer) -> (CursorInfo, CursorInfo) {
        let rows = self.term.screen_lines();
        let cols = self.term.columns();
        let parked = std::mem::replace(self.term.grid_mut(), Grid::new(rows, cols, 0));
        self.term.swap_alt();
        let (cursor, saved) = {
            let grid = self.term.grid();
            let hist = to_i32(grid.history_size());
            let end = to_i32(rows);
            // The tracker of a primary that was resized while hidden is rebuilt only when it
            // returns: its marks cannot be placed.
            let usable = !self.st.alt_resized && self.st.tracker.len() == grid.total_lines();
            let marks = if usable {
                self.row_marks(Screen::Primary, -hist, end)
            } else {
                vec![Vec::new(); usize::try_from(hist + end).unwrap_or(0)]
            };
            paint_rows(
                w,
                &ScreenRows {
                    grid,
                    first: -hist,
                    end,
                    marks,
                },
            );
            flag_last_row_wrap(w, grid, rows);
            (
                CursorInfo::of(&grid.cursor, grid),
                CursorInfo::of(&grid.saved_cursor, grid),
            )
        };
        self.term.swap_alt();
        *self.term.grid_mut() = parked;
        debug_assert!(self.term.mode().contains(TermMode::ALT_SCREEN));
        (cursor, saved)
    }

    fn kitty_stack_pushes(&self, w: &mut Writer, alt: bool) {
        for &flags in self.st.modes.kitty_stack(alt) {
            w.csi(format_args!(">{flags}u"));
        }
    }

    /// Everything after the rows: tab stops, region, modes, the saved and the real cursor.
    fn epilogue(&mut self, w: &mut Writer, cursor: &CursorInfo, saved: &CursorInfo, alt: bool) {
        let rows = self.term.screen_lines();
        let cols = self.term.columns();
        let mode = *self.term.mode();
        if !alt {
            self.kitty_stack_pushes(w, false);
        }
        w.reset_pen();
        w.set_link(None);

        // Tab stops.
        let stops = self.tab_stops();
        if stops != default_tab_stops(cols) {
            w.raw(b"\x1b[3g");
            for c in &stops {
                w.csi(format_args!("{}G", c + 1));
                w.raw(b"\x1bH");
            }
        }

        // The saved cursor (DECSC), unless it is what a fresh engine holds.
        if saved.row != 0
            || saved.col != 0
            || saved.wrap
            || saved.pen != Pen::default_pen()
            || saved.charsets != [StandardCharset::Ascii; 4]
            || saved.link.is_some()
        {
            place_cursor(w, saved, 0, true);
            self.set_charsets(w, saved);
            w.raw(b"\x1b7");
        }

        // Scroll region (homes the cursor), then origin mode (homes it again).
        let (top, bottom) = self.st.region;
        if (top, bottom) == (rows, rows) {
            // The degenerate region the core keeps for a top margin below the screen.
            w.csi(format_args!("{};{}r", rows + 1, rows + 2));
        } else if (top, bottom) != (0, rows) {
            // The core clamps a bottom margin below the screen; the margin is only valid
            // while it lies below the top one, so a region that reaches the last row asks
            // for one more.
            let bottom_param = if bottom == rows { rows + 1 } else { bottom };
            w.csi(format_args!("{};{}r", top + 1, bottom_param));
        }
        let origin = mode.contains(TermMode::ORIGIN);
        if origin {
            w.raw(b"\x1b[?6h");
        }
        let base = if origin { top } else { 0 };

        self.emit_modes(w, mode);
        self.emit_metadata(w);
        // A command that runs while marks are off has no mark to carry its state.
        if !self.st.marks_enabled {
            if self.st.output_started {
                w.mark(PromptMarkKind::OutputStart);
            } else if self.st.cmd_start.is_some() {
                w.mark(PromptMarkKind::CommandStart);
            }
        }

        // The cursor itself, last: nothing after it moves it or clears a pending wrap.
        place_cursor(w, cursor, base, true);
        self.set_charsets(w, cursor);
        if self.st.modes.sync {
            w.raw(b"\x1b[?2026h");
        }
    }

    /// Designates G0..G3 and selects the active set.
    fn set_charsets(&self, w: &mut Writer, c: &CursorInfo) {
        use alacritty_terminal::vte::ansi::CharsetIndex as I;
        for (i, set) in c.charsets.iter().enumerate() {
            let intermediate = b"()*+"[i];
            let final_byte = match set {
                StandardCharset::Ascii => b'B',
                StandardCharset::SpecialCharacterAndLineDrawing => b'0',
            };
            w.raw(&[0x1b, intermediate, final_byte]);
        }
        match self.st.active_charset {
            I::G0 => w.raw(b"\x0f"),
            I::G1 => w.raw(b"\x0e"),
            I::G2 => w.raw(b"\x1bn"),
            I::G3 => w.raw(b"\x1bo"),
        }
    }

    fn emit_modes(&self, w: &mut Writer, mode: TermMode) {
        let set = |w: &mut Writer, on: bool, n: u16| {
            w.csi(format_args!("?{n}{}", if on { 'h' } else { 'l' }));
        };
        let m = &self.st.modes;
        set(w, mode.contains(TermMode::APP_CURSOR), 1);
        w.raw(if mode.contains(TermMode::APP_KEYPAD) {
            b"\x1b="
        } else {
            b"\x1b>"
        });
        if m.x10_mouse {
            set(w, true, 9);
        } else {
            set(w, mode.contains(TermMode::MOUSE_REPORT_CLICK), 1000);
            set(w, mode.contains(TermMode::MOUSE_DRAG), 1002);
            set(w, mode.contains(TermMode::MOUSE_MOTION), 1003);
        }
        set(w, mode.contains(TermMode::UTF8_MOUSE), 1005);
        set(w, mode.contains(TermMode::SGR_MOUSE), 1006);
        if m.sgr_pixels {
            set(w, true, 1016);
        }
        set(w, mode.contains(TermMode::BRACKETED_PASTE), 2004);
        set(w, mode.contains(TermMode::FOCUS_IN_OUT), 1004);
        set(w, mode.contains(TermMode::ALTERNATE_SCROLL), 1007);
        set(w, mode.contains(TermMode::LINE_WRAP), 7);
        w.csi(format_args!(
            "20{}",
            if mode.contains(TermMode::LINE_FEED_NEW_LINE) {
                'h'
            } else {
                'l'
            }
        ));
        w.csi(format_args!(
            "4{}",
            if mode.contains(TermMode::INSERT) {
                'h'
            } else {
                'l'
            }
        ));
        set(w, m.reverse_video, 5);
        set(w, m.sixel_display, 80);
        set(w, mode.contains(TermMode::SHOW_CURSOR), 25);
        if m.modify_other_keys != 0 {
            w.csi(format_args!(">4;{}m", m.modify_other_keys));
        }
        // Cursor shape and blink.
        let style = self.term.cursor_style();
        if self.st.cursor_style_set {
            let base = match style.shape {
                CoreShape::Block | CoreShape::HollowBlock | CoreShape::Hidden => 1,
                CoreShape::Underline => 3,
                CoreShape::Beam => 5,
            };
            let ps = if style.blinking { base } else { base + 1 };
            w.csi(format_args!("{ps} q"));
            // `DECSCUSR` sets the blink from its parameter; mode 12 may have changed it since.
            if self.st.cursor_blink != Some(style.blinking) {
                set(w, self.st.cursor_blink.unwrap_or(false), 12);
            }
        } else if self.st.cursor_blink == Some(true) {
            set(w, true, 12);
        }
    }

    fn emit_metadata(&self, w: &mut Writer) {
        if let Some(title) = &self.title {
            w.osc(format_args!("2;{title}"));
        }
        let colors = self.term.colors();
        for index in 0..COLOR_SLOTS.min(259) {
            if let Some(c) = colors[index] {
                let (r, g, b) = (c.r, c.g, c.b);
                match index {
                    0..=255 => w.osc(format_args!("4;{index};rgb:{r:02x}/{g:02x}/{b:02x}")),
                    256 => w.osc(format_args!("10;rgb:{r:02x}/{g:02x}/{b:02x}")),
                    257 => w.osc(format_args!("11;rgb:{r:02x}/{g:02x}/{b:02x}")),
                    _ => w.osc(format_args!("12;rgb:{r:02x}/{g:02x}/{b:02x}")),
                }
            }
        }
        if let Some((host, path)) = &self.cwd {
            let url = cwd_url(host.as_deref(), path);
            if url.len() <= crate::preparse::CWD_MAX {
                w.out.extend_from_slice(b"\x1b]7;");
                w.out.extend_from_slice(url.as_bytes());
                w.out.extend_from_slice(b"\x1b\\");
            }
        }
    }
}

/// Moves the cursor to `cursor`'s place and gives it its pen and link. With `anchor`, a
/// cursor that waits to wrap is reproduced by reprinting the last cell of its row (the cell
/// keeps its content: it is written with its own attributes).
fn place_cursor(w: &mut Writer, cursor: &CursorInfo, base: usize, anchor: bool) {
    let row = cursor.row.saturating_sub(base);
    if anchor && cursor.wrap {
        if let Some((at, cell)) = &cursor.anchor {
            w.cup(row, *at);
            w.paint_cell(cell);
        }
    } else {
        w.cup(row, cursor.col);
    }
    w.set_pen(&cursor.pen);
    w.set_link(cursor.link.as_ref());
}

/// `file://host/path` with the path percent-encoded (the inverse of `parse_file_url`).
fn cwd_url(host: Option<&str>, path: &str) -> String {
    use std::fmt::Write as _;
    let mut url = String::from("file://");
    url.push_str(host.unwrap_or(""));
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'.' | b'_' | b'~') {
            url.push(char::from(b));
        } else {
            let _ = write!(url, "%{b:02X}");
        }
    }
    url
}
