//! Line identity property test (SPEC 5.3; suites T-SEED / T-PRE): random streams with unique
//! line tags, random resizes of all three kinds, full and non-full history. The ids recovered
//! from the tags must match the tracked ids; ids are unique and never reused; across a
//! reflow every anchor (prompt mark) still points at its tagged line; and the ink seed basis
//! `hash(line id, column, codepoint)` of an unchanged cell never changes without a reflow.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::hash::{Hash, Hasher};
use std::time::Instant;

use proptest::prelude::*;

use crate::engine::Engine;
use crate::{TermSize, TerminalConfig};

#[derive(Debug, Clone)]
enum Op {
    /// A tagged line with `pad` filler cells (wraps when longer than the width).
    Line { pad: usize },
    /// Rows only.
    Rows(u16),
    /// Columns only (reflow).
    Cols(u16),
    /// Both.
    Both(u16, u16),
    /// Cursor up `n` rows (so later resizes see the cursor away from the last row).
    Up(u16),
    /// Clear screen (ED 2): pushes the used part of the screen into history.
    Clear,
    /// Clear history (ED 3).
    ClearHistory,
    /// Plain lines without tags.
    Filler(u8),
    /// Enter (`true`) or leave the alternate screen (1049); resizes while it is active hit
    /// the hidden primary grid.
    Alt(bool),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        8 => (0_usize..60).prop_map(|pad| Op::Line { pad }),
        2 => (2_u16..14).prop_map(Op::Rows),
        1 => (6_u16..40).prop_map(Op::Cols),
        1 => ((2_u16..14), (6_u16..40)).prop_map(|(r, c)| Op::Both(r, c)),
        2 => (1_u16..6).prop_map(Op::Up),
        1 => Just(Op::Clear),
        1 => Just(Op::ClearHistory),
        2 => (1_u8..4).prop_map(Op::Filler),
        2 => any::<bool>().prop_map(Op::Alt),
    ]
}

fn tag_of(text: &str) -> Option<u32> {
    let rest = text.strip_prefix('L')?;
    let digits = rest.get(..5)?;
    digits.parse().ok()
}

fn seed(id: u64, col: usize, ch: char) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (id, col, ch).hash(&mut h);
    h.finish()
}

struct Model {
    engine: Engine,
    next_tag: u32,
    /// Tag -> id of the row the tag was written on (valid until a reflow).
    tag_ids: HashMap<u32, u64>,
    /// Ids that existed and were retired.
    retired: HashSet<u64>,
    live: HashSet<u64>,
    /// Tag rows' text before the last op (for the seed check).
    rows_before: HashMap<u32, (u64, String)>,
    /// Tagged logical lines' text before the last op.
    lines_before: HashMap<u32, String>,
    /// The alternate screen is active.
    alt: bool,
    /// A width change happened while the alternate screen was active.
    alt_reflowed: bool,
    /// Mark tags when the alternate screen was entered.
    alt_marks: Vec<u32>,
}

impl Model {
    fn new(rows: u16, cols: u16, scrollback: usize) -> Self {
        let config = TerminalConfig {
            scrollback,
            ..TerminalConfig::default()
        };
        let engine = Engine::new(TermSize::new(rows, cols), config);
        let mut m = Self {
            engine,
            next_tag: 0,
            tag_ids: HashMap::new(),
            retired: HashSet::new(),
            live: HashSet::new(),
            rows_before: HashMap::new(),
            lines_before: HashMap::new(),
            alt: false,
            alt_reflowed: false,
            alt_marks: Vec::new(),
        };
        m.live = m.engine.primary_rows().iter().map(|r| r.0).collect();
        m
    }

    fn feed(&mut self, bytes: &[u8]) {
        let mut out = Vec::new();
        self.engine.advance(bytes, Instant::now(), &mut out);
    }

    fn cursor_row_id(&self) -> u64 {
        let rows = self.engine.primary_rows();
        let term = self.engine.term();
        let grid = term.grid();
        let hist = alacritty_terminal::grid::Dimensions::history_size(grid);
        let index = hist + usize::try_from(grid.cursor.point.line.0).unwrap_or(0);
        rows[index].0
    }

