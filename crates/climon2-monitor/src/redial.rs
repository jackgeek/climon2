//! When the hub monitor dials a relay again (#504; resolution #477): pure.
//! After an ordinary ending (link lost, relay stopping or restarting, a
//! failed dial) it waits `monitor.limits.retry`'s backoff, kept per relay,
//! which starts again from its first delay only once a link has stayed up
//! 15 seconds. Against a relay that is alive but refusing (on hold, cut,
//! busy, replaced, incompatible, protocol violation) it waits 60 seconds,
//! varied by the same jitter, with no growth. After "forgotten" and after
//! its own user's disconnect it never dials. There is no attempt-count
//! cutoff.

use crate::supervisor::backoff;
use climon2_core::config::Backoff;
use climon2_link::{Ended, HubClose, HubLink, Link, Opening, RelayClose};
use std::time::Duration;

/// The pace against a refusing relay, in milliseconds: a release constant.
const SLOW_MS: u64 = 60_000;
/// How long a link stays up before the backoff starts again.
const STEADY: Duration = Duration::from_secs(15);

/// How the hub monitor goes on after a link connection ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pace {
    /// It redials after the ordinary backoff.
    Backoff,
    /// It redials every 60 seconds.
    Slow,
    /// It never dials again.
    Never,
}

/// How one link connection to a relay ended: how the hub monitor goes on,
/// and why, as its rows and its log say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Ending {
    pub(crate) pace: Pace,
    pub(crate) why: &'static str,
}

const fn ending(pace: Pace, why: &'static str) -> Ending {
    Ending { pace, why }
}

/// A dial that reached nothing, or an established link that ended with no
/// Close.
pub(crate) const LOST: Ending = ending(Pace::Backoff, "link lost");
/// The hub monitor's user disconnected the relay.
pub(crate) const DISCONNECTED: Ending = ending(Pace::Never, "disconnected");
/// The relay shares no link revision with this monitor (#508).
pub(crate) const INCOMPATIBLE: Ending = ending(Pace::Slow, "incompatible");
/// The relay forgot this hub monitor: it answered "not paired" (#507).
pub(crate) const NOT_PAIRED: Ending =
    ending(Pace::Never, "the relay no longer remembers this monitor");
/// The hub monitor's user forgot the relay (#507).
pub(crate) const FORGOTTEN: Ending = ending(Pace::Never, "forgotten");

/// How the relay's Close goes on.
const RELAY_CLOSES: [(RelayClose, Ending); 9] = [
    (RelayClose::Cut, ending(Pace::Slow, "cut")),
    (
        RelayClose::Stopping,
        ending(Pace::Backoff, "relay stopping"),
    ),
    (RelayClose::Restarting, ending(Pace::Backoff, "upgrade")),
    (RelayClose::NotPaired, NOT_PAIRED),
    (RelayClose::OnHold, ending(Pace::Slow, "on hold")),
    (RelayClose::Busy, ending(Pace::Slow, "busy")),
    (RelayClose::Replaced, ending(Pace::Slow, "replaced")),
    (
        RelayClose::ProtocolViolation,
        ending(Pace::Slow, "protocol violation"),
    ),
    (RelayClose::Superseded, LOST),
];

/// How the hub monitor's own Close goes on.
const HUB_CLOSES: [(HubClose, Ending); 4] = [
    (
        HubClose::ProtocolViolation,
        ending(Pace::Slow, "protocol violation"),
    ),
    (HubClose::Disconnected, DISCONNECTED),
    (HubClose::Forgotten, FORGOTTEN),
    (
        HubClose::Stopped,
        ending(Pace::Never, "the monitor stopped"),
    ),
];

/// How a link connection whose opening exchange ended as `opening` and
/// whose link ended as `link` goes on.
pub(crate) fn ended(opening: &Opening, link: &HubLink) -> Ending {
    if matches!(opening, Opening::Incompatible { .. }) {
        return INCOMPATIBLE;
    }
    match link {
        Link::Ended(Ended::Closed(reason)) => find(&RELAY_CLOSES, reason),
        Link::Ended(Ended::Left(reason)) => find(&HUB_CLOSES, reason),
        _ => LOST,
    }
}

