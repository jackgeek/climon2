//! One monitor holds a home's links (#513; spec #488, ST13, CM22-23): the
//! first to take the lock on `links/monitor.lock` dials the remembered
//! relays, and writes each one's live link state to the owner-only
//! `links/links-status.json` for `c2 monitor list` to read. The operating
//! system lets the lock go when its holder ends, however it ends, so a
//! status file left behind is trusted only while a monitor holds the lock.

use climon2_core::pairing::{self, LinkStatus};
use climon2_platform::{
    home_lock::{self, Held, Taken},
    key_storage::KeyStore,
};
use std::io;

/// The file whose lock the monitor holding a home's links holds.
const LOCK: &str = "monitor.lock";

/// The links lock of the home whose links folder `store` keeps, if no
/// other monitor holds it.
pub(crate) fn take(store: &KeyStore) -> io::Result<Option<Held>> {
    match home_lock::take(&store.directory().join(LOCK))? {
        Taken::Held(held) => Ok(Some(held)),
        Taken::Busy(_) => Ok(None),
    }
}

/// The live link states the monitor holding the links wrote, while one
/// holds them; none otherwise, whatever file it left behind (CM23).
pub(crate) fn live(store: &KeyStore) -> io::Result<Option<Vec<LinkStatus>>> {
    if take(store)?.is_some() {
        return Ok(None);
    }
    pairing::load_links_status(store)
}

/// Writes `statuses` as the live link states in the `links/` folder at
/// `links`, owner-only and whole (CM22).
pub(crate) fn publish(links: &std::path::Path, statuses: &[LinkStatus]) -> io::Result<()> {
    pairing::save_links_status(&KeyStore::open(links)?, statuses)
}
