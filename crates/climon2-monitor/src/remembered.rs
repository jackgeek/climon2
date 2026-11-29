//! What the hub monitor's user changes of a remembered relay without
//! dialling it (#513; spec #488, CM7, CM16-20, D9, D11-12, D15): its name,
//! its address, and whether it is disconnected. `c2 monitor edit`,
//! `disconnect` and `reconnect` run these, and so can the links dialog, so
//! that each command has the same effect as the dialog's action. Each
//! returns once `links/relays.json` is written; a running monitor notices
//! the change and acts on it (ST14). A relay's name is unique among the
//! relays this home remembers.

use crate::links::{self, Unnamed};
use climon2_core::{
    layout::HomeLayout,
    monitor::Edit,
    pairing::{Pairings, PublicKey as StoredKey, Relay},
};
use climon2_link::display_name;
use climon2_platform::key_storage::KeyStore;
use std::{fmt, io};

/// Why a remembered relay was left as it was.
#[derive(Debug)]
pub enum Unchanged {
    /// No single remembered relay was named, or the store cannot be read
    /// or written.
    Named(Unnamed),
    /// Another remembered relay already has this name (D9).
    Taken(String),
    /// This is not a name a relay can have.
    Name(String),
    /// The relay this argument names, by this name, forgot this hub
    /// monitor: only a new pairing links them again (CM19).
    PairAgain { argument: String, name: String },
}

impl From<io::Error> for Unchanged {
    fn from(error: io::Error) -> Self {
        Self::Named(Unnamed::Store(error))
    }
}

impl From<Unnamed> for Unchanged {
    fn from(unnamed: Unnamed) -> Self {
        Self::Named(unnamed)
    }
}

impl fmt::Display for Unchanged {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Named(unnamed) => write!(formatter, "{unnamed}"),
            Self::Taken(name) => write!(
                formatter,
                "another remembered relay is already named {name}"
            ),
            Self::Name(_) => formatter.write_str(NAME_RULE),
            Self::PairAgain { argument, name } => write!(
                formatter,
                "the relay {name} no longer remembers this monitor: \
                 run c2 monitor pair {argument} to pair with it again"
            ),
        }
    }
}

/// What a relay's name may be (R16): what [`display_name`] keeps whole,
/// and not empty.
const NAME_RULE: &str = "a relay's name is 1 to 64 bytes with no control character";

/// Changes the name, the address or both of the remembered relay `relay`
/// names, as `edit` says (CM7, D11). A name another relay has is refused
/// (D9). An address is kept as typed and resolved at each dial (CM9).
pub fn edit(home: &HomeLayout, relay: &str, edit: &Edit) -> Result<(), Unchanged> {
    if let Some(name) = edit.name() {
        valid(name)?;
    }
    change(home, relay, |relays, mut record| {
        if let Some(name) = edit.name() {
            unique(relays, &record, name)?;
            record.name = name.to_owned();
        }
        if let Some(address) = edit.address() {
            record.address = address.to_owned();
        }
        Ok(record)
    })
}

/// Disconnects the remembered relay `relay` names: no monitor dials it
/// until its user reconnects it, and a running one closes its link as
/// "hub monitor disconnected" (CM16, D12, ST10).
pub fn disconnect(home: &HomeLayout, relay: &str) -> Result<(), Unchanged> {
    change(home, relay, |_, mut record| {
        record.disconnected = true;
        Ok(record)
    })
}

/// Reconnects the remembered relay `relay` names, so that a running
/// monitor dials it at once (CM16, D12). A relay that forgot this hub
/// monitor is refused: only pairing again links it (CM19).
pub fn reconnect(home: &HomeLayout, relay: &str) -> Result<(), Unchanged> {
    change(home, relay, |_, mut record| {
        if record.forgotten_by_relay {
            return Err(Unchanged::PairAgain {
                argument: relay.to_owned(),
                name: record.name,
            });
        }
        record.disconnected = false;
        Ok(record)
    })
}

/// Replaces, where it stands, the record of the remembered relay
/// `argument` names in `home` with what `change` makes of it, given every
/// record. A change that fails writes nothing.
fn change(
    home: &HomeLayout,
    argument: &str,
    change: impl FnOnce(&Pairings<Relay>, Relay) -> Result<Relay, Unchanged>,
) -> Result<(), Unchanged> {
    let store = KeyStore::open(&home.links())?;
    links::change_relays(&store, |relays| {
        let record = links::one(relays.records(), argument)?.clone();
        let changed = change(relays, record)?;
        relays
            .insert(changed)
            .expect("a record replaced where it stands always fits");
        Ok(())
    })
}

/// `name`, if a relay can have it (R16).
pub(crate) fn valid(name: &str) -> Result<&str, Unchanged> {
    if name.is_empty() || display_name(name) != name {
        return Err(Unchanged::Name(name.to_owned()));
    }
    Ok(name)
}

/// Whether `name` is free for `record` among `relays`: no other relay has
/// it, exactly (D9).
fn unique(relays: &Pairings<Relay>, record: &Relay, name: &str) -> Result<(), Unchanged> {
    if free(relays.records(), &record.relay_public_key, name) != name {
        return Err(Unchanged::Taken(name.to_owned()));
    }
    Ok(())
}

/// The longest name a relay can have, in bytes (R16).
const NAME_BYTES: usize = 64;

/// `wanted`, if no relay of `relays` but the one with key `relay` has it;
/// otherwise `wanted` with the first free suffix, `-2`, `-3` and so on,
/// shortened to keep within 64 bytes (CM12).
pub(crate) fn free(relays: &[Relay], relay: &StoredKey, wanted: &str) -> String {
    let taken = |name: &str| {
        let other = |other: &&Relay| other.relay_public_key != *relay;
        relays.iter().filter(other).any(|other| other.name == name)
    };
    let names = std::iter::once(wanted.to_owned()).chain((2..).map(|n| suffixed(wanted, n)));
    let mut free = names.filter(|name| !taken(name));
    free.next().expect("64 relays leave a suffix free")
}

/// `base` with the suffix `-n`, `base` shortened by whole characters to
/// keep the whole within 64 bytes.
fn suffixed(base: &str, n: usize) -> String {
    let suffix = format!("-{n}");
    let mut base = base.to_owned();
    while base.len() + suffix.len() > NAME_BYTES {
        base.pop();
    }
    base + &suffix
}