    fn apply(&mut self, op: &Op) -> Result<(), TestCaseError> {
        let cols_now = self.size().cols;
        let width_change = match *op {
            Op::Cols(c) | Op::Both(_, c) => c != cols_now,
            _ => false,
        };
        if self.alt {
            // The primary grid is hidden: only resizes and leaving matter for it.
            match *op {
                Op::Alt(false) => {
                    self.feed(b"\x1b[?1049l");
                    self.alt = false;
                    let reflow = std::mem::take(&mut self.alt_reflowed);
                    let before = std::mem::take(&mut self.alt_marks);
                    return self.check(reflow, &before);
                }
                Op::Rows(_) | Op::Cols(_) | Op::Both(..) => {
                    self.alt_reflowed |= width_change;
                    self.resize_for(op);
                }
                Op::Line { pad } => self.feed(format!("alt{}\r\n", ".".repeat(pad)).as_bytes()),
                Op::Up(n) => self.feed(format!("\x1b[{n}A").as_bytes()),
                _ => {}
            }
            return Ok(());
        }
        if let Op::Alt(true) = *op {
            self.alt_marks = self.mark_tags();
            self.feed(b"\x1b[?1049h");
            self.alt = true;
            return Ok(());
        }
        let reflow = width_change;
        let marks_before: Vec<u32> = if reflow { self.mark_tags() } else { Vec::new() };
        match *op {
            Op::Alt(_) => {}
            Op::Line { pad } => {
                let tag = self.next_tag;
                self.next_tag += 1;
                // The prompt mark is the anchor checked across reflow.
                self.feed(b"\r\x1b]133;A\x07");
                let id = self.cursor_row_id();
                self.tag_ids.retain(|_, v| *v != id);
                self.tag_ids.insert(tag, id);
                let line = format!("L{tag:05}{}\r\n", ".".repeat(pad));
                self.feed(line.as_bytes());
            }
            Op::Rows(_) | Op::Cols(_) | Op::Both(..) => self.resize_for(op),
            Op::Up(n) => self.feed(format!("\x1b[{n}A").as_bytes()),
            Op::Clear => self.feed(b"\x1b[2J"),
            Op::ClearHistory => self.feed(b"\x1b[3J"),
            Op::Filler(n) => {
                for _ in 0..n {
                    self.feed(b"..filler..\r\n");
                }
            }
        }
        self.check(reflow, &marks_before)
    }

    fn resize_for(&mut self, op: &Op) {
        let size = self.size();
        let size = match *op {
            Op::Rows(rows) => TermSize { rows, ..size },
            Op::Cols(cols) => TermSize { cols, ..size },
            Op::Both(rows, cols) => TermSize { rows, cols, ..size },
            _ => size,
        };
        self.engine.resize(size);
    }

    fn size(&self) -> TermSize {
        let term = self.engine.term();
        let rows =
            u16::try_from(alacritty_terminal::grid::Dimensions::screen_lines(term)).unwrap_or(1);
        let cols = u16::try_from(alacritty_terminal::grid::Dimensions::columns(term)).unwrap_or(1);
        TermSize::new(rows, cols)
    }

    /// Tags under the prompt marks, in mark order.
    fn mark_tags(&self) -> Vec<u32> {
        let rows = self.engine.primary_rows();
        self.engine
            .mark_positions()
            .iter()
            .filter_map(|&(index, col)| {
                // A mark can sit inside a logical line (written on a continuation row).
                let row = rows.get(index)?;
                let mut text: String = row.1.chars().skip(col).collect();
                if row.2
                    && let Some(next) = rows.get(index + 1)
                {
                    text.push_str(&next.1);
                }
                tag_of(&text)
            })
            .collect()
    }

