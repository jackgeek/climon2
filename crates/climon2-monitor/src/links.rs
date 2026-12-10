//! The hub monitor's side of monitor links (spec #488, ADR 0011). So far:
//! pairing with a relay by its link invitation, as `c2 monitor pair` does
//! it (#501), pairing again with a remembered relay, and forgetting one
//! (#507). The bytes are the link code's (`climon2-link`); this module
//! dials, keeps the store in the home's `links/` folder, and decides when a
//! relay counts as paired: only once its first pinned-key link succeeds
//! (P20, ST15). A remembered relay is named by its exact name or by the
//! start of its key fingerprint (CM8).

use crate::Greeting;
use climon2_core::{
    layout::HomeLayout,
    pairing::{self, Pairings, PrivateKey, PublicKey as StoredKey, Relay},
};
use climon2_link::{
    Carrier, Ended, HubClose, HubEnd, Introduction, Link, Next, Opening, PairingRun, PublicKey,
    Randomness, Revisions, StaticKey, Time, display_name, drive,
};
use climon2_platform::{
    clock, home_lock, host_name,
    key_storage::KeyStore,
    link_socket::{self, LinkStream},
    randomness,
};
use std::{fmt, io, time::Duration};

/// The PIN a user types for a relay's link invitation.
pub use climon2_link::Pin;

/// How long a dial may take to connect (spec #488, Link lifecycle).
const CONNECT_WAIT: Duration = Duration::from_secs(10);
/// How long one wait for bytes lasts when the link code names no deadline.
const IDLE_WAIT: Duration = Duration::from_secs(60);

/// A relay this hub monitor has just paired with, as its user sees it.
pub use crate::relays::Paired;

/// Why a pairing did not happen. Nothing is remembered of a relay that was
/// not paired with.
#[derive(Debug)]
pub enum Unpaired {
    /// The home's pairing store cannot be read or written.
    Store(io::Error),
    /// The argument named more than one remembered relay, or the name to
    /// remember the relay by is another relay's or empty (CM11).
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
    /// The relay remembers as many hub monitors as it can (owner decision
    /// on PAIR-09, 2026-11-29).
    Full,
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
    /// What the user is told of this refusal by the relay at `address`.
    fn text(&self, address: &str) -> String {
        match self {
            Self::NoInvitation => format!("the relay at {address} has no link invitation open"),
            Self::Full => {
                format!("the relay at {address} remembers too many hub monitors: forget one there")
            }
            failure => format!(
                "pairing with the relay at {address} failed: {}",
                failure.why()
            ),
        }
    }

