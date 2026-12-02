//! The relays the hub monitor remembers, as they change while it runs
//! (#512, the links dialog): a relay paired with is held, an edited or
//! disconnected one is known as its record now says, and a forgotten one
//! is no longer listed, marked or heard. Its link thread reads the store
//! itself, so a changed address is dialled at once and a forgotten relay's
//! link closes. The store decides what a change comes to (spec #705, M1):
//! each is a read-modify-write of the record as it stands there, under
//! the store's lock.
use super::{Known, Remote, Standing, first};
use crate::relays::{self, RelayView};
use climon2_core::pairing::Relay;
use climon2_link::PublicKey;
use std::io;

/// Why a relay that is no longer remembered was not changed.
pub(crate) const FORGOTTEN: &str = "this relay is no longer remembered";

impl Remote {
    /// Every remembered relay, as the links dialog lists it now, with the
    /// live state of this monitor's own link to it (M7).
    pub(crate) fn listed(&self) -> Vec<RelayView> {
        let now = self.clock.now();
        let standing = |known: &Known| self.standing(&known.key).unwrap_or(Standing::Dialling);
        let listed = self.relays.iter();
        listed
            .map(|known| relays::view(known, standing(known), now))
            .collect()
    }

    /// Changes the name, the address or both of the remembered relay with
    /// key `relay` in the store, and knows it so; or why not.
    pub(crate) fn edit(
        &mut self,
        relay: &PublicKey,
        name: Option<&str>,
        address: Option<&str>,
    ) -> Result<(), String> {
        let record = store::edit(&self.home, relay, name, address)?;
        self.changed(&record);
        self.rewrote();
        Ok(())
    }

    /// Disconnects the remembered relay with key `relay` in the store, or
    /// reconnects it when `disconnected` is false, and knows it so; or why
    /// not. The store decides (M1): the change is made to the record as it
    /// stands there, whatever this monitor last read of it, so a relay
    /// another monitor forgot meanwhile is refused as no longer
    /// remembered.
    pub(crate) fn disconnect(
        &mut self,
        relay: &PublicKey,
        disconnected: bool,
    ) -> Result<(), String> {
        self.known(relay).ok_or(FORGOTTEN)?;
        let record = store::disconnect(&self.home, relay, disconnected)?;
        self.changed(&record);
        self.rewrote();
        Ok(())
    }

    /// Forgets the remembered relay with key `relay` in the store, and
    /// here; or why not. One another monitor forgot already is forgotten
    /// here too, and that is no error (M1).
    pub(crate) fn forget(&mut self, relay: &PublicKey) -> Result<(), String> {
        store::forget(&self.home, relay)?;
        self.forgotten(relay);
        self.rewrote();
        Ok(())
    }

    /// The relay `record` names was paired with in this monitor's dialog:
    /// it is remembered as [`Remote::remember`] says.
    pub(crate) fn hold_paired(&mut self, record: &Relay) -> io::Result<()> {
        self.rewrote();
        self.remember(record)
    }

