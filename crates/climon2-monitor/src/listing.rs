//! `c2 monitor list` (#513; spec #488, CM21-23, ST7): each remembered relay
//! with its name, state, release, address, when it last linked, key
//! fingerprint and pairing date, and why its link is down. The store gives
//! what it knows: the name, the address, the dates, and whether its user
//! disconnected it or it forgot this hub monitor.
//!
//! No monitor holds a home's links (#709; spec #705, M7), so no monitor
//! writes the home's one live status file any more, and nothing here
//! reads `links/monitor.lock` or a `links/links-status.json` left behind:
//! neither says anything of the monitors that run now. Until each monitor
//! writes a status file of its own (#712; spec #705, S1-S6), `list` gives
//! what the store knows whether or not a monitor runs, as it always has
//! with none running: no live state, and no release.

use crate::{down, redial};
use climon2_core::{
    layout::HomeLayout,
    pairing::{self, Relay},
};
use climon2_link::PublicKey;
use climon2_platform::key_storage::KeyStore;
use std::io;

/// One remembered relay, as `list` shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    /// Its state, as the links dialog names it: none when the store says
    /// nothing of it.
    pub state: Option<String>,
    /// The release it stated when it last linked: none until a monitor
    /// writes its live state (#712).
    pub version: Option<String>,
    pub address: String,
    /// When it last linked, in seconds since the Unix epoch.
    pub last_linked_at: Option<u64>,
    pub fingerprint: String,
    /// When it was paired, in seconds since the Unix epoch.
    pub paired_at: u64,
    /// Why its link is down, while it is.
    pub why: Option<String>,
}

/// Every relay `home` remembers, oldest pairing first; none, and no
/// `links/` folder made, in a home that never paired.
pub fn list(home: &HomeLayout) -> io::Result<Vec<Listed>> {
    if !home.links().exists() {
        return Ok(Vec::new());
    }
    let store = KeyStore::open(&home.links())?;
    let relays = pairing::load_relays(&store)?;
    Ok(relays.records().iter().map(listed).collect())
}

/// `relay` as listed: its link standing as its store record says, if it
/// says anything.
fn listed(relay: &Relay) -> Listed {
    let stored = stored(relay);
    Listed {
        name: relay.name.clone(),
        state: stored.map(|(state, _)| state.to_owned()),
        version: None,
        address: relay.address.clone(),
        last_linked_at: relay.last_linked_at,
        fingerprint: PublicKey::from_bytes(*relay.relay_public_key.as_bytes()).fingerprint(),
        paired_at: relay.paired_at,
        why: stored.map(|(_, why)| why.to_owned()),
    }
}

/// What the store says of `relay`'s link, as its state and why, if it
/// says anything: it forgot this hub monitor, or its user disconnected it.
fn stored(relay: &Relay) -> Option<(&'static str, &'static str)> {
    if relay.forgotten_by_relay {
        return Some((crate::relays::PAIR_AGAIN, redial::NOT_PAIRED.why));
    }
    let disconnected = down::Label::Disconnected.text();
    relay
        .disconnected
        .then_some((disconnected, redial::DISCONNECTED.why))
}
