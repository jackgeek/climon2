//! One pairing `c2 monitor pair` or the links dialog asks for, once the
//! checks made before any dial have passed (CM11): what it dials, the
//! transport plugin that is asked where, and what is remembered of the
//! relay (#501, #2402). A pairing dials the addresses it has in order,
//! each only once the one before it gave no relay that takes the PIN.
use super::{Met, Missed, Paired, Target, Unpaired, meet, remember, targeted};
use crate::{Clock, Greeting, remote};
use climon2_core::{
    layout::HomeLayout,
    pairing::Relay,
    plugin::{PluginName, TransportChoice},
};
use climon2_link::Pin;
use climon2_platform::key_storage::KeyStore;
use climon2_plugin_host::HostPort;
use std::{io, time::UNIX_EPOCH};

/// The most characters shown of a word that can name no plugin.
const MISNAMED_SHOWN: usize = 32;

/// A pairing about to be made. Nothing has been dialled for it.
pub struct Planned {
    /// The relay as the user named it.
    relay: String,
    store: KeyStore,
    target: Target,
    /// The name to remember it by, if one was given.
    name: Option<String>,
    /// What was chosen to reach it through, if anything was.
    chosen: Option<TransportChoice>,
}

/// What a pairing that succeeded writes beside what the relay said.
pub(super) struct Remembered<'a> {
    pub(super) address: &'a str,
    pub(super) name: Option<&'a str>,
    /// In seconds since the Unix epoch.
    pub(super) now: u64,
    chosen: Option<&'a TransportChoice>,
    /// The remembered relay it paired again with, if it did.
    again: Option<&'a Relay>,
}

impl Remembered<'_> {
    /// The transport plugin the record names: the one chosen, and none when
    /// `none` was. With no usable choice it stays what it was for the relay
    /// paired again with, or for `before`, the record this one replaces,
    /// where that has the same address.
    pub(super) fn transport(&self, before: Option<&Relay>) -> Option<PluginName> {
        match self.chosen {
            Some(TransportChoice::Plugin(name)) => Some(name.clone()),
            Some(TransportChoice::None) => None,
            _ => {
                let before = before.filter(|before| before.address == self.address);
                self.again.or(before)?.transport.clone()
            }
        }
    }
}

/// Plans to pair with the relay `relay` names: a remembered relay, to pair
/// again at its remembered address (CM13), or else a host and a port as the
/// user typed them. It is to be remembered as `name`, if one is given, and
/// reached through what `chosen` says; with nothing chosen, a remembered
/// relay is reached as its record says. A `name` another relay has or that
/// is empty, and a store already full unless pairing again, fail here,
/// before anything is started or dialled (CM11).
pub fn plan(
    home: &HomeLayout,
    relay: &str,
    name: Option<&str>,
    chosen: Option<TransportChoice>,
) -> Result<Planned, Unpaired> {
    let planned = planned(home, relay, name, chosen);
    if let Err(unpaired) = &planned {
        not_paired(relay, unpaired);
    }
    planned
}

/// Plans as [`plan`] does, without its record.
fn planned(
    home: &HomeLayout,
    relay: &str,
    name: Option<&str>,
    chosen: Option<TransportChoice>,
) -> Result<Planned, Unpaired> {
    let store = KeyStore::open(&home.links()).map_err(Unpaired::Store)?;
    let (target, name) = targeted(&store, relay, name)?;
    Ok(Planned {
        relay: relay.to_owned(),
        store,
        target,
        name,
        chosen,
    })
}

/// Pairs with the relay at `address`, as the user typed it or a remembered
/// relay's, by the `pin` of its link invitation, as [`Planned::pair`] does
/// with no name; a store already full fails before anything is dialled. The
/// record is dated by the system's clock.
pub fn pair_at(
    home: &HomeLayout,
    address: &str,
    pin: Pin,
    greeting: Greeting,
) -> Result<Paired, Unpaired> {
    let planned = planned(home, address, None, None)?;
    let met = planned.dial(&[]).met(&pin, greeting)?;
    planned.remember(met, &crate::System)
}

impl Planned {
    /// The transport plugin to ask where the relay can be dialled: none for
    /// an address of no form a plugin is handed.
    pub fn plugin(&self) -> Option<&PluginName> {
        let named = match &self.chosen {
            Some(TransportChoice::Plugin(name)) => Some(name),
            Some(_) => None,
            None => self.target.again.as_ref()?.transport.as_ref(),
        };
        named.filter(|_| remote::for_a_plugin(self.address()))
    }

    /// The warning for a chosen word that can name no plugin (#938, item
    /// 4): the pairing goes on without one. The word is shown quoted,
    /// escaped and cut.
    pub fn misnamed(&self) -> Option<String> {
        let Some(TransportChoice::Misnamed(word)) = &self.chosen else {
            return None;
        };
        let word: String = word.chars().take(MISNAMED_SHOWN).collect();
        Some(format!("transport {word:?} not loaded: not a plugin name"))
    }

