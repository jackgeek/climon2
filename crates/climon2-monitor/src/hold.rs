//! One relay's link, held on a thread of its own (#502, #504, #506,
//! #513): it dials the relay, holds the link, reports what it hears to the
//! monitor's `Remote`, and dials again as `redial.rs` decides.
use crate::{
    redial::{self, Ending, Redial},
    relayed::Relayed,
    remote::{self, Heard, Held, Report, Shared},
    supervisor::backoff,
};
use climon2_core::pairing::{self, Relay};
use climon2_link::{
    Carrier, Hello, HubClose, HubEnd, Link, Next, Opening, PublicKey, Randomness, RelayRecord,
    Revisions, StaticKey, Time, display_name, drive,
};
use climon2_platform::{
    host_name,
    key_storage::KeyStore,
    link_socket::{self, LinkStream},
    randomness,
};
use std::{
    cell::Cell,
    io,
    path::Path,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    thread,
    time::{Duration, Instant},
};

/// How long a dial may take to connect (spec #488, Link lifecycle).
const CONNECT_WAIT: Duration = Duration::from_secs(10);
/// The longest one wait lasts, so that a stopping monitor is noticed
/// and what the client supervisor queued goes out within it.
const TICK: Duration = Duration::from_millis(10);
/// How long one wait lasts while a relay waits to be dialled again, is
/// disconnected, or is linked; after each the store is read, so an
/// edited address is dialled at once and a disconnect or a reconnect
/// acts at once.
pub(crate) const REST: Duration = Duration::from_millis(250);

/// Holds `relay`'s link on a thread of its own, reporting what it
/// hears until the monitor stops, the store kept in `links`.
pub(crate) fn start(
    links: &Path,
    relay: &Relay,
    shared: &Shared,
    kept: &Held,
) -> io::Result<thread::JoinHandle<()>> {
    let clock = Arc::clone(&shared.clock);
    let held = Linking {
        store: KeyStore::open(links)?,
        relay: PublicKey::from_bytes(*relay.relay_public_key.as_bytes()),
        largest_record: shared.dialling.largest_record,
        redial: Redial::new(shared.dialling.retry),
        report: shared.report.clone(),
        stopping: Arc::clone(&shared.stopping),
        relayed: Arc::clone(&kept.relayed),
        wake: Arc::clone(&kept.wake),
        refused: Cell::new(None),
        asked: Cell::new(false),
        base: clock.now(),
        clock,
    };
    let dispatch = shared.dispatch.clone();
    thread::Builder::new()
        .name("relay link".into())
        .spawn(move || tracing::dispatcher::with_default(&dispatch, || held.hold()))
}

/// One relay's link and what it needs.
struct Linking {
    store: KeyStore,
    relay: PublicKey,
    largest_record: u32,
    redial: Redial,
    report: Sender<Report>,
    stopping: Arc<AtomicBool>,
    /// Its session streams.
    relayed: Arc<Relayed>,
    /// Raised to dial at once.
    wake: Arc<AtomicBool>,
    /// Why the relay last refused a link, as last logged: a refusal is
    /// logged only when its reason changes.
    refused: Cell<Option<&'static str>>,
    /// Whether the next dial was asked for: by a reconnect, a new pairing
    /// or Reconnect, so that the relay shows as Dialling until it ends
    /// (owner decision, 2026-11-29).
    asked: Cell<bool>,
    /// The links' clock, and the moment its times count from.
    clock: remote::LinkClock,
    base: Instant,
}

/// A link connection that is established: its number among the
/// relay's, and when it was established.
#[derive(Clone, Copy)]
struct Linked {
    connection: u64,
    at: Instant,
}

impl Linking {
    /// Dials and holds the link, then dials again when the redial says,
    /// while the relay is still remembered; while its user has it
    /// disconnected, waits for a reconnect, and while the relay has
    /// forgotten this hub monitor, for a new pairing. A relay whose
    /// record leaves the store was forgotten, and is never dialled.
    fn hold(mut self) {
        while !self.stopping() {
            let Some(relay) = self.remembered() else {
                return;
            };
            if !self.turn(&relay) {
                return;
            }
        }
    }

    /// The relay's record now, while it is remembered: a relay whose
    /// record has left the store is reported forgotten, and one whose
    /// store cannot be read is let go.
    fn remembered(&self) -> Option<Relay> {
        match record(&self.store, &self.relay) {
            Ok(Some(relay)) => Some(relay),
            Ok(None) => {
                self.forgotten();
                None
            }
            Err(_) => None,
        }
    }

