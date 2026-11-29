//! The hub monitor's side of monitor links (spec #488, ADR 0011). So far:
//! pairing with a relay by its link invitation, as `c2 monitor pair` does
//! it (#501), pairing again with a remembered relay, and forgetting one
//! (#507). The bytes are the link code's (`climon2-link`); this module
//! dials, keeps the store in the home's `links/` folder, and decides when a
//! relay counts as paired: only once its first pinned-key link succeeds
//! (P20, ST15). A remembered relay is named by its exact name or by the
//! start of its key fingerprint (CM8).

use climon2_core::{
    layout::HomeLayout,
    pairing::{self, Pairings, PrivateKey, PublicKey as StoredKey, Relay},
};
use climon2_link::{
    Carrier, Ended, Hello, HubClose, HubEnd, Introduction, Link, Next, Opening, PairingRun,
    PublicKey, Randomness, Revisions, StaticKey, Time, display_name, drive,
};
use climon2_platform::{
    clock, host_name,
    key_storage::KeyStore,
    link_socket::{self, LinkStream},
    randomness,
};
use std::{
    fmt, io,
    sync::{Mutex, PoisonError},
    time::Duration,
};

/// The PIN a user types for a relay's link invitation.
pub use climon2_link::Pin;

/// How long a dial may take to connect (spec #488, Link lifecycle).
const CONNECT_WAIT: Duration = Duration::from_secs(10);
/// How long one wait for bytes lasts when the link code names no deadline.
const IDLE_WAIT: Duration = Duration::from_secs(60);

/// A relay this hub monitor has just paired with, as its user sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paired {
    /// The name it is remembered by: the one the relay suggested.
    pub name: String,
    /// The relay's key fingerprint, to compare with the relay's screen.
    pub fingerprint: String,
}

/// Why a pairing did not happen. Nothing is remembered of a relay that was
/// not paired with.
#[derive(Debug)]
pub enum Unpaired {
    /// The home's pairing store cannot be read or written.
    Store(io::Error),
    /// The argument named more than one remembered relay.
    Named(Unnamed),
    /// Nothing answered at the address, as typed.
    Unreachable(String, io::Error),
    /// The relay at the address, as typed, did not pair (P25).
    Refused(String, Refusal),
}

/// How a relay that answered did not pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Its user has no link invitation open.
    NoInvitation,
    /// The pairing run failed: a wrong PIN, interference, or no relay.
    Failed,
    /// It shares no link revision with this monitor; these are its own.
    Incompatible(Revisions),
    /// The pairing ran, but the first pinned-key link did not succeed.
    FirstLink,
}

impl fmt::Display for Unpaired {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => write!(formatter, "{error}"),
            Self::Named(unnamed) => write!(formatter, "{unnamed}"),
            Self::Unreachable(address, error) => {
                write!(formatter, "cannot reach the relay at {address}: {error}")
            }
            Self::Refused(address, refusal) => formatter.write_str(&refusal.text(address)),
        }
    }
}

impl Refusal {
    fn text(&self, address: &str) -> String {
        let failed = |why: &str| format!("pairing with the relay at {address} failed: {why}");
        match self {
            Self::NoInvitation => format!("the relay at {address} has no link invitation open"),
            Self::Failed => failed("wrong PIN or interference"),
            Self::Incompatible(theirs) => failed(&incompatible(&Revisions::published(), theirs)),
            Self::FirstLink => failed("its first link did not succeed"),
        }
    }
}

/// Why a relay that supports `theirs` cannot link with this monitor, which
/// supports `ours`: both lists, and the machine to upgrade (V15).
pub(crate) fn incompatible(ours: &Revisions, theirs: &Revisions) -> String {
    let machine = match crate::down::Behind::of(ours, theirs) {
        crate::down::Behind::Relay => "the relay's machine",
        crate::down::Behind::Monitor => "this machine",
    };
    format!(
        "it shares no link revision with this monitor (relay {theirs}; monitor {ours}): \
         upgrade climon2 on {machine}"
    )
}

/// Why no single remembered relay was named.
#[derive(Debug)]
pub enum Unnamed {
    /// The home's pairing store cannot be read or written.
    Store(io::Error),
    /// No remembered relay has this name or a fingerprint that starts so.
    None(String),
    /// This names each of these remembered relays, given as name and
    /// fingerprint.
    Several(String, Vec<(String, String)>),
}

impl From<io::Error> for Unnamed {
    fn from(error: io::Error) -> Self {
        Self::Store(error)
    }
}

