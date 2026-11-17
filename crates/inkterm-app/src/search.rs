//! Search overlay state (FR-SEA-1, SPEC 3.9) and the conversion of line-anchored matches and
//! links to viewport marks. Free of window state so it is tested headless.

use inkterm_render::chrome::SearchPill;
use inkterm_render::content::{Mark, MarkKind};
use inkterm_term::{LineRange, SearchQuery, SearchStatus, Snapshot, ViewportPoint};

/// The open search overlay.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchUi {
    /// The query as typed.
    pub query: String,
    /// Regex instead of literal (Cmd+Option+R).
    pub regex: bool,
    /// Case-sensitive (Cmd+Option+C); otherwise case-insensitive.
    pub case_sensitive: bool,
    /// Viewport scroll when the overlay opened (Esc restores it).
    pub saved_offset: usize,
    /// The regex does not compile.
    pub invalid: bool,
}

impl SearchUi {
    /// The core query (`None` while empty).
    #[must_use]
    pub fn query(&self) -> Option<SearchQuery> {
        (!self.query.is_empty()).then(|| SearchQuery {
            pattern: self.query.clone(),
            regex: self.regex,
            case_sensitive: self.case_sensitive,
        })
    }

    /// The match counter of the pill: "3/17" (a `+` when the engine stopped counting), "17"
    /// before a match is focused, "none", "bad regex"; empty without a query.
    #[must_use]
    pub fn count_text(&self, status: SearchStatus) -> String {
        if self.query.is_empty() {
            return String::new();
        }
        if self.invalid {
            return "bad regex".to_owned();
        }
        if status.total == 0 {
            return "none".to_owned();
        }
        let plus = if status.capped { "+" } else { "" };
        match status.focused {
            Some(i) => format!("{}/{}{plus}", i + 1, status.total),
            None => format!("{}{plus}", status.total),
        }
    }

    /// What the search pill shows (SPEC 3.9): query, counter and the switch states.
    #[must_use]
    pub fn pill(&self, status: SearchStatus) -> SearchPill {
        SearchPill {
            query: self.query.clone(),
            count: self.count_text(status),
            regex: self.regex,
            case_sensitive: self.case_sensitive,
            problem: !self.query.is_empty() && (self.invalid || status.total == 0),
        }
    }
}

/// Viewport rows of a line-anchored range: `(start row, start col, end row, end col)`;
/// parts above or below the viewport are clipped, `None` when it is not visible at all.
#[must_use]
pub fn range_rows(snap: &Snapshot, r: &LineRange) -> Option<(usize, usize, usize, usize)> {
    let rows = snap.lines.len();
    if rows == 0 {
        return None;
    }
    let find = |id| snap.lines.iter().position(|l| l.id == id);
    let s = find(r.start.line);
    let e = find(r.end.line);
    match (s, e) {
        (Some(s), Some(e)) => Some((s, r.start.col, e, r.end.col)),
        (Some(s), None) => Some((s, r.start.col, rows - 1, usize::MAX)),
        (None, Some(e)) => Some((0, 0, e, r.end.col)),
        (None, None) => None,
    }
}

/// Marks of one span of viewport rows (inclusive), one per row.
pub fn push_marks(
    out: &mut Vec<Mark>,
    (r0, c0, r1, c1): (usize, usize, usize, usize),
    cols: usize,
    kind: MarkKind,
) {
    let last = cols.saturating_sub(1);
    for row in r0..=r1 {
        let a = if row == r0 { c0 } else { 0 };
        let b = if row == r1 { c1.min(last) } else { last };
        if let (Ok(row), Ok(a), Ok(b)) = (u32::try_from(row), u32::try_from(a), u32::try_from(b)) {
            out.push(Mark {
                row,
                c0: a,
                c1: b,
                kind,
            });
        }
    }
}

