//! The letters the hunter shoots off the page (`docs/specs/visitors.md` FR-VIS-10): which ones he
//! aims at. Pure of the window; the window glue is in `win/volley.rs`, their motion in
//! `inkterm_render::visitor::hunt`. Only the picture of the letters moves, never the text.

use std::ops::RangeInclusive;

use inkterm_render::fall::splitmix64;
use inkterm_render::fall_gpu::FallItem;
use inkterm_render::visitor::hunt::{PER_SHOT, SHOTS};
use inkterm_render::wanderer::Anchor;
use inkterm_term::{CellFlags, Color, NamedColor, Snapshot};

use crate::convert;
use crate::fall::PaneGeo;
use crate::layout::tree::PaneId;

/// The letters of one shot lie within this many cells of a row.
const SPREAD: usize = 5;

/// Where a letter is in the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum State {
    /// In its cell, not hit yet.
    Waiting,
    /// Its cell is drawn blank and its glyph (a handle of the renderer) flies.
    Away(u64),
    /// Back in its cell.
    Home,
}

/// One letter of the volley.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Letter {
    pub row: usize,
    pub col: usize,
    /// The character in that cell (the letter goes home if it changes, D402).
    pub ch: char,
    /// The shot that hits it.
    pub shot: usize,
    /// The middle of its cell (window pt).
    pub at: [f64; 2],
    pub state: State,
}

/// Everything the hunter shoots at in one appearance: [`PER_SHOT`] letters for each shot.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Volley {
    pub pane: PaneId,
    pub letters: Vec<Letter>,
    /// The letters in the air in the frame drawn last.
    pub items: Vec<FallItem>,
}

impl Volley {
    pub(crate) fn new(pane: PaneId, letters: Vec<Letter>) -> Self {
        Self {
            pane,
            letters,
            items: Vec::new(),
        }
    }

    /// Enough of them for him to come: one target (three letters) is enough (D400).
    pub(crate) fn enough(&self) -> bool {
        self.letters.len() >= PER_SHOT
    }

    /// What each shot is aimed at: the middle of its letters (window pt).
    pub(crate) fn targets(&self) -> Vec<[f64; 2]> {
        self.letters
            .chunks(PER_SHOT)
            .map(|c| [0, 1].map(|k| c.iter().map(|l| l.at[k]).sum::<f64>() / c.len() as f64))
            .collect()
    }

    /// The columns of `row` whose cells are drawn blank.
    pub(crate) fn away(&self, row: usize) -> impl Iterator<Item = usize> + '_ {
        self.letters
            .iter()
            .filter(move |l| l.row == row && matches!(l.state, State::Away(_)))
            .map(|l| l.col)
    }

    /// The rows with blank cells.
    pub(crate) fn rows(&self) -> Vec<usize> {
        let mut rows: Vec<usize> = self
            .letters
            .iter()
            .filter(|l| matches!(l.state, State::Away(_)))
            .map(|l| l.row)
            .collect();
        rows.sort_unstable();
        rows.dedup();
        rows
    }
}

/// The edges of the sheet in points.
pub(crate) fn anchor(g: &PaneGeo) -> Anchor {
    let pt = |v: f32| f64::from(v / g.scale);
    Anchor {
        right: pt(g.sheet_x + g.sheet_w),
        bottom: pt(g.sheet_y + g.sheet_h),
        top: pt(g.sheet_y),
    }
}

/// Up to [`SHOTS`] targets of [`PER_SHOT`] letters in `zone` (`[x0, y0, x1, y1]`, window pt), drawn
/// at random from `seed`; different rows as long as there are any.
pub(crate) fn pick(snap: &Snapshot, geo: &PaneGeo, zone: [f64; 4], seed: u64) -> Vec<Letter> {
    pick_in(snap, geo, zone, seed, false)
}

/// Up to the same targets drawn from the whole sheet, the cursor's own cell alone left out
/// (D400: the fallback when the corner zone has too few letters).
pub(crate) fn pick_everywhere(snap: &Snapshot, geo: &PaneGeo, seed: u64) -> Vec<Letter> {
    let px = |v: f32| f64::from(v / geo.scale);
    let zone = [
        px(geo.sheet_x),
        px(geo.sheet_y),
        px(geo.sheet_x + geo.sheet_w),
        px(geo.sheet_y + geo.sheet_h),
    ];
    pick_in(snap, geo, zone, seed, true)
}