impl fmt::Display for Unnamed {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => write!(formatter, "{error}"),
            Self::None(argument) => write!(
                formatter,
                "no remembered relay is named {argument} or has a key fingerprint starting with it"
            ),
            Self::Several(argument, relays) => {
                let listed: Vec<_> = relays
                    .iter()
                    .map(|(name, print)| format!("{name} ({print})"))
                    .collect();
                let listed = listed.join(", ");
                write!(formatter, "{argument} names more than one relay: {listed}")
            }
        }
    }
}

/// Pairs with the relay `relay` names, by the `pin` of its link invitation:
/// a remembered relay, to pair again at its remembered address (CM13), or
/// else a host and a port as the user typed them. The hub monitor makes a
/// fresh keypair for this pairing, runs the pairing, then dials the first
/// pinned-key link and closes it as "hub monitor disconnected". Only then
/// does it record the relay in `home`'s `relays.json`, connected: replacing
/// the record of a relay it already knew, under the user's name for it
/// (CM14), and otherwise under the name the relay suggested.
/// `largest_record` is the receive ceiling its Hello states.
/// The result is logged, with the relay's name and fingerprint when it
/// paired (R14); the PIN never is.
pub fn pair(
    home: &HomeLayout,
    relay: &str,
    pin: Pin,
    largest_record: u32,
) -> Result<Paired, Unpaired> {
    let paired = paired(home, relay, pin, largest_record);
    match &paired {
        Ok(paired) => tracing::info!(
            relay = paired.name,
            fingerprint = paired.fingerprint,
            named = relay,
            "relay paired"
        ),
        Err(unpaired) => tracing::info!(named = relay, %unpaired, "relay not paired"),
    }
    paired
}

fn paired(
    home: &HomeLayout,
    relay: &str,
    pin: Pin,
    largest_record: u32,
) -> Result<Paired, Unpaired> {
    let store = KeyStore::open(&home.links()).map_err(Unpaired::Store)?;
    let relays = pairing::load_relays(&store).map_err(Unpaired::Store)?;
    let address = address(relays.records(), relay).map_err(Unpaired::Named)?;
    let met = meet(&address, pin, largest_record)?;
    remember(&store, &address, met).map_err(Unpaired::Store)
}

/// The address `relay` names among `relays`: a remembered relay's, to pair
/// again with it, or else `relay` itself, an address as typed. One that
/// names several remembered relays names none.
fn address(relays: &[Relay], relay: &str) -> Result<String, Unnamed> {
    match one(relays, relay) {
        Ok(again) => Ok(again.address.clone()),
        Err(Unnamed::None(_)) => Ok(relay.to_owned()),
        Err(unnamed) => Err(unnamed),
    }
}

/// Forgets the remembered relay `relay` names (CM16-17, ST9): its record,
/// with the keypair for that pairing, leaves `home`'s `relays.json`. A
/// running monitor closes its link as "forgotten by the hub monitor"; a
/// relay that is not linked keeps a stale entry that links nothing. Nothing
/// is dialled.
/// What it did is logged: the relay forgotten, by name and fingerprint, or
/// why none was (R14).
pub fn forget(home: &HomeLayout, relay: &str) -> Result<(), Unnamed> {
    let forgotten = forgotten(home, relay);
    match &forgotten {
        Ok((name, print)) => tracing::info!(relay = name, fingerprint = print, "relay forgotten"),
        Err(unnamed) => tracing::info!(named = relay, %unnamed, "relay not forgotten"),
    }
    forgotten.map(drop)
}

/// Forgets the relay `relay` names in `home`: its name and fingerprint.
fn forgotten(home: &HomeLayout, relay: &str) -> Result<(String, String), Unnamed> {
    let store = KeyStore::open(&home.links())?;
    change_relays(&store, |relays| {
        let found = one(relays.records(), relay)?;
        let (key, gone) = (found.relay_public_key, (found.name.clone(), print(found)));
        relays.remove(&key);
        Ok(gone)
    })
}

/// The one remembered relay of `relays` that `argument` names (CM8).
fn one<'a>(relays: &'a [Relay], argument: &str) -> Result<&'a Relay, Unnamed> {
    match named(relays, argument).as_slice() {
        [one] => Ok(one),
        [] => Err(Unnamed::None(argument.to_owned())),
        several => {
            let listed = several
                .iter()
                .map(|relay| (relay.name.clone(), print(relay)));
            Err(Unnamed::Several(argument.to_owned(), listed.collect()))
        }
    }
}

