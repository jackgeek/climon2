//! The "still running" record (spec #1300, Records; D2): one for every 24
//! hours a web monitor runs, so that its log shows it was alive.
use std::time::Duration;

/// How often the record comes.
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// When the next "still running" record is due.
#[derive(Debug)]
pub(crate) struct StillRunning {
    /// The monotonic reading at the start.
    started: Duration,
    /// How long after the start the next record comes.
    next: Duration,
}

impl StillRunning {
    /// The records of a web monitor that started at the monotonic reading
    /// `started`.
    pub(crate) fn since(started: Duration) -> Self {
        Self {
            started,
            next: EVERY,
        }
    }

    /// At the monotonic reading `now`: how many whole hours the web
    /// monitor has run when a record is due, and none otherwise. A clock
    /// that leapt past several records gives one, and the next is due at
    /// the next whole day of running.
    pub(crate) fn at(&mut self, now: Duration) -> Option<u64> {
        let running = now.saturating_sub(self.started);
        if running < self.next {
            return None;
        }
        let days = running.as_secs() / EVERY.as_secs();
        self.next = Duration::from_secs((days + 1).saturating_mul(EVERY.as_secs()));
        Some(days * 24)
    }

    /// Records it at `now` when it is due.
    pub(crate) fn record(&mut self, now: Duration) {
        if let Some(hours) = self.at(now) {
            tracing::info!(hours, "web monitor still running");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: Duration = Duration::from_secs(60 * 60);
    const MILLI: Duration = Duration::from_millis(1);
    const STARTED: Duration = Duration::from_secs(5);

    /// The first record comes at 24 hours and not a millisecond before,
    /// and each next one 24 hours after it, once.
    #[test]
    fn a_record_comes_every_24_hours_and_not_before() {
        let mut running = StillRunning::since(STARTED);
        assert_eq!(running.at(STARTED), None);
        assert_eq!(running.at(STARTED + EVERY - MILLI), None);
        assert_eq!(running.at(STARTED + EVERY), Some(24));
        assert_eq!(running.at(STARTED + EVERY), None, "once");
        assert_eq!(running.at(STARTED + 2 * EVERY - MILLI), None);
        assert_eq!(running.at(STARTED + 2 * EVERY + HOUR), Some(48));
        assert_eq!(running.at(STARTED + 3 * EVERY - MILLI), None);
        assert_eq!(running.at(STARTED + 3 * EVERY), Some(72));
    }

    /// A clock that leaps past several records gives one, naming how long
    /// the web monitor has run, and the next comes at the next whole day.
    #[test]
    fn a_leap_past_several_records_gives_one() {
        let mut running = StillRunning::since(STARTED);
        assert_eq!(running.at(STARTED + 3 * EVERY + HOUR), Some(72));
        assert_eq!(running.at(STARTED + 4 * EVERY - MILLI), None);
        assert_eq!(running.at(STARTED + 4 * EVERY), Some(96));
    }

    /// A reading before the start, which no monotonic clock gives, is no
    /// time run at all.
    #[test]
    fn a_reading_before_the_start_is_none() {
        let mut running = StillRunning::since(STARTED);
        assert_eq!(running.at(Duration::ZERO), None);
    }
}
