//! What the monitor does for the links dialog (#512; #474): it pairs,
//! edits, disconnects, reconnects and forgets remembered relays, and tells
//! its consumer what each came to. A relay paired with is linked at once
//! and named in the machine column; a renamed one is named anew; a
//! forgotten one's sessions leave the list (story 98).
use super::{Event, LinkNews, Monitor};
use crate::{
    action::{Change, Linking},
    down::{self, Label},
    installed::Installed,
    registry::Recovery,
    remote::Stored,
};
use climon2_link::PublicKey;
use std::time::SystemTime;

/// What a change that was made, or refused for why, tells its consumer.
fn changed(done: Result<(), String>) -> Option<LinkNews> {
    Some(done.map_or_else(LinkNews::Refused, |()| LinkNews::Changed))
}

/// Why a relay that forgot this hub monitor is not reconnected.
const PAIR_FIRST: &str = "the relay no longer remembers this monitor: pair with it again";

impl Monitor {
    /// Does what `linking` asks, and tells its consumer what that came to,
    /// at once, or for a pairing once it ends.
    pub(super) fn link(&mut self, linking: Linking) {
        let news = match linking {
            Linking::Pair {
                address,
                pin,
                transport,
            } => {
                let started = self.remote.pair(address, pin, transport);
                started.err().map(LinkNews::Unpaired)
            }
            Linking::Relay(relay, change) => changed(self.change(&relay, change)),
        };
        self.tell(news);
    }

    /// Makes `change` to the remembered relay with key `relay`.
    fn change(&mut self, relay: &PublicKey, change: Change) -> Result<(), String> {
        match change {
            Change::Edit(edits) => self.remote.edit(relay, &edits),
            Change::Disconnect => self.remote.disconnect(relay, true),
            Change::Reconnect => self.reconnect(relay),
            Change::Forget => self.forget(*relay),
        }
    }

    /// Has the transport plugins that can be chosen for a relay looked for
    /// again (#2405). It starts none of them and waits for nothing:
    /// [`Monitor::installed`] has them once they are found.
    pub fn find_plugins(&mut self) {
        self.remote.finder.look();
    }

    /// The transport plugins the last look found, once one has ended.
    pub fn installed(&self) -> Option<Installed> {
        self.remote.finder.latest()
    }

    /// Reconnects a relay as `c2 monitor reconnect` does: the store's
    /// record says so, and every monitor that waits to dial it, this one
    /// among them, dials at once when its next look reads it (#776, item
    /// 5). A relay that forgot this hub monitor needs pairing again first
    /// (CM19).
    fn reconnect(&mut self, relay: &PublicKey) -> Result<(), String> {
        if self.remote.pairs_again(relay) {
            return Err(PAIR_FIRST.to_owned());
        }
        self.remote.disconnect(relay, false)
    }

    /// While a dial of `relay` is under way, as shown, its rows say
    /// `Dialling` and recover as it is retried (owner decision on #512,
    /// 2026-11-29), from `now`. Any link it had has ended, if nothing said
    /// so yet.
    pub(super) fn dialling(&mut self, relay: &PublicKey, now: SystemTime) {
        self.unlinked(*relay);
        let reason = format!("{}: {}", self.remote.name(relay), down::DIALLING);
        let recovery = Recovery::Retrying(reason);
        self.registry.down(*relay, &recovery, Label::Dialling, now);
    }

    /// Forgets a relay: its sessions' rows go with the look that follows,
    /// and nothing retries them. Their streams end now, before any exit
    /// asked for next (story 98, EXT-01; #1101): the supervisor hears it
    /// ahead of that exit, whenever the look comes and the link closes.
    fn forget(&mut self, relay: PublicKey) -> Result<(), String> {
        self.remote.forget(&relay)?;
        self.give_up(relay);
        Ok(())
    }

    /// The streams of every relay forgotten elsewhere, by `c2 monitor
    /// forget` or another monitor of the home, that no look has told
    /// this monitor of yet, end before the exit that asks, as this
    /// monitor's own forget ends them: the exit judges none of their
    /// sessions (story 98, EXT-01, as amended for #1113).
    pub(super) fn forgotten_elsewhere(&self) {
        for relay in self.remote.unremembered() {
            self.give_up(relay);
        }
    }

    /// The supervisor gives up the stream of every session `relay`
    /// holds, ahead of any exit asked for next (#1101).
    fn give_up(&self, relay: PublicKey) {
        for id in self.registry.held(relay) {
            self.supervisor.relay_forgotten(id);
        }
    }

    /// A forgotten relay's sessions' rows go, and nothing retries them. A
    /// selected one gives its selection up as a removed row does.
    fn dropped(&mut self, relay: PublicKey) {
        let before = self.registry.rows();
        let gone = self.registry.forget(relay);
        let after = self.registry.rows();
        for id in &gone {
            self.fall_each(id, &before, &after);
        }
        for id in gone {
            self.terminals.remove(&id);
            self.supervisor.relay_forgotten(id.clone());
            let (before, after) = (before.clone(), after.clone());
            self.events.push(Event::Removed { id, before, after });
        }
    }

    /// What other processes, another monitor of this home among them,
    /// changed of the store since the last step (#513, ST14; #709, M6): a
    /// relay paired is named
    /// and dialled, one renamed is named anew, one reconnected is dialled,
    /// and one forgotten loses its rows.
    pub(super) fn watched(&mut self) {
        for stored in self.remote.stored() {
            self.restored(stored);
        }
    }

    fn restored(&mut self, stored: Stored) {
        match stored {
            Stored::Added(relay) | Stored::Renamed(relay) => self.rename(&relay),
            Stored::Forgotten(relay) => self.dropped(relay),
        }
    }

    /// The pairing under way, once it ends: a relay paired with is linked
    /// and named from the look its record asks for.
    pub(super) fn pairing(&mut self) {
        let Some(outcome) = self.remote.paired() else {
            return;
        };
        if outcome.is_ok() {
            self.remote.look();
        }
        let news = outcome;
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
