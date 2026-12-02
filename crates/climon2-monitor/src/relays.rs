//! What the links dialog lists of each remembered relay (#512; the links
//! dialog resolution of #474, items 2 to 4): its name, its link's state,
//! the release its relay last named, its address, when it last linked, its
//! key fingerprint and pairing date, why its link is down and what happens
//! next, and which of disconnect, reconnect and pair again apply. Pure:
//! the time is the links' clock's. Every text a relay or its record
//! supplies is shown literally.
use crate::{
    redial,
    registry::literal,
    remote::{Known, Standing},
};
use climon2_core::calendar;
use climon2_link::PublicKey;
use std::time::Instant;

/// A relay this hub monitor has just paired with, as its user sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paired {
    /// The name it is remembered by: the user's name for a relay already
    /// remembered, and otherwise the one it suggested, with the first free
    /// suffix when another relay has that name (CM12).
    pub name: String,
    /// The relay's key fingerprint, to compare with the relay's screen.
    pub fingerprint: String,
    /// The relay's key.
    pub relay: PublicKey,
    /// The name the relay suggested, as it may be shown.
    pub suggested: String,
    /// Whether the relay was already remembered: this pairing replaced its
    /// record.
    pub known: bool,
}

impl std::fmt::Display for Paired {
    /// How a pairing is reported (CM15): the relay's name and its key
    /// fingerprint, to compare with the relay's screen.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "paired with {} (key fingerprint {})",
            self.name, self.fingerprint
        )
    }
}

/// A remembered relay as the links dialog lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayView {
    pub relay: PublicKey,
    pub name: String,
    /// `Linked`, `Link lost`, `On hold`, `Relay full`, `Upgrade`,
    /// `Disconnected` or `Pair again`; `Dialling` until the first dial since the monitor
    /// started or its user acted says how it went.
    pub state: &'static str,
    /// The release its relay named when it last linked in this run.
    pub release: Option<String>,
    pub address: String,
    /// The day it last linked, in UTC, or `never`.
    pub last_linked: String,
    pub fingerprint: String,
    /// The day it was paired, in UTC.
    pub paired: String,
    /// While its link is down: why, and what happens next.
    pub down: Option<String>,
    pub offers: Offers,
}

/// Which link actions apply to a relay now (#474, item 4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Offers {
    /// It is dialled or linked, and disconnecting it stops that.
    pub disconnect: bool,
    /// It is disconnected, or waits to be dialled again: reconnecting
    /// dials it at once.
    pub reconnect: bool,
    /// Its relay forgot this hub monitor: only pairing again with a new
    /// PIN links it.
    pub pair_again: bool,
}

/// The state of a relay that forgot this hub monitor (#474, item 2).
pub(crate) const PAIR_AGAIN: &str = "Pair again";
const LINKED: &str = "Linked";

/// How the links dialog lists `known`, its link standing as `standing`
/// says at `now` on the links' clock.
pub(crate) fn view(known: &Known, standing: Standing, now: Instant) -> RelayView {
    let name = literal(&known.name);
    let down = match standing {
        Standing::Down { ending, next } => Some(crate::down::reason(&name, ending, next, now)),
        _ => None,
    };
    RelayView {
        relay: known.key,
        state: state(standing),
        release: known.release.clone(),
        address: literal(&known.address),
        last_linked: known
            .last_linked_at
            .map_or_else(|| "never".to_owned(), calendar::date),
        fingerprint: known.key.fingerprint(),
        paired: calendar::date(known.paired_at),
        down,
        offers: offers(known, standing),
        name,
    }
}

/// `view` as a monitor holding the links lists it.
pub(crate) fn live(view: RelayView) -> RelayView {
    view
}

/// `view` as a monitor that does not hold the links lists it (#513, D14):
/// with no live state, `-` for its state, and no action offered.
pub(crate) fn read_only(view: RelayView) -> RelayView {
    RelayView {
        state: "-",
        release: None,
        down: None,
        offers: Offers::default(),
        ..view
    }
}

/// The state a relay's link standing as `standing` shows.
pub(crate) fn state(standing: Standing) -> &'static str {
    match standing {
        Standing::Dialling => crate::down::Label::Dialling.text(),
        Standing::Linked => LINKED,
        Standing::Down { ending, .. } if ending == redial::NOT_PAIRED => PAIR_AGAIN,
        Standing::Down { ending, .. } => ending.label.text(),
    }
}

