//! When the hub monitor dials a relay again (#504; resolution #477): pure.
//! After an ordinary ending (link lost, relay stopping or restarting, a
//! failed dial) it waits `monitor.limits.retry`'s backoff, kept per relay,
//! which starts again from its first delay only once a link has stayed up
//! 15 seconds. Against a relay that is alive but refusing (on hold, cut,
//! busy, replaced, relay full, incompatible, protocol violation) it waits
//! 60 seconds, varied by the same jitter, with no growth. So does a relay
//! that only a transport plugin can reach while that plugin is not loaded,
//! though nothing is dialled for it (#2403). After
//! "forgotten" and after its own user's disconnect it never dials. There
//! is no attempt-count cutoff. Each ending also says what the relay's rows
//! show while its link is down (#511, `down.rs`).
//!
//! One redial attempt for one relay is a pass (#2398; resolution #901): it
//! tries its candidates, the addresses the relay may be reached at, one at
//! a time and in order, until one links or the relay answers. The backoff
//! counts passes, not candidates. An "incompatible" reply comes before the
//! pinned-key handshake, so nothing proves the relay sent it: it ends a
//! pass only when no later candidate does (#2399; [`Answer::Unproven`]).
//!
//! A relay's transport plugin may say that asking it again is worth it. Its
//! `ready` skips a wait of the ordinary backoff, and nothing else a plugin
//! says changes when a relay is dialled (#2400; [`Skips`]).

use crate::{
    down::{Behind, Label},
    supervisor::backoff,
};
use climon2_core::{config::Backoff, monitor_status::Cause};
use climon2_link::{Ended, HubClose, HubLink, Link, Opening, RelayClose, Revisions};
use std::{
    ops::ControlFlow,
    time::{Duration, Instant},
};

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

/// How one link connection to a relay ended: its cause, as the monitor's
/// status file gives it (#792), how the hub monitor goes on, why, as its
/// rows' diagnostic and its log say it, and what its rows say while it is
/// down (#199, item 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Ending {
    pub(crate) cause: Cause,
    pub(crate) pace: Pace,
    pub(crate) why: &'static str,
    pub(crate) label: Label,
}

const fn ending(cause: Cause, pace: Pace, why: &'static str, label: Label) -> Ending {
    Ending {
        cause,
        pace,
        why,
        label,
    }
}

/// A dial that reached nothing, or an established link that ended with no
/// Close.
pub(crate) const LOST: Ending =
    ending(Cause::LinkLost, Pace::Backoff, "link lost", Label::LinkLost);
/// The hub monitor's user disconnected the relay.
pub(crate) const DISCONNECTED: Ending = ending(
    Cause::Disconnected,
    Pace::Never,
    "disconnected",
    Label::Disconnected,
);
/// The relay no longer remembers this monitor: only a new pairing links
/// them again.
pub(crate) const NOT_PAIRED: Ending = ending(
    Cause::NotPaired,
    Pace::Never,
    "the relay no longer remembers this monitor",
    Label::Disconnected,
);
/// The hub monitor's user forgot the relay (#507).
pub(crate) const FORGOTTEN: Ending = ending(
    Cause::Forgotten,
    Pace::Never,
    "forgotten",
    Label::Disconnected,
);

/// Only the relay's transport plugin can use its stored address, and that
/// plugin is not loaded, so nothing was dialled (#2403; resolution #901,
/// items 18 and 19). Each pass looks at the plugin's files again. The
/// surfaces that name the plugin say more than this ending does
/// (`transport_line.rs`).
pub(crate) const NO_TRANSPORT: Ending = ending(
    Cause::NoTransport,
    Pace::Slow,
    "no transport",
    Label::Disconnected,
);

/// The relay shares no link revision with this monitor, and `behind` is
/// the machine to upgrade (#508).
pub(crate) const fn incompatible(behind: Behind) -> Ending {
    ending(
        Cause::Incompatible,
        Pace::Slow,
        "incompatible",
        Label::Upgrade(behind),
    )
}

