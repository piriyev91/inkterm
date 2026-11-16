//! Anchor conversion across reflow (SPEC 5.3 "Reflow").
//!
//! Before a column change every anchor is converted to (logical line ordinal, cell offset in
//! the logical line), where a logical line is a run of soft-wrapped rows; afterwards it is
//! converted back.
//!
//! The core's reflow is not perfectly structure-preserving: it can drop or add rows at the top
//! of history or below the cursor, clamp the cursor, and occasionally merge two logical lines
//! through a stale wrap flag. So the logical lines before and after are aligned by content
//! (a hash of each line's text without trailing blanks): the longest matching prefix and the
//! longest matching suffix map one to one; in between, lines whose hash is unique on both
//! sides are matched in order (patience alignment). Anchors on any other line are dropped
//! (SPEC 12 risk 12: conservative drop on any inconsistency).

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use alacritty_terminal::Grid;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Flags};

/// Anchor position independent of the column count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LogicalPos {
    /// Logical line, counted from the oldest row.
    pub(crate) ordinal: usize,
    /// Cell offset inside the logical line (leading wide-char spacers not counted).
    pub(crate) offset: usize,
}

/// Anchors in logical form plus the line signatures needed to restore them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SavedAnchors {
    hashes: Vec<u64>,
    pub(crate) positions: Vec<Option<LogicalPos>>,
}

fn line_of(grid: &Grid<Cell>, index: usize) -> Line {
    let hist = i64::try_from(grid.history_size()).unwrap_or(0);
    let index = i64::try_from(index).unwrap_or(i64::MAX);
    Line(i32::try_from(index - hist).unwrap_or(i32::MAX))
}

/// Per row (logical ordinal, offset base) and per logical line a content hash.
struct Layout {
    rows: Vec<(usize, usize)>,
    hashes: Vec<u64>,
}

fn layout(grid: &Grid<Cell>) -> Layout {
    let total = grid.total_lines();
    let cols = grid.columns();
    let mut rows = Vec::with_capacity(total);
    let mut hashes = Vec::new();
    let mut hasher = DefaultHasher::new();
    let mut blanks = 0_usize;
    let mut base = 0;
    let mut wrapped_before = false;
    for index in 0..total {
        if index > 0 && !wrapped_before {
            hashes.push(hasher.finish());
            hasher = DefaultHasher::new();
            blanks = 0;
            base = 0;
        }
        rows.push((hashes.len(), base));
        let row = &grid[line_of(grid, index)];
        let last = &row[Column(cols - 1)];
        wrapped_before = last.flags.contains(Flags::WRAPLINE);
        let usable = if last.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER) {
            cols - 1
        } else {
            cols
        };
        for cell in &row[..Column(usable)] {
            if cell.c == ' ' && cell.extra.is_none() {
                blanks += 1;
            } else {
                for _ in 0..blanks {
                    ' '.hash(&mut hasher);
                }
                blanks = 0;
                cell.c.hash(&mut hasher);
            }
        }
        base += usable;
    }
    if total > 0 {
        hashes.push(hasher.finish());
    }
    Layout { rows, hashes }
}

/// Converts (row index from the oldest row, column) anchors to logical form.
pub(crate) fn save(grid: &Grid<Cell>, anchors: &[(usize, usize)]) -> SavedAnchors {
    if anchors.is_empty() {
        return SavedAnchors::default();
    }
    let layout = layout(grid);
    let positions = anchors
        .iter()
        .map(|&(index, col)| {
            layout.rows.get(index).map(|&(ordinal, base)| LogicalPos {
                ordinal,
                offset: base + col,
            })
        })
        .collect();
    SavedAnchors {
        hashes: layout.hashes,
        positions,
    }
}

/// Lines unique on both sides, matched in increasing order on both sides (before -> after).
fn middle_matches(before: &[u64], after: &[u64]) -> HashMap<usize, usize> {
    let mut count: HashMap<u64, (usize, usize, usize, usize)> = HashMap::new();
    for (i, h) in before.iter().enumerate() {
        let e = count.entry(*h).or_insert((0, 0, 0, 0));
        e.0 += 1;
        e.2 = i;
    }
    for (j, h) in after.iter().enumerate() {
        let e = count.entry(*h).or_insert((0, 0, 0, 0));
        e.1 += 1;
        e.3 = j;
    }
    let mut pairs: Vec<(usize, usize)> = count
        .values()
        .filter(|e| e.0 == 1 && e.1 == 1)
        .map(|e| (e.2, e.3))
        .collect();
    pairs.sort_unstable();
    // Keep an increasing chain in `after` (crossing pairs are dropped: conservative).
    let mut out = HashMap::new();
    let mut last: Option<usize> = None;
    for (i, j) in pairs {
        if last.is_none_or(|l| j > l) {
            out.insert(i, j);
            last = Some(j);
        }
    }
    out
}

/// Converts saved anchors back to (row index, column) after a reflow; `None` for anchors
/// whose line could not be matched or whose offset no longer exists.
pub(crate) fn restore(grid: &Grid<Cell>, saved: &SavedAnchors) -> Vec<Option<(usize, usize)>> {
    if saved.positions.is_empty() {
        return Vec::new();
    }
    let layout = layout(grid);
    let (before, after) = (&saved.hashes, &layout.hashes);
    let prefix = before.iter().zip(after).take_while(|(a, b)| a == b).count();
    let max_suffix = before.len().min(after.len()) - prefix;
    let suffix = before
        .iter()
        .rev()
        .zip(after.iter().rev())
        .take(max_suffix)
        .take_while(|(a, b)| a == b)
        .count();
    let middle = middle_matches(
        &before[prefix..before.len() - suffix],
        &after[prefix..after.len() - suffix],
    );
    let map = |ordinal: usize| -> Option<usize> {
        if ordinal < prefix {
            Some(ordinal)
        } else if ordinal >= before.len() - suffix {
            Some(ordinal + after.len() - before.len())
        } else {
            middle.get(&(ordinal - prefix)).map(|&a| a + prefix)
        }
    };
    let cols = grid.columns();
    saved
        .positions
        .iter()
        .map(|pos| {
            let pos = (*pos)?;
            let target = map(pos.ordinal)?;
            let mut index = layout
                .rows
                .partition_point(|&(ordinal, _)| ordinal < target);
            while index < layout.rows.len() && layout.rows[index].0 == target {
                let base = layout.rows[index].1;
                let end = layout
                    .rows
                    .get(index + 1)
                    .filter(|r| r.0 == target)
                    .map_or(base + cols, |r| r.1);
                if pos.offset < end {
                    return (pos.offset >= base).then_some((index, pos.offset - base));
                }
                index += 1;
            }
            None
        })
        .collect()
}