    /// The relay's user forgot it: the monitor hears that its link is
    /// over.
    fn forgotten(&self) {
        let ending = redial::FORGOTTEN;
        tracing::info!(why = ending.why, "relay not dialled again");
        let _ = self.report.send(Report::Heard(Heard::Down {
            relay: self.relay,
            ending,
            next: None,
        }));
    }

    /// One turn of holding `relay`'s link: a relay that waits for its
    /// record to change waits a moment, or the relay is dialled, its
    /// link held, and the next dial waited for. A relay that answers
    /// "not paired" is recorded as having forgotten this hub monitor.
    /// Whether to go on: not once the relay is never to be dialled
    /// again, unless its record waits for a reconnect or a new pairing.
    fn turn(&mut self, relay: &Relay) -> bool {
        if remote::waits(relay) {
            self.waiting_for(relay);
            thread::sleep(REST);
            return true;
        }
        if self.asked.take() {
            let _ = self.report.send(Report::Dialling(self.relay));
        }
        let (ending, up) = self.dial(relay);
        if ending == redial::NOT_PAIRED {
            self.forgotten_by_relay(relay);
        }
        // A Reconnect while a dial or a link was under way asks for
        // nothing: only one while it waits dials at once.
        self.wake.store(false, Ordering::Relaxed);
        let next = self.next(ending, up);
        let _ = self.report.send(Report::Heard(Heard::Down {
            relay: self.relay,
            ending,
            next,
        }));
        let Some(next) = next else {
            tracing::info!(
                relay = relay.name,
                why = ending.why,
                "relay not dialled again"
            );
            return self.waiting();
        };
        self.rest(next, relay);
        true
    }

    /// `relay` waits for its record to change, its link down as its record
    /// says: the monitor hears so once, as the wait begins, and the dial
    /// that ends it is one its user asked for. A reconnect or a new pairing
    /// is read from the store next turn.
    fn waiting_for(&self, relay: &Relay) {
        if self.asked.replace(true) {
            return;
        }
        if let remote::Standing::Down { ending, next } = remote::first(relay) {
            let down = Heard::Down {
                relay: self.relay,
                ending,
                next,
            };
            let _ = self.report.send(Report::Heard(down));
        }
    }

    /// Records that the relay forgot the pairing `dialled` was dialled
    /// with, so that no monitor dials it until a new pairing.
    fn forgotten_by_relay(&self, dialled: &Relay) {
        let marked = crate::links::change_relays(&self.store, |relays| {
            remote::mark_forgotten(relays, dialled);
            io::Result::Ok(())
        });
        if let Err(error) = marked {
            tracing::error!(%error, relay = dialled.name, "relay's forgetting not recorded");
        }
    }

    /// When to dial again after `ending`, having been linked for `up`.
    fn next(&mut self, ending: Ending, up: Duration) -> Option<Instant> {
        let wait = self.redial.after(ending, up, backoff::random())?;
        Some(self.clock.now() + wait)
    }

    fn stopping(&self) -> bool {
        self.stopping.load(Ordering::Relaxed)
    }

    /// The relay's record as the store holds it now, while it is
    /// remembered and the store can be read.
    fn current(&self) -> Option<Relay> {
        record(&self.store, &self.relay).ok().flatten()
    }

    /// Whether the store says the relay waits for a reconnect or a new
    /// pairing.
    fn waiting(&self) -> bool {
        self.current().is_some_and(|relay| remote::waits(&relay))
    }

    /// One dial of `relay`: how it ended, and how long it was linked.
    /// A dial that reaches nothing is a lost link.
    fn dial(&self, relay: &Relay) -> (Ending, Duration) {
        match link_socket::dial_named(&relay.address, CONNECT_WAIT) {
            Ok(stream) => self.link(relay, stream),
            Err(_) => (redial::LOST, Duration::ZERO),
        }
    }

    /// One link connection to `relay` over `stream`, driven until it
    /// ends: how it ended, and how long it was linked.
    fn link(&self, relay: &Relay, stream: LinkStream) -> (Ending, Duration) {
        let own = StaticKey::from_private(*relay.private_key.expose());
        let name = display_name(&host_name::get().unwrap_or_default());
        let hello = Hello::new(env!("CARGO_PKG_VERSION"), &name, self.largest_record)
            .expect("this release's Hello is valid");
        let mut end = HubEnd::dialling(Revisions::published(), own, self.relay, hello);
        let mut linked = None;
        let (over, withdrawn) = (AtomicBool::new(false), OnceLock::new());
        let mut wire = Wire {
            stream,
            clock: &*self.clock,
            base: self.base,
        };
        let watched = (&self.store, &self.relay);
        thread::scope(|scope| {
            let watcher = scope.spawn(|| watch(watched, &over, &withdrawn));
            let between = |end: &mut HubEnd| Ok(self.between(end, relay, &mut linked, &withdrawn));
            let _ = drive(&mut end, &mut wire, &mut System, between);
            over.store(true, Ordering::Relaxed);
            watcher.thread().unpark();
            self.ended(relay, &end, linked)
        })
    }