fn find<R: PartialEq>(table: &[(R, Ending)], reason: &R) -> Ending {
    let (_, ending) = table
        .iter()
        .find(|(each, _)| each == reason)
        .expect("every reason is listed");
    *ending
}

/// One relay's redial: its backoff, and how many delays it has taken since
/// it last started again.
pub(crate) struct Redial {
    backoff: Backoff,
    attempt: u32,
}

impl Redial {
    pub(crate) fn new(backoff: Backoff) -> Self {
        Self {
            backoff,
            attempt: 0,
        }
    }

    /// The wait before the next dial after a connection that ended as
    /// `ending`, having been linked for `up`; none when it is never dialled
    /// again. `random`, a uniformly random value, picks the jitter.
    pub(crate) fn after(&mut self, ending: Ending, up: Duration, random: u64) -> Option<Duration> {
        if up >= STEADY {
            self.attempt = 0;
        }
        match ending.pace {
            Pace::Backoff => Some(self.next(random)),
            Pace::Slow => Some(slow(self.backoff.jitter_percent, random)),
            Pace::Never => None,
        }
    }

    /// The backoff's next delay.
    fn next(&mut self, random: u64) -> Duration {
        let delay = backoff::delay(self.backoff, self.attempt, random);
        self.attempt = self.attempt.saturating_add(1);
        delay
    }
}

