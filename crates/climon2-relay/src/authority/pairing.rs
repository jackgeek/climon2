//! Pairing and forgetting: how a new pairing, a failed pairing attempt and
//! a forgotten hub monitor change the relay's consent (U11, RT10, RT12).
use super::{Authority, Consent, RESERVED};
use climon2_link::{PublicKey, RelayClose, Time};
use std::net::SocketAddr;

impl Authority {
    /// The relay's user forgot the hub monitor `key`, remembered as
    /// `name`, at `wall` (RT12, ST8): its link closes now as "not paired",
    /// the relay waits for it no more and is reserved for it no more, and
    /// an event line says so.
    pub(crate) fn forget(&mut self, key: &PublicKey, name: &str, wall: u64) {
        let fingerprint = key.fingerprint();
        self.event(wall, &format!("forgot {name} {fingerprint}"));
        if let Consent::Accepting { linked, reserved } = &mut self.consent {
            *reserved = reserved.filter(|(newly, _)| newly != key);
            if linked.as_ref().is_some_and(|home| home.key() == *key) {
                self.release(RelayClose::NotPaired, wall);
            }
        }
        self.lost = self
            .lost
            .take()
            .filter(|lost| lost.fingerprint != fingerprint);
    }

    /// A pairing attempt from `from` failed at `wall`, leaving `left`
    /// attempts (RT10): the pair box and an event line say so.
    pub(crate) fn failed(&mut self, from: SocketAddr, left: u8, wall: u64) {
        let attempts = ["attempts", "attempt"][usize::from(left == 1)];
        self.event(
            wall,
            &format!(
                "pairing attempt failed from {from} (unauthenticated): {left} {attempts} left"
            ),
        );
        self.failed = Some(from);
    }

    /// The relay's user minted an invitation: no attempt at it failed yet.
    pub(crate) fn minted(&mut self) {
        tracing::info!("relay invitation minted");
        self.failed = None;
    }