    /// The link connection to `relay` that `end` held is over, linked
    /// as `linked` says: how it ended, and how long it was linked.
    fn ended(&self, relay: &Relay, end: &HubEnd, linked: Option<Linked>) -> (Ending, Duration) {
        let ending = redial::ended(end.opening(), end.link());
        let Some(linked) = linked else {
            self.refusal(relay, ending.why, end.opening());
            return (ending, Duration::ZERO);
        };
        self.refused.set(None);
        self.relayed.lost(linked.connection);
        tracing::info!(relay = relay.name, why = ending.why, "relay link ended");
        (
            ending,
            self.clock.now().saturating_duration_since(linked.at),
        )
    }

    /// A link that never linked ended for `why`, its opening exchange
    /// ending as `opening`: logged when the reason changes, so a relay
    /// refusing every minute logs once. An incompatible relay's
    /// refusal names both link revision lists and the machine to
    /// upgrade (V15).
    fn refusal(&self, relay: &Relay, why: &'static str, opening: &Opening) {
        if self.refused.replace(Some(why)) == Some(why) {
            return;
        }
        match opening {
            Opening::Incompatible { theirs } => {
                let detail = crate::links::incompatible(&Revisions::published(), theirs);
                tracing::warn!(relay = relay.name, why, "relay link refused: {detail}");
            }
            _ => tracing::info!(relay = relay.name, why, "relay link refused"),
        }
    }

    /// Between two steps of the link: its establishment and what the
    /// relay advertised go to the monitor, the session streams' records
    /// both ways, and a stopping monitor, or the user's disconnect or
    /// forget, closes it.
    fn between(
        &self,
        end: &mut HubEnd,
        relay: &Relay,
        linked: &mut Option<Linked>,
        withdrawn: &OnceLock<HubClose>,
    ) -> Next {
        let sent = self.heard(end, relay, linked);
        let Some(reason) = self.closing(withdrawn) else {
            return [Next::Wait, Next::Step][usize::from(sent)];
        };
        match end.close(reason) {
            Ok(()) => Next::Step,
            Err(_) => Next::Stop,
        }
    }

    /// Why the link must close now, if it must: the monitor is
    /// stopping, or the store withdrew the relay as `withdrawn` says.
    fn closing(&self, withdrawn: &OnceLock<HubClose>) -> Option<HubClose> {
        if self.stopping() {
            return Some(HubClose::Stopped);
        }
        withdrawn.get().copied()
    }

    /// The link's establishment, once, and what the relay advertised
    /// since the last step go to the monitor; what the relay sent on
    /// session streams goes to them, and what they have to send goes
    /// out. Whether anything was given to send.
    fn heard(&self, end: &mut HubEnd, relay: &Relay, linked: &mut Option<Linked>) -> bool {
        self.established(end, relay, linked);
        let Some(Linked { connection, .. }) = *linked else {
            return false;
        };
        for record in end.records() {
            self.record(connection, record);
        }
        // The link code has closed each stream the relay broke a rule of,
        // and sends nothing more on it; its Stream ended, or Stream
        // refused, still ends it here.
        let _ = end.violations();
        self.send(end)
    }

    /// The link to `relay` is established, once: the store records
    /// when (STO-07), the monitor hears of it and of the release the
    /// relay stated, and the log records it with that release, as
    /// hostile text (V14, R16).
    fn established(&self, end: &HubEnd, relay: &Relay, linked: &mut Option<Linked>) {
        let (None, Link::Established(peer)) = (*linked, end.link()) else {
            return;
        };
        *linked = Some(Linked {
            connection: self.relayed.linked(),
            at: self.clock.now(),
        });
        let release = display_name(peer.hello.release());
        tracing::info!(relay = relay.name, release, "relay linked");
        self.record_linked(relay);
        let _ = self.report.send(Report::Stated(self.relay, release));
        let _ = self.report.send(Report::Heard(Heard::Linked(self.relay)));
    }

    /// Records in the store that the pairing `relay` was dialled with
    /// linked now.
    fn record_linked(&self, relay: &Relay) {
        let now = climon2_platform::clock::wall().as_secs();
        let marked = crate::links::change_relays(&self.store, |relays| {
            remote::mark_linked(relays, relay, now);
            io::Result::Ok(())
        });
        if let Err(error) = marked {
            tracing::error!(%error, relay = relay.name, "relay's link not recorded");
        }
    }

