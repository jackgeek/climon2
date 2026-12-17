//! What the thread that serves a link was doing while the link was silent
//! (#740). One thread sends an end's units, hears the other end's and does
//! the link's other work between two steps, so work that takes long
//! silences the link. The thread tells its [`Doing`] each time it turns to
//! something else, and a [`Lapse`] is then logged with the slowest thing
//! the thread did meanwhile. What it does is named in fixed words, so a
//! record holds no key, address or session content.

use crate::{Lapse, Time};
use std::{cell::RefCell, time::Duration};

/// The least time a thing takes to be slow: a tenth of what separates a
/// late keepalive from a lost link.
const SLOW: Duration = Duration::from_secs(1);
/// How long a slow thing is kept: no lapse is longer than the silence that
/// loses a link, unless the thread did one thing throughout, which then
/// ended just before the lapse.
const KEPT: Duration = Duration::from_secs(15);
/// What a record says when the thread did nothing slow: the silence was the
/// other end's, or the network's.
const NOTHING: &str = "nothing slow";

/// What a thread does, timed on its caller's clock.
pub struct Doing<'a> {
    clock: &'a dyn Fn() -> Time,
    now: RefCell<Now>,
}

/// The thing a thread does now, and the slow ones it did before.
struct Now {
    what: &'static str,
    since: Time,
    slow: Vec<Slow>,
}

/// A slow thing, over.
struct Slow {
    what: &'static str,
    took: Duration,
    ended: Time,
}

/// A lapse as its record says it: the same words at either end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lapsed {
    /// Which silence it was.
    pub what: &'static str,
    /// How long it was, in milliseconds.
    pub gap_ms: u64,
    /// The slowest thing the end's own thread did meanwhile.
    pub doing: &'static str,
    /// How long that took, in milliseconds.
    pub took_ms: u64,
}

impl<'a> Doing<'a> {
    /// A thread that does `what` now, timed on `clock`.
    pub fn new(clock: &'a dyn Fn() -> Time, what: &'static str) -> Self {
        let since = clock();
        Self {
            clock,
            now: RefCell::new(Now {
                what,
                since,
                slow: Vec::new(),
            }),
        }
    }

    /// The thread turns to `what`, done with what it did before.
    pub fn turn(&self, what: &'static str) {
        let ended = (self.clock)();
        let mut now = self.now.borrow_mut();
        let took = since(now.since, ended);
        if took >= SLOW {
            now.slow.retain(|slow| since(slow.ended, ended) < KEPT);
            let what = now.what;
            now.slow.push(Slow { what, took, ended });
        }
        now.what = what;
        now.since = ended;
    }

    /// How the record of `lapse`, which has just ended, reads.
    pub fn lapsed(&self, lapse: Lapse) -> Lapsed {
        let (what, gap) = match lapse {
            Lapse::Sent(gap) => (
                "link sent nothing for longer than the keepalive interval",
                gap,
            ),
            Lapse::Heard(gap) => (
                "link heard nothing for much longer than the keepalive interval",
                gap,
            ),
        };
        let (doing, took) = self.slowest(gap);
        Lapsed {
            what,
            gap_ms: milliseconds(gap),
            doing,
            took_ms: milliseconds(took),
        }
    }

    /// The slowest thing that ended in the last `gap`.
    fn slowest(&self, gap: Duration) -> (&'static str, Duration) {
        let now = (self.clock)();
        let doing = self.now.borrow();
        let meanwhile = |slow: &&Slow| since(slow.ended, now) <= gap;
        let slowest = doing.slow.iter().filter(meanwhile);
        slowest
            .max_by_key(|slow| slow.took)
            .map_or((NOTHING, Duration::ZERO), |slow| (slow.what, slow.took))
    }
}

/// The time from `from` to `to`.
fn since(from: Time, to: Time) -> Duration {
    to.elapsed().saturating_sub(from.elapsed())
}

fn milliseconds(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const HEARD: &str = "link heard nothing for much longer than the keepalive interval";

    fn ms(milliseconds: u64) -> Duration {
        Duration::from_millis(milliseconds)
    }

    fn heard(gap_ms: u64, doing: &'static str, took_ms: u64) -> Lapsed {
        Lapsed {
            what: HEARD,
            gap_ms,
            doing,
            took_ms,
        }
    }

    /// Does each of `did`, for so many milliseconds each, and gives how the
    /// record of `lapse` then reads.
    fn after(did: &[(&'static str, u64)], lapse: Lapse) -> Lapsed {
        let at = Cell::new(Duration::ZERO);
        let clock = || Time::since_start(at.get());
        let doing = Doing::new(&clock, "nothing yet");
        for (what, took) in did {
            doing.turn(what);
            at.set(at.get() + ms(*took));
        }
        doing.turn("logging");
        doing.lapsed(lapse)
    }

    /// The record of a lapse says which silence it was, how long it was and
    /// the slowest thing the thread did meanwhile.
    #[test]
    fn a_lapse_names_the_slowest_thing_done_meanwhile() {
        let did = [("loading", 4000), ("waiting", 10), ("recording", 2500)];
        assert_eq!(
            after(&did, Lapse::Sent(ms(6510))),
            Lapsed {
                what: "link sent nothing for longer than the keepalive interval",
                gap_ms: 6510,
                doing: "loading",
                took_ms: 4000,
            }
        );
        let lapsed = after(&did, Lapse::Heard(ms(7500)));
        assert_eq!(lapsed, heard(7500, "loading", 4000));
    }

    /// A thing that takes a second is slow, and one that takes less is not:
    /// with nothing slow the record says so.
    #[test]
    fn a_thread_that_did_nothing_slow_says_so() {
        let lapse = Lapse::Heard(ms(9000));
        let did = [("loading", 999), ("waiting", 999)];
        assert_eq!(after(&did, lapse), heard(9000, NOTHING, 0));
        let slow = after(&[("loading", 1000)], lapse);
        assert_eq!(slow, heard(9000, "loading", 1000));
    }

    /// What ended before the silence began did not cause it.
    #[test]
    fn a_slow_thing_before_the_lapse_is_not_named() {
        let did = [("loading", 8000), ("waiting", 900), ("sending", 100)];
        let lapsed = after(&did, Lapse::Heard(ms(999)));
        assert_eq!(lapsed, heard(999, NOTHING, 0));
        let lapsed = after(&did, Lapse::Heard(ms(1000)));
        assert_eq!(lapsed, heard(1000, "loading", 8000));
    }

    /// Slow things are kept for 15 seconds, so a thread that is often slow
    /// holds a few of them and no more.
    #[test]
    fn slow_things_are_kept_for_15_seconds() {
        let at = Cell::new(Duration::ZERO);
        let clock = || Time::since_start(at.get());
        let doing = Doing::new(&clock, "working");
        for _ in 0..100 {
            at.set(at.get() + ms(1000));
            doing.turn("working");
        }
        assert_eq!(doing.now.borrow().slow.len(), 15);
    }
}
