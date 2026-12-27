//! What a hub monitor shows of its links (#511; the selector resolution of
//! #199, items 2 and 3): the label every row of a relay whose link is down
//! says in place of its status, and the status strip above the selector's
//! footer. While a row whose link is down is highlighted the strip names
//! its relay, why the link is down and what happens next; otherwise it
//! gives one state mark per relay. Pure: the time is the links' clock's.
use crate::{
    redial::{self, Ending, Pace},
    state::SessionState,
};
use climon2_link::Revisions;
use std::time::{Duration, Instant};

/// What every row of a relay whose link is down says, unless its outcome
/// is final. Every way a link ends maps onto one of these (`redial.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Label {
    /// The link was lost, or ended in a way that mends itself: it is
    /// redialled after the backoff.
    LinkLost,
    /// The relay refuses this monitor for now (its user cut the link or
    /// holds it, or another hub monitor has it): it is retried every
    /// minute.
    OnHold,
    /// The relay has as many linked monitors of this home as it takes
    /// (spec #705, A4): it is retried every minute.
    RelayFull,
    /// The two share no link revision, and this machine must upgrade.
    Upgrade(Behind),
    /// It is not dialled: its user disconnected it, or the pairing is over.
    Disconnected,
    /// A dial its user asked for, or a pairing again, is under way (owner
    /// decision on #512, 2026-11-29): nothing says Disconnected meanwhile.
    Dialling,
}

impl Label {
    /// The state it shows: a relay not dialled is ST-15, not the local
    /// `Disconnected` it reads as.
    pub(crate) fn state(self) -> SessionState {
        match self {
            Self::Upgrade(_) => SessionState::Upgrade,
            Self::Disconnected => SessionState::LinkDisconnected,
            retried => retried.retrying(),
        }
    }

    /// The state of a link that is retried, or being dialled.
    fn retrying(self) -> SessionState {
        match self {
            Self::LinkLost => SessionState::LinkLost,
            Self::OnHold => SessionState::OnHold,
            Self::RelayFull => SessionState::RelayFull,
            _ => SessionState::Dialling,
        }
    }
}

/// The machine that must upgrade when the two ends share no link revision
/// (V15): the one whose newest revision is the older.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Behind {
    Relay,
    Monitor,
}

impl Behind {
    /// Which of a monitor supporting `ours` and a relay supporting
    /// `theirs` must upgrade.
    pub(crate) fn of(ours: &Revisions, theirs: &Revisions) -> Self {
        [Self::Relay, Self::Monitor][usize::from(ours.is_behind(theirs))]
    }

    /// The machine, as the hub monitor names it to its user: the relay by
    /// `relay`, the name the user knows it by.
    pub(crate) fn machine(self, relay: &str) -> &str {
        match self {
            Self::Relay => relay,
            Self::Monitor => "this machine",
        }
    }
}

/// The strip's mark for a relay that is linked.
const LINKED: char = '●';
/// The strip's mark for a relay that is not.
const UNLINKED: char = '○';

/// The strip while no row whose link is down is highlighted: each relay's
/// mark, then its name, in the order given.
pub(crate) fn summary<'a>(links: impl IntoIterator<Item = (&'a str, bool)>) -> String {
    let marked = |(name, linked): (&str, bool)| {
        let mark = [UNLINKED, LINKED][usize::from(linked)];
        format!("{mark} {name}")
    };
    links.into_iter().map(marked).collect::<Vec<_>>().join("  ")
}

/// The strip while a row of the relay called `relay` is highlighted, its
/// link down after `ending` and dialled again at `next`, if ever, on the
/// links' clock, which reads `now`: the relay, why, and what happens next.
/// `ended` is as [`reason`] takes it.
pub(crate) fn explained(
    relay: &str,
    ended: (Ending, &str),
    next: Option<Instant>,
    now: Instant,
) -> String {
    format!("{UNLINKED} {relay}: {}", reason(relay, ended, next, now))
}

/// The strip while a row of the relay called `relay` is highlighted, a
/// dial of it under way.
pub(crate) fn dialling(relay: &str) -> String {
    format!("{UNLINKED} {relay}: {DIALLING}")
}

/// Why a row of a relay being dialled is not live, as its top row and its
/// overlay say.
pub(crate) const DIALLING: &str = "dialling";