/// The slow pace, varied by `percent` either way.
fn slow(percent: u32, random: u64) -> Duration {
    Duration::from_millis(backoff::jittered(SLOW_MS, percent, random))
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_link::Revisions;

    const STEADY_BACKOFF: Backoff = Backoff {
        initial_ms: 1000,
        cap_ms: 8000,
        jitter_percent: 0,
    };
    const SECOND: Duration = Duration::from_secs(1);

    fn seconds(waits: impl IntoIterator<Item = Option<Duration>>) -> Vec<Option<u64>> {
        let whole = |wait: Duration| wait.as_secs();
        waits.into_iter().map(|wait| wait.map(whole)).collect()
    }

    fn closed(reason: RelayClose) -> Ending {
        ended(&Opening::Pending, &Link::Ended(Ended::Closed(reason)))
    }

    fn left(reason: HubClose) -> Ending {
        ended(&Opening::Pending, &Link::Ended(Ended::Left(reason)))
    }

    /// LOSS-07 (K5-7): the delay doubles from `initial_ms` to `cap_ms` with
    /// no end. A link that dies at once, or after just under 15 seconds,
    /// keeps it climbing; one that stayed up 15 seconds starts it again.
    #[test]
    fn loss_07_the_backoff_climbs_to_its_cap_and_starts_again_only_after_15_seconds_up() {
        let mut redial = Redial::new(STEADY_BACKOFF);
        let waits: Vec<_> = (0..6)
            .map(|_| redial.after(LOST, Duration::ZERO, 0))
            .collect();
        assert_eq!(
            seconds(waits),
            [Some(1), Some(2), Some(4), Some(8), Some(8), Some(8)]
        );
        let almost = 15 * SECOND - Duration::from_nanos(1);
        assert_eq!(redial.after(LOST, almost, 0), Some(8 * SECOND));
        assert_eq!(redial.after(LOST, 15 * SECOND, 0), Some(SECOND));
        assert_eq!(redial.after(LOST, Duration::ZERO, 0), Some(2 * SECOND));
    }

    /// LOSS-07 (K8): against a refusing relay the wait is 60 seconds,
    /// varied by the backoff's jitter either way, and never grows; it
    /// leaves the backoff where it was, though a link up 15 seconds still
    /// starts that again.
    #[test]
    fn loss_07_a_refusing_relay_is_redialled_every_60_seconds_with_jitter() {
        let slow = ending(Pace::Slow, "busy");
        let mut redial = Redial::new(STEADY_BACKOFF);
        redial.after(LOST, Duration::ZERO, 0);
        for _ in 0..3 {
            assert_eq!(redial.after(slow, Duration::ZERO, 0), Some(60 * SECOND));
        }
        assert_eq!(redial.after(LOST, Duration::ZERO, 0), Some(2 * SECOND));
        redial.after(slow, 15 * SECOND, 0);
        assert_eq!(redial.after(LOST, Duration::ZERO, 0), Some(SECOND));

        let jittery = Backoff {
            jitter_percent: 20,
            ..STEADY_BACKOFF
        };
        let mut redial = Redial::new(jittery);
        let at = |redial: &mut Redial, random| redial.after(slow, Duration::ZERO, random);
        assert_eq!(at(&mut redial, 0), Some(48 * SECOND));
        assert_eq!(at(&mut redial, 12_000), Some(60 * SECOND));
        assert_eq!(at(&mut redial, 24_000), Some(72 * SECOND));
        assert_eq!(at(&mut redial, 24_001), Some(48 * SECOND));
    }

    /// LOSS-07 (K10): after "forgotten" and after its own user's
    /// disconnect, nothing is ever dialled again.
    #[test]
    fn loss_07_final_endings_are_never_redialled() {
        let mut redial = Redial::new(STEADY_BACKOFF);
        for reason in [HubClose::Disconnected, HubClose::Forgotten] {
            assert_eq!(redial.after(left(reason), 15 * SECOND, 0), None);
        }
        assert_eq!(
            redial.after(closed(RelayClose::NotPaired), Duration::ZERO, 0),
            None
        );
    }

    /// LOSS-07 (K6, K8, K10): how each ending goes on, and the word its
    /// rows give.
    #[test]
    fn loss_07_each_ending_has_its_pace() {
        let paces = [
            (RelayClose::Cut, Pace::Slow, "cut"),
            (RelayClose::Stopping, Pace::Backoff, "relay stopping"),
            (RelayClose::Restarting, Pace::Backoff, "upgrade"),
            (
                RelayClose::NotPaired,
                Pace::Never,
                "the relay no longer remembers this monitor",
            ),
            (RelayClose::OnHold, Pace::Slow, "on hold"),
            (RelayClose::Busy, Pace::Slow, "busy"),
            (RelayClose::Replaced, Pace::Slow, "replaced"),
            (
                RelayClose::ProtocolViolation,
                Pace::Slow,
                "protocol violation",
            ),
            (RelayClose::Superseded, Pace::Backoff, "link lost"),
        ];
        for (reason, pace, why) in paces {
            assert_eq!(closed(reason), Ending { pace, why }, "{reason:?}");
        }
        let ours = [
            (
                HubClose::ProtocolViolation,
                Pace::Slow,
                "protocol violation",
            ),
            (HubClose::Disconnected, Pace::Never, "disconnected"),
            (HubClose::Forgotten, Pace::Never, "forgotten"),
            (HubClose::Stopped, Pace::Never, "the monitor stopped"),
        ];
        for (reason, pace, why) in ours {
            assert_eq!(left(reason), Ending { pace, why }, "{reason:?}");
        }
        for link in [
            Link::Ended(Ended::Lost),
            Link::Ended(Ended::Failed),
            Link::Pending,
        ] {
            assert_eq!(ended(&Opening::Pending, &link), LOST);
        }
        let theirs = Revisions::new(&[2]).unwrap();
        let incompatible = Opening::Incompatible { theirs };
        let ending = ended(&incompatible, &Link::Ended(Ended::Failed));
        assert_eq!(ending, ending_of(Pace::Slow, "incompatible"));
    }

    fn ending_of(pace: Pace, why: &'static str) -> Ending {
        Ending { pace, why }
    }

    /// REV-02 and K8 (#508): a relay that shares no link revision with
    /// this monitor is redialled every 60 seconds, varied either way by
    /// `retry.jitter_percent`, however short the ordinary redial and
    /// however often it refuses.
    #[test]
    fn rev_02_an_incompatible_relay_is_redialled_every_60_seconds() {
        let theirs = Revisions::new(&[2, 3]).unwrap();
        let ending = ended(&Opening::Incompatible { theirs }, &Link::Pending);
        assert_eq!(ending, INCOMPATIBLE);
        let quick = Backoff {
            initial_ms: 200,
            cap_ms: 30_000,
            jitter_percent: 20,
        };
        let mut redial = Redial::new(quick);
        for (random, seconds) in [(0, 48), (12_000, 60), (24_000, 72), (12_000, 60)] {
            let wait = redial.after(ending, Duration::ZERO, random);
            assert_eq!(wait, Some(seconds * SECOND), "random {random}");
        }
    }
}