    /// Why a pairing that ran failed.
    fn why(&self) -> String {
        match self {
            Self::Incompatible(theirs) => incompatible(&Revisions::published(), theirs),
            Self::FirstLink => "its first link did not succeed".to_owned(),
            _ => "wrong PIN or interference".to_owned(),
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
    /// A relay cannot be remembered by the name asked for (CM11).
    Name(Unchanged),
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
            Self::Name(unchanged) => write!(formatter, "{unchanged}"),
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
/// else a host and a port as the user typed them. A `name` another relay
/// has or that is empty, and a store already full unless pairing again,
/// fail before anything is dialled (CM11). The hub monitor makes a fresh
/// keypair for this pairing, runs the pairing, then dials the first
/// pinned-key link and closes it as "hub monitor disconnected". Only then
/// does it record the relay in `home`'s `relays.json`, connected: replacing
/// the record of a relay it already knew (CM14), and remembering it as
/// `name`, else under the user's name for it, else under the name it
/// suggested, with the first free suffix if another relay has that (CM12).
/// `greeting` is what its Hello states: an ordinary Hello, with this
/// process's own monitor instance ID.
/// The result is logged, with the relay's name and fingerprint when it
/// paired (R14); the PIN never is.
pub fn pair(
    home: &HomeLayout,
    relay: &str,
    name: Option<&str>,
    pin: Pin,
    greeting: Greeting,
) -> Result<Paired, Unpaired> {
    let paired = paired(home, relay, name, pin, greeting);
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
    name: Option<&str>,
    pin: Pin,
    greeting: Greeting,
) -> Result<Paired, Unpaired> {
    let store = KeyStore::open(&home.links()).map_err(Unpaired::Store)?;
    let (target, name) = targeted(&store, relay, name)?;
    paired_at(&store, &target.address, name.as_deref(), pin, greeting)
}

/// Pairs with the relay at `address`, as the user typed it or a remembered
/// relay's, by the `pin` of its link invitation, as [`pair`] does with no
/// name; a store already full fails before anything is dialled.
pub fn pair_at(
    home: &HomeLayout,
    address: &str,
    pin: Pin,
    greeting: Greeting,
) -> Result<Paired, Unpaired> {
    let store = KeyStore::open(&home.links()).map_err(Unpaired::Store)?;
    let (target, _) = targeted(&store, address, None)?;
    paired_at(&store, &target.address, None, pin, greeting)
}

/// Pairs with the relay at `address`, then records it in `store` as
/// `name` or as [`record`] names it.
fn paired_at(
    store: &KeyStore,
    address: &str,
    name: Option<&str>,
    pin: Pin,
    greeting: Greeting,
) -> Result<Paired, Unpaired> {
    let met = meet(address, pin, greeting)?;
    remember(store, address, name, met).map_err(Unpaired::Store)
}

/// The record of the remembered relay with key `relay` in `home`, if it is
/// remembered.
pub fn remembered(home: &HomeLayout, relay: &PublicKey) -> io::Result<Option<Relay>> {
    let store = KeyStore::open(&home.links())?;
    let relays = pairing::load_relays(&store)?;
    Ok(find(relays.records(), relay).cloned())
}

/// What a pairing with the relay `relay` names dials, among the relays
/// `store` keeps, and the name it is to be remembered by, once the checks
/// made before any dial pass (CM11).
fn targeted(
    store: &KeyStore,
    relay: &str,
    name: Option<&str>,
) -> Result<(Target, Option<String>), Unpaired> {
    let relays = pairing::load_relays(store).map_err(Unpaired::Store)?;
    let target = target(relays.records(), relay).map_err(Unpaired::Named)?;
    let name = target.check(relays.records(), name)?;
    Ok((target, name))
}

/// What a pairing dials: the address, and the remembered relay it pairs
/// again with, if it does.
struct Target {
    address: String,
    again: Option<StoredKey>,
}

impl Target {
    /// Whether `relays` leave room for this pairing, and `name`, if given,
    /// is one this relay can have, as an edit takes it: not empty and no
    /// other relay's (CM11). The name as it would be remembered.
    fn check(&self, relays: &[Relay], name: Option<&str>) -> Result<Option<String>, Unpaired> {
        if self.again.is_none() && relays.len() >= pairing::MAX_PAIRINGS {
            return Err(Unpaired::Store(full()));
        }
        name.map(|name| self.named(relays, name))
            .transpose()
            .map_err(|unchanged| Unpaired::Named(Unnamed::Name(unchanged)))
    }

    /// `name` as the relay is to be remembered by it, as an edit takes it,
    /// unless it is empty or another relay's.
    fn named(&self, relays: &[Relay], name: &str) -> Result<String, Unchanged> {
        let name = display_name(name.trim());
        let other = |relay: &&Relay| Some(relay.relay_public_key) != self.again;
        if name.is_empty() {
            return Err(Unchanged::Unnamed);
        }
        if relays.iter().filter(other).any(|relay| relay.name == name) {
            return Err(Unchanged::Taken(name));
        }
        Ok(name)
    }
}

/// What `relay` names among `relays`: a remembered relay, to pair again
/// with it at its address, or else `relay` itself, an address as typed.
/// One that names several remembered relays names none.
fn target(relays: &[Relay], relay: &str) -> Result<Target, Unnamed> {
    match one(relays, relay) {
        Ok(again) => Ok(Target {
            address: again.address.clone(),
            again: Some(again.relay_public_key),
        }),
        Err(Unnamed::None(_)) => Ok(Target {
            address: relay.to_owned(),
            again: None,
        }),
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
pub(crate) fn one<'a>(relays: &'a [Relay], argument: &str) -> Result<&'a Relay, Unnamed> {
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
fn meet(address: &str, pin: Pin, greeting: Greeting) -> Result<Met, Unpaired> {
    let (own, private) = fresh_key();
    let name = own_name();
    let introduction =
        Introduction::new(*own.public().as_bytes(), &name).expect("a display name fits");
    let relay = run_pairing(
        address,
        HubEnd::pair(Revisions::published(), pin, introduction),
    )?;
    let relay_key = PublicKey::from_bytes(*relay.key());
    let hello = greeting.hello(&name);
    let dialling = HubEnd::dialling(Revisions::published(), own.clone(), relay_key, hello);
    first_link(address, dialling)?;
    Ok(Met {
        relay,
        own,
        private,
    })
}

/// Records the relay `met` at `address`, connected and linked now, in the
/// relays `store` keeps, as `name` or as [`record`] names it.
fn remember(store: &KeyStore, address: &str, name: Option<&str>, met: Met) -> io::Result<Paired> {
    change_relays(store, |relays| record(relays, address, name, met))
}

/// Records the relay `met` at `address` in `relays`, and says so: as
/// `name` when given, else under the user's name for it when it is already
/// remembered, else under the name it suggested, with the first free suffix
/// when another relay has that (CM12).
fn record(
    relays: &mut Pairings<Relay>,
    address: &str,
    name: Option<&str>,
    met: Met,
) -> io::Result<Paired> {
    let now = clock::wall().as_secs();
    let relay_key = PublicKey::from_bytes(*met.relay.key());
    let suggested = display_name(met.relay.name());
    let before = find(relays.records(), &relay_key);
    let found = before.map(|known| known.name.clone());
    // When the home last linked never moves backwards (spec #705, M4).
    let linked = before.and_then(|known| known.last_linked_at).max(Some(now));
    let known = found.is_some();
    let name = name
        .map(str::to_owned)
        .or(found)
        .unwrap_or_else(|| free(relays.records(), &suggested));
    let record = Relay {
        name,
        address: address.to_owned(),
        relay_public_key: StoredKey::new(*relay_key.as_bytes()),
        public_key: StoredKey::new(*met.own.public().as_bytes()),
        private_key: met.private,
        paired_at: now,
        last_linked_at: linked,
        disconnected: false,
        forgotten_by_relay: false,
        reconnects: 0,
    };
    let paired = Paired {
        name: record.name.clone(),
        fingerprint: relay_key.fingerprint(),
        relay: relay_key,
        suggested,
        known,
    };
    relays.insert(record).map_err(|_| full())?;
    Ok(paired)
}

/// The remembered relay of `relays` with key `relay`, if there is one.
fn find<'a>(relays: &'a [Relay], relay: &PublicKey) -> Option<&'a Relay> {
    relays
        .iter()
        .find(|record| record.relay_public_key.as_bytes() == relay.as_bytes())
}

/// Whether a remembered relay of `relays` other than `relay` is named
/// `name`.
fn taken(relays: &[Relay], name: &str, relay: &PublicKey) -> bool {
    let other = |record: &&Relay| record.relay_public_key.as_bytes() != relay.as_bytes();
    relays
        .iter()
        .filter(other)
        .any(|record| record.name == name)
}

/// `name`, or with the first free suffix (`buildbox-2`) when a relay of
/// `relays` already has it (CM12).
fn free(relays: &[Relay], name: &str) -> String {
    let used = |candidate: &String| relays.iter().any(|record| &record.name == candidate);
    (1..)
        .map(|count| suffixed(name, count))
        .find(|candidate| !used(candidate))
        .expect("a store of 64 relays leaves a suffix free")
}

/// The `count`th choice of name for a relay that suggests `name`: `name`
/// itself, then `name-2`, `name-3` and on, `name` shortened so that the
/// suffix stays whole in a display name.
fn suffixed(name: &str, count: u32) -> String {
    if count == 1 {
        return name.to_owned();
    }
    let suffix = format!("-{count}");
    let mut base = name.to_owned();
    while display_name(&format!("{base}{suffix}")).len() < base.len() + suffix.len() {
        base.pop();
    }
    format!("{base}{suffix}")
}

/// Why a remembered relay was not changed.
#[derive(Debug)]
pub enum Unchanged {
    /// The home's pairing store cannot be read or written.
    Store(io::Error),
    /// It is no longer remembered.
    Forgotten,
    /// Another remembered relay already has this name (D9).
    Taken(String),
    /// The name is empty.
    Unnamed,
    /// The address is empty.
    Unaddressed,
}

impl From<io::Error> for Unchanged {
    fn from(error: io::Error) -> Self {
        Self::Store(error)
    }
}

impl fmt::Display for Unchanged {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => write!(formatter, "{error}"),
            Self::Taken(name) => write!(formatter, "another relay is already named {name}"),
            unchanged => formatter.write_str(unchanged.said()),
        }
    }
}

