//! The keeper of a hub monitor's links (#513; spec #488, ST13-15): one
//! thread that takes the home's links lock, starts a link thread for each
//! relay the store remembers, and goes on watching the store. A relay paired
//! while the monitor runs gets a thread and is dialled; a relay forgotten
//! and paired again gets a new one; a renamed relay is heard under its new
//! name. A monitor that started while another held the links takes them
//! over once that one lets them go, and dials every relay as a monitor
//! starting then would.

use crate::{
    hold, holder,
    relayed::{Relayed, Relays},
    remote::{self, Heard, Held, Hold, Holder, Holding, Report, Shared},
};
use climon2_core::pairing::{self, Relay};
use climon2_link::PublicKey;
use climon2_platform::key_storage::KeyStore;
use std::{
    collections::BTreeMap,
    io,
    path::PathBuf,
    sync::{Arc, Mutex, atomic::Ordering},
    thread,
};

/// The keeper: what it holds, and what it has told the monitor.
pub(crate) struct Keeper {
    /// The home's `links/` folder.
    links: PathBuf,
    shared: Shared,
    holding: Arc<Mutex<Holding>>,
    streams: Relays,
    /// Who it last told the monitor holds the links.
    holder: Holder,
    /// The name it last told the monitor for each relay.
    named: BTreeMap<PublicKey, String>,
}

impl Keeper {
    pub(crate) fn new(
        links: PathBuf,
        shared: Shared,
        holding: &Arc<Mutex<Holding>>,
        streams: &Relays,
    ) -> Self {
        Self {
            links,
            shared,
            holding: Arc::clone(holding),
            streams: streams.clone(),
            holder: Holder::Nobody,
            named: BTreeMap::new(),
        }
    }

    /// Turns every [`hold::REST`] on a thread of its own until the monitor
    /// stops; a turn that fails is logged and tried again.
    pub(crate) fn spawn(mut self) -> io::Result<thread::JoinHandle<()>> {
        let dispatch = self.shared.dispatch.clone();
        let run = move || {
            while !self.shared.stopping.load(Ordering::Relaxed) {
                thread::sleep(hold::REST);
                if let Err(error) = self.turn() {
                    tracing::warn!(%error, "relay store unreadable");
                }
            }
        };
        thread::Builder::new()
            .name("links keeper".into())
            .spawn(move || tracing::dispatcher::with_default(&dispatch, run))
    }

    /// One turn: once the home has a `links/` folder, takes its links lock
    /// unless another monitor holds it, and while this monitor holds it,
    /// holds the link of every relay the store remembers.
    pub(crate) fn turn(&mut self) -> io::Result<()> {
        let Some(store) = self.store()? else {
            return Ok(());
        };
        let relays = pairing::load_relays(&store)?;
        relays
            .records()
            .iter()
            .try_for_each(|relay| self.keep(relay))
    }

    /// The home's links folder, once it has one and this monitor holds its
    /// links.
    fn store(&mut self) -> io::Result<Option<KeyStore>> {
        if !self.links.exists() {
            return Ok(None);
        }
        let store = KeyStore::open(&self.links)?;
        Ok(self.holds(&store)?.then_some(store))
    }

    /// Whether this monitor holds the links, taking their lock if nobody
    /// does; the monitor hears who holds them when that changes.
    fn holds(&mut self, store: &KeyStore) -> io::Result<bool> {
        let mut holding = remote::held(&self.holding);
        if holding.lock.is_none() {
            holding.lock = holder::take(store)?;
        }
        let holder = [Holder::Another, Holder::This][usize::from(holding.lock.is_some())];
        if holder != self.holder {
            self.holder = holder;
            self.tell(Report::Holder(holder));
        }
        Ok(holder == Holder::This)
    }

    /// Holds `relay`'s link: a relay with no running thread gets one, and
    /// the monitor hears of it; one already held is heard of again only
    /// under a new name.
    fn keep(&mut self, relay: &Relay) -> io::Result<()> {
        let (key, name) = remote::named(relay);
        if self.running(&key) {
            self.rename(key, name);
            return Ok(());
        }
        self.start(&key, relay)?;
        self.named.insert(key, name.clone());
        let first = Some(remote::first(relay));
        self.tell(Report::Heard(Heard::Remembered {
            relay: key,
            name,
            first,
        }));
        Ok(())
    }

    /// Whether the link thread of the relay with key `relay` runs.
    fn running(&self, relay: &PublicKey) -> bool {
        let holding = remote::held(&self.holding);
        let hold = holding.links.get(relay);
        hold.is_some_and(|hold| !hold.thread.is_finished())
    }

    /// Starts a link thread for `relay`, with key `key`, sharing what an
    /// earlier thread of it shared, if one ran.
    fn start(&self, key: &PublicKey, relay: &Relay) -> io::Result<()> {
        let mut holding = remote::held(&self.holding);
        let held = match holding.links.remove(key) {
            Some(hold) => hold.held,
            None => new_held()?,
        };
        self.streams.add(*key, &held.relayed);
        let thread = hold::start(&self.links, relay, &self.shared, &held)?;
        holding.links.insert(*key, Hold { held, thread });
        Ok(())
    }

    /// The monitor hears `relay`'s name, if it is not the one it last heard.
    fn rename(&mut self, relay: PublicKey, name: String) {
        if self.named.get(&relay) == Some(&name) {
            return;
        }
        self.named.insert(relay, name.clone());
        let first = None;
        self.tell(Report::Heard(Heard::Remembered { relay, name, first }));
    }

    fn tell(&self, report: Report) {
        let _ = self.shared.report.send(report);
    }
}

/// What a newly held relay's link thread shares with the monitor.
fn new_held() -> io::Result<Held> {
    Ok(Held {
        relayed: Arc::new(Relayed::new()?),
        wake: Arc::default(),
    })
}
