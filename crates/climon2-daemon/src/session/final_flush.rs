//! The final flush: what an ended session still has queued for its clients,
//! and how long it stays to send it (#2136) and, on Windows, for them to
//! read it (#2224).
use climon2_core::protocol::PTY_DRAIN_CAP;
use std::time::{Duration, Instant};

/// How long the flush goes on while no client takes anything.
const NO_PROGRESS: Duration = PTY_DRAIN_CAP;
/// How long it lasts at most, however slowly its clients read.
const CAP: Duration = Duration::from_secs(30);

/// A flush that began as the session finished.
pub(super) struct FinalFlush {
    /// When it ends, whatever is still queued.
    cap: Instant,
    /// When a client last took some of what is queued, or the flush began.
    progressed: Instant,
    /// The bytes then still to be written.
    unsent: usize,
}

impl FinalFlush {
    pub fn new(now: Instant, unsent: usize) -> Self {
        Self {
            cap: now + CAP,
            progressed: now,
            unsent,
        }
    }

    /// Whether the session's daemon may end at `now`, with `unsent` bytes
    /// still to be written: every connection is `closed`, which each is once
    /// it has all it was sent, or nobody took anything for a second, or the
    /// flush reached its cap. The daemon asks once a turn.
    pub fn over(&mut self, now: Instant, unsent: usize, closed: bool) -> bool {
        if unsent < self.unsent {
            self.progressed = self.progressed.max(now);
        }
        self.unsent = unsent;
        closed || crate::passed(self.deadline(), now)
    }

    fn deadline(&self) -> Instant {
        self.cap.min(self.progressed + NO_PROGRESS)
    }
}

#[cfg(test)]
mod tests {
    use super::FinalFlush;
    use std::time::Duration;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    #[test]
    fn a_flush_is_over_as_soon_as_every_connection_is_closed() {
        let start = climon2_platform::clock::epoch();
        assert!(FinalFlush::new(start, 0).over(start, 0, true));
        let mut flush = FinalFlush::new(start, 10);
        assert!(!flush.over(start, 10, false));
        assert!(flush.over(start + MS(1), 0, true));
    }

    /// #2224: with everything written, a client that has not ended its side
    /// holds the flush up for a second after it took the last of it.
    #[test]
    fn a_flush_waits_a_second_for_a_client_to_read_what_was_written() {
        let start = climon2_platform::clock::epoch();
        let mut flush = FinalFlush::new(start, 10);
        assert!(!flush.over(start + MS(600), 0, false));
        assert!(!flush.over(start + MS(1_599), 0, false));
        assert!(flush.over(start + MS(1_600), 0, false));
    }

    /// Clients that take nothing hold it up for one second; more queued
    /// meanwhile is not progress.
    #[test]
    fn a_flush_nobody_reads_lasts_one_second() {
        let start = climon2_platform::clock::epoch();
        let mut flush = FinalFlush::new(start, 10);
        assert!(!flush.over(start + MS(500), 12, false));
        assert!(!flush.over(start + MS(999), 12, false));
        assert!(flush.over(start + MS(1_000), 12, false));
    }

    /// Each byte taken gives it a second more. A turn that began before the
    /// session finished shortens nothing.
    #[test]
    fn a_flush_goes_on_for_a_second_after_the_last_progress() {
        let start = climon2_platform::clock::epoch() + MS(5);
        let mut flush = FinalFlush::new(start, 10);
        assert!(!flush.over(start - MS(5), 9, false));
        assert!(!flush.over(start + MS(999), 8, false));
        assert!(!flush.over(start + MS(1_998), 8, false));
        assert!(flush.over(start + MS(1_999), 8, false));
    }

    #[test]
    fn a_flush_lasts_thirty_seconds_at_most() {
        let start = climon2_platform::clock::epoch();
        let mut flush = FinalFlush::new(start, 1_000);
        for half in 1..60 {
            assert!(!flush.over(start + MS(500 * half), 1_000 - half as usize, false));
        }
        assert!(!flush.over(start + MS(29_999), 500, false));
        assert!(flush.over(start + MS(30_000), 499, false));
    }
}
