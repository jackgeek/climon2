//! The link commands that change a remembered relay without dialling it
//! (#513; spec #488, CM7, CM16-20, D15): `c2 monitor edit`, `disconnect`
//! and `reconnect` name a relay as the user typed it (CM8), and then make
//! the same change the links dialog makes by key, through `links.rs`, so
//! each command has the dialog action's effect, unique-name rule and all.
//! Each returns once `links/relays.json` is written; a running monitor
//! notices the change and acts on it (ST14).

use crate::links::{self, Unchanged, Unnamed};
use climon2_core::{layout::HomeLayout, monitor::Edit, pairing::Relay};
use climon2_link::PublicKey;
use climon2_platform::key_storage::KeyStore;
use std::fmt;

/// Why a link command left a remembered relay as it was.
#[derive(Debug)]
pub enum Refused {
    /// No single remembered relay was named, or the store cannot be read.
    Named(Unnamed),
    /// The store refused the change, as it refuses the dialog's.
    Unchanged(Unchanged),
    /// The relay this argument names, by this name, forgot this hub
    /// monitor: only a new pairing links them again (CM19).
    PairAgain { argument: String, name: String },
}

impl From<Unnamed> for Refused {
    fn from(unnamed: Unnamed) -> Self {
        Self::Named(unnamed)
    }
}

impl From<Unchanged> for Refused {
    fn from(unchanged: Unchanged) -> Self {
        Self::Unchanged(unchanged)
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Named(unnamed) => write!(formatter, "{unnamed}"),
            Self::Unchanged(unchanged) => write!(formatter, "{unchanged}"),
            Self::PairAgain { argument, name } => write!(
                formatter,
                "the relay {name} no longer remembers this monitor: \
                 run c2 monitor pair {argument} to pair with it again"
            ),
        }
    }
}

/// Changes the name, the address or both of the remembered relay `relay`
/// names, as `edit` says (CM7, D11).
pub fn edit(home: &HomeLayout, relay: &str, edit: &Edit) -> Result<(), Refused> {
    let key = key(&named(home, relay)?);
    links::edit(home, &key, edit.name(), edit.address())?;
    Ok(())
}

/// Disconnects the remembered relay `relay` names (CM16, D12, ST10).
pub fn disconnect(home: &HomeLayout, relay: &str) -> Result<(), Refused> {
    let key = key(&named(home, relay)?);
    links::disconnect(home, &key, true)?;
    Ok(())
}

/// Reconnects the remembered relay `relay` names (CM16, D12). A relay that
/// forgot this hub monitor is refused: only pairing again links it (CM19).
pub fn reconnect(home: &HomeLayout, relay: &str) -> Result<(), Refused> {
    let record = named(home, relay)?;
    if record.forgotten_by_relay {
        return Err(Refused::PairAgain {
            argument: relay.to_owned(),
            name: record.name,
        });
    }
    links::disconnect(home, &key(&record), false)?;
    Ok(())
}

/// The record of the one remembered relay `relay` names in `home`. A home
/// with no `links/` folder remembers none, and gains none.
fn named(home: &HomeLayout, relay: &str) -> Result<Relay, Unnamed> {
    if !home.links().exists() {
        return Err(Unnamed::None(relay.to_owned()));
    }
    let store = KeyStore::open(&home.links())?;
    let relays = climon2_core::pairing::load_relays(&store)?;
    Ok(links::one(relays.records(), relay)?.clone())
}

/// The relay's key.
fn key(relay: &Relay) -> PublicKey {
    PublicKey::from_bytes(*relay.relay_public_key.as_bytes())
}
