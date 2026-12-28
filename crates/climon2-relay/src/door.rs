//! Connections before authentication (#514; resolution #412, item 8, and
//! T5): the relay holds at most 8 connections at once that have not yet
//! completed pairing or the handshake, a release constant. Each is closed
//! by the link code's 30-second deadline if it never authenticates, and a
//! further one is closed at once. An established link holds no place, so a
//! flood can never cut one off.
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

/// The most connections that have not authenticated, at once.
pub(crate) const UNAUTHENTICATED_MOST: usize = 8;

/// The places for connections that have not authenticated yet.
#[derive(Clone, Default)]
pub(crate) struct Door(Arc<AtomicUsize>);

impl Door {
    /// A place for one more connection that has not authenticated, or none
    /// while all 8 are taken.
    pub(crate) fn enter(&self) -> Option<Place> {
        let taken = self
            .0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |held| {
                (held < UNAUTHENTICATED_MOST).then_some(held + 1)
            });
        taken.ok().map(|_| Place(Some(self.clone())))
    }
}

#[cfg(test)]
impl Door {
    /// How many places are taken.
    pub(crate) fn taken(&self) -> usize {
        self.0.load(Ordering::Acquire)
    }
}

/// One connection's place, held until it authenticates or ends.
pub(crate) struct Place(Option<Door>);

impl Place {
    /// The connection's link is established, when `linked`: its place is
    /// free (see [`Place::authenticated`]).
    pub(crate) fn settled(&mut self, linked: bool) {
        if linked {
            self.authenticated();
        }
    }

    /// The connection has authenticated: its place is free; idempotent.
    pub(crate) fn authenticated(&mut self) {
        if let Some(door) = self.0.take() {
            door.0.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.authenticated();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SEC-05 (pure): eight places, no ninth; a place freed by
    /// authenticating, once only, or by its connection ending, admits
    /// another.
    #[test]
    fn sec_05_eight_places_and_each_freed_once() {
        let door = Door::default();
        let mut places: Vec<_> = (0..8).map(|_| door.enter().unwrap()).collect();
        assert!(door.enter().is_none());
        places[0].authenticated();
        places[0].authenticated();
        let ninth = door.enter().expect("an authenticated place is free");
        assert!(
            door.enter().is_none(),
            "authenticating twice frees one place"
        );
        drop(places.pop());
        let tenth = door.enter().expect("an ended place is free");
        assert!(door.enter().is_none());
        drop((places, ninth, tenth));
        assert_eq!(door.0.load(Ordering::Acquire), 0);
        let mut place = door.enter().unwrap();
        place.settled(false);
        assert_eq!(door.0.load(Ordering::Acquire), 1, "not linked yet");
        place.settled(true);
        assert_eq!(door.0.load(Ordering::Acquire), 0, "linked");
    }
}
