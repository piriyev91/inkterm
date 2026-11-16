//! Line identity and generation counters (SPEC 5.3 "Line identity").
//!
//! The core exposes neither line ids nor generations, so the handler wrapper observes every
//! operation and keeps this side structure aligned with the core's rows:
//!
//! - Primary screen: one [`RowMeta`] per row, history (oldest first) then the visible rows, so
//!   `rows.len() == history_size + screen_lines` after every handler call. Ids are allocated
//!   from a monotonic counter and move with their row: scrolling a row into history keeps its
//!   id, new rows get fresh ids, dropped rows retire theirs (never reused).
//! - Alternate screen: the id is the row index (its own id space, SPEC 5.3); only the
//!   generation is tracked.
//! - Generation: the batch stamp of the last content change of the row.

use std::collections::VecDeque;

/// Per row metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RowMeta {
    pub(crate) id: u64,
    pub(crate) generation: u64,
}

/// Line identity tracker of one pane.
#[derive(Debug)]
pub(crate) struct LineTracker {
    rows: VecDeque<RowMeta>,
    alt: Vec<u64>,
    next_id: u64,
    evicted: u64,
    stamp: u64,
}

impl LineTracker {
    pub(crate) fn new(screen_lines: usize) -> Self {
        let mut tracker = Self {
            rows: VecDeque::new(),
            alt: vec![0; screen_lines],
            next_id: 0,
            evicted: 0,
            stamp: 1,
        };
        tracker.renumber(screen_lines);
        tracker
    }

    /// Starts a new parse batch; content changes in it are stamped with a new generation.
    pub(crate) fn begin_batch(&mut self) {
        self.stamp += 1;
    }

    fn fresh(&mut self) -> RowMeta {
        let meta = RowMeta {
            id: self.next_id,
            generation: self.stamp,
        };
        self.next_id += 1;
        meta
    }

    pub(crate) fn len(&self) -> usize {
        self.rows.len()
    }

    /// Rows dropped from the old end of history so far.
    pub(crate) fn evicted(&self) -> u64 {
        self.evicted
    }

    pub(crate) fn get(&self, index: usize) -> Option<RowMeta> {
        self.rows.get(index).copied()
    }

    /// Index of the row with `id`, searching from the newest row.
    pub(crate) fn index_of(&self, id: u64) -> Option<usize> {
        self.rows.iter().rposition(|row| row.id == id)
    }

    /// `count` rows entered history: fresh rows are inserted at `index` (the end of the
    /// scrolled region, so fixed rows below it keep their ids).
    pub(crate) fn push(&mut self, count: usize, index: usize) {
        let index = index.min(self.rows.len());
        if index == self.rows.len() {
            for _ in 0..count {
                let meta = self.fresh();
                self.rows.push_back(meta);
            }
        } else {
            for _ in 0..count {
                let meta = self.fresh();
                self.rows.insert(index, meta);
            }
        }
    }

    /// Drops `count` rows from the old end of history; returns their ids.
    pub(crate) fn evict_front(&mut self, count: usize) -> Vec<u64> {
        let count = count.min(self.rows.len());
        self.evicted += count as u64;
        self.rows.drain(..count).map(|row| row.id).collect()
    }

    /// Makes the row count `total`: drops rows from the bottom (discarded below the cursor on
    /// a row-only shrink) or appends fresh rows (blank rows added on a grow).
    pub(crate) fn set_len_at_bottom(&mut self, total: usize) {
        if self.rows.len() > total {
            self.rows.truncate(total);
        }
        while self.rows.len() < total {
            let meta = self.fresh();
            self.rows.push_back(meta);
        }
    }

    /// Gives every row a fresh id (reflow, reset, or recovery from an inconsistency).
    pub(crate) fn renumber(&mut self, total: usize) {
        self.rows.clear();
        for _ in 0..total {
            let meta = self.fresh();
            self.rows.push_back(meta);
        }
    }

    pub(crate) fn touch(&mut self, index: usize) {
        let stamp = self.stamp;
        if let Some(row) = self.rows.get_mut(index) {
            row.generation = stamp;
        }
    }

    pub(crate) fn touch_range(&mut self, start: usize, end: usize) {
        let stamp = self.stamp;
        let end = end.min(self.rows.len());
        for index in start.min(end)..end {
            self.rows[index].generation = stamp;
        }
    }

    pub(crate) fn alt_generation(&self, line: usize) -> u64 {
        self.alt.get(line).copied().unwrap_or(0)
    }

    pub(crate) fn alt_resize(&mut self, lines: usize) {
        self.alt.clear();
        self.alt.resize(lines, self.stamp);
    }

    pub(crate) fn alt_touch(&mut self, line: usize) {
        if let Some(g) = self.alt.get_mut(line) {
            *g = self.stamp;
        }
    }

    pub(crate) fn alt_touch_range(&mut self, start: usize, end: usize) {
        let end = end.min(self.alt.len());
        let stamp = self.stamp;
        for g in &mut self.alt[start.min(end)..end] {
            *g = stamp;
        }
    }

    /// Ids of all rows, oldest first (tests and diagnostics).
    #[cfg(test)]
    pub(crate) fn ids(&self) -> Vec<u64> {
        self.rows.iter().map(|row| row.id).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_keeps_ids_and_adds_fresh_rows() {
        let mut t = LineTracker::new(3);
        assert_eq!(t.ids(), vec![0, 1, 2]);
        t.push(1, 3);
        assert_eq!(t.ids(), vec![0, 1, 2, 3]);
        // Region 0..2 of a 3 line screen with one line of history: insert before the fixed row.
        t.push(1, 1 + 2);
        assert_eq!(t.ids(), vec![0, 1, 2, 4, 3]);
        assert_eq!(t.evict_front(2), vec![0, 1]);
        assert_eq!(t.evicted(), 2);
        t.set_len_at_bottom(2);
        assert_eq!(t.ids(), vec![2, 4]);
        t.set_len_at_bottom(3);
        assert_eq!(t.ids(), vec![2, 4, 5]);
    }
}
