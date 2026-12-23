//! The heartbeat of one web view's connection (web view protocol, Opening
//! and liveness; resolution #1015, items 11 to 13): a `ping` message every
//! [`EVERY`], and the other side given up after [`SILENCE`] in which
//! nothing came from it. Both are measured on the web monitor's clock.
//! The WebSocket's own pings are never sent.
use std::time::Duration;

/// How often the web monitor sends a `ping`.
pub(crate) const EVERY: Duration = Duration::from_secs(5);
/// How long a connection may give nothing before it counts as lost.
pub(crate) const SILENCE: Duration = Duration::from_secs(15);

/// When a connection last gave something, and when it is pinged next.
#[derive(Debug)]
pub(crate) struct Heartbeat {
    heard: Duration,
    next: Duration,
}

impl Heartbeat {
    /// The heartbeat of a connection that gave something at `now`.
    pub(crate) fn from(now: Duration) -> Self {
        Self {
            heard: now,
            next: now + EVERY,
        }
    }

    /// The connection gave something at `now`.
    pub(crate) fn heard(&mut self, now: Duration) {
        self.heard = now;
    }

    /// Whether the connection is lost at `now`.
    pub(crate) fn silent(&self, now: Duration) -> bool {
        now.saturating_sub(self.heard) >= SILENCE
    }

    /// Whether a `ping` is due at `now`; if so the next is due [`EVERY`]
    /// later. Pings that a leaping clock or a slow browser left behind are
    /// one ping.
    pub(crate) fn pings(&mut self, now: Duration) -> bool {
        let due = now >= self.next;
        if due {
            self.next = now + EVERY;
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Duration = Duration::from_secs(50);
    const MILLI: Duration = Duration::from_millis(1);
    const SECOND: Duration = Duration::from_secs(1);

    /// WLOSS-01 (L11): a ping is due every 5 seconds and not a
    /// millisecond before, once each time. A leap past several gives one.
    #[test]
    fn wloss_01_a_ping_is_due_every_5_seconds() {
        let mut heartbeat = Heartbeat::from(START);
        for at in [START + 5 * SECOND, START + 10 * SECOND] {
            assert!(!heartbeat.pings(at - MILLI));
            assert!(heartbeat.pings(at));
            assert!(!heartbeat.pings(at), "once");
        }
        assert!(heartbeat.pings(START + 60 * SECOND));
        assert!(!heartbeat.pings(START + 65 * SECOND - MILLI));
        assert!(heartbeat.pings(START + 65 * SECOND));
    }

    /// WLOSS-01 (L12): a connection is lost at 15 seconds of silence and
    /// not at 14.999, counted from the last thing it gave. Its pings do
    /// not count: they are the web monitor's own. A clock that reads
    /// earlier loses nobody.
    #[test]
    fn wloss_01_a_connection_is_lost_at_15_seconds_of_silence() {
        let mut heartbeat = Heartbeat::from(START);
        assert!(heartbeat.pings(START + 14 * SECOND));
        assert!(!heartbeat.silent(START + 15 * SECOND - MILLI));
        assert!(heartbeat.silent(START + 15 * SECOND));
        let later = START + 14 * SECOND;
        heartbeat.heard(later);
        assert!(!heartbeat.silent(later + 15 * SECOND - MILLI));
        assert!(heartbeat.silent(later + 15 * SECOND));
        assert!(!heartbeat.silent(Duration::ZERO));
    }
}
