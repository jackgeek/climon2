//! The relays the hub monitor remembers, as they change while it runs
//! (#512, the links dialog): a relay paired with is held, an edited or
//! disconnected one is known as its record now says, and a forgotten one
//! is no longer listed, marked or heard. The store decides what a change
//! comes to (spec #705, M1): each is a read-modify-write of the record as
//! it stands there, under the store's lock. The roster knows a change only
//! from the watcher's next look, which this monitor's own writes ask for
//! at once (#775, item 4); and it alone starts and ends link threads, from
//! those looks (#785).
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
    /// key `relay` in the store, and asks for a look; or why not.
    pub(crate) fn edit(
        &mut self,
        relay: &PublicKey,
        name: Option<&str>,
        address: Option<&str>,
    ) -> Result<(), String> {
        store::edit(&self.home, relay, name, address)?;
        self.look();
        Ok(())
    }

    /// Disconnects the remembered relay with key `relay` in the store, or
    /// reconnects it when `disconnected` is false, and asks for a look; or
    /// why not. The store decides (M1): the change is made to the record as it
    /// stands there, whatever this monitor last read of it, so a relay
    /// another monitor forgot meanwhile is refused as no longer
    /// remembered.
    pub(crate) fn disconnect(
        &mut self,
        relay: &PublicKey,
        disconnected: bool,
    ) -> Result<(), String> {
        self.known(relay).ok_or(FORGOTTEN)?;
        store::disconnect(&self.home, relay, disconnected)?;
        self.look();
        Ok(())
    }

    /// Forgets the remembered relay with key `relay` in the store, and
    /// asks for a look; or why not. One another monitor forgot already is
    /// no error (M1).
    pub(crate) fn forget(&mut self, relay: &PublicKey) -> Result<(), String> {
        store::forget(&self.home, relay)?;
        self.look();
        Ok(())
    }

    /// This monitor wrote the store, or a pairing it ran did: the watcher
    /// looks at once, and the roster follows that look (M6; #775, item 4).
    pub(crate) fn look(&self) {
        self.snapshots.look_now();
    }

    /// The relay `record` names is newly remembered: it is held, its link
    /// on a new thread of its own, even while a thread of an earlier
    /// presence still closes (#785, item 1), and dialled unless it waits.
    pub(crate) fn remember(&mut self, record: &Relay) -> io::Result<()> {
        let key = Known::of(record).key;
        self.hold(record)?;
        self.states.insert(key, first(record));
        self.know(record);
        self.links.count(self.relays.len());
        Ok(())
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
    /// marked, nothing its link still hears reaches the monitor, and its
    /// thread is told to end, kept until it has (#785, item 1).
    pub(super) fn forgotten(&mut self, relay: &PublicKey) {
        self.relays.retain(|known| &known.key != relay);
        self.states.remove(relay);
        self.links.count(self.relays.len());
        self.wakes.remove(relay);
        self.closing.retain(|thread| !thread.is_finished());
        if let Some(thread) = self.threads.remove(relay) {
            thread
                .ending
                .store(true, std::sync::atomic::Ordering::Relaxed);
            self.closing.push(thread.handle);
        }
    }

    /// Whether the relay with key `relay` forgot this hub monitor, so that
    /// only pairing again links it.
    pub(crate) fn pairs_again(&self, relay: &PublicKey) -> bool {
        let standing = self.standing(relay);
        matches!(standing, Some(Standing::Down { ending, .. }) if ending == crate::redial::NOT_PAIRED)
    }

    /// Holds `record`'s link on a new thread of its own.
    fn hold(&mut self, record: &Relay) -> io::Result<()> {
        let key = super::named(record).0;
        let number = self.numbered;
        let (held, handle) = super::hold::one(&self.home, record, &self.shared, number)?;
        self.numbered += 1;
        self.wakes.insert(key, held.wake);
        self.streams.insert(key, held.relayed);
        let ending = held.ending;
        let thread = super::Thread {
            number,
            handle,
            ending,
        };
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
    use super::super::Heard;
    use super::*;
    use climon2_core::pairing::{PrivateKey, PublicKey as StoredKey};
    use std::sync::Arc;

    /// A record of the relay with key byte 3 at an address that takes one
    /// dial and closes it, paired with the hub monitor key byte `own`.
    fn paired(own: u8) -> Relay {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        std::thread::spawn(move || while listener.accept().is_ok() {});
        Relay {
            name: "yak".to_owned(),
            address,
            relay_public_key: StoredKey::new([3; 32]),
            public_key: StoredKey::new([own; 32]),
            private_key: PrivateKey::new([own; 32]),
            paired_at: 1,
            last_linked_at: None,
            disconnected: false,
            forgotten_by_relay: false,
        }
    }

    /// #785, item 1 (HOME-12): a relay forgotten and remembered again gets
    /// a new thread at once, while the old one, told to end, may still
    /// close; what the old one still reports is never heard, and only the
    /// new one's is.
    #[test]
    fn a_relay_remembered_again_gets_a_new_thread_and_the_old_one_is_not_heard() {
        let folder = tempfile::tempdir().unwrap();
        let mut remote = super::super::tests::holding(Vec::new(), Arc::default());
        remote.home = climon2_core::layout::HomeLayout::at(folder.path()).unwrap();
        let (report, heard) = std::sync::mpsc::channel();
        remote.heard = heard;
        remote.shared.report = report.clone();
        let first = paired(4);
        let key = Known::of(&first).key;
        remote.remember(&first).unwrap();
        let old = remote.threads[&key].number;
        let ending = Arc::clone(&remote.threads[&key].ending);
        remote.forgotten(&key);
        assert!(
            ending.load(std::sync::atomic::Ordering::Relaxed),
            "told to end"
        );
        assert!(remote.known(&key).is_none());

        remote.remember(&paired(5)).unwrap();
        let new = remote.threads[&key].number;
        assert_ne!(new, old);
        assert_eq!(remote.closing.len(), 1, "the old thread is kept");
        let linked = |release: &str| Heard::Linked {
            relay: key,
            release: release.to_owned(),
        };
        report.send((old, linked("0.1.0"))).unwrap();
        report.send((new, linked("0.2.0"))).unwrap();
        assert_eq!(remote.heard(), [linked("0.2.0")]);
        remote.stop();
    }

    /// A thread that ended for a forget is let go at the next forget;
    /// one still closing is kept.
    #[test]
    fn only_threads_still_closing_are_kept() {
        let stopping = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen = Arc::clone(&stopping);
        let closing = std::thread::spawn(move || {
            while !seen.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::park_timeout(std::time::Duration::from_millis(5));
            }
        });
        let mut remote = super::super::tests::holding(vec![closing], Arc::clone(&stopping));
        let ended = std::thread::spawn(|| {});
        while !ended.is_finished() {
            std::thread::yield_now();
        }
        remote.closing.push(ended);
        remote.forgotten(&PublicKey::from_bytes([0; 32]));
        assert_eq!(remote.closing.len(), 1, "the ended thread was let go");
        assert!(!remote.closing[0].is_finished());
        stopping.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}
