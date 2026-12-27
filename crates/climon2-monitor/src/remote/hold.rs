//! One relay's link, held on a thread of its own from the snapshot its
//! relay appears in until the roster tells it to end (#785). It reads its
//! relay's record only in the watcher's snapshots (#788), and never ends
//! on its own reading of them: a record that is gone closes its link, and
//! the thread waits to be told to end.
use super::{
    Heard, Held, Reached, Report, Shared,
    counted::Counters,
    watch::Snapshots,
    withdrawn::{self, Leave, Withdrawn},
};
use crate::{
    Greeting,
    redial::{self, Ending, Redial, Skips, Tried},
    relayed::Relayed,
    supervisor::backoff,
    transports::{Asking, Ready, Whereabouts},
};
use climon2_core::{
    config::Backoff,
    layout::HomeLayout,
    pairing::{PublicKey as Paired, Relay},
    plugin::PluginName,
};
use climon2_link::{
    Doing, HubClose, HubEnd, Link, Next, Noted, Opening, PublicKey, RelayRecord, Revisions,
    StaticKey, Time, display_name, drive,
};
use climon2_platform::{
    host_name,
    key_storage::KeyStore,
    link_socket::{self, LinkStream},
};
use std::{
    cell::{Cell, RefCell},
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

mod ended;
mod link;
mod marks;
mod pass;
pub(crate) use pass::{dialled, for_a_plugin};
mod rest;
mod wire;

use wire::{System, Wire};

/// How long a dial may take to connect (spec #488, Link lifecycle).
const CONNECT_WAIT: Duration = Duration::from_secs(10);
/// Why a dial is given up once [`CONNECT_WAIT`] has passed on the links'
/// clock, as the log says it.
const NOT_CONNECTED: &str = "not connected within 10 seconds";
/// The longest one wait lasts, so that a stopping monitor is noticed
/// and what the client supervisor queued goes out within it.
const TICK: Duration = Duration::from_millis(10);

/// What dials a relay's address, as typed, within a wait.
type Connect = Arc<dyn Fn(&str, Duration) -> io::Result<LinkStream> + Send + Sync>;

/// Holds `relay`'s link on a thread of its own: what the monitor keeps
/// of it, and the thread.
/// Its reports carry `number`.
pub(super) fn one(
    home: &HomeLayout,
    relay: &Relay,
    shared: &Shared,
    number: u64,
) -> io::Result<(Held, thread::JoinHandle<()>)> {
    let kept = Held {
        relayed: Arc::new(Relayed::new()?),
        ending: Arc::default(),
    };
    let thread = start(home, relay, shared, &kept, number)?;
    Ok((kept, thread))
}

/// Holds `relay`'s link on a thread of its own, reporting what it
/// hears, each report carrying `number`, until the monitor stops or the
/// thread is told to end.
fn start(
    home: &HomeLayout,
    relay: &Relay,
    shared: &Shared,
    kept: &Held,
    number: u64,
) -> io::Result<thread::JoinHandle<()>> {
    let clock = Arc::clone(&shared.clock);
    let held = Linking {
        store: KeyStore::open(&home.links())?,
        snapshots: Arc::clone(&shared.snapshots),
        seen: Cell::default(),
        relay: PublicKey::from_bytes(*relay.relay_public_key.as_bytes()),
        keypair: relay.public_key,
        greeting: shared.dialling.greeting,
        retry: shared.dialling.retry,
        redial: Redial::new(shared.dialling.retry),
        report: shared.report.clone(),
        number,
        stopping: Arc::clone(&shared.stopping),
        ending: Arc::clone(&kept.ending),
        relayed: Arc::clone(&kept.relayed),
        connect: Arc::new(link_socket::dial_named),
        refused: Cell::new(None),
        reconnects: Cell::new(relay.reconnects),
        dials: Cell::new(0),
        failed: Cell::new(false),
        told: Cell::new(None),
        woke: Cell::default(),
        asked: Cell::default(),
        contradicted: Cell::default(),
        transports: shared.transports.clone(),
        path: RefCell::default(),
        skips: RefCell::default(),
        reached: RefCell::default(),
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
    /// The store, which it only writes.
    store: KeyStore,
    /// The watcher's latest good look, where it reads its record.
    snapshots: Arc<Snapshots>,
    /// The number of the latest look it read: it waits only for a later
    /// one, so no look's news is missed.
    seen: Cell<u64>,
    relay: PublicKey,
    /// The hub monitor key of the pairing it last dialled with: a new one
    /// starts its backoff afresh (M3).
    keypair: Paired,
    greeting: Greeting,
    retry: Backoff,
    redial: Redial,
    report: Sender<(u64, Heard)>,
    /// What its reports carry.
    number: u64,
    stopping: Arc<AtomicBool>,
    /// Raised when the roster tells it to end.
    ending: Arc<AtomicBool>,
    /// Its session streams.
    relayed: Arc<Relayed>,
    /// What dials its address.
    connect: Connect,
    /// Why the relay last refused a link, as last logged: a refusal is
    /// logged only when its reason changes.
    refused: Cell<Option<&'static str>>,
    /// The record's reconnects counter as this thread last took it: at
    /// its first read, at the end of each dial and link, which use up a
    /// reconnect stored meanwhile, and when a new value ends a wait
    /// (#776, items 3 and 4).
    reconnects: Cell<u64>,
    /// How many dials there have been since the relay last linked, or
    /// since the monitor started, and whether one of them failed: only
    /// the first that fails is logged at INFO (R14).
    dials: Cell<u32>,
    failed: Cell<bool>,
    /// How the monitor last heard that the relay is not dialled, while
    /// it is not: each wait for a record to change is told once.
    told: Cell<Option<Told>>,
    /// Whether a reconnect ended its last wait: the monitor hears that it
    /// dials.
    woke: Cell<bool>,
    /// Whether a reconnect ended the wait before the pass under way, which
    /// then has a plugin that is not loaded looked at again (#2403).
    asked: Cell<bool>,
    /// Whether the link under way was told the record contradicts it:
    /// the relay forgot the home, by the record, while it is linked
    /// (#782). Logged once for each link.
    contradicted: Cell<bool>,
    /// The monitor's transport plugins, which it asks by its own number
    /// where a relay whose record names one can be dialled (#2399).
    transports: Asking,
    /// The path a plugin holds for its relay, until it is released.
    path: RefCell<Option<Path>>,
    /// Which of its waits that plugin's `ready` may skip.
    skips: RefCell<Skips>,
    /// How the connection under way was reached, for a relay whose record
    /// names a plugin.
    reached: RefCell<Option<Reached>>,
    /// The links' clock, and the moment its times count from.
    clock: super::LinkClock,
    base: Instant,
}

/// The path a plugin holds for a relay.
struct Path {
    /// The plugin: the one last asked.
    plugin: PluginName,
    /// Where that plugin's `ready` is left.
    ready: Ready,
}

/// What the monitor last heard of a relay that is not dialled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Told {
    /// Its record waits for a reconnect or a new pairing.
    NotDialling,
    /// Its last dial or link ended for good.
    NeverAgain,
}

/// A link connection that is established: its number among the
/// relay's, when it was established, and what it has done (R15).
#[derive(Clone, Copy)]
struct Linked {
    connection: u64,
    at: Instant,
    counters: Counters,
}

impl Linking {
    /// Dials and holds the link, then dials again when the redial says,
    /// while the relay is remembered; while its user has it disconnected,
    /// waits for a reconnect, and while the relay has forgotten this hub
    /// monitor, for a new pairing. While its record is gone from the
    /// snapshot it waits too: only the roster ends it. The path a plugin
    /// held for its relay is released when it ends.
    fn hold(mut self) {
        while !self.over() {
            match self.current() {
                Some(relay) => self.turn(&relay),
                None => self.pause(),
            }
        }
        self.release();
    }

    /// Whether the monitor stops or the roster told this thread to end.
    fn over(&self) -> bool {
        self.stopping() || self.ending.load(Ordering::Relaxed)
    }

    /// Tells the monitor `heard`, as this thread's.
    fn tell(&self, heard: Heard) {
        let _ = self.report.send((self.number, heard));
    }

    /// One turn of holding `relay`'s link: a relay that waits for its
    /// record to change waits a moment, or the relay is dialled, its
    /// link held, and the next dial waited for. A relay whose record names
    /// a transport plugin is dialled where the plugin says, asked afresh
    /// at each turn; one that waits needs no path, which is released
    /// (#2399). A relay that answers
    /// "not paired" is recorded as having forgotten this hub monitor.
    /// One never to be dialled again waits until its record changes or a
    /// Reconnect asks for a dial, unless its record waits for a reconnect
    /// or a new pairing, or its user's Disconnect ended the link: the
    /// next turn reads the record again.
    fn turn(&mut self, relay: &Relay) {
        if super::waits(relay) {
            self.release();
            self.waiting_for();
            // A reconnect or a new pairing is read from the snapshot next
            // turn.
            self.pause();
            return;
        }
        self.leaves_wait();
        self.paired_again(relay);
        // A dial or a link the store withdrew is told by the next turn,
        // which reads the record that withdrew it.
        let Some((ending, up)) = self.passed(relay) else {
            return;
        };
        self.used_up();
        let next = self.after(relay, ending, up);
        self.waits(ending, next);
        self.tell(Heard::Down {
            relay: self.relay,
            ending,
            next,
        });
        if next.is_none() {
            self.told.set(Some(Told::NeverAgain));
            tracing::info!(
                relay = relay.name,
                why = ending.why,
                "relay not dialled again"
            );
            if self.goes_on() {
                return;
            }
        }
        self.rest(next, relay);
    }

    /// `relay` holds another keypair than the one last dialled with: the
    /// home paired with it again, and its backoff starts afresh (M3;
    /// #785, item 2).
    fn paired_again(&mut self, relay: &Relay) {
        let keypair = relay.public_key;
        if std::mem::replace(&mut self.keypair, keypair) != keypair {
            self.redial = Redial::new(self.retry);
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

    /// The relay's record at the watcher's latest good look, while it is
    /// remembered. The look is the latest this thread has read.
    fn current(&self) -> Option<Relay> {
        let latest = self.snapshots.latest();
        self.seen.set(latest.look);
        latest.record(&self.relay).cloned()
    }

    /// Waits for a look later than the latest this thread read, or until
    /// it is over: what the thread does next turns on the store alone.
    fn pause(&self) {
        self.snapshots.after(self.seen.get(), || self.over());
    }

    /// Whether to turn again at once when an ending means no dial again:
    /// while the snapshot says the relay waits for a reconnect or a new
    /// pairing, or no longer holds it. A link the store withdrew, as its
    /// user's Disconnect does, reports no ending and turns again at once
    /// (CMD-03, #549; #789).
    fn goes_on(&self) -> bool {
        self.current().is_none_or(|relay| super::waits(&relay))
    }

    /// A connection to `relay` at `address`, or why there is none; nothing
    /// once the monitor stops or the store withdraws the dial, which is
    /// then abandoned where it stands: it may take [`CONNECT_WAIT`] to
    /// end, and nothing is sent on what it reaches. A dial not connected
    /// once [`CONNECT_WAIT`] has passed on the links' clock is given up
    /// the same way, as timed out (LOSS-07).
    fn connected(
        &self,
        relay: &Relay,
        address: String,
    ) -> io::Result<Option<io::Result<LinkStream>>> {
        let connect = Arc::clone(&self.connect);
        let dial = move || connect(&address, CONNECT_WAIT);
        let (until, late) = (self.clock.now() + CONNECT_WAIT, Cell::new(false));
        let given = withdrawn::abandonable(dial, || {
            self.abandon(relay) || {
                late.set(self.late(until));
                late.get()
            }
        })?;
        let timed_out = || io::Error::new(io::ErrorKind::TimedOut, NOT_CONNECTED);
        Ok(if late.get() {
            Some(Err(timed_out()))
        } else {
            given
        })
    }

    /// Whether `until`, on the links' clock, has passed: if not, the clock
    /// hears that the connect wait was looked at, at the reading taken,
    /// and kept.
    fn late(&self, until: Instant) -> bool {
        let now = self.clock.now();
        let late = now >= until;
        if !late {
            self.clock.kept("connect wait", now);
        }
        late
    }

    /// Abandons the dial of `relay` under way if the monitor stops, the
    /// thread is told to end, or the store withdrew it, which the log
    /// says: whether it did.
    fn abandon(&self, relay: &Relay) -> bool {
        let withdrawn = self.withdrawn(relay);
        if let Some(withdrawn) = withdrawn {
            abandoned(relay, withdrawn);
        }
        self.depart(withdrawn, false).is_some()
    }

    /// Why the latest snapshot ends the connection dialled with the
    /// pairing of `dialled`, if it does.
    fn withdrawn(&self, dialled: &Relay) -> Option<Withdrawn> {
        Withdrawn::of(self.current().as_ref(), dialled)
    }
}

/// The dial of `relay` under way was abandoned because the store
/// `withdrawn` it (#762).
fn abandoned(relay: &Relay, withdrawn: Withdrawn) {
    let why = withdrawn.why();
    tracing::info!(relay = relay.name, why, "relay dial abandoned");
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::pairing::{PrivateKey, PublicKey as Stored};
    use std::sync::{Mutex, mpsc};

    /// No jitter, a first delay of 1 second.
    const STEADY: Backoff = Backoff {
        initial_ms: 1000,
        cap_ms: 8000,
        jitter_percent: 0,
    };

    pub(super) fn waiting(disconnected: bool, forgotten_by_relay: bool) -> Relay {
        Relay {
            name: "buildbox".to_owned(),
            address: "127.0.0.1:9".to_owned(),
            relay_public_key: Stored::new([3; 32]),
            public_key: Stored::new([4; 32]),
            private_key: PrivateKey::new([4; 32]),
            paired_at: 1,
            last_linked_at: None,
            disconnected,
            forgotten_by_relay,
            reconnects: 0,
            transport: None,
        }
    }

    /// The record of `waiting(false, false)` after `reconnects`
    /// reconnects.
    pub(super) fn reconnected(reconnects: u64) -> Relay {
        Relay {
            reconnects,
            ..waiting(false, false)
        }
    }

    /// The record of `waiting(false, false)` paired again with the hub
    /// monitor key byte `own`.
    fn paired_with(own: u8) -> Relay {
        Relay {
            public_key: Stored::new([own; 32]),
            private_key: PrivateKey::new([own; 32]),
            ..waiting(false, false)
        }
    }

    /// A relay's link, number 7, its reports going to the receiver
    /// given.
    pub(super) fn linking() -> (Linking, mpsc::Receiver<(u64, Heard)>, tempfile::TempDir) {
        let directory = tempfile::tempdir().unwrap();
        let (report, heard) = mpsc::channel();
        let clock: super::super::LinkClock = super::super::tests::Still::new();
        let linking = Linking {
            store: KeyStore::open(&directory.path().join("links")).unwrap(),
            snapshots: Arc::default(),
            seen: Cell::new(0),
            relay: PublicKey::from_bytes([3; 32]),
            keypair: Stored::new([4; 32]),
            greeting: Greeting::starting(1024),
            retry: STEADY,
            redial: Redial::new(STEADY),
            report,
            number: 7,
            stopping: Arc::default(),
            ending: Arc::default(),
            relayed: Arc::new(Relayed::new().unwrap()),
            connect: Arc::new(link_socket::dial_named),
            refused: Cell::new(None),
            reconnects: Cell::new(0),
            told: Cell::new(None),
            woke: Cell::default(),
            asked: Cell::default(),
            contradicted: Cell::default(),
            transports: Asking::nowhere(),
            path: RefCell::default(),
            skips: RefCell::default(),
            reached: RefCell::default(),
            base: clock.now(),
            clock,
            dials: Cell::new(0),
            failed: Cell::new(false),
        };
        (linking, heard, directory)
    }

    /// What `heard` was told since last asked, each as thread 7's.
    pub(super) fn told(heard: &mpsc::Receiver<(u64, Heard)>) -> Vec<Heard> {
        let ours = |(number, heard): (u64, Heard)| {
            assert_eq!(number, 7, "{heard:?}");
            heard
        };
        heard.try_iter().map(ours).collect()
    }

    /// A relay ended for good turns again at once while its record
    /// waits, or is gone from the snapshot, and rests otherwise.
    #[test]
    fn a_relay_ended_for_good_turns_again_only_for_its_record() {
        let (linking, _heard, _directory) = linking();
        let snapshot = |relays: &[Relay]| linking.snapshots.publish(relays.to_vec());
        snapshot(&[waiting(false, false)]);
        assert!(!linking.goes_on());
        snapshot(&[waiting(true, false)]);
        assert!(linking.goes_on());
        snapshot(&[waiting(false, true)]);
        assert!(linking.goes_on());
        snapshot(&[]);
        assert!(linking.goes_on());
    }

    /// M3 (#785, item 2): a new keypair starts the backoff afresh; the
    /// same keypair dialled again keeps counting.
    #[test]
    fn a_new_keypair_starts_the_backoff_afresh() {
        let (mut linking, _heard, _directory) = linking();
        let next = |linking: &mut Linking| {
            let wait = linking.redial.after(redial::LOST, Duration::ZERO, 0);
            wait.unwrap().as_secs()
        };
        assert_eq!([next(&mut linking), next(&mut linking)], [1, 2]);
        linking.paired_again(&paired_with(4));
        assert_eq!(next(&mut linking), 4, "the same keypair");
        linking.paired_again(&paired_with(5));
        assert_eq!(next(&mut linking), 1, "a new keypair");
        assert_eq!(linking.keypair, Stored::new([5; 32]));
        linking.paired_again(&paired_with(5));
        assert_eq!(next(&mut linking), 2);
    }

    /// A dial that tells `under_way` the address it dials and then
    /// reaches nothing until the test lets it go: no clock ends it.
    fn held_dial(under_way: mpsc::Sender<String>) -> (Connect, mpsc::Sender<()>) {
        let (let_go, held) = mpsc::channel::<()>();
        let held = Mutex::new(held);
        let connect = move |address: &str, _: Duration| {
            under_way.send(address.to_owned()).unwrap();
            let _ = held.lock().unwrap().recv();
            Err(io::Error::other("let go"))
        };
        (Arc::new(connect), let_go)
    }

    /// #762 (spec #705, M5 and M6): a monitor dialling a relay that does
    /// not answer abandons the dial once the snapshot disconnects the
    /// relay or says the relay forgot the home, and tells its monitor
    /// that it does not dial (#789) while the dial itself has not ended. It dials no more until the
    /// record says so. The links' clock stands still and the dial ends
    /// only when the test lets it, so nothing but the snapshot ends it.
    #[test]
    fn a_dial_under_way_is_abandoned_on_a_disconnect_and_a_mark() {
        let dialled = waiting(false, false);
        for record in [waiting(true, false), waiting(false, true)] {
            let (mut linking, heard, _directory) = linking();
            linking.snapshots.publish(vec![dialled.clone()]);
            let (under_way, dials) = mpsc::channel();
            let (connect, let_go) = held_dial(under_way);
            linking.connect = connect;
            let (relay, stopping) = (linking.relay, Arc::clone(&linking.stopping));
            let snapshots = Arc::clone(&linking.snapshots);
            let link = thread::spawn(move || linking.hold());
            crate::give_up::received("a dial under way", &dials);

            snapshots.publish(vec![record]);
            let (_, told) = crate::give_up::received("the dial was left", &heard);
            assert_eq!(told, Heard::Reported(relay, Report::NotDialling));
            stopping.store(true, Ordering::Relaxed);
            link.join().unwrap();
            assert!(dials.try_recv().is_err(), "dialled again");
            assert!(heard.try_recv().is_err(), "told more");
            let_go.send(()).unwrap();
        }
    }

    /// #785, item 1: a dial under way is abandoned once its record is
    /// gone from the snapshot, and the monitor is told nothing. The
    /// thread does not end on its own reading: with its record back, it
    /// dials again. Told to end, it ends, still telling nothing, while
    /// the abandoned dial has not ended.
    #[test]
    fn a_thread_whose_record_is_gone_tells_nothing_and_waits_to_be_told_to_end() {
        let (mut linking, heard, _directory) = linking();
        let dialled = waiting(false, false);
        linking.snapshots.publish(vec![dialled.clone()]);
        let (under_way, dials) = mpsc::channel();
        let (connect, let_go) = held_dial(under_way);
        linking.connect = connect;
        let (snapshots, ending) = (Arc::clone(&linking.snapshots), Arc::clone(&linking.ending));
        let (dispatch, log) = crate::tests::shared_log();
        let link = thread::spawn(move || {
            tracing::dispatcher::with_default(&dispatch, || linking.hold());
        });
        crate::give_up::received("a dial under way", &dials);

        snapshots.publish(Vec::new());
        let abandoned =
            crate::give_up::poll_for(|| log().contains("relay dial abandoned").then_some(()));
        assert!(abandoned.is_some(), "{}", log());
        assert!(log().contains("why=\"forgotten\""), "{}", log());
        snapshots.publish(vec![dialled]);
        crate::give_up::received("dialled again", &dials);
        snapshots.publish(Vec::new());
        ending.store(true, Ordering::Relaxed);
        link.join().unwrap();
        assert!(heard.try_recv().is_err(), "told something");
        drop(let_go);
    }

    /// M3: a dial under way with a pairing the home has since replaced
    /// is abandoned, and the relay is dialled at once with the new one;
    /// and a stopping monitor abandons its dial.
    #[test]
    fn a_dial_under_way_gives_way_to_a_new_pairing_and_to_a_stop() {
        let (mut linking, heard, _directory) = linking();
        linking.snapshots.publish(vec![waiting(false, false)]);
        let (under_way, dials) = mpsc::channel();
        let (connect, let_go) = held_dial(under_way);
        linking.connect = connect;
        let stopping = Arc::clone(&linking.stopping);
        let snapshots = Arc::clone(&linking.snapshots);
        let link = thread::spawn(move || linking.hold());
        crate::give_up::received("a dial under way", &dials);

        snapshots.publish(vec![paired_with(5)]);
        crate::give_up::received("a dial at once", &dials);
        assert!(heard.try_recv().is_err(), "nothing ended");

        stopping.store(true, Ordering::Relaxed);
        link.join().unwrap();
        assert!(heard.try_recv().is_err(), "nothing ended");
        drop(let_go);
    }

    /// #790 (#776, item 7): a dial under way to a relay's old address is
    /// abandoned once the snapshot gives it another, which is dialled at
    /// once; the monitor is told nothing, as the dial goes on under way,
    /// and the log says why. The links' clock stands still and the dial
    /// ends only when the test lets it, so nothing but the snapshot ends
    /// it.
    #[test]
    fn a_dial_under_way_gives_way_to_an_address_edit() {
        let (mut linking, heard, _directory) = linking();
        linking.snapshots.publish(vec![waiting(false, false)]);
        let (under_way, dials) = mpsc::channel();
        let (connect, let_go) = held_dial(under_way);
        linking.connect = connect;
        let (snapshots, stopping) = (
            Arc::clone(&linking.snapshots),
            Arc::clone(&linking.stopping),
        );
        let (dispatch, log) = crate::tests::shared_log();
        let link = thread::spawn(move || {
            tracing::dispatcher::with_default(&dispatch, || linking.hold());
        });
        let first = crate::give_up::received("a dial under way", &dials);
        assert_eq!(first, "127.0.0.1:9");

        let moved = Relay {
            address: "127.0.0.1:10".to_owned(),
            ..waiting(false, false)
        };
        snapshots.publish(vec![moved]);
        let second = crate::give_up::received("a dial at once", &dials);
        assert_eq!(second, "127.0.0.1:10");
        assert!(log().contains("relay dial abandoned"), "{}", log());
        assert!(log().contains("why=\"address edited\""), "{}", log());
        stopping.store(true, Ordering::Relaxed);
        link.join().unwrap();
        assert!(heard.try_recv().is_err(), "told something");
        drop(let_go);
    }

    /// #776, item 3: a reconnect stored while the relay was dialled, or
    /// linked, is used up by that dial or link: the wait after it is not
    /// cut short by it.
    #[test]
    fn a_reconnect_stored_while_dialling_or_linked_is_used_up() {
        let (mut linking, heard, _directory) = linking();
        let dialled = Relay {
            address: "no port".to_owned(),
            ..reconnected(1)
        };
        let said = turned_with(&mut linking, &heard, &dialled);
        assert!(matches!(said[..], [Heard::Down { .. }]), "{said:?}");
        linking.stopping.store(false, Ordering::Relaxed);
        assert!(!linking.rested(None, &dialled), "the reconnect was used up");
    }

    /// What one turn of `linking` told its monitor, for a record that
    /// is dialled: the dial reaches nothing.
    fn turned(linking: &mut Linking, heard: &mpsc::Receiver<(u64, Heard)>) -> Vec<Heard> {
        let dialled = Relay {
            address: "no port".to_owned(),
            ..waiting(false, false)
        };
        turned_with(linking, heard, &dialled)
    }

    /// What one turn of `linking` told its monitor for `dialled`, which
    /// the snapshot holds, up to and including how its dial went, which
    /// it waits for. Only then does the monitor stop, ending the wait
    /// after the dial: a monitor that stops while the dial is under way
    /// abandons it and tells nothing (#990).
    fn turned_with(
        linking: &mut Linking,
        heard: &mpsc::Receiver<(u64, Heard)>,
        dialled: &Relay,
    ) -> Vec<Heard> {
        linking.snapshots.publish(vec![dialled.clone()]);
        let stopping = Arc::clone(&linking.stopping);
        thread::scope(|scope| {
            scope.spawn(|| linking.turn(dialled));
            let said = told_until_down(heard);
            stopping.store(true, Ordering::Relaxed);
            said
        })
    }

    /// What `heard` is told, each as thread 7's, up to and including the
    /// first `Heard::Down`, which it waits for with no limit of time.
    fn told_until_down(heard: &mpsc::Receiver<(u64, Heard)>) -> Vec<Heard> {
        let mut said = Vec::new();
        while !matches!(said.last(), Some(Heard::Down { .. })) {
            let (number, one) = heard.recv().expect("told how it went");
            assert_eq!(number, 7, "{one:?}");
            said.push(one);
        }
        said
    }

    /// #733: a link that leaves a wait for a reconnect or for a new
    /// pairing tells the monitor that it dials, though the store's
    /// watcher saw no change: a disconnect and a reconnect both stored
    /// between two of its looks. A link that waited for nothing tells
    /// only how its dial went.
    #[test]
    fn a_link_that_leaves_its_wait_tells_that_it_dials() {
        let (mut linking, heard, _directory) = linking();
        linking.waiting_for();
        assert_eq!(
            told(&heard),
            [Heard::Reported(linking.relay, Report::NotDialling)]
        );
        let said = turned(&mut linking, &heard);
        assert_eq!(
            said.first(),
            Some(&Heard::Reported(linking.relay, Report::Dialling))
        );
        assert!(
            matches!(
                said[1..],
                [Heard::Down {
                    ending: redial::LOST,
                    next: Some(_),
                    ..
                }]
            ),
            "then how the dial went: {said:?}"
        );

        let (mut plain, heard, _directory) = self::linking();
        let said = turned(&mut plain, &heard);
        assert!(matches!(said[..], [Heard::Down { .. }]), "{said:?}");
        assert_eq!(told(&heard), [], "told more");
    }

    /// #817: a dial the store withdraws because the record waits, for a
    /// reconnect or for a new pairing, tells the monitor at once that it
    /// does not dial. A reconnect stored before the thread's next turn
    /// reads the record then leaves that wait, and the next dial is told
    /// as dialling, so nothing shows the link as it last was.
    #[test]
    fn a_dial_withdrawn_for_a_wait_is_told_before_the_next_turn() {
        let dialled = waiting(false, false);
        for record in [waiting(true, false), waiting(false, true)] {
            let (mut linking, heard, _directory) = linking();
            let (under_way, _dials) = mpsc::channel();
            let (connect, let_go) = held_dial(under_way);
            linking.connect = connect;
            linking.snapshots.publish(vec![record]);
            linking.turn(&dialled);
            assert_eq!(
                told(&heard),
                [Heard::Reported(linking.relay, Report::NotDialling)]
            );
            linking.connect = Arc::new(link_socket::dial_named);
            let said = turned(&mut linking, &heard);
            assert_eq!(
                said.first(),
                Some(&Heard::Reported(linking.relay, Report::Dialling))
            );
            drop(let_go);
        }
    }
}
