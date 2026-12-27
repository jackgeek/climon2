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
    state::SessionState,
    transport_line::{self, TransportView},
    transports::Stands,
};
use climon2_core::calendar;
use climon2_link::PublicKey;
use std::time::Instant;

/// A relay this hub monitor has just paired with, as its user sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paired {
    /// The name it is remembered by: the one given for it, or else the
    /// user's name for a relay already remembered, or else the one it
    /// suggested; with the first free suffix when another relay has that
    /// name (CM12).
    pub name: String,
    /// The relay's key fingerprint, to compare with the relay's screen.
    pub fingerprint: String,
    /// The relay's key.
    pub relay: PublicKey,
    /// The name the relay suggested, as it may be shown, or `relay` when
    /// no relay can have that one (#1199).
    pub suggested: String,
    /// The name it was to have and another relay has.
    pub taken: Option<String>,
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
    /// `Disconnected`, `Pair again` or `No transport`; `Dialling` until the
    /// first dial since the monitor started or its user acted says how it
    /// went.
    pub state: &'static str,
    /// The state `state` shows (#848), which its STATE column is drawn in:
    /// none while `Linked`, which takes the default colours.
    pub value: Option<SessionState>,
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
    /// Its transport plugin, when its record names one (#2404).
    pub transport: Option<TransportView>,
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
    /// Its transport plugin asks its user something, which
    /// [`Monitor::prompt`](crate::Monitor::prompt) gives.
    pub answer: bool,
}

const LINKED: &str = "Linked";

/// How the links dialog lists `known`, its link standing as `standing`
/// says at `now` on the links' clock, and the monitor's transport plugins
/// as `stands` does.
pub(crate) fn view(
    known: &Known,
    standing: Standing,
    (now, stands): (Instant, &Stands),
) -> RelayView {
    let name = literal(&known.name);
    let down = match standing {
        Standing::Down { ending, next } => {
            let why = transport_line::known_down(known, ending, stands);
            Some(crate::down::reason(&name, (ending, &why), next, now))
        }
        _ => None,
    };
    RelayView {
        relay: known.key,
        state: state(standing),
        value: value(standing),
        release: known.release.clone(),
        address: literal(&known.address),
        last_linked: known
            .last_linked_at
            .map_or_else(|| "never".to_owned(), calendar::date),
        fingerprint: known.key.fingerprint(),
        paired: calendar::date(known.paired_at),
        down,
        transport: transport_line::view(known, standing, stands),
        offers: offers(known, standing, stands),
        name,
    }
}

/// The state a relay's link standing as `standing` shows.
pub(crate) fn state(standing: Standing) -> &'static str {
    value(standing).map_or(LINKED, SessionState::text)
}

/// The state value of a relay's link standing as `standing`: none while
/// it is linked.
fn value(standing: Standing) -> Option<SessionState> {
    match standing {
        Standing::Dialling => Some(SessionState::Dialling),
        Standing::Linked => None,
        Standing::Down { ending, .. } => Some(downed(ending)),
    }
}

/// The state of a relay whose link is down after `ending`: the label its
/// rows show, but for the two endings only a relay's own state names.
fn downed(ending: redial::Ending) -> SessionState {
    match ending {
        redial::NOT_PAIRED => SessionState::PairAgain,
        redial::NO_TRANSPORT => SessionState::NoTransport,
        _ => ending.label.state(),
    }
}