impl Unchanged {
    /// Why it was not changed, when that needs nothing filled in.
    fn said(&self) -> &'static str {
        match self {
            Self::Forgotten => "this relay is no longer remembered",
            Self::Unnamed => "a relay needs a name",
            _ => "a relay needs an address",
        }
    }
}

/// Changes the name, the address or both of the remembered relay with key
/// `relay`, in `home`'s `relays.json` (D11): no PIN is needed, and a name
/// another relay has is refused (D9). Each is taken as typed, without
/// surrounding spaces, and the name as a display name; neither may be
/// empty. A running monitor dials a changed address at once. Returns the
/// record as it now stands.
pub fn edit(
    home: &HomeLayout,
    relay: &PublicKey,
    name: Option<&str>,
    address: Option<&str>,
) -> Result<Relay, Unchanged> {
    recorded(relay, "edited", edited(home, relay, name, address))
}

/// Edits the relay with key `relay` as [`edit`] does, without its record.
fn edited(
    home: &HomeLayout,
    relay: &PublicKey,
    name: Option<&str>,
    address: Option<&str>,
) -> Result<Relay, Unchanged> {
    let (name, address) = typed(name, address)?;
    change(home, relay, |relays, record| {
        renamed(relays, record, name, address)
    })
}

/// `record`, the others in `relays` beside it, takes `name` and `address`
/// where they are given: a name another relay has is refused.
fn renamed(
    relays: &[Relay],
    record: &mut Relay,
    name: Option<String>,
    address: Option<&str>,
) -> Result<(), Unchanged> {
    let key = PublicKey::from_bytes(*record.relay_public_key.as_bytes());
    if let Some(name) = name {
        if taken(relays, &name, &key) {
            return Err(Unchanged::Taken(name));
        }
        record.name = name;
    }
    if let Some(address) = address {
        address.clone_into(&mut record.address);
    }
    Ok(())
}