/// Where a hub user finds the monitors of the home that hold a relay's
/// slots or its budget (#781, item 3): said after why with `Relay full`
/// and with a stream awaiting the relay's resources.
pub(crate) const SEE_LIST: &str = " (see c2 monitor list)";

/// Why the link to the relay called `relay` is down after `ending`, for
/// `why` as `transport_line.rs` words it, and
/// what happens next, dialled again at `next`, if ever, on the links'
/// clock, which reads `now`: as the strip and the links dialog's detail
/// strip say it (#474, item 3).
pub(crate) fn reason(
    relay: &str,
    (ending, why): (Ending, &str),
    next: Option<Instant>,
    now: Instant,
) -> String {
    let then = match next {
        Some(next) => redialled(relay, ending, next.saturating_duration_since(now)),
        None => stopped(ending).to_owned(),
    };
    let listed = ["", SEE_LIST][usize::from(ending.label == Label::RelayFull)];
    format!("{why}{listed}; {then}")
}

/// What happens next to a relay called `relay` dialled again in `wait`
/// after `ending`: redialled after the backoff, retried every minute, or
/// retried every minute until the machine behind upgrades. One that needs
/// its transport is not dialled then, but looked at again.
fn redialled(relay: &str, ending: Ending, wait: Duration) -> String {
    if ending == redial::NO_TRANSPORT {
        return "checking again every minute".to_owned();
    }
    let lead = match (ending.label, ending.pace) {
        (Label::Upgrade(behind), _) => format!("upgrade climon2 on {}", behind.machine(relay)),
        (_, Pace::Slow) => "retrying every minute".to_owned(),
        _ => "redialling".to_owned(),
    };
    format!("{lead}, next attempt {}", when(wait))
}

/// When the next attempt comes, `wait` from now, in whole seconds rounded
/// up: a wait of none, or one already over, is now.
fn when(wait: Duration) -> String {
    let seconds = wait.as_millis().div_ceil(1000);
    if seconds == 0 {
        return "now".to_owned();
    }
    format!("in {seconds}s")
}