/// Which link actions apply to `known`, its link standing as `standing`
/// says and the monitor's transport plugins as `stands` does.
fn offers(known: &Known, standing: Standing, stands: &Stands) -> Offers {
    let pair_again = value(standing) == Some(SessionState::PairAgain);
    let waiting = matches!(standing, Standing::Down { next: Some(_), .. });
    let stood = known.transport.as_ref().and_then(|name| stands.get(name));
    Offers {
        disconnect: !pair_again && !known.disconnected,
        reconnect: !pair_again && (known.disconnected || waiting),
        pair_again,
        answer: stood.is_some_and(|stood| stood.prompt.is_some()),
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
            transport: None,
            reached: None,
        }
    }

    fn down(ending: redial::Ending, next: Option<Instant>) -> Standing {
        Standing::Down { ending, next }
    }

    /// #474, items 2 and 3: a relay's row, with its text shown literally
    /// and its dates in UTC.
    #[test]
    fn a_relay_is_listed_with_its_record_and_its_link() {
        let now = climon2_platform::clock::epoch();
        let mut known = known();
        let linked = view(&known, Standing::Linked, (now, &Stands::new()));
        assert_eq!(
            linked,
            RelayView {
                relay: known.key,
                name: "build\\u{1b}box".to_owned(),
                state: "Linked",
                value: None,
                release: Some("0.4.2".to_owned()),
                address: "10.0.0.5:7222".to_owned(),
                last_linked: "never".to_owned(),
                fingerprint: known.key.fingerprint(),
                paired: "2026-11-28".to_owned(),
                down: None,
                transport: None,
                offers: Offers {
                    disconnect: true,
                    reconnect: false,
                    pair_again: false,
                    answer: false,
                },
            }
        );
        known.last_linked_at = Some(20_786 * 86_400);
        known.address = "host\n:1".to_owned();
        let lost = view(
            &known,
            down(redial::LOST, Some(now + Duration::from_secs(3))),
            (now, &Stands::new()),
        );
        assert_eq!(lost.last_linked, "2026-11-29");
        assert_eq!(lost.address, "host\\n:1");
        assert_eq!(
            lost.down.as_deref(),
            Some("link lost; redialling, next attempt in 3s")
        );
    }

    /// #474, item 2, and spec #705, A4: the eight states, and Dialling
    /// until a dial says how it went.
    #[test]
    fn each_standing_shows_its_state() {
        use climon2_link::{Ended, Link, Opening, RelayClose};
        let refused = Link::Ended(Ended::Closed(RelayClose::Full));
        let full = redial::ended(&Opening::Pending, &refused);
        let cut = redial::ended(
            &Opening::Pending,
            &Link::Ended(Ended::Closed(RelayClose::Cut)),
        );
        let states = [
            (Standing::Dialling, "Dialling", Some(SessionState::Dialling)),
            (Standing::Linked, "Linked", None),
            (
                down(redial::LOST, None),
                "Link lost",
                Some(SessionState::LinkLost),
            ),
            (down(cut, None), "On hold", Some(SessionState::OnHold)),
            (
                down(full, None),
                "Relay full",
                Some(SessionState::RelayFull),
            ),
            (
                down(redial::DISCONNECTED, None),
                "Disconnected",
                Some(SessionState::LinkDisconnected),
            ),
            (
                down(redial::NOT_PAIRED, None),
                "Pair again",
                Some(SessionState::PairAgain),
            ),
            (
                down(redial::incompatible(Behind::Monitor), None),
                "Upgrade",
                Some(SessionState::Upgrade),
            ),
            (
                down(redial::NO_TRANSPORT, None),
                "No transport",
                Some(SessionState::NoTransport),
            ),
            (
                down(redial::FORGOTTEN, None),
                "Disconnected",
                Some(SessionState::LinkDisconnected),
            ),
        ];
        for (standing, shown, wanted) in states {
            assert_eq!(
                (state(standing), value(standing)),
                (shown, wanted),
                "{standing:?}"
            );
        }
    }

    /// #474, item 4: disconnect while dialled, reconnect while
    /// disconnected or waiting to be dialled again, and only pair again
    /// once the relay forgot this hub monitor.
    #[test]
    fn each_relay_offers_the_actions_that_apply() {
        let soon = Some(climon2_platform::clock::epoch());
        let mut known = known();
        let offered = |known: &Known, standing| {
            let Offers {
                disconnect,
                reconnect,
                pair_again,
                answer,
            } = offers(known, standing, &Stands::new());
            assert!(!answer, "no plugin asks");
            (disconnect, reconnect, pair_again)
        };
        assert_eq!(offered(&known, Standing::Dialling), (true, false, false));
        assert_eq!(offered(&known, Standing::Linked), (true, false, false));
        assert_eq!(
            offered(&known, down(redial::LOST, soon)),
            (true, true, false)
        );
        assert_eq!(
            offered(&known, down(redial::NO_TRANSPORT, soon)),
            (true, true, false),
            "reconnecting looks for the plugin at once"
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
            taken: Some("buildbox".to_owned()),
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
