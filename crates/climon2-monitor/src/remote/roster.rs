//! The relays the hub monitor remembers, as they change while it runs
//! (#512, the links dialog): a relay paired with is held, an edited or
//! disconnected one is known as its record now says, and a forgotten one
//! is no longer listed, marked or heard. Its link thread reads the store
//! itself, so a changed address is dialled at once and a forgotten relay's
//! link closes.
use super::{Known, Remote, Standing, first};
use crate::relays::{self, RelayView};
use climon2_core::pairing::Relay;
use climon2_link::PublicKey;
use std::io;

/// Why a relay that is no longer remembered was not changed.
pub(crate) const FORGOTTEN: &str = "this relay is no longer remembered";
/// Why no relay is changed on a system without monitor links.
#[cfg_attr(unix, allow(dead_code))]
pub(crate) const UNSUPPORTED: &str = "monitor links run on macOS and Linux only";

impl Remote {
    /// Every remembered relay, as the links dialog lists it now: read-only
    /// and with no live state while another monitor holds the links (D14).
    pub(crate) fn listed(&self) -> Vec<RelayView> {
        let now = self.clock.now();
        let standing = |known: &Known| self.standing(&known.key).unwrap_or(Standing::Dialling);
        let shown = [relays::live, relays::read_only][usize::from(self.held_elsewhere())];
        let listed = self.relays.iter();
        listed
            .map(|known| shown(relays::view(known, standing(known), now)))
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
        Ok(())
    }

    /// Disconnects the remembered relay with key `relay` in the store, or
    /// reconnects it when `disconnected` is false, and knows it so; or why
    /// not. A relay already so is left as it is.
    pub(crate) fn disconnect(
        &mut self,
        relay: &PublicKey,
        disconnected: bool,
    ) -> Result<(), String> {
        let known = self.known(relay).ok_or(FORGOTTEN)?;
        if known.disconnected == disconnected {
            return Ok(());
        }
        let record = store::disconnect(&self.home, relay, disconnected)?;
        self.changed(&record);
        Ok(())
    }

    /// Forgets the remembered relay with key `relay` in the store, and
    /// here; or why not.
    pub(crate) fn forget(&mut self, relay: &PublicKey) -> Result<(), String> {
        store::forget(&self.home, relay)?;
        self.forgotten(relay);
        Ok(())
    }

    /// The relay `record` names is remembered as it says: a relay already
    /// remembered is known by its new record, keeping its release, and
    /// dialled at once unless it waits; another is held, its link on a
    /// thread of its own unless one still runs from before it was
    /// forgotten, which reads the new record itself.
    pub(crate) fn remember(&mut self, record: &Relay) -> io::Result<()> {
        let key = Known::of(record).key;
        if !self.running(&key) {
            self.hold(record)?;
        }
        self.states.insert(key, first(record));
        self.reconnect(&key);
        self.know(record);
        self.links.count(self.relays.len());
        Ok(())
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
    #[cfg(unix)]
    fn hold(&mut self, record: &Relay) -> io::Result<()> {
        let key = super::named(record).0;
        let (held, thread) = super::hold::one(&self.home, record, &self.shared)?;
        self.wakes.insert(key, held.wake);
        self.streams.insert(key, held.relayed);
        self.threads.insert(key, thread);
        Ok(())
    }

    /// Monitor links are for macOS and Linux only (spec #488, Out of
    /// scope).
    #[cfg(not(unix))]
    fn hold(&mut self, _: &Relay) -> io::Result<()> {
        Ok(())
    }
}

/// The relays `relays.json` remembers, changed as the links dialog asks.
#[cfg(unix)]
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

/// Monitor links are for macOS and Linux only (spec #488, Out of scope).
#[cfg(not(unix))]
mod store {
    use super::UNSUPPORTED;
    use climon2_core::{layout::HomeLayout, pairing::Relay};
    use climon2_link::PublicKey;

    pub(super) fn edit(
        _: &HomeLayout,
        _: &PublicKey,
        _: Option<&str>,
        _: Option<&str>,
    ) -> Result<Relay, String> {
        Err(UNSUPPORTED.to_owned())
    }

    pub(super) fn disconnect(_: &HomeLayout, _: &PublicKey, _: bool) -> Result<Relay, String> {
        Err(UNSUPPORTED.to_owned())
    }

    pub(super) fn forget(_: &HomeLayout, _: &PublicKey) -> Result<(), String> {
        Err(UNSUPPORTED.to_owned())
    }
}