/// The remembered relays of `relays` that `argument` names: those it is the
/// exact name of, and only if there are none, those whose key fingerprint
/// starts with it, case and separators ignored.
fn named<'a>(relays: &'a [Relay], argument: &str) -> Vec<&'a Relay> {
    let exact: Vec<_> = relays
        .iter()
        .filter(|relay| relay.name == argument)
        .collect();
    if !exact.is_empty() {
        return exact;
    }
    let Some(prefix) = fingerprint_prefix(argument) else {
        return Vec::new();
    };
    let starts = |relay: &&Relay| print(relay).replace(':', "").starts_with(&prefix);
    relays.iter().filter(starts).collect()
}

/// `argument` as the start of a key fingerprint, in lowercase without
/// separators, if it is one: at least one hexadecimal digit, and nothing
/// else but colons, hyphens and spaces.
fn fingerprint_prefix(argument: &str) -> Option<String> {
    let separator = |character: &char| matches!(character, ':' | '-' | ' ');
    let bare: String = argument.chars().filter(|c| !separator(c)).collect();
    let hexadecimal = !bare.is_empty() && bare.chars().all(|c| c.is_ascii_hexdigit());
    hexadecimal.then(|| bare.to_ascii_lowercase())
}

/// The key fingerprint of a remembered relay.
fn print(relay: &Relay) -> String {
    PublicKey::from_bytes(*relay.relay_public_key.as_bytes()).fingerprint()
}

/// A relay that paired and then linked: its introduction, and this hub
/// monitor's keypair for it.
struct Met {
    relay: Introduction,
    own: StaticKey,
    private: PrivateKey,
}

/// Pairs with the relay at `address`, then links with it once.
fn meet(address: &str, pin: Pin, largest_record: u32) -> Result<Met, Unpaired> {
    let (own, private) = fresh_key();
    let name = own_name();
    let introduction =
        Introduction::new(*own.public().as_bytes(), &name).expect("a display name fits");
    let relay = run_pairing(
        address,
        HubEnd::pair(Revisions::published(), pin, introduction),
    )?;
    let relay_key = PublicKey::from_bytes(*relay.key());
    let hello = Hello::new(env!("CARGO_PKG_VERSION"), &name, largest_record)
        .expect("this release's Hello is valid");
    let dialling = HubEnd::dialling(Revisions::published(), own.clone(), relay_key, hello);
    first_link(address, dialling)?;
    Ok(Met {
        relay,
        own,
        private,
    })
}

/// Records the relay `met` at `address`, connected and linked now, in the
/// relays `store` keeps: under the user's name for it when it is already
/// remembered, and otherwise under the name it suggested.
fn remember(store: &KeyStore, address: &str, met: Met) -> io::Result<Paired> {
    change_relays(store, |relays| record(relays, address, met))
}

/// Records the relay `met` at `address` in `relays`, and says so.
fn record(relays: &mut Pairings<Relay>, address: &str, met: Met) -> io::Result<Paired> {
    let now = clock::wall().as_secs();
    let relay_key = PublicKey::from_bytes(*met.relay.key());
    let known = |record: &&Relay| record.relay_public_key.as_bytes() == relay_key.as_bytes();
    let name = relays.records().iter().find(known).map_or_else(
        || display_name(met.relay.name()),
        |known| known.name.clone(),
    );
    let record = Relay {
        name,
        address: address.to_owned(),
        relay_public_key: StoredKey::new(*relay_key.as_bytes()),
        public_key: StoredKey::new(*met.own.public().as_bytes()),
        private_key: met.private,
        paired_at: now,
        last_linked_at: Some(now),
        disconnected: false,
        forgotten_by_relay: false,
    };
    let paired = Paired {
        name: record.name.clone(),
        fingerprint: relay_key.fingerprint(),
    };
    relays.insert(record).map_err(|_| full())?;
    Ok(paired)
}

/// Held while this process changes `relays.json`, so that no two of its
/// threads lose each other's change.
static RELAYS: Mutex<()> = Mutex::new(());

/// Reads the relays `store` keeps, applies `change` and writes them back:
/// one change at a time in this process. A change that fails writes
/// nothing.
pub(crate) fn change_relays<T, E: From<io::Error>>(
    store: &KeyStore,
    change: impl FnOnce(&mut Pairings<Relay>) -> Result<T, E>,
) -> Result<T, E> {
    // Nothing is written until the change is whole, so a panic elsewhere
    // leaves nothing half-done.
    let _one = RELAYS.lock().unwrap_or_else(PoisonError::into_inner);
    let mut relays = pairing::load_relays(store)?;
    let changed = change(&mut relays)?;
    pairing::save_relays(store, &relays)?;
    Ok(changed)
}

