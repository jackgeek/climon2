//! The link toasts (toasts.md, "Link toasts"; LNK-08): a relay's link that
//! was up going down for any reason but its user's disconnect or forget, a
//! relay marking this home as no longer remembered, and the store notice
//! starting each raise a notice. A failed redial, a link coming back, a
//! pairing, a disconnect and a forget raise none. Pure: it compares what
//! the monitor library lists now with what it listed before.
use climon2_monitor::{PublicKey, RelayView, SessionState, Toasting, toast::Kind};

/// The states a link that was up never goes down to on its own: its
/// user's disconnect and a dial its user asked for.
const ASKED: [SessionState; 2] = [SessionState::LinkDisconnected, SessionState::Dialling];

/// What the relays and the store notice were when last heard.
#[derive(Debug, Default)]
pub(crate) struct Watch {
    /// Each relay's state, none while linked.
    states: Vec<(PublicKey, Option<SessionState>)>,
    notice: bool,
}

impl Watch {
    /// The toasts `relays` and the store `notice` raise, against what was
    /// heard before; then remembers them. A relay's toast is about that
    /// relay, by the name this home remembers it by, and the state its link
    /// is now in, so that it is shown as a chip before that state's label
    /// (#1474), in the label's colour (#1492); the store notice is about
    /// none.
    pub(crate) fn heard(&mut self, relays: &[RelayView], notice: Option<&str>) -> Vec<Toasting> {
        let mut toasts: Vec<Toasting> = relays
            .iter()
            .filter_map(|relay| Some(Toasting::Link(relay.name.clone(), self.went_down(relay)?)))
            .collect();
        let started = notice.filter(|_| !self.notice);
        toasts.extend(started.map(|notice| Toasting::Notice(Kind::Notice, notice.to_owned())));
        self.states = relays
            .iter()
            .map(|relay| (relay.relay, relay.value))
            .collect();
        self.notice = notice.is_some();
        toasts
    }

    /// The state `relay` went down to: it was linked and is down now, not
    /// as its user asked, or has just been marked `Pair again`.
    fn went_down(&self, relay: &RelayView) -> Option<SessionState> {
        let mut heard = self.states.iter();
        let (_, before) = heard.find(|(key, _)| *key == relay.relay)?;
        relay.value.filter(|now| told(*before, *now))
    }
}

/// Whether a link going from `before`, none while linked, to `now` raises
/// a toast.
fn told(before: Option<SessionState>, now: SessionState) -> bool {
    let lost = before.is_none() && !ASKED.contains(&now);
    lost || now == SessionState::PairAgain && before != Some(now)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{DIALLED, relay};
    use super::*;

    /// The relay `name`, its link in `state`, or linked without one.
    fn in_state(byte: u8, name: &str, state: Option<SessionState>) -> RelayView {
        let mut relay = relay(byte, name, DIALLED);
        relay.value = state;
        relay
    }

    /// The toast about the relay `name` saying the label of `state`.
    fn about(name: &str, state: SessionState) -> Toasting {
        Toasting::Link(name.to_owned(), state)
    }

    /// LNK-08 (pure supplement): a linked relay going down for each reason
    /// names it and the state its label shows; one marked `Pair again` says so; the store
    /// notice says itself when it starts. A disconnect, a forget, a link
    /// coming back, a failed redial, a relay new to the list and a notice
    /// that holds raise none.
    #[test]
    fn lnk_08_a_link_going_down_and_the_store_notice_raise_toasts() {
        let mut watch = Watch::default();
        let linked = [in_state(1, "buildbox", None), in_state(2, "yak", None)];
        assert!(watch.heard(&linked, None).is_empty(), "new to the list");
        for state in [
            SessionState::LinkLost,
            SessionState::OnHold,
            SessionState::RelayFull,
            SessionState::Upgrade,
            SessionState::PairAgain,
            SessionState::NoTransport,
        ] {
            let mut watch = Watch::default();
            watch.heard(&linked, None);
            let down = [in_state(1, "buildbox", Some(state)), linked[1].clone()];
            assert_eq!(watch.heard(&down, None), [about("buildbox", state)]);
            assert!(watch.heard(&down, None).is_empty(), "a failed redial");
            assert!(watch.heard(&linked, None).is_empty(), "the link back");
        }
        for state in ASKED {
            let asked = [in_state(1, "buildbox", Some(state)), linked[1].clone()];
            assert!(watch.heard(&asked, None).is_empty(), "{state:?}");
            watch.heard(&linked, None);
        }
        assert!(watch.heard(&linked[1..], None).is_empty(), "a forget");
        let lost = in_state(2, "yak", Some(SessionState::LinkLost));
        watch.heard(&[lost], None);
        let marked = [in_state(2, "yak", Some(SessionState::PairAgain))];
        assert_eq!(
            watch.heard(&marked, None),
            [about("yak", SessionState::PairAgain)]
        );
        assert!(watch.heard(&marked, None).is_empty());
        let notice = "relay changes not followed: damaged pairing file relays.json";
        let noticed = [Toasting::Notice(Kind::Notice, notice.to_owned())];
        assert_eq!(watch.heard(&marked, Some(notice)), noticed);
        assert!(watch.heard(&marked, Some(notice)).is_empty(), "it holds");
        watch.heard(&marked, None);
        assert_eq!(watch.heard(&marked, Some(notice)), noticed, "again");
    }
}