    /// This monitor wrote the store itself, and knows the record as it
    /// wrote it. Another process may change it back before the watcher
    /// looks again, and that look would see the store as last told: so
    /// the watcher tells how the store stands at its next look, changed
    /// or not, and the roster follows it (M6).
    fn rewrote(&self) {
        let rewritten = &self.rewritten;
        rewritten.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// The relay `record` names is remembered as it says: a relay already
    /// remembered is known by its new record, keeping its release, and
    /// dialled at once unless it waits or its link is up; another is held, its link on a
    /// thread of its own unless one still runs from before it was
    /// forgotten, which reads the new record itself.
    pub(crate) fn remember(&mut self, record: &Relay) -> io::Result<()> {
        let key = Known::of(record).key;
        let running = self.running(&key);
        if !running {
            self.hold(record)?;
        }
        self.stand(key, first(record), running);
        self.reconnect(&key);
        self.know(record);
        self.links.count(self.relays.len());
        Ok(())
    }

    /// The link to the relay with key `relay` stands as `standing`, its
    /// record's. A link its running thread reported up stays up: the
    /// thread tells every change of its link, and an established one has
    /// none to tell, so Dialling here would never be replaced.
    fn stand(&mut self, relay: PublicKey, standing: Standing, running: bool) {
        let up = running && self.linked(&relay);
        if !(up && standing == Standing::Dialling) {
            self.states.insert(relay, standing);
        }
    }

    /// Whether a link thread still runs for the relay with key `relay`.
    fn running(&self, relay: &PublicKey) -> bool {
        let held = self.threads.get(relay);
        held.is_some_and(|thread| !thread.is_finished())
    }

    /// Knows the relay `record` names as it says, keeping the release it
    /// last named; a relay not yet known is listed last.
    pub(super) fn know(&mut self, record: &Relay) {
        let mut known = Known::of(record);
        match self.known_mut(&known.key) {
            Some(before) => {
                known.release = before.release.take();
                *before = known;
            }
            None => self.relays.push(known),
        }
    }

    /// The remembered relay `record` names is known as it now says, after
    /// an edit or a disconnect: a disconnected relay is not dialled.
    pub(crate) fn changed(&mut self, record: &Relay) {
        let key = Known::of(record).key;
        if self.known(&key).is_none() {
            return;
        }
        self.know(record);
        if record.disconnected {
            self.states.insert(key, first(record));
        }
    }

    /// The relay with key `relay` is forgotten: it is no longer listed or
    /// marked, and nothing its link still hears reaches the monitor.
    pub(super) fn forgotten(&mut self, relay: &PublicKey) {
        self.relays.retain(|known| &known.key != relay);
        self.states.remove(relay);
        self.links.count(self.relays.len());
    }

    /// Whether the relay with key `relay` forgot this hub monitor, so that
    /// only pairing again links it.
    pub(crate) fn pairs_again(&self, relay: &PublicKey) -> bool {
        let standing = self.standing(relay);
        matches!(standing, Some(Standing::Down { ending, .. }) if ending == crate::redial::NOT_PAIRED)
    }

    /// Holds `record`'s link on a thread of its own.
    fn hold(&mut self, record: &Relay) -> io::Result<()> {
        let key = super::named(record).0;
        let (held, thread) = super::hold::one(&self.home, record, &self.shared)?;
        self.wakes.insert(key, held.wake);
        self.streams.insert(key, held.relayed);
        self.threads.insert(key, thread);
        Ok(())
    }
}

/// The relays `relays.json` remembers, changed as the links dialog asks.
mod store {
    use crate::links;
    use climon2_core::{layout::HomeLayout, pairing::Relay};
    use climon2_link::PublicKey;

    pub(super) fn edit(
        home: &HomeLayout,
        relay: &PublicKey,
        name: Option<&str>,
        address: Option<&str>,
    ) -> Result<Relay, String> {
        links::edit(home, relay, name, address).map_err(|unchanged| unchanged.to_string())
    }

    pub(super) fn disconnect(
        home: &HomeLayout,
        relay: &PublicKey,
        disconnected: bool,
    ) -> Result<Relay, String> {
        links::disconnect(home, relay, disconnected).map_err(|unchanged| unchanged.to_string())
    }

    pub(super) fn forget(home: &HomeLayout, relay: &PublicKey) -> Result<(), String> {
        links::forget_relay(home, relay).map_err(|unchanged| unchanged.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::pairing::PublicKey as StoredKey;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    /// PAIR-09 (seen on 2026-12-02): a relay just paired with is
    /// remembered twice, once as the store's watcher sees its record and
    /// once as the pairing's outcome arrives. When its link was up before
    /// the second, the row said Dialling for good: the link's thread tells
    /// only changes, and an established link has none to tell. A link its
    /// running thread reported up stays Linked.
    #[test]
    fn a_relay_remembered_again_while_its_link_is_up_stays_linked() {
        let stopping = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&stopping);
        let link = std::thread::spawn(move || {
            while !seen.load(Ordering::Relaxed) {
                std::thread::park_timeout(std::time::Duration::from_millis(5));
            }
        });
        let mut remote = super::super::tests::holding(vec![link], Arc::clone(&stopping));
        let record = Relay {
            name: "yak".to_owned(),
            address: "127.0.0.1:9".to_owned(),
            relay_public_key: StoredKey::new([0; 32]),
            public_key: StoredKey::new([4; 32]),
            private_key: climon2_core::pairing::PrivateKey::new([4; 32]),
            paired_at: 1,
            last_linked_at: None,
            disconnected: false,
            forgotten_by_relay: false,
        };
        let key = Known::of(&record).key;
        remote.know(&record);
        remote.states.insert(key, Standing::Linked);

        remote.remember(&record).unwrap();
        assert_eq!(remote.standing(&key), Some(Standing::Linked));

        // A link that is not up is dialling from now, as before.
        remote.states.remove(&key);
        remote.remember(&record).unwrap();
        assert_eq!(remote.standing(&key), Some(Standing::Dialling));
        stopping.store(true, Ordering::Relaxed);
    }
}
