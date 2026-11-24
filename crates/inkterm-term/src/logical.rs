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
//! sides are matched in order (patience alignment), and a line whose hash repeats takes the
//! candidate nearest to its expected position inside the gap between two matched lines.
//! Anchors on any other line are dropped (SPEC 12 risk 12: conservative drop on any
//! inconsistency).

use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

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

/// Per row (logical ordinal, offset base) and per logical line a content hash, both counted
/// from the oldest row of the grid.
struct Layout {
    rows: Vec<(usize, usize)>,
    hashes: Vec<u64>,
}

/// Hash of a logical line that lies entirely in the rows the caller evicts. It keeps the
/// ordinals of the lines after it aligned with the saved layout and is unique per ordinal, so
/// it never pairs with a saved line.
fn evicted_placeholder(ordinal: usize) -> u64 {
    let mut hasher = DefaultHasher::new();
    ("evicted", ordinal).hash(&mut hasher);
    hasher.finish()
}

/// Hash of a finished logical line: its content, or the placeholder when no row survives.
fn line_hash(hasher: &DefaultHasher, kept: bool, ordinal: usize) -> u64 {
    if kept {
        hasher.finish()
    } else {
        evicted_placeholder(ordinal)
    }
}

/// Layout of the whole grid, with the rows below `skip` (the oldest rows the caller is about to
/// evict) left out of the hashes. A logical line entirely below `skip` gets a placeholder; a
/// line cut by `skip` is hashed from its surviving rows only, so it keeps its ordinal but
/// matches no saved line (its head is gone).
fn layout(grid: &Grid<Cell>, skip: usize) -> Layout {
    let total = grid.total_lines();
    let cols = grid.columns();
    let mut rows = Vec::with_capacity(total);
    let mut hashes = Vec::new();
    let mut hasher = DefaultHasher::new();
    let mut blanks = 0_usize;
    let mut base = 0;
    let mut wrapped_before = false;
    let mut kept = false;
    for index in 0..total {
        if index > 0 && !wrapped_before {
            hashes.push(line_hash(&hasher, kept, hashes.len()));
            hasher = DefaultHasher::new();
            blanks = 0;
            base = 0;
            kept = false;
        }
        if index == skip {
            // The surviving part of a line cut by `skip` counts its offsets from its first row.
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
        if index >= skip {
            kept = true;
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
        }
        base += usable;
    }
    if total > 0 {
        hashes.push(line_hash(&hasher, kept, hashes.len()));
    }
    Layout { rows, hashes }
}

/// Converts (row index from the oldest row, column) anchors to logical form.
pub(crate) fn save(grid: &Grid<Cell>, anchors: &[(usize, usize)]) -> SavedAnchors {
    if anchors.is_empty() {
        return SavedAnchors::default();
    }
    let layout = layout(grid, 0);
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

/// Pairs (before -> after) of equal lines inside `middle` (a span of before and after indices),
/// increasing on both sides. The returned indices are relative to the span start.
///
/// Lines unique on both sides are paired first, keeping an increasing chain (crossing pairs
/// are dropped). Then, inside each gap between two paired lines, every unpaired line takes the
/// candidate equal line nearest to its expected position: the position shifted from the nearest
/// paired line below it (or above it, or the same index when the gap has no pair at all). A
/// candidate is only ever taken from the open gap, so pairs stay in order and never cross.
///
/// Uniqueness is decided on the whole lists, not inside the span: a hash that repeats outside
/// the span (e.g. blank rows around the changed lines) is not a reliable anchor inside it.
fn middle_matches(
    before: &[u64],
    after: &[u64],
    middle: &(Range<usize>, Range<usize>),
) -> BTreeMap<usize, usize> {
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
    let (before, after) = (&before[middle.0.clone()], &after[middle.1.clone()]);
    let mut pairs: Vec<(usize, usize)> = count
        .values()
        .filter(|e| e.0 == 1 && e.1 == 1)
        .map(|e| (e.2, e.3))
        .filter(|(i, j)| middle.0.contains(i) && middle.1.contains(j))
        .map(|(i, j)| (i - middle.0.start, j - middle.1.start))
        .collect();
    pairs.sort_unstable();
    let mut out = BTreeMap::new();
    let mut last: Option<usize> = None;
    for (i, j) in pairs {
        if last.is_none_or(|l| j > l) {
            out.insert(i, j);
            last = Some(j);
        }
    }

    // Equal lines on the after side, by hash, in increasing order.
    let mut positions: HashMap<u64, Vec<usize>> = HashMap::new();
    for (j, h) in after.iter().enumerate() {
        positions.entry(*h).or_default().push(j);
    }
    for (i, h) in before.iter().enumerate() {
        if out.contains_key(&i) {
            continue;
        }
        let Some(candidates) = positions.get(h) else {
            continue;
        };
        // Nearest paired lines around `i` (no pair inside the gap, so the window is free).
        let lower = out.range(..i).next_back().map(|(&bi, &aj)| (bi, aj));
        let upper = out.range(i..).next().map(|(&bi, &aj)| (bi, aj));
        let expected = match (lower, upper) {
            (Some((bi, aj)), _) => aj + (i - bi),
            (None, Some((bi, aj))) => aj.saturating_sub(bi - i),
            (None, None) => i,
        };
        let start = lower.map_or(0, |(_, aj)| candidates.partition_point(|&j| j <= aj));
        let end = upper.map_or(candidates.len(), |(_, aj)| {
            candidates.partition_point(|&j| j < aj)
        });
        let window = &candidates[start..end];
        let next = window.partition_point(|&j| j < expected);
        let nearest = [next.checked_sub(1), Some(next)]
            .into_iter()
            .flatten()
            .filter_map(|k| window.get(k).copied())
            .min_by_key(|&j| j.abs_diff(expected));
        if let Some(j) = nearest {
            out.insert(i, j);
        }
    }
    out
}

/// Converts saved anchors back to (row index, column) after a reflow; `None` for anchors
/// whose line could not be matched or whose offset no longer exists.
///
/// `evicted` is the number of oldest rows the caller removes from history right after the
/// restore (history trimming). The alignment keeps the full ordinal sequence (evicted lines
/// become placeholders, see `layout`), so before and after stay aligned even when identical
/// lines sit at the eviction boundary. Anchors on an evicted row are dropped; the returned row
/// indices address the grid as it is before the trim.
///
/// Known heuristics: a mark in the surviving tail of a wrapped line whose head was evicted gets
/// a different hash, so it is dropped (conservative). A repeated line is paired by nearest
/// position inside its gap, so a mark on a repeated line can attach to a wrong duplicate; the
/// order is kept and pairs never cross.
pub(crate) fn restore(
    grid: &Grid<Cell>,
    saved: &SavedAnchors,
    evicted: usize,
) -> Vec<Option<(usize, usize)>> {
    if saved.positions.is_empty() {
        return Vec::new();
    }
    let layout = layout(grid, evicted);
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
        before,
        after,
        &(prefix..before.len() - suffix, prefix..after.len() - suffix),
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
            // Evicted rows are never a target, even when their line continues below `evicted`.
            let mut index = layout
                .rows
                .partition_point(|&(ordinal, _)| ordinal < target)
                .max(evicted);
            while index < layout.rows.len() && layout.rows[index].0 == target {
                let base = layout.rows[index].1;
                let end = layout
                    .rows
                    .get(index + 1)
                    .filter(|r| r.0 == target)
                    .map_or(base + cols, |r| r.1);
                if pos.offset < end {
                    return (pos.offset >= base && index >= evicted)
                        .then_some((index, pos.offset - base));
                }
                index += 1;
            }
            None
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::Grid;
    use alacritty_terminal::index::{Column, Line};
    use alacritty_terminal::term::cell::Cell;

    use super::{middle_matches, restore, save};

    /// Grid of one row per text, no history and no soft wraps.
    fn grid(rows: &[&str]) -> Grid<Cell> {
        let mut grid = Grid::<Cell>::new(rows.len(), 4, 0);
        for (i, text) in rows.iter().enumerate() {
            for (c, ch) in text.chars().enumerate() {
                grid[Line(i32::try_from(i).unwrap())][Column(c)].c = ch;
            }
        }
        grid
    }

    /// The oldest row is evicted after the restore. The mark on that row must not follow its
    /// identical twin on the surviving row, and the surviving mark keeps its row.
    #[test]
    fn evicted_row_does_not_anchor_on_an_identical_surviving_row() {
        let saved = save(&grid(&["x", "x", "y"]), &[(0, 0), (1, 0)]);
        assert_eq!(
            restore(&grid(&["x", "x", "y"]), &saved, 1),
            vec![None, Some((1, 0))]
        );
    }

    /// Same at the eviction boundary with repeated blank rows.
    #[test]
    fn evicted_blank_row_does_not_anchor_on_an_identical_surviving_row() {
        let saved = save(&grid(&["", "", "y"]), &[(0, 0), (1, 0)]);
        assert_eq!(
            restore(&grid(&["", "", "y"]), &saved, 1),
            vec![None, Some((1, 0))]
        );
    }

    const X: u64 = 1;
    const Q: u64 = 2;
    const C: u64 = 10;
    const D: u64 = 11;
    const E: u64 = 12;

    /// Duplicates take the nearest equal line by position, measured from the paired lines
    /// around them; the unpaired duplicate in the second gap maps to the nearest candidate too.
    #[test]
    fn duplicate_hashes_match_the_nearest_candidate_in_their_gap() {
        // Unique pairs: C (0 -> 0), D (2 -> 3), E (4 -> 6).
        let before = [C, X, D, X, E];
        let after = [C, X, X, D, X, X, E];
        let got = middle_matches(&before, &after, &(0..before.len(), 0..after.len()));
        // Gap 1 (before 1, after window 1..3): expected 1, nearest is 1 (not the far 2).
        // Gap 2 (before 3, after window 4..6): expected 4, nearest is 4 (not the far 5).
        assert_eq!(got.get(&1), Some(&1));
        assert_eq!(got.get(&3), Some(&4));
        assert_eq!(got.len(), 5);
    }

    /// A duplicate never pairs outside its gap, so pairs keep their order and do not cross.
    #[test]
    fn duplicate_hashes_keep_order_and_never_cross_a_pair() {
        // Unique pair: C (1 -> 2). Before 0 (X) may use after 0 or 1, before 2 (X) lies past C
        // and has no candidate after C in the after list.
        let before = [X, C, X];
        let after = [X, X, C];
        let got = middle_matches(&before, &after, &(0..before.len(), 0..after.len()));
        assert_eq!(got.get(&0), Some(&1));
        assert_eq!(got.get(&1), Some(&2));
        assert_eq!(got.get(&2), None);
        let pairs: Vec<(usize, usize)> = got.iter().map(|(&i, &j)| (i, j)).collect();
        assert!(pairs.windows(2).all(|w| w[0].1 < w[1].1));
    }

    /// A hash that repeats outside the span (blank rows) is not unique inside it, so the unique
    /// line C still pairs, and the blank rows pair only after it.
    #[test]
    fn repeated_hashes_outside_the_span_do_not_anchor_inside_it() {
        const B: u64 = 20;
        let before = [B, C, B, B];
        let after = [C, B, B];
        let got = middle_matches(&before, &after, &(0..before.len(), 0..after.len()));
        assert_eq!(got.get(&1), Some(&0));
        assert_eq!(got.get(&2), Some(&1));
        assert_eq!(got.get(&3), Some(&2));
        assert_eq!(got.get(&0), None);
    }

    /// A line whose hash is absent on the other side is never paired, even inside a gap.
    #[test]
    fn lines_without_an_equal_candidate_are_not_paired() {
        let before = [C, Q, D];
        let after = [C, E, D];
        let got = middle_matches(&before, &after, &(0..before.len(), 0..after.len()));
        assert_eq!(got.get(&1), None);
        assert_eq!(got.len(), 2);
    }
}