fn pick_in(
    snap: &Snapshot,
    geo: &PaneGeo,
    zone: [f64; 4],
    seed: u64,
    allow_cursor_row: bool,
) -> Vec<Letter> {
    let px = |v: f32| f64::from(v / geo.scale);
    let (w, h) = (px(geo.cell_w), px(geo.cell_h));
    if !(w > 0.0 && h > 0.0) || snap.modes.reverse_video {
        return Vec::new();
    }
    let at = |row: usize, col: usize| {
        [
            px(geo.grid_x) + (col as f64 + 0.5) * w,
            px(geo.grid_y) + (row as f64 + 0.5) * h,
        ]
    };
    let mut free: Vec<(usize, Vec<usize>)> = (0..snap.rows.min(geo.rows as usize))
        .filter(|&row| {
            (zone[1]..=zone[3]).contains(&at(row, 0)[1]) && shootable(snap, row, allow_cursor_row)
        })
        .map(|row| {
            let selected = selected(snap, row);
            let cols = (0..snap.cols.min(geo.cols as usize))
                .filter(|&col| {
                    (zone[0]..=zone[2]).contains(&at(row, col)[0])
                        && letter(snap, row, col)
                        && selected.as_ref().is_none_or(|s| !s.contains(&col))
                        && !(snap.cursor.row == Some(row) && snap.cursor.col == col)
                })
                .collect();
            (row, cols)
        })
        .collect();
    let mut dice = seed;
    let mut roll = |n: usize| {
        dice = splitmix64(dice);
        (dice % n.max(1) as u64) as usize
    };
    for i in (1..free.len()).rev() {
        free.swap(i, roll(i + 1));
    }
    let mut out = Vec::new();
    loop {
        let before = out.len();
        for (row, cols) in &mut free {
            let starts: Vec<usize> = (0..(cols.len() + 1).saturating_sub(PER_SHOT))
                .filter(|&i| cols[i + PER_SHOT - 1] - cols[i] < SPREAD)
                .collect();
            if starts.is_empty() {
                continue;
            }
            let first = starts[roll(starts.len())];
            let shot = out.len() / PER_SHOT;
            out.extend(cols.drain(first..first + PER_SHOT).map(|col| Letter {
                row: *row,
                col,
                ch: snap.cell(*row, col).map_or(' ', |c| c.ch),
                shot,
                at: at(*row, col),
                state: State::Waiting,
            }));
            if out.len() == SHOTS.len() * PER_SHOT {
                return out;
            }
        }
        if out.len() == before {
            return out;
        }
    }
}

/// Neither the cursor's row (unless the fallback allows it) nor one under an image.
pub(crate) fn shootable(snap: &Snapshot, row: usize, allow_cursor_row: bool) -> bool {
    let n = i64::try_from(row).unwrap_or(i64::MAX);
    (allow_cursor_row || snap.cursor.row != Some(row))
        && !snap.images.iter().any(|i| {
            convert::image_row(snap, i.line)
                .is_some_and(|top| (top..top + i64::from(i.rows.max(1))).contains(&n))
        })
}

pub(crate) fn selected(snap: &Snapshot, row: usize) -> Option<RangeInclusive<usize>> {
    let (first, last) =
        convert::selection_row_span(snap, snap.selection?, i64::try_from(row).ok()?)?;
    Some(first..=last)
}