/// How the relay's Close goes on.
const RELAY_CLOSES: [(RelayClose, Ending); 10] = [
    (
        RelayClose::Cut,
        ending(Cause::Cut, Pace::Slow, "cut", Label::OnHold),
    ),
    (
        RelayClose::Stopping,
        ending(
            Cause::RelayStopping,
            Pace::Backoff,
            "relay stopping",
            Label::LinkLost,
        ),
    ),
    (
        RelayClose::Restarting,
        ending(
            Cause::RelayRestarting,
            Pace::Backoff,
            "relay restarting for an upgrade",
            Label::LinkLost,
        ),
    ),
    (RelayClose::NotPaired, NOT_PAIRED),
    (
        RelayClose::OnHold,
        ending(Cause::OnHold, Pace::Slow, "on hold", Label::OnHold),
    ),
    (
        RelayClose::Busy,
        ending(Cause::Busy, Pace::Slow, "busy", Label::OnHold),
    ),
    (
        RelayClose::Replaced,
        ending(Cause::Replaced, Pace::Slow, "replaced", Label::OnHold),
    ),
    (RelayClose::ProtocolViolation, VIOLATION),
    (RelayClose::Superseded, LOST),
    (
        RelayClose::Full,
        ending(Cause::RelayFull, Pace::Slow, "relay full", Label::RelayFull),
    ),
];

/// Either end found the other breaking the protocol.
const VIOLATION: Ending = ending(
    Cause::ProtocolViolation,
    Pace::Slow,
    "protocol violation",
    Label::LinkLost,
);

/// How the hub monitor's own Close goes on.
const HUB_CLOSES: [(HubClose, Ending); 4] = [
    (HubClose::ProtocolViolation, VIOLATION),
    (HubClose::Disconnected, DISCONNECTED),
    (HubClose::Forgotten, FORGOTTEN),
    (
        HubClose::Stopped,
        ending(
            Cause::Stopped,
            Pace::Never,
            "the monitor stopped",
            Label::Disconnected,
        ),
    ),
];

/// How a link connection whose opening exchange ended as `opening` and
/// whose link ended as `link` goes on.
pub(crate) fn ended(opening: &Opening, link: &HubLink) -> Ending {
    if let Opening::Incompatible { theirs } = opening {
        return incompatible(Behind::of(&Revisions::published(), theirs));
    }
    match link {
        Link::Ended(Ended::Closed(reason)) => find(&RELAY_CLOSES, reason),
        Link::Ended(Ended::Left(reason)) => find(&HUB_CLOSES, reason),
        _ => LOST,
    }
}

/// What a candidate's link connection says of its relay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    /// The relay answered, as the pinned-key handshake proves: it linked,
    /// or it refused this monitor.
    Relay,
    /// Something answered before the handshake, which proves nothing of
    /// who it was.
    Unproven,
    /// Nothing answered: another key, garbage or a deadline passed.
    Nothing,
}

/// What the link connection whose opening exchange ended as `opening` and
/// whose link ended as `link` says of its relay. A reply that shares no
/// link revision is unproven, which is the working rule of #2399; to end a
/// pass at once with it, as item 13 of resolution #901 lists it, give
/// [`Answer::Relay`] for it here.
pub(crate) fn answered(opening: &Opening, link: &HubLink) -> Answer {
    let failed = matches!(link, Link::Pending | Link::Ended(Ended::Failed));
    match opening {
        _ if !failed => Answer::Relay,
        Opening::Incompatible { .. } => Answer::Unproven,
        _ => Answer::Nothing,
    }
}

/// How a pass, or a link connection, ended and how long it was linked;
/// nothing when the store withdrew it or the monitor stops.
pub(crate) type Outcome = Option<(Ending, Duration)>;

/// What trying one candidate means for its pass: the pass is over with
/// this outcome, or goes on to the next candidate. A candidate that goes
/// on may leave an ending, an unproven answer's, for a pass that no later
/// candidate ends.
pub(crate) type Tried = ControlFlow<Outcome, Option<Ending>>;

/// What a link connection that ended as `ended` says, as `answer` gives
/// it, means for its pass.
pub(crate) fn tried(answer: Answer, ended: (Ending, Duration)) -> Tried {
    match answer {
        Answer::Relay => Tried::Break(Some(ended)),
        Answer::Unproven => Tried::Continue(Some(ended.0)),
        Answer::Nothing => Tried::Continue(None),
    }
}

/// One pass: `dial` tries each of `candidates` in order, each only once
/// the one before it has failed, until one ends the pass. A pass that runs
/// out of candidates is one failed dial, however many there were: a lost
/// link, or the first ending a candidate left.
pub(crate) fn pass<C>(
    candidates: impl IntoIterator<Item = C>,
    mut dial: impl FnMut(C) -> Tried,
) -> Outcome {
    let mut left = None;
    for candidate in candidates {
        match dial(candidate) {
            Tried::Break(outcome) => return outcome,
            Tried::Continue(ending) => left = left.or(ending),
        }
    }
    Some((left.unwrap_or(LOST), Duration::ZERO))
}

