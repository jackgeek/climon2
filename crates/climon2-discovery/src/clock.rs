//! The clock a probe's hello deadline is set and checked on: the system's
//! monotonic clock (`climon2_platform::clock::monotonic`), or one a caller
//! moves, so that a test holds the deadline to the millisecond however
//! slowly the machine runs.
use std::time::Duration;

/// What a probe reads its deadline on.
pub trait Clock: Sync {
    /// The time now, counted from a fixed origin. It never goes back.
    fn now(&self) -> Duration;

    /// A probe found its deadline not yet passed at `now`, a reading this
    /// clock gave, and goes on waiting.
    fn kept(&self, _now: Duration) {}

    /// How long a wait for something `left` away lasts before the probe
    /// reads the clock again.
    fn look(&self, left: Duration) -> Duration {
        left
    }
}

/// The system's monotonic clock.
pub struct System;

impl Clock for System {
    fn now(&self) -> Duration {
        climon2_platform::clock::monotonic()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_systems_clock_never_goes_back_and_waits_as_long_as_asked() {
        let first = System.now();
        assert!(System.now() >= first);
        System.kept(first);
        let left = Duration::from_secs(7);
        assert_eq!(System.look(left), left);
    }
}
