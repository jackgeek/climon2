//! The relay's current link (#504; resolution #197, items 7, 19 and 20):
//! the connection whose link was established last. A new link from the
//! hub monitor that is already linked takes the place of its old one,
//! which closes as "superseded by your own new connection", so a half-dead
//! link never locks that hub monitor out. When the current link is lost
//! the relay keeps listening and says it waits for that hub monitor; it
//! never dials. Nothing here holds, lifts a hold or forgets anyone.

use climon2_link::{PublicKey, display_name};
use std::sync::{
    Arc, Mutex, MutexGuard, PoisonError,
    atomic::{AtomicBool, Ordering},
};

/// What the relay's screen says of its link.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Shown {
    /// No link has been established, or the last one was closed.
    #[default]
    Nothing,
    /// Linked with the hub monitor of this name.
    Linked(String),
    /// The link with the hub monitor of this name was lost.
    Lost(String),
}

/// The relay's current link, shared by every connection's thread and the
/// relay's screen.
#[derive(Clone, Default)]
pub(crate) struct Current(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    held: Option<Held>,
    /// How many links have been established.
    links: u64,
    shown: Shown,
}

/// The current link: its hub monitor's key and name, its number, and what
/// tells its connection that a newer one took its place.
struct Held {
    key: PublicKey,
    name: String,
    link: u64,
    superseded: Arc<AtomicBool>,
}

/// One connection's established link, as the current link knows it.
pub(crate) struct Seat {
    current: Current,
    link: u64,
    superseded: Arc<AtomicBool>,
}

impl Current {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A connection's link with the hub monitor whose key is `key` and
    /// whose Hello suggests `name` is established: it is the current link
    /// now, and the same hub monitor's older link, if it is the current
    /// one, is superseded.
    pub(crate) fn linked(&self, key: PublicKey, name: &str) -> Seat {
        let mut state = self.state();
        if let Some(held) = state.held.as_ref().filter(|held| held.key == key) {
            held.superseded.store(true, Ordering::Relaxed);
        }
        state.links += 1;
        let superseded = Arc::new(AtomicBool::new(false));
        let name = display_name(name);
        state.shown = Shown::Linked(name.clone());
        state.held = Some(Held {
            key,
            name,
            link: state.links,
            superseded: Arc::clone(&superseded),
        });
        Seat {
            current: self.clone(),
            link: state.links,
            superseded,
        }
    }

    /// What the screen says of the link now.
    pub(crate) fn shown(&self) -> Shown {
        self.state().shown.clone()
    }
}

impl Seat {
    /// Whether a newer link from the same hub monitor took this one's
    /// place.
    pub(crate) fn superseded(&self) -> bool {
        self.superseded.load(Ordering::Relaxed)
    }

    /// The link has ended, `lost` or closed. While it was the current one
    /// the screen says the relay waits for its hub monitor after a loss,
    /// and nothing after a close.
    pub(crate) fn ended(self, lost: bool) {
        let mut state = self.current.state();
        let Some(held) = state.held.take_if(|held| held.link == self.link) else {
            return;
        };
        state.shown = [Shown::Nothing, Shown::Lost(held.name)][usize::from(lost)].clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(byte: u8) -> PublicKey {
        PublicKey::from_bytes([byte; 32])
    }

    /// LOSS-09 (U7): a second link from the same hub monitor supersedes the
    /// first, which no longer counts once it ends; a link from another
    /// hub monitor supersedes nothing.
    #[test]
    fn loss_09_the_same_hub_monitors_new_link_supersedes_its_old_one() {
        let current = Current::default();
        let old = current.linked(key(1), "laptop");
        let other = current.linked(key(2), "desktop");
        assert!(!old.superseded(), "another hub monitor supersedes nothing");
        let new = current.linked(key(2), "desktop");
        assert!(other.superseded());
        assert!(!new.superseded());
        other.ended(true);
        assert_eq!(current.shown(), Shown::Linked("desktop".into()));
        old.ended(false);
        assert_eq!(current.shown(), Shown::Linked("desktop".into()));
        new.ended(true);
        assert_eq!(current.shown(), Shown::Lost("desktop".into()));
    }

    /// LOSS-09 (U19): the screen names the linked hub monitor, then says
    /// the relay waits for it once its link is lost; a link that closes
    /// leaves nothing to say. Names are shown as inert text.
    #[test]
    fn loss_09_the_screen_says_the_relay_waits_for_a_lost_hub_monitor() {
        let current = Current::default();
        assert_eq!(current.shown(), Shown::Nothing);
        let seat = current.linked(key(1), "lap\x1btop");
        assert_eq!(current.shown(), Shown::Linked("laptop".into()));
        seat.ended(true);
        assert_eq!(current.shown(), Shown::Lost("laptop".into()));
        current.linked(key(1), "laptop").ended(false);
        assert_eq!(current.shown(), Shown::Nothing);
    }
}