/// A name and an address as typed, without surrounding spaces and the name
/// as a display name; an empty one is refused.
fn typed<'a>(
    name: Option<&str>,
    address: Option<&'a str>,
) -> Result<(Option<String>, Option<&'a str>), Unchanged> {
    let name = name.map(|name| display_name(name.trim()));
    let address = address.map(str::trim);
    let refusal = match (name.as_deref(), address) {
        (Some(""), _) => Some(Unchanged::Unnamed),
        (_, Some("")) => Some(Unchanged::Unaddressed),
        _ => None,
    };
    refusal.map_or(Ok((name, address)), Err)
}

/// Disconnects the remembered relay with key `relay`, or reconnects it
/// when `disconnected` is false (D12, ST10): a running monitor closes its
/// link as "hub monitor disconnected" and stops dialling it, across
/// restarts, until it is reconnected. A reconnect raises the record's
/// reconnects counter by one, whatever the record said before, so that
/// every running monitor waiting to dial the relay again dials at once
/// (#776, item 1). Returns the record as it now stands.
pub fn disconnect(
    home: &HomeLayout,
    relay: &PublicKey,
    disconnected: bool,
) -> Result<Relay, Unchanged> {
    let changed = change(home, relay, |_, record| {
        record.disconnected = disconnected;
        if !disconnected {
            record.reconnects += 1;
        }
        Ok(())
    });
    let done = ["reconnected", "disconnected"][usize::from(disconnected)];
    recorded(relay, done, changed)
}

/// Records what a change to the relay with key `relay`, `done` when it is
/// made, came to (R14): the relay's name, address and fingerprint, or why
/// it was refused. No key or PIN is ever recorded.
fn recorded(
    relay: &PublicKey,
    done: &str,
    changed: Result<Relay, Unchanged>,
) -> Result<Relay, Unchanged> {
    let fingerprint = relay.fingerprint();
    match &changed {
        Ok(record) => tracing::info!(
            relay = record.name,
            address = record.address,
            fingerprint,
            "relay {done}"
        ),
        Err(unchanged) => tracing::info!(fingerprint, %unchanged, "relay not {done}"),
    }
    changed
}

/// Forgets the remembered relay with key `relay` (D13, ST9), as
/// [`forget`] does one it names.
pub fn forget_relay(home: &HomeLayout, relay: &PublicKey) -> Result<(), Unchanged> {
    let store = KeyStore::open(&home.links())?;
    let forgotten = change_relays(&store, |relays| {
        Ok::<_, Unchanged>(relays.remove(&StoredKey::new(*relay.as_bytes())))
    });
    let fingerprint = relay.fingerprint();
    match &forgotten {
        Ok(Some(record)) => tracing::info!(relay = record.name, fingerprint, "relay forgotten"),
        Ok(None) => {}
        Err(unchanged) => tracing::info!(fingerprint, %unchanged, "relay not forgotten"),
    }
    forgotten.map(drop)
}

