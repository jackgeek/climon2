//! Retaking a session after a reconnect (#505; resolution #198, item 9),
//! for a holder that takes nothing from anyone (`Returning::Retake`): pure.
//! The terminal interface, which takes control of whatever it shows as its
//! client opens, does not ask it (`terminal/opening.rs`, #1963). A session
//! is retaken when both hold: the monitor controlled it when its connection
//! ended, and it is still the selected session, with no selection change in
//! between. A local session is retaken as its new client opens. A remote one
//! waits for its relay to link again and to start its new client; one whose
//! link has not ended, because only its stream fell behind as its relay
//! says (#2139), waits for that new client alone. At most
//! one session waits: the one selected when its connection ended. The end of
//! a client that went with its link can be heard later than the link's end,
//! even after its relay has linked again (#1163). Whichever end is heard
//! first settles which session was selected, so every selection change after
//! it counts (#737); the client's own end settles whether the monitor
//! controlled it.

use crate::machine::{Machine, SessionAt};
use climon2_link::PublicKey;
use std::collections::BTreeSet;

/// The session that may be taken back, if one may.
#[derive(Clone, Default)]
pub(crate) struct Reacquire {
    held: Option<Held>,
    /// Sessions whose client went with a link that has ended, the
    /// client's own end not heard yet.
    unheard: BTreeSet<SessionAt>,
    /// Sessions whose client's stream fell behind, as their relay says,
    /// the client's own end not heard yet.
    behind: BTreeSet<SessionAt>,
}

#[derive(Clone)]
struct Held {
    id: SessionAt,
    /// The relay of a remote session; none for a local one.
    relay: Option<PublicKey>,
    stage: Stage,
}

/// How far the session has come since its link ended.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Its link or its client ended while it was selected.
    Lost,
    /// Its relay has linked again, or its link never ended: only its
    /// stream fell behind.
    Relinked,
    /// Its new client may be taken as it opens: a local session's at
    /// once, a remote one's since its relay started it after the relink.
    Free,
}

impl Reacquire {
    /// A link ended while `selected` was the selection, and the clients of
    /// `open` went with it, their own ends not heard yet. The selected one
    /// of them waits. Saying again that the link has ended changes nothing.
    pub(crate) fn unlinked(&mut self, open: Vec<SessionAt>, selected: Option<&SessionAt>) {
        for id in open {
            let selected = selected == Some(&id);
            if self.unheard.insert(id.clone()) && selected {
                self.wait(&id, Stage::Lost);
            }
        }
    }

    /// The client of `id` ended, while it was `selected` or not, and while
    /// the monitor `controlled` it or not. Only a session selected and
    /// controlled may be taken back; any other end of the one waiting
    /// leaves it waiting. Once its link's end was heard, that settled
    /// whether it waits, and only control is still to be known. One whose
    /// stream fell behind, its link still up, has no relink to wait for.
    pub(crate) fn lost(&mut self, id: &SessionAt, selected: bool, controlled: bool) {
        let behind = self.behind.remove(id);
        if self.unheard.remove(id) {
            self.held.take_if(|held| held.id == *id && !controlled);
        } else if selected && controlled {
            self.wait(id, [Stage::Lost, Stage::Relinked][usize::from(behind)]);
        }
    }

    /// The stream of `id`'s client fell behind, its relay says: the end of
    /// that client, heard next, is not the end of its link.
    pub(crate) fn behind(&mut self, id: &SessionAt) {
        self.behind.insert(id.clone());
    }

    /// `id` waits to be taken back: a remote session from `stage` on, a
    /// local one only until its new client opens.
    fn wait(&mut self, id: &SessionAt, stage: Stage) {
        let (relay, stage) = match id.machine {
            Machine::Relay(relay) => (Some(relay), stage),
            Machine::Local => (None, Stage::Free),
        };
        self.held = Some(Held {
            id: id.clone(),
            relay,
            stage,
        });
    }

