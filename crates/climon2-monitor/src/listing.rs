//! `c2 monitor list` (#513; spec #488, CM21-23, ST7): each remembered relay
//! with its name, state, release, address, when it last linked, key
//! fingerprint and pairing date, and why its link is down. The store gives
//! what it knows: the name, the address, the dates, and whether its user
//! disconnected it or it forgot this hub monitor. The monitor holding the
//! links gives the rest, through its status file, while it holds them.

use crate::{holder, redial};
use climon2_core::{
    layout::HomeLayout,
    pairing::{self, LinkStatus, Relay},
};
use climon2_link::PublicKey;
use climon2_platform::key_storage::KeyStore;
use std::io;

/// One remembered relay, as `list` shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    /// Its state, as the links dialog names it: none when no monitor holds
    /// the links and the store says nothing of it.
    pub state: Option<String>,
    /// The release it stated when it last linked to the monitor holding
    /// the links.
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
    let live = holder::live(&store)?.unwrap_or_default();
    let listed = relays.records().iter().map(|relay| listed(relay, &live));
    Ok(listed.collect())
}

/// `relay` as listed, its link standing as `live` says: what its store
/// record says of it overrides any live state.
fn listed(relay: &Relay, live: &[LinkStatus]) -> Listed {
    let status = live
        .iter()
        .find(|status| status.relay_public_key == relay.relay_public_key);
    let (state, why) = stored(relay).map_or_else(
        || {
            let state = status.map(|status| status.state.clone());
            (state, status.and_then(|status| status.why.clone()))
        },
        |(state, why)| (Some(state.to_owned()), Some(why.to_owned())),
    );
    Listed {
        name: relay.name.clone(),
        state,
        version: status.and_then(|status| status.release.clone()),
        address: relay.address.clone(),
        last_linked_at: relay.last_linked_at,
        fingerprint: PublicKey::from_bytes(*relay.relay_public_key.as_bytes()).fingerprint(),
        paired_at: relay.paired_at,
        why,
    }
}

/// What the store says of `relay`'s link, as its state and why, if it
/// says anything: it forgot this hub monitor, or its user disconnected it.
fn stored(relay: &Relay) -> Option<(&'static str, &'static str)> {
    if relay.forgotten_by_relay {
        return Some((PAIR_AGAIN, redial::NOT_PAIRED.why));
    }
    relay
        .disconnected
        .then_some((DISCONNECTED, redial::DISCONNECTED.why))
}

/// The state of a relay that forgot this hub monitor (D2).
pub(crate) const PAIR_AGAIN: &str = "Pair again";
const DISCONNECTED: &str = "Disconnected";