/// Marks of a viewport point range (links).
pub fn push_viewport(
    out: &mut Vec<Mark>,
    start: ViewportPoint,
    end: ViewportPoint,
    rows: usize,
    cols: usize,
    kind: MarkKind,
) {
    let Ok(rows_i) = i64::try_from(rows) else {
        return;
    };
    if end.row < 0 || start.row >= rows_i {
        return;
    }
    let (r0, c0) = if start.row < 0 {
        (0, 0)
    } else {
        (start.row as usize, start.col)
    };
    let (r1, c1) = if end.row >= rows_i {
        (rows - 1, usize::MAX)
    } else {
        (end.row as usize, end.col)
    };
    push_marks(out, (r0, c0, r1, c1), cols, kind);
}

/// Whether a viewport cell lies in an inclusive viewport range.
#[must_use]
pub fn contains(start: ViewportPoint, end: ViewportPoint, row: i64, col: usize) -> bool {
    (row, col) >= (start.row, start.col) && (row, col) <= (end.row, end.col)
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkterm_term::{Direction, TermSize, Terminal, TerminalConfig};

    #[test]
    fn matches_map_to_viewport_marks_and_follow_scrolling() {
        let t = Terminal::headless(TermSize::new(4, 20), TerminalConfig::default());
        t.feed(b"alpha\r\nfoo bar\r\nbaz foo\r\nend");
        let ui = SearchUi {
            query: "foo".to_owned(),
            ..SearchUi::default()
        };
        t.set_search_query(ui.query().as_ref()).unwrap();
        let snap = t.snapshot();
        let mut marks = Vec::new();
        for m in t.search_viewport_matches() {
            push_marks(
                &mut marks,
                range_rows(&snap, &m).unwrap(),
                snap.cols,
                MarkKind::Match,
            );
        }
        let spans: Vec<_> = marks.iter().map(|m| (m.row, m.c0, m.c1)).collect();
        assert_eq!(spans, [(1, 0, 2), (2, 4, 6)]);
        let focused = t.search_next_range(Direction::Backward).unwrap();
        let snap = t.snapshot();
        assert_eq!(range_rows(&snap, &focused), Some((2, 4, 2, 6)));
        assert_eq!(ui.count_text(t.search_status()), "2/2");
        // New output scrolls the screen: the range stays on its line.
        t.feed(b"\r\nmore\r\nlines");
        let snap = t.snapshot();
        let rows = range_rows(&snap, &focused);
        assert!(
            rows.is_none() || rows.unwrap().0 < 2,
            "the match moved up with its line"
        );
    }

    #[test]
    fn pill_state_and_link_ranges() {
        let ui = SearchUi {
            query: "x(".to_owned(),
            regex: true,
            invalid: true,
            ..SearchUi::default()
        };
        let p = ui.pill(SearchStatus::default());
        assert_eq!(p.count, "bad regex");
        assert!(p.regex && !p.case_sensitive && p.problem);
        let ok = SearchUi {
            query: "a".to_owned(),
            case_sensitive: true,
            ..SearchUi::default()
        };
        let st = SearchStatus {
            total: 10_000,
            capped: true,
            focused: Some(4),
        };
        let p = ok.pill(st);
        assert_eq!(p.count, "5/10000+");
        assert!(p.case_sensitive && !p.regex && !p.problem);
        let some = SearchStatus {
            total: 3,
            ..SearchStatus::default()
        };
        assert_eq!(ok.count_text(some), "3");
        let none = ok.pill(SearchStatus::default());
        assert_eq!((none.count.as_str(), none.problem), ("none", true));
        // No query: no counter and nothing wrong.
        let empty = SearchUi::default().pill(SearchStatus::default());
        assert_eq!((empty.count.as_str(), empty.problem), ("", false));
        assert!(SearchUi::default().query().is_none());
        // A link wrapped over two rows, one of them above the viewport.
        let mut m = Vec::new();
        push_viewport(
            &mut m,
            ViewportPoint { row: -1, col: 15 },
            ViewportPoint { row: 0, col: 4 },
            4,
            20,
            MarkKind::Link,
        );
        assert_eq!(m.len(), 1);
        assert_eq!((m[0].row, m[0].c0, m[0].c1), (0, 0, 4));
        let (s, e) = (
            ViewportPoint { row: 1, col: 18 },
            ViewportPoint { row: 2, col: 3 },
        );
        assert!(contains(s, e, 1, 19) && contains(s, e, 2, 0) && !contains(s, e, 2, 4));
    }
}