    /// The hub monitor `hub`, named `name`, has just paired, at `now` and
    /// `wall` (U11): an event line names it (P23, RT10), a hold is lifted,
    /// the current link closes as replaced, and only `hub` is admitted
    /// until it links or [`RESERVED`] passes.
    pub(crate) fn paired(&mut self, hub: PublicKey, name: &str, now: Time, wall: u64) {
        self.event(wall, &format!("paired with {name} {}", hub.fingerprint()));
        self.release(RelayClose::Replaced, wall);
        let until = Time::since_start(now.elapsed() + RESERVED);
        self.lost = None;
        self.incompatible = None;
        self.consent = Consent::Accepting {
            linked: None,
            reserved: Some((hub, until)),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{NOON, ONE, at, cut, ended, hub, linked, lost};
    use super::*;
    use crate::authority::State;
    use climon2_link::{Ended, HubClose, Link};
    use std::net::Ipv4Addr;

    /// PAIR-08, the Link-layer part (U10-12): a new pairing lifts a hold,
    /// closes the current link as replaced, and admits only the newly paired
    /// hub monitor, refusing the rest as replaced, until it links or 30
    /// seconds pass. Once it links, the rest are busy.
    #[test]
    fn pair_08_a_new_pairing_replaces_the_link_and_reserves_the_relay() {
        let mut authority = linked();
        authority.paired(hub(0x33), "tablet", at(10), NOON);
        assert_eq!(authority.order(1), Some(RelayClose::Replaced));
        assert_eq!(authority.shown().state, State::Listening);
        authority.ended(1, &ended(RelayClose::Replaced), NOON);
        let refused = authority.admit(2, hub(0x11), ONE, at(39));
        assert_eq!(refused, Some(RelayClose::Replaced), "until 30 seconds pass");
        assert_eq!(authority.admit(3, hub(0x33), ONE, at(39)), None);
        assert_eq!(
            authority.admit(4, hub(0x11), ONE, at(41)),
            Some(RelayClose::Busy)
        );
        authority.ended(3, &Link::Ended(Ended::Closed(HubClose::Disconnected)), NOON);
        assert_eq!(
            authority.admit(5, hub(0x11), ONE, at(41)),
            None,
            "its link ended"
        );

        let mut held = linked();
        assert!(held.cut(NOON));
        held.paired(hub(0x33), "tablet", at(10), NOON);
        assert_eq!(
            held.shown().state,
            State::Listening,
            "a new pairing lifts the hold"
        );
        let refused = held.admit(2, hub(0x11), ONE, at(20));
        assert_eq!(refused, Some(RelayClose::Replaced));

        let mut lapsed = Authority::starting(false);
        lapsed.paired(hub(0x33), "tablet", at(10), NOON);
        assert_eq!(
            lapsed.admit(1, hub(0x11), ONE, at(40)),
            None,
            "30 seconds passed"
        );
        assert_eq!(
            lapsed.admit(2, hub(0x33), ONE, at(41)),
            Some(RelayClose::Busy)
        );
    }

    /// PAIR-08 (U11, owner decision on #506): the pairing command's first
    /// link, which it closes as "hub monitor disconnected", does not end
    /// the reservation: the displaced hub monitor is still refused as
    /// replaced until the newly paired one's own monitor links and that
    /// link ends otherwise, or 30 seconds pass.
    #[test]
    fn pair_08_the_pairing_commands_first_link_keeps_the_relay_reserved() {
        let mut authority = linked();
        authority.paired(hub(0x33), "tablet", at(10), NOON);
        authority.ended(1, &ended(RelayClose::Replaced), NOON);
        assert_eq!(
            authority.admit(2, hub(0x33), ONE, at(11)),
            None,
            "the first link"
        );
        let disconnected = Link::Ended(Ended::Closed(HubClose::Disconnected));
        authority.ended(2, &disconnected, NOON);
        let refused = authority.admit(3, hub(0x11), ONE, at(12));
        assert_eq!(refused, Some(RelayClose::Replaced), "still reserved");

        assert_eq!(
            authority.admit(4, hub(0x33), ONE, at(13)),
            None,
            "its monitor"
        );
        authority.ended(4, &Link::Ended(Ended::Lost), NOON);
        assert_eq!(
            authority.admit(5, hub(0x11), ONE, at(14)),
            None,
            "it linked"
        );

        let mut other = linked();
        other.paired(hub(0x33), "tablet", at(10), NOON);
        other.admit(2, hub(0x22), ONE, at(11));
        other.ended(2, &Link::Ended(Ended::Lost), NOON);
        let refused = other.admit(3, hub(0x11), ONE, at(12));
        assert_eq!(refused, Some(RelayClose::Replaced), "another's end");
    }

    /// STO-03, RT12 (ST8): forgetting the linked hub monitor closes its
    /// link now as "not paired", and an event line names it; the relay is
    /// then reserved for it no more.
    #[test]
    fn sto_03_forgetting_the_linked_hub_monitor_closes_its_link_as_not_paired() {
        let mut authority = linked();
        authority.forget(&hub(0x22), "desk", NOON + 1);
        assert_eq!(authority.order(1), None, "another's forgetting");
        assert!(matches!(authority.shown().state, State::Linked(..)));
        authority.forget(&hub(0x11), "laptop", NOON + 2);
        assert_eq!(authority.order(1), Some(RelayClose::NotPaired));
        assert_eq!(authority.shown().state, State::Listening);
        assert_eq!(
            authority.shown().events[1..],
            [
                format!("12:00:01 forgot desk {}", hub(0x22).fingerprint()),
                format!("12:00:02 forgot laptop {}", hub(0x11).fingerprint()),
                "12:00:02 link to laptop ended: not paired".to_owned(),
            ]
        );

        let mut reserved = Authority::starting(false);
        reserved.paired(hub(0x33), "tablet", at(10), NOON);
        reserved.forget(&hub(0x33), "tablet", NOON);
        assert_eq!(
            reserved.admit(1, hub(0x11), ONE, at(11)),
            None,
            "no longer reserved"
        );
        let mut kept = Authority::starting(false);
        kept.paired(hub(0x33), "tablet", at(10), NOON);
        kept.forget(&hub(0x22), "desk", NOON);
        assert_eq!(
            kept.admit(1, hub(0x11), ONE, at(11)),
            Some(RelayClose::Replaced)
        );
    }

    /// STO-03 (U19): a hub monitor forgotten while its link is lost is
    /// waited for no more; forgetting another keeps the wait.
    #[test]
    fn sto_03_a_forgotten_hub_monitor_is_waited_for_no_more() {
        let mut authority = linked();
        authority.ended(1, &Link::Ended(Ended::Lost), NOON);
        authority.forget(&hub(0x22), "desk", NOON);
        assert_eq!(authority.shown().state, State::Lost(lost()));
        authority.forget(&hub(0x11), "laptop", NOON);
        assert_eq!(authority.shown().state, State::Listening);
        let mut held = linked();
        held.cut(NOON);
        held.forget(&hub(0x11), "laptop", NOON);
        assert_eq!(
            held.shown().state,
            State::OnHold(Some(cut())),
            "the hold stays"
        );
    }

    /// PAIR-03, RT10: each failed pairing attempt is an event line with its
    /// source address, marked unauthenticated, and the attempts left, and
    /// the latest is shown until the next mint.
    #[test]
    fn pair_03_a_failed_pairing_attempt_is_reported() {
        let mut authority = Authority::starting(false);
        assert_eq!(authority.shown().failed, None);
        let from = SocketAddr::from((Ipv4Addr::new(203, 0, 113, 9), 41_000));
        authority.failed(from, 2, NOON);
        authority.failed(from, 1, NOON + 1);
        authority.failed(from, 0, NOON + 2);
        assert_eq!(authority.shown().failed, Some(from));
        assert_eq!(
            authority.shown().events,
            [
                "12:00:00 pairing attempt failed from 203.0.113.9:41000 (unauthenticated): 2 attempts left",
                "12:00:01 pairing attempt failed from 203.0.113.9:41000 (unauthenticated): 1 attempt left",
                "12:00:02 pairing attempt failed from 203.0.113.9:41000 (unauthenticated): 0 attempts left",
            ]
        );
        authority.minted();
        assert_eq!(authority.shown().failed, None);
    }
}