    /// What the relay sent goes to the monitor, or to its stream.
    fn record(&self, connection: u64, record: RelayRecord) {
        match record {
            RelayRecord::Advertisement(advertisement) => {
                self.relayed.advertised(&advertisement);
                let advertised = Heard::Advertised(self.relay, advertisement);
                let _ = self.report.send(Report::Heard(advertised));
            }
            RelayRecord::Stream { stream, record } => {
                self.relayed.heard(connection, stream, record);
            }
        }
    }

    /// Sends what the session streams have to send; whether there was
    /// anything.
    fn send(&self, end: &mut HubEnd) -> bool {
        let outgoing = self.relayed.outgoing();
        for record in &outgoing {
            if let Err(refused) = end.send(record) {
                tracing::warn!(
                    ?refused,
                    stream = record.stream,
                    "session stream record not sent"
                );
            }
        }
        !outgoing.is_empty()
    }

    /// Waits until `next` on the links' clock, or until the relay is
    /// to be dialled at once: Reconnect, an edit of its address, or its
    /// record gone from the store. A stopping monitor ends the wait.
    fn rest(&self, next: Instant, relay: &Relay) {
        while !self.rested(next, relay) {
            thread::sleep(REST);
        }
    }

    /// Whether the wait for `next` is over: the monitor stops, the
    /// moment has come, Reconnect was asked for, or the store's record
    /// changed.
    fn rested(&self, next: Instant, relay: &Relay) -> bool {
        self.stopping() || self.clock.now() >= next || self.woken() || self.changed(relay)
    }

    /// Whether Reconnect asked for a dial at once.
    fn woken(&self) -> bool {
        let woken = self.wake.swap(false, Ordering::Relaxed);
        self.asked.set(self.asked.get() || woken);
        woken
    }

    /// Whether the store no longer holds `relay` as it was dialled:
    /// its address was edited, or it is disconnected or forgotten.
    fn changed(&self, relay: &Relay) -> bool {
        self.current()
            .is_none_or(|current| current.disconnected || current.address != relay.address)
    }
}

/// The record of the relay with key `relay` that `store` holds now:
/// none once it is forgotten, and an error while the store cannot be
/// read.
fn record(store: &KeyStore, relay: &PublicKey) -> io::Result<Option<Relay>> {
    let relays = pairing::load_relays(store)
        .inspect_err(|error| tracing::warn!(%error, "relay store unreadable"))?;
    let key = |record: &&Relay| record.relay_public_key.as_bytes() == relay.as_bytes();
    Ok(relays.records().iter().find(key).cloned())
}

/// While a connection lasts, until `over`, reads the relay's record in
/// `store` after each [`REST`] and sets `withdrawn` once it says why
/// the link must close. A store that cannot be read withdraws nothing.
/// The connection's end unparks it, so the redial waits for no REST.
fn watch(
    (store, relay): (&KeyStore, &PublicKey),
    over: &AtomicBool,
    withdrawn: &OnceLock<HubClose>,
) {
    while !over.load(Ordering::Relaxed) {
        thread::park_timeout(REST);
        let reason = record(store, relay)
            .ok()
            .and_then(|record| withdrawal(record.as_ref()));
        if let Some(reason) = reason {
            let _ = withdrawn.set(reason);
        }
    }
}

/// Why a linked relay's record, as the store holds it now, closes its
/// link, if it does: it is gone, so the relay was forgotten, or it says
/// its user disconnected it.
fn withdrawal(record: Option<&Relay>) -> Option<HubClose> {
    let Some(record) = record else {
        return Some(HubClose::Forgotten);
    };
    record.disconnected.then_some(HubClose::Disconnected)
}

/// One TCP connection and the links' clock, as the link code is driven
/// over them.
struct Wire<'a> {
    stream: LinkStream,
    clock: &'a (dyn crate::monitor::Clock + Send + Sync),
    base: Instant,
}

impl Carrier for Wire<'_> {
    fn now(&mut self) -> Time {
        Time::since_start(self.clock.now().saturating_duration_since(self.base))
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.stream.write_all(bytes)
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        self.stream
            .read(buffer, wait.map_or(TICK, |wait| wait.min(TICK)))
    }
}

/// The operating system's generator, which is all the link code draws
/// on.
struct System;

impl Randomness for System {
    fn fill(&mut self, bytes: &mut [u8]) {
        randomness::fill(bytes).expect("the operating system's generator gives bytes");
    }
}
