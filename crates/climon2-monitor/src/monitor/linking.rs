//! What the monitor does for the links dialog (#512; #474): it pairs,
//! edits, disconnects, reconnects and forgets remembered relays, and tells
//! its consumer what each came to. A relay paired with is linked at once
//! and named in the machine column; a renamed one is named anew; a
//! forgotten one's sessions leave the list (story 98).
use super::{Event, LinkNews, Monitor, ids};
use crate::{
    action::{Change, Linking},
    delete,
    down::{self, Label},
    registry::Recovery,
    remote::Standing,
    remote::Stored,
};
use climon2_link::PublicKey;
use std::time::SystemTime;

/// What a change that was made, or refused for why, tells its consumer.
fn changed(done: Result<(), String>) -> Option<LinkNews> {
    Some(done.map_or_else(LinkNews::Refused, |()| LinkNews::Changed))
}

/// Why no link action is taken while another monitor holds the links
/// (D14).
const ELSEWHERE: &str = "another monitor holds this home's links";

/// Why a relay that forgot this hub monitor is not reconnected.
const PAIR_FIRST: &str = "the relay no longer remembers this monitor: pair with it again";

impl Monitor {
    /// Does what `linking` asks, and tells its consumer what that came to,
    /// at once, or for a pairing once it ends.
    pub(super) fn link(&mut self, linking: Linking) {
        if self.remote.held_elsewhere() {
            return self.tell(Some(LinkNews::Refused(ELSEWHERE.to_owned())));
        }
        let news = match linking {
            Linking::Pair { address, pin } => {
                self.remote.pair(address, pin).err().map(LinkNews::Unpaired)
            }
            Linking::Relay(relay, change) => changed(self.change(&relay, change)),
        };
        self.tell(news);
    }

    /// Makes `change` to the remembered relay with key `relay`.
    fn change(&mut self, relay: &PublicKey, change: Change) -> Result<(), String> {
        match change {
            Change::Edit { name, address } => self.edit(relay, name.as_deref(), address.as_deref()),
            Change::Disconnect => self.remote.disconnect(relay, true),
            Change::Reconnect => self.reconnect(relay),
            Change::Forget => self.forget(*relay),
        }
    }

    /// Changes a relay's name and address, and names it so in the machine
    /// column.
    fn edit(
        &mut self,
        relay: &PublicKey,
        name: Option<&str>,
        address: Option<&str>,
    ) -> Result<(), String> {
        self.remote.edit(relay, name, address)?;
        self.rename(relay);
        Ok(())
    }

    /// Reconnects a disconnected relay, and dials it at once; a relay that
    /// forgot this hub monitor needs pairing again first (CM19).
    fn reconnect(&mut self, relay: &PublicKey) -> Result<(), String> {
        if self.remote.pairs_again(relay) {
            return Err(PAIR_FIRST.to_owned());
        }
        self.remote.disconnect(relay, false)?;
        self.remote.reconnect(relay);
        self.dialling(relay);
        Ok(())
    }

    /// While a dial of `relay` its user asked for is under way, its rows
    /// say `Dialling` and recover as it is retried (owner decision on #512,
    /// 2026-11-29).
    pub(super) fn dialling(&mut self, relay: &PublicKey) {
        if self.remote.standing(relay) != Some(Standing::Dialling) {
            return;
        }
        let reason = format!("{}: {}", self.remote.name(relay), down::DIALLING);
        let recovery = Recovery::Retrying(reason);
        let now = SystemTime::now();
        self.registry.down(*relay, &recovery, Label::Dialling, now);
    }

    /// Forgets a relay: its sessions' rows go, and nothing retries them.
    /// A selected one gives its selection up as a removed row does.
    fn forget(&mut self, relay: PublicKey) -> Result<(), String> {
        self.remote.forget(&relay)?;
        self.dropped(relay);
        Ok(())
    }

    /// A forgotten relay's sessions' rows go, and nothing retries them. A
    /// selected one gives its selection up as a removed row does.
    fn dropped(&mut self, relay: PublicKey) {
        let before = self.registry.rows();
        let gone = self.registry.forget(relay);
        let after = self.registry.rows();
        let selected = self.selected.clone().filter(|id| gone.contains(id));
        if let Some(id) = selected {
            self.select(delete::fallback(&id, &ids(&before), &ids(&after)));
        }
        for id in gone {
            self.terminals.remove(&id);
            self.supervisor.relay_forgotten(id.clone());
            let (before, after) = (before.clone(), after.clone());
            self.events.push(Event::Removed { id, before, after });
        }
    }

    /// What other processes changed of the store, and of who holds the
    /// links, since the last step (#513, ST14): a relay paired is named
    /// and dialled, one renamed is named anew, one reconnected is dialled,
    /// and one forgotten loses its rows.
    pub(super) fn watched(&mut self) {
        for stored in self.remote.stored() {
            self.restored(stored);
        }
    }

    fn restored(&mut self, stored: Stored) {
        match stored {
            Stored::Added(relay) => {
                self.rename(&relay);
                self.dialling(&relay);
            }
            Stored::Renamed(relay) => self.rename(&relay),
            Stored::Dialled(relay) => self.dialling(&relay),
            Stored::Forgotten(relay) => self.dropped(relay),
        }
    }

    /// The pairing under way, once it ends: a relay paired with is linked
    /// and named.
    pub(super) fn pairing(&mut self) {
        let Some(outcome) = self.remote.paired() else {
            return;
        };
        let news = outcome.and_then(|(paired, record)| {
            let held = self.remote.remember(&record);
            held.map_err(|error| format!("paired, but its link cannot be held: {error}"))?;
            self.rename(&paired.relay);
            self.dialling(&paired.relay);
            Ok(paired)
        });
        self.tell(Some(news.map_or_else(LinkNews::Unpaired, LinkNews::Paired)));
    }

    /// The machine column names `relay` as it is remembered now.
    fn rename(&mut self, relay: &PublicKey) {
        if let Some(known) = self.remote.known(relay) {
            self.registry.relay(*relay, known.name.clone());
        }
    }

    fn tell(&mut self, news: Option<LinkNews>) {
        self.events.extend(news.map(Event::Link));
    }
}
