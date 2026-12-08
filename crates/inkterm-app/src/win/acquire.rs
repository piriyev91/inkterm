//! Drawable-acquire statistics of `--bench-cat` (refactor step 9, `docs/specs/refactor-step9.md`
//! section 4): how long the main thread waited in `Surface::get_current_texture`, call by
//! call. The numbers are the instrument of the step's acceptance check; nothing here runs
//! outside a `--bench-cat` run.

use std::time::Duration;

/// A call that took at least this long is a stall: half a frame of a 120 Hz display.
pub(crate) const STALL_US: u32 = 4_000;

/// The waits of one run, in microseconds, in call order.
#[derive(Debug, Default)]
pub(crate) struct Acquire {
    waits_us: Vec<u32>,
}

impl Acquire {
    /// One `get_current_texture` call returned after `wait`.
    pub(crate) fn note(&mut self, wait: Duration) {
        self.waits_us
            .push(u32::try_from(wait.as_micros()).unwrap_or(u32::MAX));
    }

    /// The report line: calls, summed wait, median, 99th percentile (nearest rank), longest
    /// wait and the number of stalls.
    pub(crate) fn line(&self) -> String {
        let mut sorted = self.waits_us.clone();
        sorted.sort_unstable();
        let total: u64 = sorted.iter().map(|&us| u64::from(us)).sum();
        let stalls = sorted.iter().filter(|&&us| us >= STALL_US).count();
        format!(
            "bench-acquire: calls {}; total {:.1} ms; p50 {:.2} ms; p99 {:.2} ms; max {:.2} ms; stalls {} (>= {:.1} ms)",
            sorted.len(),
            total as f64 / 1e3,
            ms(rank(&sorted, 50)),
            ms(rank(&sorted, 99)),
            ms(sorted.last().copied().unwrap_or(0)),
            stalls,
            ms(STALL_US)
        )
    }
}

fn ms(us: u32) -> f64 {
    f64::from(us) / 1e3
}

/// Nearest-rank percentile `pct` (1..=100) of an ascending list; 0 for an empty list.
fn rank(sorted: &[u32], pct: usize) -> u32 {
    if sorted.is_empty() {
        return 0;
    }
    let n = (sorted.len() * pct).div_ceil(100).max(1);
    sorted[n - 1]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acquire(waits_us: &[u32]) -> Acquire {
        let mut a = Acquire::default();
        for &us in waits_us {
            a.note(Duration::from_micros(u64::from(us)));
        }
        a
    }

    #[test]
    fn empty_run_reports_zeros() {
        assert_eq!(
            Acquire::default().line(),
            "bench-acquire: calls 0; total 0.0 ms; p50 0.00 ms; p99 0.00 ms; max 0.00 ms; stalls 0 (>= 4.0 ms)"
        );
    }

    #[test]
    fn line_counts_stalls_from_the_threshold() {
        // 3 999 us is no stall, 4 000 us is one.
        assert_eq!(
            acquire(&[100, 3_999, 4_000, 8_300]).line(),
            "bench-acquire: calls 4; total 16.4 ms; p50 4.00 ms; p99 8.30 ms; max 8.30 ms; stalls 2 (>= 4.0 ms)"
        );
    }

    #[test]
    fn percentiles_are_nearest_rank_in_any_call_order() {
        let mut waits: Vec<u32> = (1..=200).map(|k| k * 10).collect();
        waits.reverse();
        assert_eq!(
            acquire(&waits).line(),
            "bench-acquire: calls 200; total 201.0 ms; p50 1.00 ms; p99 1.98 ms; max 2.00 ms; stalls 0 (>= 4.0 ms)"
        );
    }

    #[test]
    fn a_wait_beyond_the_counter_saturates() {
        let mut a = Acquire::default();
        a.note(Duration::from_secs(5_000));
        assert_eq!(a.waits_us, vec![u32::MAX]);
    }
}
