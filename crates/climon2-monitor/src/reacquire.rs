//! Taking control back after a reconnect (#505; resolution #198, item 9):
//! pure. The hub monitor takes control of a remote session again by itself
//! only when all three hold: it controlled the session when its relay's
//! link ended, nobody has controlled it since, and it is still the
//! selected session, with no selection change in between. Its relay says
//! whether it found the session with a controller when it started the new
//! client; one that did, or could not tell, leaves recovery passive. A
//! client that took control and left again during the gap leaves no
//! controller behind, so it goes unseen and control is taken back. Local
//! sessions always recover passively. At most one session waits: the one
//! selected when its link ended.

use crate::machine::{Machine, SessionAt};
use climon2_link::PublicKey;

/// The session that may be taken back, if one may.
#[derive(Default)]
pub(crate) struct Reacquire(Option<Held>);

struct Held {
    id: SessionAt,
    relay: PublicKey,
    stage: Stage,
}

/// How far the session has come since its link ended.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Its client ended while the monitor controlled it.
    Lost,
    /// Its relay has linked again.
    Relinked,
    /// The relay found it with no controller when it started the new
    /// client.
    Free,
}

impl Reacquire {
    /// The client of `id` ended, while it was `selected` or not, and while
    /// the monitor `controlled` it or not. Only a remote session selected
    /// and controlled may be taken back; any other end of the one waiting
    /// leaves it waiting.
    pub(crate) fn lost(&mut self, id: &SessionAt, selected: bool, controlled: bool) {
        let Machine::Relay(relay) = id.machine else {
            return;
        };
        if selected && controlled {
            self.0 = Some(Held {
                id: id.clone(),
                relay,
                stage: Stage::Lost,
            });
        }
    }

    /// The selection changed: nothing is taken back.
    pub(crate) fn moved(&mut self) {
        self.0 = None;
    }

    /// `relay` has linked again.
    pub(crate) fn relinked(&mut self, relay: PublicKey) {
        if let Some(held) = self.0.as_mut().filter(|held| held.relay == relay) {
            held.stage = held.stage.after_relink();
        }
    }

    /// The relay found `id` `controlled` or not when it started its client.
    /// A session found with one, or found before a reconnect, is not taken
    /// back.
    pub(crate) fn found(&mut self, id: &SessionAt, controlled: bool) {
        let Some(held) = self.0.as_mut().filter(|held| held.id == *id) else {
            return;
        };
        if held.stage == Stage::Relinked && !controlled {
            held.stage = Stage::Free;
        } else {
            self.0 = None;
        }
    }

    /// `id`'s new client is open: whether to take control of it now, once.
    pub(crate) fn opened(&mut self, id: &SessionAt) -> bool {
        self.0
            .take_if(|held| held.id == *id && held.stage == Stage::Free)
            .is_some()
    }
}

impl Stage {
    /// A relink moves a lost session on, and nothing else.
    fn after_relink(self) -> Self {
        [self, Self::Relinked][usize::from(self == Self::Lost)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::SessionId;

    fn relay(byte: u8) -> PublicKey {
        PublicKey::from_bytes([byte; 32])
    }

    fn id(last: u8) -> SessionId {
        format!("0d5c0000-0000-4000-8000-0000000000{last:02x}")
            .parse()
            .unwrap()
    }

    fn remote(last: u8) -> SessionAt {
        SessionAt::remote(relay(1), id(last))
    }

    /// The session lost while selected and controlled, its relay linked
    /// again.
    fn relinked() -> Reacquire {
        let mut reacquire = Reacquire::default();
        reacquire.lost(&remote(1), true, true);
        reacquire.relinked(relay(1));
        reacquire
    }

    /// LOSS-06: a remote session lost while selected and controlled is
    /// taken back once its relay links again, finds it with no controller
    /// and its client opens; once only.
    #[test]
    fn loss_06_a_session_controlled_at_the_drop_is_taken_back_once() {
        let mut reacquire = relinked();
        reacquire.found(&remote(1), false);
        assert!(!reacquire.opened(&remote(2)), "another session");
        assert!(reacquire.opened(&remote(1)));
        assert!(!reacquire.opened(&remote(1)), "once");
    }

    /// LOSS-06: nothing is taken back of a session not controlled or not
    /// selected at the drop, nor of a local session.
    #[test]
    fn loss_06_only_a_selected_controlled_remote_session_waits() {
        let local = SessionAt::local(id(1));
        let lost = [
            (remote(1), true, false),
            (remote(1), false, true),
            (local.clone(), true, true),
        ];
        for (id, selected, controlled) in lost {
            let mut reacquire = Reacquire::default();
            reacquire.lost(&id, selected, controlled);
            reacquire.relinked(relay(1));
            reacquire.found(&id, false);
            assert!(!reacquire.opened(&id), "{id:?} {selected} {controlled}");
        }
    }

    /// LOSS-06: a session the relay found with a controller, or could not
    /// tell, recovers passively.
    #[test]
    fn loss_06_a_session_found_controlled_is_not_taken_back() {
        let mut reacquire = relinked();
        reacquire.found(&remote(1), true);
        reacquire.found(&remote(1), false);
        assert!(!reacquire.opened(&remote(1)));
    }

    /// LOSS-06: a selection change in between means nothing is taken back,
    /// whenever it comes.
    #[test]
    fn loss_06_a_selection_change_cancels_taking_back() {
        let mut before_relink = Reacquire::default();
        before_relink.lost(&remote(1), true, true);
        before_relink.moved();
        before_relink.relinked(relay(1));
        before_relink.found(&remote(1), false);
        assert!(!before_relink.opened(&remote(1)));

        let mut before_open = relinked();
        before_open.found(&remote(1), false);
        before_open.moved();
        assert!(!before_open.opened(&remote(1)));
    }

    /// Only a reconnect of the session's own relay counts: a new client
    /// without one, as after a stream that fell behind, recovers
    /// passively, and another relay's link changes nothing.
    #[test]
    fn only_its_own_relays_reconnect_counts() {
        let mut no_relink = Reacquire::default();
        no_relink.lost(&remote(1), true, true);
        no_relink.relinked(relay(2));
        no_relink.found(&remote(1), false);
        no_relink.relinked(relay(1));
        no_relink.found(&remote(1), false);
        assert!(!no_relink.opened(&remote(1)));
    }

    /// What another session's client says changes nothing, and a second
    /// relink keeps the stage reached.
    #[test]
    fn another_sessions_word_changes_nothing() {
        let mut reacquire = relinked();
        reacquire.found(&remote(2), true);
        reacquire.lost(&remote(2), false, true);
        reacquire.found(&remote(1), false);
        reacquire.relinked(relay(1));
        assert!(reacquire.opened(&remote(1)));
    }

    /// Before its new client says what the relay found, an open takes
    /// nothing back.
    #[test]
    fn an_open_before_the_relays_word_takes_nothing_back() {
        let mut reacquire = relinked();
        assert!(!reacquire.opened(&remote(1)));
        reacquire.found(&remote(1), false);
        assert!(reacquire.opened(&remote(1)));
    }
}
