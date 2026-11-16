//! Mouse selection gestures (FR-SEL-1, pulled forward from M3): click counting for
//! character / word / line selection, which half of a cell the pointer is on, and the
//! auto-scroll direction while dragging past the grid.

use std::time::{Duration, Instant};

use inkterm_term::{SelectionKind, Side};

/// Two clicks closer than this on the same cell count as a double click (the macOS default
/// `NSEvent.doubleClickInterval` is 0.5 s).
pub const MULTI_CLICK: Duration = Duration::from_millis(500);
/// Interval of auto-scroll steps while the pointer is held past the top or bottom edge.
pub const AUTOSCROLL_EVERY: Duration = Duration::from_millis(50);

/// Click counter: 1 = characters, 2 = words, 3 = lines, then back to 1.
#[derive(Debug, Default, Clone, Copy)]
pub struct Clicks {
    last: Option<(Instant, (u32, u32))>,
    count: u8,
}

impl Clicks {
    /// Registers a press on `cell` at `now`; returns the click count (1..=3).
    pub fn press(&mut self, now: Instant, cell: (u32, u32)) -> u8 {
        self.count = match self.last {
            Some((t, c)) if c == cell && now.saturating_duration_since(t) <= MULTI_CLICK => {
                self.count % 3 + 1
            }
            _ => 1,
        };
        self.last = Some((now, cell));
        self.count
    }
}

/// Selection kind for a click count.
#[must_use]
pub fn kind_for(count: u8) -> SelectionKind {
    match count {
        2 => SelectionKind::Semantic,
        3 => SelectionKind::Lines,
        _ => SelectionKind::Simple,
    }
}

/// Which half of its cell an x position (px, relative to the grid) is on.
#[must_use]
pub fn side(x: f32, cell_w: f32) -> Side {
    if cell_w <= 0.0 || (x / cell_w).fract() < 0.5 {
        Side::Left
    } else {
        Side::Right
    }
}

/// Auto-scroll while dragging: `Some(lines)` (positive = into history) when `y` (px, window)
/// is above the grid top or below its bottom.
#[must_use]
pub fn autoscroll(y: f32, grid_top: f32, grid_bottom: f32) -> Option<i32> {
    if y < grid_top {
        Some(1)
    } else if y >= grid_bottom {
        Some(-1)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_count_and_cycle() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let mut c = Clicks::default();
        assert_eq!(c.press(ms(0), (3, 4)), 1);
        assert_eq!(c.press(ms(200), (3, 4)), 2);
        assert_eq!(c.press(ms(400), (3, 4)), 3);
        assert_eq!(c.press(ms(600), (3, 4)), 1, "a fourth click starts over");
        // Too slow, or another cell: a new single click.
        assert_eq!(c.press(ms(1200), (3, 4)), 1);
        assert_eq!(c.press(ms(1300), (4, 4)), 1);
        assert_eq!(kind_for(1), SelectionKind::Simple);
        assert_eq!(kind_for(2), SelectionKind::Semantic);
        assert_eq!(kind_for(3), SelectionKind::Lines);
    }

    #[test]
    fn side_and_autoscroll() {
        assert_eq!(side(4.0, 9.0), Side::Left);
        assert_eq!(side(5.0, 9.0), Side::Right);
        assert_eq!(side(13.0, 9.0), Side::Left);
        assert_eq!(autoscroll(5.0, 10.0, 100.0), Some(1));
        assert_eq!(autoscroll(50.0, 10.0, 100.0), None);
        assert_eq!(autoscroll(100.0, 10.0, 100.0), Some(-1));
    }
}