/// Which link actions apply to `known`, its link standing as `standing`
/// says.
fn offers(known: &Known, standing: Standing) -> Offers {
    let pair_again = state(standing) == PAIR_AGAIN;
    let waiting = matches!(standing, Standing::Down { next: Some(_), .. });
    Offers {
        disconnect: !pair_again && !known.disconnected,
        reconnect: !pair_again && (known.disconnected || waiting),
        pair_again,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{down::Behind, redial};
    use std::time::Duration;

    fn known() -> Known {
        Known {
            key: PublicKey::from_bytes([7; 32]),
            name: "build\u{1b}box".to_owned(),
            address: "10.0.0.5:7222".to_owned(),
            paired_at: 20_785 * 86_400 + 3600,
            last_linked_at: None,
            disconnected: false,
            forgotten_by_relay: false,
            release: Some("0.4.2".to_owned()),
        }
    }

    fn down(ending: redial::Ending, next: Option<Instant>) -> Standing {
        Standing::Down { ending, next }
    }

    /// #474, items 2 and 3: a relay's row, with its text shown literally
    /// and its dates in UTC.
    #[test]
    fn a_relay_is_listed_with_its_record_and_its_link() {
        let now = Instant::now();
        let mut known = known();
        let linked = view(&known, Standing::Linked, now);
        assert_eq!(
            linked,
            RelayView {
                relay: known.key,
                name: "build\\u{1b}box".to_owned(),
                state: "Linked",
                release: Some("0.4.2".to_owned()),
                address: "10.0.0.5:7222".to_owned(),
                last_linked: "never".to_owned(),
                fingerprint: known.key.fingerprint(),
                paired: "2026-11-28".to_owned(),
                down: None,
                offers: Offers {
                    disconnect: true,
                    reconnect: false,
                    pair_again: false,
                },
            }
        );
        known.last_linked_at = Some(20_786 * 86_400);
        known.address = "host\n:1".to_owned();
        let lost = view(
            &known,
            down(redial::LOST, Some(now + Duration::from_secs(3))),
            now,
        );
        assert_eq!(lost.last_linked, "2026-11-29");
        assert_eq!(lost.address, "host\\n:1");
        assert_eq!(
            lost.down.as_deref(),
            Some("link lost; redialling, next attempt in 3s")
        );
    }

    /// #474, item 2, and spec #705, A4: the seven states, and Dialling
    /// until a dial says how it went.
    #[test]
    fn each_standing_shows_its_state() {
        use climon2_link::{Ended, Link, Opening, RelayClose};
        let refused = Link::Ended(Ended::Closed(RelayClose::Full));
        let full = redial::ended(&Opening::Pending, &refused);
        let states = [
            (Standing::Dialling, "Dialling"),
            (Standing::Linked, "Linked"),
            (down(redial::LOST, None), "Link lost"),
            (down(full, None), "Relay full"),
            (down(redial::DISCONNECTED, None), "Disconnected"),
            (down(redial::NOT_PAIRED, None), "Pair again"),
            (down(redial::incompatible(Behind::Monitor), None), "Upgrade"),
            (down(redial::FORGOTTEN, None), "Disconnected"),
        ];
        for (standing, shown) in states {
            assert_eq!(state(standing), shown, "{standing:?}");
        }
    }

    /// #474, item 4: disconnect while dialled, reconnect while
    /// disconnected or waiting to be dialled again, and only pair again
    /// once the relay forgot this hub monitor.
    #[test]
    fn each_relay_offers_the_actions_that_apply() {
        let soon = Some(Instant::now());
        let mut known = known();
        let offered = |known: &Known, standing| {
            let Offers {
                disconnect,
                reconnect,
                pair_again,
            } = offers(known, standing);
            (disconnect, reconnect, pair_again)
        };
        assert_eq!(offered(&known, Standing::Dialling), (true, false, false));
        assert_eq!(offered(&known, Standing::Linked), (true, false, false));
        assert_eq!(
            offered(&known, down(redial::LOST, soon)),
            (true, true, false)
        );
        assert_eq!(
            offered(&known, down(redial::LOST, None)),
            (true, false, false)
        );
        assert_eq!(
            offered(&known, down(redial::NOT_PAIRED, None)),
            (false, false, true)
        );
        known.disconnected = true;
        let disconnected = down(redial::DISCONNECTED, None);
        assert_eq!(offered(&known, disconnected), (false, true, false));
        assert_eq!(
            offered(&known, down(redial::NOT_PAIRED, None)),
            (false, false, true)
        );
    }

    /// CM15: a pairing names the relay and its key fingerprint.
    #[test]
    fn a_pairing_is_reported_with_the_relays_name_and_fingerprint() {
        let relay = PublicKey::from_bytes([7; 32]);
        let paired = Paired {
            name: "buildbox-2".to_owned(),
            fingerprint: relay.fingerprint(),
            relay,
            suggested: "buildbox".to_owned(),
            known: false,
        };
        assert_eq!(
            paired.to_string(),
            format!(
                "paired with buildbox-2 (key fingerprint {})",
                relay.fingerprint()
            )
        );
    }
}