    /// The selection changed: nothing is taken back.
    pub(crate) fn moved(&mut self) {
        self.held = None;
    }

    /// `relay` has linked again.
    pub(crate) fn relinked(&mut self, relay: PublicKey) {
        if let Some(held) = self.held.as_mut().filter(|held| held.relay == Some(relay)) {
            held.stage = held.stage.after_relink();
        }
    }

    /// The relay of `id` started its client, and said whether it found
    /// the session with a controller, which no longer decides anything
    /// (ADR 0019). A session whose client was started before a reconnect,
    /// or whose old client never said it ended under control, is not
    /// taken back. What its relay said of a stream before this client
    /// says nothing of this client's end.
    pub(crate) fn found(&mut self, id: &SessionAt) {
        self.behind.remove(id);
        let ended = !self.unheard.remove(id);
        let Some(held) = self.held.as_mut().filter(|held| held.id == *id) else {
            return;
        };
        if ended && held.stage == Stage::Relinked {
            held.stage = Stage::Free;
        } else {
            self.held = None;
        }
    }

    /// `id`'s new client is open: whether to take control of it now, once.
    pub(crate) fn opened(&mut self, id: &SessionAt) -> bool {
        self.held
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
    /// taken back once its relay links again and its new client opens,
    /// whatever the relay found; once only.
    #[test]
    fn loss_06_a_session_controlled_at_the_drop_is_taken_back_once() {
        let mut reacquire = relinked();
        reacquire.found(&remote(1));
        assert!(!reacquire.opened(&remote(2)), "another session");
        assert!(reacquire.opened(&remote(1)));
        assert!(!reacquire.opened(&remote(1)), "once");
    }

    /// LOSS-06: a local session lost while selected and controlled is
    /// taken back as its new client opens, once, with no relay to wait
    /// for; not one that was not controlled or not selected, and not after
    /// a selection change.
    #[test]
    fn loss_06_a_local_session_controlled_at_the_drop_is_taken_back_once() {
        let local = SessionAt::local(id(1));
        let mut reacquire = Reacquire::default();
        reacquire.lost(&local, true, true);
        assert!(!reacquire.opened(&remote(1)), "another session");
        assert!(reacquire.opened(&local));
        assert!(!reacquire.opened(&local), "once");
        for (selected, controlled) in [(true, false), (false, true)] {
            reacquire.lost(&local, selected, controlled);
            assert!(!reacquire.opened(&local), "{selected} {controlled}");
        }
        reacquire.lost(&local, true, true);
        reacquire.moved();
        assert!(!reacquire.opened(&local), "the selection changed");
    }

    /// LOSS-06: nothing is taken back of a session not controlled or not
    /// selected at the drop.
    #[test]
    fn loss_06_only_a_selected_controlled_remote_session_waits() {
        let lost = [(remote(1), true, false), (remote(1), false, true)];
        for (id, selected, controlled) in lost {
            let mut reacquire = Reacquire::default();
            reacquire.lost(&id, selected, controlled);
            reacquire.relinked(relay(1));
            reacquire.found(&id);
            assert!(!reacquire.opened(&id), "{id:?} {selected} {controlled}");
        }
    }

    /// LOSS-06: a client started a second time with no reconnect in
    /// between recovers passively.
    #[test]
    fn loss_06_a_client_started_again_without_a_reconnect_is_not_taken_back() {
        let mut reacquire = relinked();
        reacquire.found(&remote(1));
        reacquire.found(&remote(1));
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
        before_relink.found(&remote(1));
        assert!(!before_relink.opened(&remote(1)));

        let mut before_open = relinked();
        before_open.found(&remote(1));
        before_open.moved();
        assert!(!before_open.opened(&remote(1)));
    }

    /// Only a reconnect of the session's own relay counts: a new client
    /// without one, whose old one did not end because its stream fell
    /// behind, recovers passively, and another relay's link changes
    /// nothing.
    #[test]
    fn only_its_own_relays_reconnect_counts() {
        let mut no_relink = Reacquire::default();
        no_relink.lost(&remote(1), true, true);
        no_relink.relinked(relay(2));
        no_relink.found(&remote(1));
        no_relink.relinked(relay(1));
        no_relink.found(&remote(1));
        assert!(!no_relink.opened(&remote(1)));
    }

    /// The stream of the session fell behind and then ended, while the
    /// session was `selected` and `controlled`.
    fn behind(selected: bool, controlled: bool) -> Reacquire {
        let mut reacquire = Reacquire::default();
        reacquire.behind(&remote(1));
        reacquire.lost(&remote(1), selected, controlled);
        reacquire
    }

    /// LIM-15 (#2139): a session whose stream fell behind while it was
    /// selected and controlled is taken back as its new client opens, with
    /// no reconnect; once only, and not before its relay started that
    /// client.
    #[test]
    fn lim_15_a_session_whose_stream_fell_behind_is_taken_back_once() {
        let mut reacquire = behind(true, true);
        assert!(!reacquire.opened(&remote(1)), "its relay said nothing yet");
        reacquire.found(&remote(1));
        assert!(!reacquire.opened(&remote(2)), "another session");
        assert!(reacquire.opened(&remote(1)));
        assert!(!reacquire.opened(&remote(1)), "once");
    }

    /// LIM-15 (#2139): nothing is taken back of a session not controlled
    /// or not selected when its stream fell behind, nor after a selection
    /// change in between.
    #[test]
    fn lim_15_only_a_selected_controlled_session_that_fell_behind_is_taken_back() {
        for (selected, controlled) in [(true, false), (false, true)] {
            let mut reacquire = behind(selected, controlled);
            reacquire.found(&remote(1));
            assert!(!reacquire.opened(&remote(1)), "{selected} {controlled}");
        }
        let mut moved = behind(true, true);
        moved.moved();
        moved.found(&remote(1));
        assert!(!moved.opened(&remote(1)), "the selection changed");
    }

    /// LIM-15 (#2139): each end counts for itself. That one stream fell
    /// behind says nothing of the session's next end, of an end heard for
    /// a client its relay has replaced since, or of another session's end.
    #[test]
    fn lim_15_only_the_end_that_fell_behind_counts() {
        let mut next = behind(true, true);
        next.found(&remote(1));
        assert!(next.opened(&remote(1)));
        next.lost(&remote(1), true, true);
        next.found(&remote(1));
        assert!(!next.opened(&remote(1)), "its next end did not fall behind");

        let mut twice = behind(false, true);
        twice.lost(&remote(1), true, true);
        twice.found(&remote(1));
        assert!(!twice.opened(&remote(1)), "one end fell behind, not two");

        let mut replaced = Reacquire::default();
        replaced.behind(&remote(1));
        replaced.found(&remote(1));
        replaced.lost(&remote(1), true, true);
        replaced.found(&remote(1));
        assert!(!replaced.opened(&remote(1)), "a client started since");

        let mut other = Reacquire::default();
        other.behind(&remote(2));
        other.lost(&remote(1), true, true);
        other.found(&remote(1));
        assert!(!other.opened(&remote(1)), "another session's stream");
    }

    /// LIM-15 (#2139): a second client started with no new end in between
    /// recovers passively, as after a reconnect.
    #[test]
    fn lim_15_a_client_started_twice_after_one_end_is_not_taken_back() {
        let mut reacquire = behind(true, true);
        reacquire.found(&remote(1));
        reacquire.found(&remote(1));
        assert!(!reacquire.opened(&remote(1)));
    }

    /// LIM-15 (#2139): a stream that fell behind and whose link then ended
    /// before its end was heard went with that link: the session waits for
    /// its relay to link again. One whose link ends after its end was
    /// heard is taken back by the client the relay starts next, before or
    /// after the relink.
    #[test]
    fn lim_15_a_link_that_ends_around_a_stream_that_fell_behind() {
        let mut with_link = unlinked();
        with_link.behind(&remote(1));
        with_link.lost(&remote(1), true, true);
        with_link.found(&remote(1));
        assert!(!with_link.opened(&remote(1)), "its relay has not linked");

        let mut reacquire = unlinked();
        reacquire.behind(&remote(1));
        reacquire.lost(&remote(1), true, true);
        reacquire.relinked(relay(1));
        reacquire.found(&remote(1));
        assert!(reacquire.opened(&remote(1)));

        let mut after = behind(true, true);
        after.unlinked(Vec::new(), Some(&remote(1)));
        after.relinked(relay(1));
        after.found(&remote(1));
        assert!(after.opened(&remote(1)));
    }

    /// What another session's client says changes nothing, and a second
    /// relink keeps the stage reached.
    #[test]
    fn another_sessions_word_changes_nothing() {
        let mut reacquire = relinked();
        reacquire.found(&remote(2));
        reacquire.lost(&remote(2), false, true);
        reacquire.found(&remote(1));
        reacquire.relinked(relay(1));
        assert!(reacquire.opened(&remote(1)));
    }

    /// The session's link ended while it was selected, its client's end
    /// not heard yet.
    fn unlinked() -> Reacquire {
        let mut reacquire = Reacquire::default();
        reacquire.unlinked(vec![remote(2), remote(1)], Some(&remote(1)));
        reacquire
    }

    /// LOSS-06 (#1163): the relay links again before the end of the
    /// selected session's old client is heard. That end, heard after the
    /// relink, still leaves the session to be taken back once its new
    /// client finds it free and opens; only for a session controlled then.
    #[test]
    fn loss_06_an_old_end_heard_after_the_relink_is_still_taken_back() {
        for controlled in [true, false] {
            let mut reacquire = unlinked();
            reacquire.relinked(relay(1));
            reacquire.lost(&remote(2), false, false);
            reacquire.lost(&remote(1), true, controlled);
            reacquire.found(&remote(1));
            assert_eq!(reacquire.opened(&remote(1)), controlled);
        }
    }

    /// LOSS-06 (#737): the selection is settled when the link ends. A
    /// session selected only since, or again, is not taken back, even when
    /// the link's end is said again.
    #[test]
    fn loss_06_a_session_selected_since_its_link_ended_is_not_taken_back() {
        let mut again = unlinked();
        again.moved();
        again.unlinked(vec![remote(1)], Some(&remote(1)));
        let mut since = Reacquire::default();
        since.unlinked(vec![remote(1)], Some(&remote(2)));
        since.moved();
        for mut reacquire in [again, since] {
            reacquire.lost(&remote(1), true, true);
            reacquire.relinked(relay(1));
            reacquire.found(&remote(1));
            assert!(!reacquire.opened(&remote(1)));
        }
    }

    /// A link's end settles the selection for the clients that went with it
    /// only: the new client's own end is a loss of its own, which waits for
    /// the next relink, and a session whose old client never said it ended
    /// under control is not taken back.
    #[test]
    fn only_the_old_clients_end_is_relinked_past() {
        for old_end_heard in [true, false] {
            let mut reacquire = unlinked();
            reacquire.relinked(relay(1));
            if old_end_heard {
                reacquire.lost(&remote(1), true, false);
            }
            reacquire.found(&remote(1));
            assert!(!reacquire.opened(&remote(1)), "{old_end_heard}");
            reacquire.lost(&remote(1), true, true);
            reacquire.found(&remote(1));
            assert!(!reacquire.opened(&remote(1)), "{old_end_heard}");
        }
    }

    /// Before its new client says what the relay found, an open takes
    /// nothing back.
    #[test]
    fn an_open_before_the_relays_word_takes_nothing_back() {
        let mut reacquire = relinked();
        assert!(!reacquire.opened(&remote(1)));
        reacquire.found(&remote(1));
        assert!(reacquire.opened(&remote(1)));
    }
}
