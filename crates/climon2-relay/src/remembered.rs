//! The hub monitors this relay remembers (spec #488, Storage): one writer
//! at a time, behind one lock, with the store they are written to. Each
//! change is written whole before it is kept, so the file and what the
//! relay acts on never part.
use climon2_core::pairing::{self, HubMonitor, PublicKey as StoredKey, RelayPairings};
use climon2_link::{Introduction, PublicKey, display_name};
use climon2_platform::key_storage::KeyStore;
use std::{
    io,
    sync::{Arc, Mutex, PoisonError},
};

/// The hub monitors this relay remembers, and the store that keeps them.
#[derive(Clone)]
pub(crate) struct Remembered(Arc<Mutex<Store>>);

struct Store {
    files: KeyStore,
    pairings: RelayPairings,
}

impl Remembered {
    /// What `files` holds, read once at the relay's start.
    pub(crate) fn new(files: KeyStore, pairings: RelayPairings) -> Self {
        Self(Arc::new(Mutex::new(Store { files, pairings })))
    }

    fn store(&self) -> std::sync::MutexGuard<'_, Store> {
        // Every change is written whole before the lock is let go, so a
        // panic elsewhere leaves nothing half-done.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The keys of every remembered hub monitor.
    pub(crate) fn keys(&self) -> Vec<PublicKey> {
        let store = self.store();
        let records = store.pairings.hub_monitors.records();
        let key = |record: &HubMonitor| PublicKey::from_bytes(*record.public_key.as_bytes());
        records.iter().map(key).collect()
    }

    /// Every remembered hub monitor, oldest pairing first.
    pub(crate) fn hub_monitors(&self) -> Vec<HubMonitor> {
        self.store().pairings.hub_monitors.records().to_vec()
    }

    /// Whether the hub monitor with `key` is remembered now.
    pub(crate) fn knows(&self, key: &PublicKey) -> bool {
        let key = StoredKey::new(*key.as_bytes());
        let store = self.store();
        let records = store.pairings.hub_monitors.records();
        records.iter().any(|record| record.public_key == key)
    }

    /// Forgets the hub monitor with `key` (ST8-9), and gives back its
    /// record, if it was remembered. It needs a new pairing to link again.
    pub(crate) fn forget(&self, key: &PublicKey) -> io::Result<Option<HubMonitor>> {
        let key = StoredKey::new(*key.as_bytes());
        let mut forgotten = None;
        self.change(|pairings| {
            forgotten = pairings.hub_monitors.remove(&key);
            Ok(())
        })?;
        Ok(forgotten)
    }

    /// Remembers `hub`, which has just paired, at `now` in seconds since
    /// the Unix epoch. A hub monitor already remembered is replaced; none
    /// is evicted (P17).
    pub(crate) fn pin(&self, hub: &Introduction, now: u64) -> io::Result<()> {
        let record = HubMonitor {
            public_key: StoredKey::new(*hub.key()),
            name: display_name(hub.name()),
            paired_at: now,
            last_linked_at: None,
        };
        self.change(|pairings| {
            pairings.hold = false;
            pairings.hub_monitors.insert(record).map_err(|_| full())
        })
    }

    /// Whether the store records a hold, which only the upgrade restart
    /// has kept by the time the links start (#509).
    pub(crate) fn held(&self) -> bool {
        self.store().pairings.hold
    }

    /// Records whether the relay is on hold, which only its upgrade restart
    /// keeps (#509).
    pub(crate) fn hold(&self, hold: bool) -> io::Result<()> {
        self.change(|pairings| {
            pairings.hold = hold;
            Ok(())
        })
    }

    /// Records that the hub monitor with `key` linked at `now`, under the
    /// name its Hello suggests.
    pub(crate) fn linked(&self, key: &PublicKey, name: &str, now: u64) -> io::Result<()> {
        let key = StoredKey::new(*key.as_bytes());
        self.change(|pairings| {
            let records = pairings.hub_monitors.records();
            let Some(record) = records.iter().find(|record| record.public_key == key) else {
                return Ok(());
            };
            let mut record = record.clone();
            record.last_linked_at = Some(now);
            record.name = display_name(name);
            pairings.hub_monitors.insert(record).map_err(|_| full())
        })
    }

    /// Applies `change` and writes the result; a change that fails, or is
    /// not written, is not kept.
    fn change(&self, change: impl FnOnce(&mut RelayPairings) -> io::Result<()>) -> io::Result<()> {
        let mut store = self.store();
        let mut pairings = store.pairings.clone();
        change(&mut pairings)?;
        pairing::save_hub_monitors(&store.files, &pairings)?;
        store.pairings = pairings;
        Ok(())
    }
}

fn full() -> io::Error {
    io::Error::other(format!(
        "this relay already remembers {} hub monitors",
        pairing::MAX_PAIRINGS
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hub(byte: u8, name: &str) -> HubMonitor {
        HubMonitor {
            public_key: StoredKey::new([byte; 32]),
            name: name.to_owned(),
            paired_at: 1,
            last_linked_at: Some(2),
        }
    }

    fn key(byte: u8) -> PublicKey {
        PublicKey::from_bytes([byte; 32])
    }

    /// A relay that remembers `hubs`, on hold, in a folder of its own.
    fn remembering(hubs: &[HubMonitor]) -> (tempfile::TempDir, KeyStore, Remembered) {
        let folder = tempfile::tempdir().unwrap();
        let open = || KeyStore::open(&folder.path().join("links")).unwrap();
        let mut pairings = RelayPairings {
            hold: true,
            ..RelayPairings::default()
        };
        for hub in hubs {
            pairings.hub_monitors.insert(hub.clone()).unwrap();
        }
        let remembered = Remembered::new(open(), pairings);
        let files = open();
        (folder, files, remembered)
    }

    /// STO-03 (ST8): forgetting a hub monitor gives back its record and
    /// writes the store without it, keeping every other and the hold; it is
    /// no longer known.
    #[test]
    fn sto_03_a_forgotten_hub_monitor_leaves_the_store() {
        let (_folder, files, remembered) = remembering(&[hub(1, "laptop"), hub(2, "desktop")]);
        assert!(remembered.knows(&key(1)));
        let forgotten = remembered.forget(&key(1)).unwrap();
        assert_eq!(forgotten, Some(hub(1, "laptop")));
        assert!(!remembered.knows(&key(1)));
        assert!(remembered.knows(&key(2)));
        assert_eq!(remembered.hub_monitors(), [hub(2, "desktop")]);
        assert_eq!(remembered.keys(), [key(2)]);
        let stored = pairing::load_hub_monitors(&files).unwrap();
        assert!(stored.hold, "the hold is kept");
        assert_eq!(stored.hub_monitors.records(), [hub(2, "desktop")]);
    }

    /// Forgetting a hub monitor that is not remembered forgets nothing.
    #[test]
    fn forgetting_an_unknown_hub_monitor_forgets_nothing() {
        let (_folder, files, remembered) = remembering(&[hub(1, "laptop")]);
        assert!(!remembered.knows(&key(3)));
        assert_eq!(remembered.forget(&key(3)).unwrap(), None);
        assert_eq!(remembered.hub_monitors(), [hub(1, "laptop")]);
        let stored = pairing::load_hub_monitors(&files).unwrap();
        assert_eq!(stored.hub_monitors.records(), [hub(1, "laptop")]);
    }
}