/// A letter or digit alone on the paper: nothing else of its cell would stay behind.
fn letter(snap: &Snapshot, row: usize, col: usize) -> bool {
    const MORE: CellFlags = CellFlags(
        CellFlags::INVERSE.0
            | CellFlags::HIDDEN.0
            | CellFlags::UNDERLINE.0
            | CellFlags::DOUBLE_UNDERLINE.0
            | CellFlags::UNDERCURL.0
            | CellFlags::DOTTED_UNDERLINE.0
            | CellFlags::DASHED_UNDERLINE.0
            | CellFlags::STRIKEOUT.0
            | CellFlags::WIDE_CHAR.0
            | CellFlags::WIDE_CHAR_SPACER.0
            | CellFlags::LEADING_WIDE_CHAR_SPACER.0,
    );
    snap.cell(row, col).is_some_and(|c| {
        c.ch.is_alphanumeric()
            && c.bg == Color::Named(NamedColor::Background)
            && !c.flags.intersects(MORE)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkterm_term::{SelectionKind, Side, TermSize, Terminal, TerminalConfig, ViewportPoint};

    const PANE: PaneId = PaneId(3);
    /// Cells of 10 x 20 pt from the origin; the zone holds rows 1 to 6 and columns 2 to 21.
    const ZONE: [f64; 4] = [20.0, 20.0, 220.0, 140.0];

    fn geo() -> PaneGeo {
        PaneGeo {
            scale: 2.0,
            sheet_x: 0.0,
            sheet_y: 0.0,
            sheet_w: 800.0,
            sheet_h: 400.0,
            grid_x: 0.0,
            grid_y: 0.0,
            cell_w: 20.0,
            cell_h: 40.0,
            cols: 40,
            rows: 10,
        }
    }

    fn term(text: &str) -> Terminal {
        let t = Terminal::headless(TermSize::new(10, 40), TerminalConfig::default());
        t.feed(text.as_bytes());
        t
    }

    fn letters(text: &str, seed: u64) -> Vec<Letter> {
        pick(&term(text).snapshot(), &geo(), ZONE, seed)
    }

    /// Ten full rows; the cursor is on the last one.
    fn page() -> String {
        ["abcdefghij klmnopqrst uvwxyz 0123456789"; 10].join("\r\n")
    }

    #[test]
    fn volley_is_twelve_times_three_letters_of_one_row_each() {
        for seed in 0..200 {
            let v = Volley::new(PANE, letters(&page(), seed));
            assert_eq!(v.letters.len(), SHOTS.len() * PER_SHOT);
            assert!(v.enough());
            let snap = term(&page()).snapshot();
            let mut cells = std::collections::HashSet::new();
            let mut rows = std::collections::HashSet::new();
            for (shot, c) in v.letters.chunks(3).enumerate() {
                assert!(c.iter().all(|l| l.row == c[0].row && l.shot == shot));
                assert!(c[2].col - c[0].col < 5 && c[0].col < c[1].col && c[1].col < c[2].col);
                rows.insert(c[0].row);
                for l in c {
                    assert!(
                        (1..=6).contains(&l.row) && (2..=21).contains(&l.col),
                        "{l:?}"
                    );
                    assert!(snap.cell(l.row, l.col).expect("cell").ch.is_alphanumeric());
                    assert!(cells.insert((l.row, l.col)), "each letter once");
                }
            }
            assert!(rows.len() >= 6, "different rows while there are any");
            assert_eq!(v.targets().len(), SHOTS.len());
            assert!((v.targets()[0][0] - v.letters[1].at[0]).abs() < 20.0);
        }
        assert_eq!(letters(&page(), 7), letters(&page(), 7));
        assert_ne!(letters(&page(), 7), letters(&page(), 8));
    }

    #[test]
    fn volley_leaves_marked_wide_and_selected_cells_alone() {
        let none = |sgr: &str| {
            let row = format!("\x1b[{sgr}mabcdefghijklmnopqrstuvwxyz\x1b[0m\r\n");
            assert_eq!(letters(&row.repeat(8), 1), [], "SGR {sgr}");
        };
        // Reverse, hidden, underlines, strike, a background.
        for sgr in ["7", "8", "4", "4:3", "4:2", "9", "44", "48;5;200"] {
            none(sgr);
        }
        assert_eq!(
            letters(&"\x1b[1;3;31mabcdefghij\x1b[0m\r\n".repeat(8), 1).len(),
            SHOTS.len() * PER_SHOT
        );
        assert_eq!(
            letters(&"\u{4f60}\u{597d}\u{4f60}\u{597d}\u{4f60}\r\n".repeat(8), 1),
            []
        );
        assert_eq!(letters(&"--- === /// *** ---\r\n".repeat(8), 1), []);
        // DECSCNM: every cell is a dark block.
        assert_eq!(letters(&format!("{}\x1b[?5h", page()), 1), []);
        // The cursor's row.
        let up = format!("{}\x1b[4;1H", page());
        assert!((0..50).all(|s| letters(&up, s).iter().all(|l| l.row != 3)));
        // The selection.
        let t = term(&page());
        t.start_selection(
            SelectionKind::Simple,
            ViewportPoint { row: 0, col: 0 },
            Side::Left,
        );
        t.update_selection(ViewportPoint { row: 4, col: 39 }, Side::Right);
        let snap = t.snapshot();
        for seed in 0..50 {
            let l = pick(&snap, &geo(), ZONE, seed);
            assert!(!l.is_empty() && l.iter().all(|l| l.row > 4), "{l:?}");
        }
    }

    #[test]
    fn one_target_is_enough_for_the_hunter() {
        assert!(!Volley::new(PANE, letters("", 1)).enough());
        let few = letters("\r\nabcdef\r\nab cd ef\r\nx\r\n", 1);
        assert!(!few.is_empty() && few.len().is_multiple_of(3), "{few:?}");
        assert!(
            Volley::new(PANE, few).enough(),
            "one target is enough (D400)"
        );
    }

    #[test]
    fn the_whole_sheet_is_the_fallback_and_the_cursor_cell_stays() {
        // A login line above the hunter's corner and a prompt on the cursor row: the corner
        // zone has nothing, the whole sheet gives letters (D400).
        let t = term("Last login: Fri Dec 25 16:21:08 on ttys011\r\n");
        let snap = t.snapshot();
        let corner = pick(&snap, &geo(), [20.0, 220.0, 220.0, 340.0], 1);
        assert!(corner.is_empty(), "{corner:?}");
        let all = pick_everywhere(&snap, &geo(), 1);
        assert!(Volley::new(PANE, all.clone()).enough(), "{all:?}");
        assert!(all.iter().any(|l| l.row == 0), "the login line is a target");
        // On the cursor's row the other letters are targets, the cursor's own cell is not.
        let t = term("$ abcdefghij\x1b[1;4H");
        let snap = t.snapshot();
        let all = pick_everywhere(&snap, &geo(), 1);
        assert!(Volley::new(PANE, all.clone()).enough(), "{all:?}");
        assert!(
            all.iter().all(|l| !(l.row == 0 && l.col == 3)),
            "the cursor cell is never chosen: {all:?}"
        );
    }

    #[test]
    fn only_letters_that_are_away_leave_a_blank() {
        let mut v = Volley::new(PANE, letters(&page(), 5));
        assert!(v.rows().is_empty());
        v.letters[0].state = State::Away(9);
        v.letters[1].state = State::Home;
        let (row, col) = (v.letters[0].row, v.letters[0].col);
        assert_eq!(v.rows(), [row]);
        assert_eq!(v.away(row).collect::<Vec<_>>(), [col]);
    }
}