    fn check(&mut self, reflow: bool, marks_before: &[u32]) -> Result<(), TestCaseError> {
        let rows = self.engine.primary_rows();
        let total = rows.len();
        prop_assert_eq!(
            total,
            alacritty_terminal::grid::Dimensions::total_lines(self.engine.term()),
            "tracker length"
        );

        // Unique ids, never reused.
        let ids: HashSet<u64> = rows.iter().map(|r| r.0).collect();
        prop_assert_eq!(ids.len(), total, "ids are unique");
        for id in &ids {
            prop_assert!(!self.retired.contains(id), "id {} reused", id);
        }
        for id in self.live.difference(&ids) {
            self.retired.insert(*id);
        }
        self.live = ids;

        // Logical line starts showing a tag, with the whole logical line's text.
        let mut tag_rows: HashMap<u32, (u64, String)> = HashMap::new();
        let mut tag_lines: HashMap<u32, String> = HashMap::new();
        for (i, (id, text, _)) in rows.iter().enumerate() {
            let starts_logical = i == 0 || !rows[i - 1].2;
            if let (true, Some(tag)) = (starts_logical, tag_of(text)) {
                tag_rows.insert(tag, (*id, text.clone()));
                let mut full = String::new();
                let mut k = i;
                loop {
                    let width = usize::from(self.size().cols);
                    let _ = write!(full, "{:<width$}", rows[k].1);
                    if !rows[k].2 || k + 1 >= rows.len() {
                        break;
                    }
                    k += 1;
                }
                tag_lines.insert(tag, full.trim_end().to_owned());
            }
        }

        if reflow {
            // Anchors survive reflow: every surviving mark points at a tagged line, in order,
            // and they are a subsequence of the marks before.
            let after = self.mark_tags();
            let mut it = marks_before.iter();
            for tag in &after {
                prop_assert!(
                    it.any(|t| t == tag),
                    "mark order/subsequence broken: {:?} -> {:?}",
                    marks_before,
                    after
                );
            }
            // A mark may only be dropped when the core changed its line's content.
            for (tag, line) in &tag_lines {
                if marks_before.contains(tag) && self.lines_before.get(tag) == Some(line) {
                    prop_assert!(after.contains(tag), "mark of tag {} lost in reflow", tag);
                }
            }
            // Ids were renumbered: re-record them.
            self.tag_ids = tag_rows.iter().map(|(t, (id, _))| (*t, *id)).collect();
        } else {
            for (tag, (id, text)) in &tag_rows {
                if let Some(expected) = self.tag_ids.get(tag) {
                    prop_assert_eq!(id, expected, "tag {} moved to another id", tag);
                }
                // T-SEED basis: an unchanged tagged row keeps every cell seed.
                if let Some((old_id, old_text)) = self.rows_before.get(tag)
                    && old_text == text
                {
                    let a: Vec<u64> = old_text
                        .chars()
                        .enumerate()
                        .map(|(c, ch)| seed(*old_id, c, ch))
                        .collect();
                    let b: Vec<u64> = text
                        .chars()
                        .enumerate()
                        .map(|(c, ch)| seed(*id, c, ch))
                        .collect();
                    prop_assert_eq!(a, b, "seed changed for tag {}", tag);
                }
            }
        }
        self.rows_before = tag_rows;
        self.lines_before = tag_lines;
        Ok(())
    }
}

proptest! {

    #[test]
    fn line_ids_follow_rows(
        rows in 2_u16..12,
        cols in 6_u16..40,
        scrollback in prop_oneof![Just(0_usize), Just(3), Just(20), Just(10_000)],
        ops in prop::collection::vec(op(), 1..60),
    ) {
        let mut model = Model::new(rows, cols, scrollback);
        for op in &ops {
            model.apply(op)?;
        }
    }
}

/// Minimal case of `line_ids_follow_rows` (seed in proptest-regressions): the core merges the
/// tagged line into the line above it through a stale wrap flag, and the history trim then
/// evicts the head of the merged line. The mark must follow its line, not be dropped.
#[test]
fn mark_survives_reflow_when_trim_evicts_the_head_of_its_merged_line() {
    let mut m = Model::new(2, 6, 3);
    let ops = [
        Op::Cols(7),
        Op::Line { pad: 16 },
        Op::Up(1),
        Op::Cols(29),
        Op::Line { pad: 37 },
        Op::Cols(14),
    ];
    for op in &ops {
        m.apply(op).expect("replay step");
    }
    assert_eq!(m.mark_tags(), vec![1], "{:?}", m.engine.mark_positions());
}

/// Interaction pin for seed `58a9...` (proptest-regressions), not a failing-before case: a
/// tagged line on the primary grid is reflowed while the alternate screen is active, and the
/// blank rows around it repeat their hash. It passed at HEAD and pins that the whole-list
/// uniqueness rule in `middle_matches` keeps the tagged line matched.
#[test]
fn mark_survives_alternate_screen_reflow_next_to_repeated_blank_rows() {
    let mut m = Model::new(2, 6, 0);
    let ops = [
        Op::Cols(22),
        Op::Line { pad: 0 },
        Op::Rows(8),
        Op::Clear,
        Op::Line { pad: 16 },
        Op::Alt(true),
        Op::Both(9, 11),
        Op::Alt(false),
    ];
    for op in &ops {
        m.apply(op).expect("replay step");
    }
    assert_eq!(m.mark_tags(), vec![1], "{:?}", m.engine.mark_positions());
}

#[test]
fn row_only_shrink_with_cursor_above_bottom_discards_rows_below() {
    let mut m = Model::new(6, 20, 100);
    for _ in 0..3 {
        m.apply(&Op::Line { pad: 0 }).expect("line");
    }
    m.feed(b"\x1b[2;1H");
    let before = m.engine.primary_rows();
    m.engine.resize(TermSize::new(3, 20));
    let after = m.engine.primary_rows();
    // Cursor on row 1: nothing enters history, rows 3.. are discarded.
    assert_eq!(after.len(), 3);
    assert_eq!(after[..2], before[..2]);
    m.engine.resize(TermSize::new(6, 20));
    let grown = m.engine.primary_rows();
    let old: HashSet<u64> = before.iter().map(|r| r.0).collect();
    assert!(
        grown[3..].iter().all(|r| !old.contains(&r.0)),
        "fresh ids for new rows"
    );
}

