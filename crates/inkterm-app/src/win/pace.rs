//! Frame pacing of a window that is on screen (refactor step 9,
//! `docs/specs/refactor-step9.md` section 5): at most one frame per refresh of its display,
//! so the main thread never waits for a drawable in `Surface::get_current_texture`.
//!
//! The rule ([`step`]): a frame asked for at least one refresh interval after the start of
//! the last one is drawn at once (an idle window answers a key without delay); an earlier
//! request waits for the next tick of the window's display link, which then draws it. The link
//! runs only while a request waits and stops at the first tick that finds none.

use std::time::{Duration, Instant};

use inkterm_macos::display_link::DisplayLink;

/// What a frame request does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// Draw now.
    Draw,
    /// Wait for the next tick of the display link.
    Wait,
}

/// The pacing rule. `tick`: the request is the display link's; `since_last`: the time since
/// the start of the last frame that got a drawable (`None`: there was none); `interval`: the
/// refresh interval of the display.
pub(crate) fn step(tick: bool, since_last: Option<Duration>, interval: Duration) -> Step {
    if tick || since_last.is_none_or(|d| d >= interval) {
        Step::Draw
    } else {
        Step::Wait
    }
}

/// The pacing state of one window.
#[derive(Debug)]
pub(crate) struct Pacer {
    link: DisplayLink,
    /// Start of the last frame that got a drawable.
    last: Option<Instant>,
    /// A frame was asked for and waits for the next tick.
    waiting: bool,
    /// The frame request in progress is the display link's.
    tick: bool,
    /// Frame requests answered at once, answered by a tick, and made to wait; ticks received.
    counts: [u64; 4],
}

impl Pacer {
    pub(crate) fn new(link: DisplayLink) -> Self {
        Self {
            link,
            last: None,
            waiting: false,
            tick: false,
            counts: [0; 4],
        }
    }

    /// A frame request at `now`: whether it must wait for the next tick (the link runs then).
    pub(crate) fn request(&mut self, now: Instant) -> bool {
        let tick = std::mem::take(&mut self.tick);
        let since = self.last.map(|t| now.saturating_duration_since(t));
        match step(tick, since, self.link.interval()) {
            Step::Draw => {
                self.waiting = false;
                self.counts[usize::from(tick)] += 1;
                false
            }
            Step::Wait => {
                self.waiting = true;
                self.counts[2] += 1;
                self.link.set_running(true);
                true
            }
        }
    }

    /// A tick of the display link: whether a waiting request is to be drawn now. Without one
    /// (or when the window cannot draw: `drawable` is false) the link stops.
    pub(crate) fn tick(&mut self, drawable: bool) -> bool {
        self.counts[3] += 1;
        if self.waiting && drawable {
            self.waiting = false;
            self.tick = true;
            true
        } else {
            self.waiting = false;
            self.link.set_running(false);
            false
        }
    }

    /// The window cannot draw on screen: nothing waits for a tick.
    pub(crate) fn clear(&mut self) {
        self.waiting = false;
        self.tick = false;
    }

    /// A frame that started at `start` got its drawable.
    pub(crate) fn drawn(&mut self, start: Instant) {
        self.last = Some(start);
    }

    /// Whether a request waits for the next tick.
    pub(crate) fn waiting(&self) -> bool {
        self.waiting
    }

    /// Whether the user is resizing the window with the mouse (such frames are never made to
    /// wait: `AppKit` asks for them from inside its resize loop).
    pub(crate) fn resizing(&self) -> bool {
        self.link.in_live_resize()
    }

    /// The refresh interval of the window's display.
    pub(crate) fn interval(&self) -> Duration {
        self.link.interval()
    }

    /// The counts of the window so far: frame requests drawn at once, drawn by a tick and made
    /// to wait, and the ticks received.
    pub(crate) fn counts(&self) -> [u64; 4] {
        self.counts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: Duration = Duration::from_micros(8_333);

    #[test]
    fn the_first_frame_is_drawn_at_once() {
        assert_eq!(step(false, None, T), Step::Draw);
    }

    #[test]
    fn a_request_within_the_interval_waits() {
        assert_eq!(step(false, Some(Duration::ZERO), T), Step::Wait);
        assert_eq!(
            step(false, Some(Duration::from_micros(8_332)), T),
            Step::Wait
        );
    }

    #[test]
    fn a_request_from_the_interval_on_is_drawn_at_once() {
        assert_eq!(step(false, Some(T), T), Step::Draw);
        assert_eq!(step(false, Some(Duration::from_secs(60)), T), Step::Draw);
    }

    #[test]
    fn a_tick_always_draws() {
        assert_eq!(step(true, Some(Duration::ZERO), T), Step::Draw);
        assert_eq!(step(true, None, T), Step::Draw);
    }
}
