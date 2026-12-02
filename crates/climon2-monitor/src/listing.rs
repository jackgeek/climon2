//! `c2 monitor list` (#513; spec #488, CM21-23, ST7): each remembered relay
//! with its name, state, release, address, when it last linked, key
//! fingerprint and pairing date, and why its link is down. The store gives
//! what it knows: the name, the address, the dates, and whether its user
//! disconnected it or it forgot this hub monitor.
//!
//! Every running monitor of a home gives the live state of its own links,
//! through its status file (#712; spec #705, S1-S6, `status.rs`). Each
//! relay is listed once, in the best state any running monitor reports,
//! with the reason and release of the monitor whose state was chosen; the
//! store's `Disconnected` and `Pair again` override it. With no monitor
//! running, the store alone gives the state. A `links/links-status.json`
//! or `links/monitor.lock` an earlier build left behind is never read.

use crate::{down, redial, status};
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
    /// Its state, as the links dialog names it: none when the store says
    /// nothing of it.
    pub state: Option<String>,
    /// The release it stated when it last linked to the running monitor
    /// whose state was chosen.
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
    let live = status::live(&home.links())?;
    let listed = relays.records().iter().map(|relay| listed(relay, &live));
    Ok(listed.collect())
}

/// `relay` as listed, its link standing as the best of the `live` states
/// of each running monitor says: what its store record says of it
/// overrides any live state.
fn listed(relay: &Relay, live: &[Vec<LinkStatus>]) -> Listed {
    let best = best(live, relay);
    let (state, why) = stored(relay).map_or_else(
        || {
            let state = best.map(|status| status.state.clone());
            (state, best.and_then(|status| status.why.clone()))
        },
        |(state, why)| (Some(state.to_owned()), Some(why.to_owned())),
    );
    Listed {
        name: relay.name.clone(),
        state,
        version: best.and_then(|status| status.release.clone()),
        address: relay.address.clone(),
        last_linked_at: relay.last_linked_at,
        fingerprint: PublicKey::from_bytes(*relay.relay_public_key.as_bytes()).fingerprint(),
        paired_at: relay.paired_at,
        why,
    }
}

/// The best state any running monitor reports of `relay` (S2): the first
/// reported of the most hopeful.
fn best<'a>(live: &'a [Vec<LinkStatus>], relay: &Relay) -> Option<&'a LinkStatus> {
    let reported = live.iter().flatten();
    let of_relay = reported.filter(|status| status.relay_public_key == relay.relay_public_key);
    of_relay.min_by_key(|status| rank(&status.state))
}

/// Where `state` stands among the states, the most hopeful first: any
/// other comes after them all.
fn rank(state: &str) -> usize {
    let order = [
        crate::relays::LINKED,
        down::Label::Dialling.text(),
        down::Label::LinkLost.text(),
        down::Label::RelayFull.text(),
        down::Label::OnHold.text(),
        "Upgrade",
    ];
    let place = order.iter().position(|hopeful| *hopeful == state);
    place.unwrap_or(order.len())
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