/// The ending a status file gives by its `cause`, and by `behind` for an
/// incompatible one (#793): none for a cause this release does not know,
/// or an incompatible one that names no machine to upgrade.
pub(crate) fn caused(cause: Cause, behind: Option<Behind>) -> Option<Ending> {
    if cause == Cause::Incompatible {
        return behind.map(incompatible);
    }
    let relays = RELAY_CLOSES.iter().map(|(_, ending)| *ending);
    let ours = HUB_CLOSES.iter().map(|(_, ending)| *ending);
    let mut every = relays.chain(ours).chain([NO_TRANSPORT]);
    every.find(|ending| ending.cause == cause)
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

    /// The wait before the next pass after one that ended as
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

/// Which waits a plugin's `ready` may skip, for one relay (#2400;
/// resolution #901, items 14 and 15): one on the ordinary backoff, never
/// one at the slow pace. A wait that was skipped still runs: until the
/// moment it would have ended, no `ready` skips another. A pass that fails
/// at once begins the next wait at once, so one skip for each wait would
/// let a plugin that always says `ready` have its relay dialled without
/// end. This way the skipped waits never overlap, and `ready` adds at most
/// one pass for each delay the backoff has counted out in full.
#[derive(Debug, Default)]
pub(crate) struct Skips {
    /// When the wait under way ends, while `ready` may skip it.
    until: Option<Instant>,
    /// When the wait skipped last would have ended.
    skipped: Option<Instant>,
}

impl Skips {
    /// The relay waits after `ending` for its next pass at `next`, if there
    /// is to be one.
    pub(crate) fn waits(&mut self, ending: Ending, next: Option<Instant>) {
        self.until = next.filter(|_| ending.pace == Pace::Backoff);
    }

    /// The relay's plugin said `ready` by `now`: whether that ends the
    /// wait under way.
    pub(crate) fn ready(&mut self, now: Instant) -> bool {
        if self.skipped.is_some_and(|skipped| now < skipped) {
            return false;
        }
        let Some(until) = self.until.take() else {
            return false;
        };
        self.skipped = Some(until);
        true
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
        let slow = ending(Cause::Busy, Pace::Slow, "busy", Label::OnHold);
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

    /// LOSS-07 (K6, K8, K10) and SEL-05 (#199, item 2): how each ending
    /// goes on, the word its rows' diagnostic gives, and what its rows say
    /// while the link is down: every close reason maps onto one of the
    /// five labels.
    #[test]
    fn loss_07_and_sel_05_each_ending_has_its_pace_and_its_rows_label() {
        use Label::{Disconnected, LinkLost, OnHold, RelayFull};
        let paces = [
            (RelayClose::Cut, Cause::Cut, Pace::Slow, "cut", OnHold),
            (
                RelayClose::Stopping,
                Cause::RelayStopping,
                Pace::Backoff,
                "relay stopping",
                LinkLost,
            ),
            (
                RelayClose::Restarting,
                Cause::RelayRestarting,
                Pace::Backoff,
                "relay restarting for an upgrade",
                LinkLost,
            ),
            (
                RelayClose::NotPaired,
                Cause::NotPaired,
                Pace::Never,
                "the relay no longer remembers this monitor",
                Disconnected,
            ),
            (
                RelayClose::OnHold,
                Cause::OnHold,
                Pace::Slow,
                "on hold",
                OnHold,
            ),
            (RelayClose::Busy, Cause::Busy, Pace::Slow, "busy", OnHold),
            (
                RelayClose::Replaced,
                Cause::Replaced,
                Pace::Slow,
                "replaced",
                OnHold,
            ),
            (
                RelayClose::ProtocolViolation,
                Cause::ProtocolViolation,
                Pace::Slow,
                "protocol violation",
                LinkLost,
            ),
            (
                RelayClose::Superseded,
                Cause::LinkLost,
                Pace::Backoff,
                "link lost",
                LinkLost,
            ),
            (
                RelayClose::Full,
                Cause::RelayFull,
                Pace::Slow,
                "relay full",
                RelayFull,
            ),
        ];
        for (reason, cause, pace, why, label) in paces {
            let expected = Ending {
                cause,
                pace,
                why,
                label,
            };
            assert_eq!(closed(reason), expected, "{reason:?}");
        }
        let ours = [
            (
                HubClose::ProtocolViolation,
                Cause::ProtocolViolation,
                Pace::Slow,
                "protocol violation",
                LinkLost,
            ),
            (
                HubClose::Disconnected,
                Cause::Disconnected,
                Pace::Never,
                "disconnected",
                Disconnected,
            ),
            (
                HubClose::Forgotten,
                Cause::Forgotten,
                Pace::Never,
                "forgotten",
                Disconnected,
            ),
            (
                HubClose::Stopped,
                Cause::Stopped,
                Pace::Never,
                "the monitor stopped",
                Disconnected,
            ),
        ];
        for (reason, cause, pace, why, label) in ours {
            let expected = Ending {
                cause,
                pace,
                why,
                label,
            };
            assert_eq!(left(reason), expected, "{reason:?}");
        }
        for link in [
            Link::Ended(Ended::Lost),
            Link::Ended(Ended::Failed),
            Link::Pending,
        ] {
            assert_eq!(ended(&Opening::Pending, &link), LOST);
        }
        assert_eq!((LOST.cause, LOST.label), (Cause::LinkLost, LinkLost));
        // Only a newer relay can share no revision with this release, which
        // supports every one published.
        let theirs = Revisions::new(&[2]).unwrap();
        let incompatible = Opening::Incompatible { theirs };
        let ending = ended(&incompatible, &Link::Ended(Ended::Failed));
        let label = Label::Upgrade(Behind::Monitor);
        let expected = Ending {
            cause: Cause::Incompatible,
            pace: Pace::Slow,
            why: "incompatible",
            label,
        };
        assert_eq!(ending, expected);
    }

    /// TLK-06 (R14-15): the first `ready` of an ordinary wait ends it, and
    /// the rest of that wait skips no other: only from the moment it would
    /// have ended does `ready` end the wait under way then.
    #[test]
    fn tlk_06_ready_skips_a_wait_and_no_other_until_that_one_would_have_ended() {
        let start = climon2_platform::clock::epoch();
        let at = |seconds: u32| start + seconds * SECOND;
        let mut skips = Skips::default();
        assert!(!skips.ready(start), "nothing waits yet");
        skips.waits(LOST, Some(at(4)));
        assert!(skips.ready(at(1)));
        assert!(!skips.ready(at(4)), "that wait was skipped already");
        skips.waits(LOST, Some(at(9)));
        assert!(!skips.ready(at(1)));
        assert!(!skips.ready(at(4) - Duration::from_nanos(1)));
        assert!(skips.ready(at(4)));
        skips.waits(LOST, Some(at(12)));
        assert!(!skips.ready(at(9) - Duration::from_nanos(1)));
        assert!(skips.ready(at(9)));
    }

    /// TLK-06 (R15): `ready` ends no wait at the slow pace, and none of a
    /// relay that is never dialled again; neither uses up the next skip.
    #[test]
    fn tlk_06_ready_skips_no_wait_at_the_slow_pace() {
        let start = climon2_platform::clock::epoch();
        let next = Some(start + 60 * SECOND);
        let mut skips = Skips::default();
        for (ending, next) in [
            (closed(RelayClose::Busy), next),
            (incompatible(Behind::Relay), next),
            (NO_TRANSPORT, next),
            (NOT_PAIRED, None),
        ] {
            skips.waits(LOST, next);
            skips.waits(ending, next);
            assert!(!skips.ready(start), "{ending:?}");
        }
        skips.waits(LOST, next);
        assert!(skips.ready(start));
    }

    /// #2398 (resolution #901, items 4, 5, 12 and 13): a pass tries its
    /// candidates in order and stops at the first that ends it, whatever
    /// its outcome; one that runs out of candidates, or has none, is one
    /// failed dial.
    #[test]
    fn a_pass_tries_its_candidates_in_order_until_one_ends_it() {
        let refused = Some((closed(RelayClose::Busy), Duration::ZERO));
        let linked = Some((LOST, 20 * SECOND));
        for outcome in [refused, linked, None] {
            let mut tried = Vec::new();
            let over = pass(["a", "b", "c"], |candidate| {
                tried.push(candidate);
                match candidate {
                    "b" => ControlFlow::Break(outcome),
                    _ => ControlFlow::Continue(None),
                }
            });
            assert_eq!((over, tried), (outcome, vec!["a", "b"]));
        }
        let lost = Some((LOST, Duration::ZERO));
        let mut tried = Vec::new();
        let over = pass(["a", "b"], |candidate| {
            tried.push(candidate);
            ControlFlow::Continue(None)
        });
        assert_eq!((over, tried), (lost, vec!["a", "b"]));
        assert_eq!(pass([(); 0], |()| ControlFlow::Break(None)), lost);
    }

    /// #2399: an ending a candidate left ends its pass only when no later
    /// candidate does, and then with no time linked. The first one left
    /// is the one kept.
    #[test]
    fn an_ending_a_candidate_left_ends_only_a_pass_nothing_else_ends() {
        let left = |behind| ControlFlow::Continue(Some(incompatible(behind)));
        let linked = Some((LOST, 20 * SECOND));
        let mut tried = Vec::new();
        let over = pass(["a", "b", "c"], |candidate| {
            tried.push(candidate);
            match candidate {
                "a" => left(Behind::Monitor),
                "b" => ControlFlow::Break(linked),
                _ => ControlFlow::Continue(None),
            }
        });
        assert_eq!((over, tried), (linked, vec!["a", "b"]));

        let mut tried = Vec::new();
        let over = pass(["a", "b", "c", "d"], |candidate| {
            tried.push(candidate);
            match candidate {
                "b" => left(Behind::Monitor),
                "c" => left(Behind::Relay),
                _ => ControlFlow::Continue(None),
            }
        });
        let slow = Some((incompatible(Behind::Monitor), Duration::ZERO));
        assert_eq!((over, tried), (slow, vec!["a", "b", "c", "d"]));
        assert_eq!(
            pass(["a"], |_| left(Behind::Relay)).unwrap().0.pace,
            Pace::Slow
        );
    }

    /// #2398 and #2399 (resolution #901, items 12 and 13): a relay that
    /// linked or closed the link for any reason answered; a connection
    /// that failed before its link was established did not; and a reply
    /// that shares no link revision, which comes before the handshake, is
    /// unproven.
    #[test]
    fn a_relay_answered_when_it_linked_or_refused() {
        let pending = Opening::Pending;
        for (reason, _) in RELAY_CLOSES {
            let link = Link::Ended(Ended::Closed(reason));
            assert_eq!(answered(&pending, &link), Answer::Relay, "{reason:?}");
        }
        let left = Link::Ended(Ended::Left(HubClose::ProtocolViolation));
        assert_eq!(answered(&pending, &left), Answer::Relay);
        assert_eq!(answered(&pending, &Link::Ended(Ended::Lost)), Answer::Relay);
        let theirs = Revisions::new(&[2]).unwrap();
        let incompatible = Opening::Incompatible { theirs };
        for failed in [Link::Pending, Link::Ended(Ended::Failed)] {
            assert_eq!(answered(&incompatible, &failed), Answer::Unproven);
            assert_eq!(answered(&pending, &failed), Answer::Nothing);
            assert_eq!(answered(&Opening::Failed, &failed), Answer::Nothing);
        }
    }

    /// #2399: the relay's answer ends the pass with how its connection
    /// ended; an unproven one moves the pass on and leaves its ending;
    /// no answer moves it on and leaves nothing.
    #[test]
    fn only_the_relays_answer_ends_a_pass_at_once() {
        let ended = (closed(RelayClose::Busy), 3 * SECOND);
        assert_eq!(tried(Answer::Relay, ended), Tried::Break(Some(ended)));
        assert_eq!(
            tried(Answer::Unproven, ended),
            Tried::Continue(Some(ended.0))
        );
        assert_eq!(tried(Answer::Nothing, ended), Tried::Continue(None));
    }

    /// #793: every ending a link can end with is found again by the cause
    /// a status file gives, and by the machine behind for an incompatible
    /// one; an unknown cause, or an incompatible one naming no machine, is
    /// none.
    #[test]
    fn every_ending_is_found_by_its_cause() {
        let relays = RELAY_CLOSES.iter().map(|(_, ending)| *ending);
        let mut every: Vec<_> = relays
            .chain(HUB_CLOSES.iter().map(|(_, ending)| *ending))
            .collect();
        every.extend([LOST, DISCONNECTED, NOT_PAIRED, FORGOTTEN, NO_TRANSPORT]);
        for ending in every {
            assert_eq!(caused(ending.cause, None), Some(ending), "{ending:?}");
        }
        for behind in [Behind::Relay, Behind::Monitor] {
            let ending = incompatible(behind);
            assert_eq!(caused(Cause::Incompatible, Some(behind)), Some(ending));
        }
        assert_eq!(caused(Cause::Incompatible, None), None);
        assert_eq!(caused(Cause::Unknown, Some(Behind::Relay)), None);
    }

    /// REV-02 and K8 (#508): a relay that shares no link revision with
    /// this monitor is redialled every 60 seconds, varied either way by
    /// `retry.jitter_percent`, however short the ordinary redial and
    /// however often it refuses.
    #[test]
    fn rev_02_an_incompatible_relay_is_redialled_every_60_seconds() {
        let theirs = Revisions::new(&[2, 3]).unwrap();
        let ending = ended(&Opening::Incompatible { theirs }, &Link::Pending);
        assert_eq!(ending, incompatible(Behind::Monitor));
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