/// Applies `change` to the record of the remembered relay with key
/// `relay`, the others given beside it, and writes it: nothing is written
/// when it refuses. Returns the record as it now stands.
fn change(
    home: &HomeLayout,
    relay: &PublicKey,
    change: impl FnOnce(&[Relay], &mut Relay) -> Result<(), Unchanged>,
) -> Result<Relay, Unchanged> {
    let store = KeyStore::open(&home.links())?;
    change_relays(&store, |relays| {
        let mut record = find(relays.records(), relay)
            .ok_or(Unchanged::Forgotten)?
            .clone();
        change(relays.records(), &mut record)?;
        relays
            .insert(record.clone())
            .expect("a record replaced where it stands always fits");
        Ok(record)
    })
}

/// The file whose lock a process holds while it changes `relays.json`.
const RELAYS_LOCK: &str = "relays.lock";

/// Reads the relays `store` keeps, applies `change` and writes them back,
/// holding the store's lock throughout, so that no two writers, threads of
/// one process or processes of one home, lose each other's change (#513).
/// A change that fails writes nothing.
pub(crate) fn change_relays<T, E: From<io::Error>>(
    store: &KeyStore,
    change: impl FnOnce(&mut Pairings<Relay>) -> Result<T, E>,
) -> Result<T, E> {
    // Nothing is written until the change is whole, so a panic elsewhere
    // leaves nothing half-done.
    let _alone = home_lock::wait(&store.directory().join(RELAYS_LOCK))?;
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
    match pairing {
        PairingRun::Paired(relay) => Ok(relay.clone()),
        PairingRun::Full => Err(Refusal::Full),
        _ => Err(unpaired(opening)),
    }
}