#[test]
fn row_only_resize_on_the_alternate_screen_keeps_primary_ids() {
    let mut m = Model::new(6, 20, 100);
    for _ in 0..10 {
        m.apply(&Op::Line { pad: 0 }).expect("line");
    }
    m.feed(b"\x1b[3A");
    let before = m.engine.primary_rows();
    m.feed(b"\x1b[?1049h");
    m.engine.resize(TermSize::new(3, 20));
    m.engine.resize(TermSize::new(9, 20));
    m.engine.resize(TermSize::new(4, 20));
    m.feed(b"\x1b[?1049l");
    let after = m.engine.primary_rows();
    let old: HashMap<u64, String> = before.iter().map(|r| (r.0, r.1.clone())).collect();
    // Every surviving row kept its id and text (no rebuild with fresh ids).
    let kept = after.iter().filter(|r| old.get(&r.0) == Some(&r.1)).count();
    assert!(kept >= after.len() - 1, "{before:?}\n{after:?}");
}

/// Replays a `pty_stream` fuzz input (see `fuzz/fuzz_targets/pty_stream.rs`): `FF FE rows
/// cols` resizes, `FF FD` ends a feed chunk.
fn replay_pty_stream(data: &[u8]) {
    let config = TerminalConfig {
        scrollback: 200,
        ..TerminalConfig::default()
    };
    let t = crate::Terminal::headless(TermSize::new(24, 80), config);
    let mut rest = data;
    while !rest.is_empty() {
        let Some(at) = rest
            .windows(2)
            .position(|w| w[0] == 0xFF && (w[1] == 0xFE || w[1] == 0xFD))
        else {
            t.feed(rest);
            break;
        };
        t.feed(&rest[..at]);
        let marker = rest[at + 1];
        rest = &rest[at + 2..];
        if marker == 0xFE
            && let [rows, cols, tail @ ..] = rest
        {
            t.resize(TermSize::new(
                u16::from(*rows % 120),
                u16::from(*cols % 200),
            ));
            rest = tail;
        }
        let _ = t.snapshot();
    }
    let _ = t.snapshot();
}

/// Fuzz crashes (`pty_stream`): a TAB with a pending wrap wraps the line in the core (it may
/// scroll the region); the tracker missed the pushed row. The debug assertion in
/// `check_consistency` is the oracle.
#[test]
fn tab_with_pending_wrap_keeps_tracker_in_sync_fuzz_artifacts() {
    // minimized-from-a9c13d8a: "a", resize to 1x1, TAB.
    replay_pty_stream(&[0x61, 0xFF, 0xFE, 0x00, 0x00, 0x09]);
    // crash-64fe861a
    replay_pty_stream(&[
        0x61, 0x62, 0x63, 0xFF, 0xFE, 0x00, 0x00, 0x00, 0x00, 0x05, 0x20, 0x64, 0x65, 0x7F, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x09, 0x3B, 0x35, 0x72, 0x1B, 0xA1, 0xC0, 0x32,
    ]);
    // crash-6ed471a9
    replay_pty_stream(&[
        0x61, 0x24, 0x63, 0xFF, 0x7A, 0x7A, 0xFF, 0xFE, 0x7A, 0x00, 0x00, 0x00, 0x05, 0x01, 0x18,
        0x20, 0x00, 0x7A, 0x7A, 0x7A, 0x34, 0x72, 0x1B, 0x30, 0x9B, 0x5B, 0x09, 0x1B, 0xA1, 0xC0,
        0x32,
    ]);
}

/// Same at a normal width: a full bottom row, then TAB, scrolls one row into history and
/// every row keeps its id (no recovery renumbering).
#[test]
fn tab_with_pending_wrap_at_bottom_scrolls_with_ids_kept() {
    let mut m = Model::new(3, 10, 100);
    m.feed(b"one\r\ntwo\r\n0123456789");
    let before = m.engine.primary_rows();
    assert_eq!(before.len(), 3);
    m.feed(b"\t");
    let after = m.engine.primary_rows();
    assert_eq!(after.len(), 4, "{after:?}");
    let ids = |rows: &[(u64, String, bool)]| rows.iter().map(|r| r.0).collect::<Vec<_>>();
    assert_eq!(ids(&after[..3]), ids(&before), "{before:?}\n{after:?}");
    assert!(!ids(&before).contains(&after[3].0));
}