fn full() -> io::Error {
    io::Error::other(format!(
        "this monitor already remembers {} relays",
        pairing::MAX_PAIRINGS
    ))
}

/// A new static keypair, and its private key as the store keeps it.
fn fresh_key() -> (StaticKey, PrivateKey) {
    let mut private = <[u8; 32]>::default();
    System.fill(&mut private);
    (StaticKey::from_private(private), PrivateKey::new(private))
}

/// The name this hub monitor suggests: its host name.
fn own_name() -> String {
    display_name(&host_name::get().unwrap_or_default())
}

/// Runs the pairing connection to its end, and gives the relay's
/// introduction when it paired.
fn run_pairing(address: &str, mut end: HubEnd) -> Result<Introduction, Unpaired> {
    let mut wire = dial(address)?;
    drive(&mut end, &mut wire, &mut System, |_| Ok(Next::Wait)).expect("nothing refuses a step");
    outcome(end.opening(), end.pairing())
        .map_err(|refusal| Unpaired::Refused(address.to_owned(), refusal))
}

/// What a pairing connection that ended with `opening` and `pairing` gave.
fn outcome(opening: &Opening, pairing: &PairingRun) -> Result<Introduction, Refusal> {
    match (opening, pairing) {
        (_, PairingRun::Paired(relay)) => Ok(relay.clone()),
        (Opening::PairingUnavailable, _) => Err(Refusal::NoInvitation),
        (Opening::Incompatible { theirs }, _) => Err(Refusal::Incompatible(theirs.clone())),
        _ => Err(Refusal::Failed),
    }
}

/// Runs the first pinned-key link until it is established, then closes it
/// as "hub monitor disconnected".
fn first_link(address: &str, mut end: HubEnd) -> Result<(), Unpaired> {
    let first_link = || Unpaired::Refused(address.to_owned(), Refusal::FirstLink);
    let mut wire = dial(address).map_err(|_| first_link())?;
    drive(&mut end, &mut wire, &mut System, disconnect_once_linked)
        .expect("nothing refuses a step");
    match end.link() {
        Link::Ended(Ended::Left(HubClose::Disconnected)) => Ok(()),
        _ => Err(first_link()),
    }
}

/// Between two steps of the first link: once it is established, close it.
fn disconnect_once_linked(end: &mut HubEnd) -> io::Result<Next> {
    match end.link() {
        Link::Established(_) => {
            end.close(HubClose::Disconnected)
                .expect("an established link closes");
            Ok(Next::Step)
        }
        _ => Ok(Next::Wait),
    }
}

fn dial(address: &str) -> Result<Wire, Unpaired> {
    link_socket::dial_named(address, CONNECT_WAIT)
        .map(Wire)
        .map_err(|error| Unpaired::Unreachable(address.to_owned(), error))
}

/// One TCP connection and this process's clock, as the link code is
/// driven over them.
struct Wire(LinkStream);

impl Carrier for Wire {
    fn now(&mut self) -> Time {
        Time::since_start(clock::monotonic())
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.write_all(bytes)
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        self.0.read(buffer, wait.unwrap_or(IDLE_WAIT))
    }
}

/// The operating system's generator, which is all the link code draws on.
struct System;

impl Randomness for System {
    fn fill(&mut self, bytes: &mut [u8]) {
        randomness::fill(bytes).expect("the operating system's generator gives bytes");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn revisions(list: &[u16]) -> Revisions {
        Revisions::new(list).unwrap()
    }

    /// V15: the machine to upgrade is the one whose newest revision is the
    /// older, whichever end that is.
    #[test]
    fn an_incompatible_relay_is_told_apart_by_the_machine_to_upgrade() {
        assert_eq!(
            incompatible(&revisions(&[2, 3]), &revisions(&[1])),
            "it shares no link revision with this monitor (relay 1; monitor 2, 3): \
             upgrade climon2 on the relay's machine"
        );
        assert_eq!(
            incompatible(&revisions(&[1]), &revisions(&[2])),
            "it shares no link revision with this monitor (relay 2; monitor 1): \
             upgrade climon2 on this machine"
        );
    }
}