/// Why a pairing connection whose opening exchange ended as `opening`
/// did not pair.
fn unpaired(opening: &Opening) -> Refusal {
    match opening {
        Opening::PairingUnavailable => Refusal::NoInvitation,
        Opening::Incompatible { theirs } => Refusal::Incompatible(theirs.clone()),
        _ => Refusal::Failed,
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

    fn relay(name: &str, key: u8) -> Relay {
        Relay {
            name: name.to_owned(),
            address: "127.0.0.1:9".to_owned(),
            relay_public_key: StoredKey::new([key; 32]),
            public_key: StoredKey::new([key; 32]),
            private_key: PrivateKey::new([key; 32]),
            paired_at: 1,
            last_linked_at: None,
            disconnected: false,
            reconnects: 0,
            forgotten_by_relay: false,
        }
    }

    /// CM12: a suggested name another relay has takes the first free
    /// suffix, and one that fills a display name is shortened so that the
    /// suffix stays whole.
    #[test]
    fn a_taken_name_takes_the_first_free_suffix() {
        let kept = [
            relay("buildbox", 1),
            relay("buildbox-2", 2),
            relay("yak-3", 3),
        ];
        assert_eq!(free(&kept, "buildbox"), "buildbox-3");
        assert_eq!(free(&kept, "yak"), "yak");
        assert_eq!(free(&kept, "yak-3"), "yak-3-2");
        let long = "é".repeat(32);
        let kept = [relay(&long, 1)];
        let freed = free(&kept, &long);
        assert_eq!(freed, format!("{}-2", "é".repeat(31)));
        assert!(freed.len() <= 64);
        assert_eq!(suffixed("pi", 1), "pi");
        assert_eq!(suffixed("pi", 12), "pi-12");
    }

    /// D9: a name is taken only by another relay.
    #[test]
    fn a_name_is_taken_only_by_another_relay() {
        let kept = [relay("buildbox", 1), relay("yak", 2)];
        let first = PublicKey::from_bytes([1; 32]);
        assert!(taken(&kept, "yak", &first));
        assert!(!taken(&kept, "buildbox", &first));
        assert!(!taken(&kept, "pi", &first));
    }

    fn stored(root: &std::path::Path, relays: &[Relay]) -> HomeLayout {
        let home = HomeLayout::at(root).unwrap();
        let store = KeyStore::open(&home.links()).unwrap();
        let mut pairings = Pairings::default();
        for relay in relays {
            pairings.insert(relay.clone()).unwrap();
        }
        pairing::save_relays(&store, &pairings).unwrap();
        home
    }

    fn names(home: &HomeLayout) -> Vec<(String, String, bool)> {
        let store = KeyStore::open(&home.links()).unwrap();
        let relays = pairing::load_relays(&store).unwrap();
        let named = |relay: &Relay| {
            (
                relay.name.clone(),
                relay.address.clone(),
                relay.disconnected,
            )
        };
        relays.records().iter().map(named).collect()
    }

    /// D9 and D11: an edit changes the name, the address or both, without
    /// surrounding spaces; an empty one, a taken name or a relay no longer
    /// remembered is refused, and nothing is written.
    #[test]
    fn an_edit_changes_what_it_is_given_and_refuses_the_rest() {
        let directory = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(directory.path()).unwrap();
        let home = stored(&root, &[relay("buildbox", 1), relay("yak", 2)]);
        let first = PublicKey::from_bytes([1; 32]);
        let refusal = |name, address| edit(&home, &first, name, address).unwrap_err().to_string();
        assert_eq!(
            refusal(Some("yak"), None),
            "another relay is already named yak"
        );
        assert_eq!(refusal(Some(" \u{7} "), None), "a relay needs a name");
        assert_eq!(refusal(None, Some("  ")), "a relay needs an address");
        let gone = PublicKey::from_bytes([9; 32]);
        let forgotten = edit(&home, &gone, Some("pi"), None).unwrap_err();
        assert_eq!(forgotten.to_string(), "this relay is no longer remembered");
        assert_eq!(
            names(&home)[0],
            ("buildbox".into(), "127.0.0.1:9".into(), false)
        );

        let edited = edit(&home, &first, Some(" pi "), None).unwrap();
        assert_eq!(
            (edited.name.as_str(), edited.address.as_str()),
            ("pi", "127.0.0.1:9")
        );
        edit(&home, &first, None, Some(" host:7222 ")).unwrap();
        edit(&home, &first, Some("buildbox"), Some("10.0.0.5:7222")).unwrap();
        assert_eq!(
            names(&home),
            [
                ("buildbox".into(), "10.0.0.5:7222".into(), false),
                ("yak".into(), "127.0.0.1:9".into(), false),
            ]
        );
    }

    /// ST13: a damaged store changes and forgets nothing, and says why.
    #[test]
    fn a_damaged_store_is_refused_by_every_change() {
        let directory = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(directory.path()).unwrap();
        let home = stored(&root, &[relay("buildbox", 1)]);
        std::fs::write(home.links().join("relays.json"), b"{").unwrap();
        let first = PublicKey::from_bytes([1; 32]);
        let edited = edit(&home, &first, Some("pi"), None).unwrap_err();
        assert!(matches!(edited, Unchanged::Store(_)), "{edited:?}");
        let damaged = edited.to_string();
        assert!(
            damaged.starts_with("damaged pairing file relays.json"),
            "{damaged}"
        );
        let forgotten = forget_relay(&home, &first).unwrap_err();
        assert_eq!(forgotten.to_string(), damaged);
        assert!(matches!(
            disconnect(&home, &first, true),
            Err(Unchanged::Store(_))
        ));
        assert_eq!(
            std::fs::read(home.links().join("relays.json")).unwrap(),
            b"{"
        );
    }

    /// D12 and D13: a disconnect and a reconnect are kept in the store,
    /// and a forgotten relay leaves it; a relay no longer remembered is
    /// refused, and forgetting it again does nothing.
    #[test]
    fn a_disconnect_is_kept_and_a_forgotten_relay_leaves_the_store() {
        let directory = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(directory.path()).unwrap();
        let home = stored(&root, &[relay("buildbox", 1), relay("yak", 2)]);
        let first = PublicKey::from_bytes([1; 32]);
        assert!(disconnect(&home, &first, true).unwrap().disconnected);
        assert!(names(&home)[0].2);
        assert!(!disconnect(&home, &first, false).unwrap().disconnected);
        assert!(!names(&home)[0].2);
        forget_relay(&home, &first).unwrap();
        assert_eq!(names(&home), [("yak".into(), "127.0.0.1:9".into(), false)]);
        forget_relay(&home, &first).unwrap();
        let refused = disconnect(&home, &first, true).unwrap_err();
        assert!(matches!(refused, Unchanged::Forgotten));
        let stored = remembered(&home, &PublicKey::from_bytes([2; 32])).unwrap();
        assert_eq!(stored.map(|relay| relay.name), Some("yak".to_owned()));
        assert!(remembered(&home, &first).unwrap().is_none());
    }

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