    /// The relay's stored address, or the one the user typed.
    pub(super) fn address(&self) -> &str {
        &self.target.address
    }

    /// What a plugin is told the user calls the relay: the name given, the
    /// remembered one, or the address of a relay that has none yet.
    pub(super) fn label(&self) -> &str {
        let remembered = self.target.again.as_ref().map(|again| &again.name);
        self.name
            .as_ref()
            .or(remembered)
            .map_or(self.address(), |name| name)
    }

    /// Pairs with the relay by the `pin` of its link invitation, asking no
    /// plugin where it is. The hub monitor makes a fresh keypair for this
    /// pairing, runs the pairing, then dials the first pinned-key link and
    /// closes it as "hub monitor disconnected". Only then does it record
    /// the relay in the home's `relays.json`, connected: replacing the
    /// record of a relay it already knew (CM14), and remembering it as the
    /// name given, else under the user's name for it, else under the name
    /// it suggested, with the first free suffix if another relay has that
    /// (CM12).
    /// `greeting` is what its Hello states: an ordinary Hello, with this
    /// process's own monitor instance ID. The record is dated by `clock`'s
    /// date: a consumer gives the system's clock.
    /// The result is logged, with the relay's name and fingerprint when it
    /// paired (R14); the PIN never is.
    pub fn pair(
        &self,
        pin: &Pin,
        greeting: Greeting,
        clock: &dyn Clock,
    ) -> Result<Paired, Unpaired> {
        let met = self.dial(&[]).met(pin, greeting);
        self.logged(met.and_then(|met| self.remember(met, clock)))
    }

    /// The addresses to dial once the relay's plugin `contributed` these
    /// candidates: those alone, or with none the address itself. One a
    /// plugin was to turn into candidates is dialled only when it is a host
    /// and a port (#901, items 1 to 3).
    pub(super) fn dial(&self, contributed: &[HostPort]) -> Dial {
        let address = self.address().to_owned();
        let places = match self.plugin() {
            Some(_) => {
                let dialled = remote::dialled(&address, contributed).into_iter();
                dialled.map(|(place, _)| place).collect()
            }
            None => vec![address.clone()],
        };
        Dial { address, places }
    }

    /// Records the relay `met` in the store.
    pub(super) fn remember(&self, met: Met, clock: &dyn Clock) -> Result<Paired, Unpaired> {
        let now = clock.wall().duration_since(UNIX_EPOCH).unwrap_or_default();
        let remembered = Remembered {
            address: self.address(),
            name: self.name.as_deref(),
            now: now.as_secs(),
            chosen: self.chosen.as_ref(),
            again: self.target.again.as_ref(),
        };
        remember(&self.store, &remembered, met).map_err(Unpaired::Store)
    }

    /// `paired`, which the log now holds.
    pub(super) fn logged(&self, paired: Result<Paired, Unpaired>) -> Result<Paired, Unpaired> {
        match &paired {
            Ok(paired) => tracing::info!(
                relay = paired.name,
                fingerprint = paired.fingerprint,
                named = self.relay,
                "relay paired"
            ),
            Err(unpaired) => not_paired(&self.relay, unpaired),
        }
        paired
    }
}

fn not_paired(named: &str, unpaired: &Unpaired) {
    tracing::info!(named, %unpaired, "relay not paired");
}

/// The places one pairing dials, in order.
pub(super) struct Dial {
    /// The relay's own address, as its user knows it.
    address: String,
    places: Vec<String>,
}

impl Dial {
    /// Pairs with the relay at the first of the places that has one, by
    /// `pin`, and links with it once. A pairing run that began ends the
    /// dial however it ended: a PIN is tried on one relay only, and once.
    pub(super) fn met(self, pin: &Pin, greeting: Greeting) -> Result<Met, Unpaired> {
        self.first(|place| meet(place, pin.clone(), greeting))
    }

    /// What `meet` gives for the first place it does not miss, or misses
    /// with the PIN spent. When every place is missed, an answer says more
    /// than silence: the last place that answered is why.
    fn first<T>(self, meet: impl FnMut(&str) -> Result<T, Missed>) -> Result<T, Unpaired> {
        let Self { address, places } = self;
        let mut meet = meet;
        let mut why = None;
        for place in places {
            match meet(&place) {
                Ok(met) => return Ok(met),
                Err(missed) if missed.spent => return Err(missed.why),
                Err(missed) => why = Some(telling(why, missed.why)),
            }
        }
        Err(why.unwrap_or_else(|| nowhere(address)))
    }
}

/// The one of two misses, `before` and then `now`, that says more.
fn telling(before: Option<Unpaired>, now: Unpaired) -> Unpaired {
    match (before, &now) {
        (Some(before @ Unpaired::Refused(..)), Unpaired::Unreachable(..)) => before,
        _ => now,
    }
}

/// There is nothing to dial for a relay at `address`.
fn nowhere(address: String) -> Unpaired {
    let why = "only its transport can use this address";
    Unpaired::Unreachable(address, io::Error::other(why))
}