/// What happens to a relay that is never dialled again after `ending`.
fn stopped(ending: Ending) -> &'static str {
    let said = [
        (redial::DISCONNECTED, "not dialling until you reconnect it"),
        (redial::NOT_PAIRED, "not dialling until you pair again"),
    ];
    said.iter()
        .find(|(each, _)| *each == ending)
        .map_or("not dialling", |(_, then)| then)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::redial::LOST;
    use climon2_link::{Ended, HubClose, Link, Opening, RelayClose};

    const SECOND: Duration = Duration::from_secs(1);

    fn revisions(list: &[u16]) -> Revisions {
        Revisions::new(list).unwrap()
    }

    fn closed(reason: RelayClose) -> Ending {
        redial::ended(&Opening::Pending, &Link::Ended(Ended::Closed(reason)))
    }

    /// SEL-05 (#199, item 2; spec #705, A4): the five labels a down
    /// relay's rows say.
    #[test]
    fn sel_05_a_down_relays_rows_say_one_of_five_labels() {
        let labels = [
            Label::LinkLost,
            Label::OnHold,
            Label::RelayFull,
            Label::Upgrade(Behind::Relay),
            Label::Upgrade(Behind::Monitor),
            Label::Disconnected,
        ];
        assert_eq!(
            labels.map(|label| label.state().text()),
            [
                "Link lost",
                "On hold",
                "Relay full",
                "Upgrade",
                "Upgrade",
                "Disconnected"
            ]
        );
        assert_eq!(
            labels.map(Label::state),
            [
                SessionState::LinkLost,
                SessionState::OnHold,
                SessionState::RelayFull,
                SessionState::Upgrade,
                SessionState::Upgrade,
                SessionState::LinkDisconnected
            ]
        );
    }

    /// V15: the machine to upgrade is the one whose newest revision is the
    /// older, named as the hub monitor's user knows it.
    /// Owner decision on #512 (2026-11-29): a dial its user asked for
    /// says `Dialling` in the rows, and the strip over them names it.
    #[test]
    fn a_relay_being_dialled_says_so_in_its_rows_and_strip() {
        assert_eq!(Label::Dialling.state(), SessionState::Dialling);
        assert_eq!(Label::Dialling.state().text(), "Dialling");
        assert_eq!(dialling("buildbox"), "○ buildbox: dialling");
    }

    #[test]
    fn the_machine_to_upgrade_is_the_one_behind() {
        let behind = Behind::of(&revisions(&[2, 3]), &revisions(&[1]));
        assert_eq!(behind, Behind::Relay);
        assert_eq!(behind.machine("buildbox"), "buildbox");
        let behind = Behind::of(&revisions(&[1]), &revisions(&[2]));
        assert_eq!(behind, Behind::Monitor);
        assert_eq!(behind.machine("buildbox"), "this machine");
        let even = Behind::of(&revisions(&[1, 2]), &revisions(&[2]));
        assert_eq!(even, Behind::Relay, "an equal newest is not behind");
    }

    /// SEL-06 (#199, item 3): with no down row highlighted, the strip has
    /// one state mark per relay, in order: filled while linked.
    #[test]
    fn sel_06_the_summary_marks_each_relay_linked_or_not() {
        let links = [("buildbox", true), ("mac-mini", false), ("yak", true)];
        assert_eq!(summary(links), "● buildbox  ○ mac-mini  ● yak");
        assert_eq!(summary([("solo", false)]), "○ solo");
        assert_eq!(summary([]), "");
    }

    /// SEL-06 (#199, item 3): over a down relay's row, the strip names the
    /// relay and the reason, then what happens next: redialling with the
    /// next attempt in whole seconds rounded up, retrying every minute
    /// while refused, which machine to upgrade, or not dialling.
    #[test]
    fn sel_06_the_strip_says_why_a_relay_is_down_and_what_happens_next() {
        let now = climon2_platform::clock::epoch();
        let at = |wait: Duration| Some(now + wait);
        let millisecond = Duration::from_millis(1);
        let cases = [
            (
                LOST,
                at(8 * SECOND),
                "link lost; redialling, next attempt in 8s",
            ),
            (
                LOST,
                at(7 * SECOND + millisecond),
                "link lost; redialling, next attempt in 8s",
            ),
            (
                LOST,
                at(millisecond),
                "link lost; redialling, next attempt in 1s",
            ),
            (
                LOST,
                at(Duration::ZERO),
                "link lost; redialling, next attempt now",
            ),
            (
                closed(RelayClose::Stopping),
                at(2 * SECOND),
                "relay stopping; redialling, next attempt in 2s",
            ),
            (
                closed(RelayClose::OnHold),
                at(60 * SECOND),
                "on hold; retrying every minute, next attempt in 60s",
            ),
            (
                closed(RelayClose::Full),
                at(60 * SECOND),
                "relay full (see c2 monitor list); retrying every minute, next attempt in 60s",
            ),
            (
                closed(RelayClose::Cut),
                at(72 * SECOND),
                "cut; retrying every minute, next attempt in 72s",
            ),
            (
                closed(RelayClose::ProtocolViolation),
                at(48 * SECOND),
                "protocol violation; retrying every minute, next attempt in 48s",
            ),
            (
                redial::incompatible(Behind::Monitor),
                at(42 * SECOND),
                "incompatible; upgrade climon2 on this machine, next attempt in 42s",
            ),
            (
                redial::incompatible(Behind::Relay),
                at(42 * SECOND),
                "incompatible; upgrade climon2 on buildbox, next attempt in 42s",
            ),
            (
                redial::DISCONNECTED,
                None,
                "disconnected; not dialling until you reconnect it",
            ),
            (
                closed(RelayClose::NotPaired),
                None,
                "the relay no longer remembers this monitor; not dialling until you pair again",
            ),
            (
                redial::ended(
                    &Opening::Pending,
                    &Link::Ended(Ended::Left(HubClose::Forgotten)),
                ),
                None,
                "forgotten; not dialling",
            ),
        ];
        for (ending, next, said) in cases {
            let strip = explained("buildbox", (ending, ending.why), next, now);
            assert_eq!(strip, format!("○ buildbox: {said}"), "{ending:?}");
        }
        let past = explained("buildbox", (LOST, LOST.why), Some(now), now + SECOND);
        assert_eq!(past, "○ buildbox: link lost; redialling, next attempt now");
    }
}
