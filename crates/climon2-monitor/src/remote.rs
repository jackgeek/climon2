//! The hub monitor's links to the relays it remembers (#502; spec #488,
//! ADR 0011): one thread per remembered relay dials it, holds the link and
//! hands what the relay advertises to the monitor, which applies it on its
//! own thread. A link that ends is dialled again after
//! `monitor.limits.retry.initial_ms`; the redial backoff, its reset and the
//! slower redial against a refusing relay come with #504. Each dial reads
//! the relay's record afresh, so a changed address is dialled and a relay
//! that was forgotten is not. A relay its user disconnected is not dialled
//! until its user reconnects it, across monitor restarts (U17, ST10); the
//! record says so, and the thread watches it, closing a live link as "hub
//! monitor disconnected" and dialling at once on reconnect (#506). How each
//! link ended, with the reason either end gave, goes to the monitor log.
//! Each relay's link also carries the session streams the client
//! supervisor opens to its sessions (#503, `relayed.rs`). The bytes are the
//! link code's (`climon2-link`).
//!
//! A monitor whose home has no `links/` folder remembers no relay and
//! creates none.
use crate::relayed::Relays;
use climon2_core::{layout::HomeLayout, pairing::Relay};
use climon2_link::{Advertisement, PublicKey};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

/// What a relay's link tells the monitor. Only macOS and Linux hold links.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) enum Heard {
    /// A link connection to the relay is established: it starts with
    /// nothing held, so whatever the previous one advertised is gone.
    Linked(PublicKey),
    /// The relay advertised something on the link.
    Advertised(PublicKey, Advertisement),
}

/// How the hub monitor links: the ceiling its Hello states, how long it
/// waits before dialling a relay again, and the monitor log each link's
/// thread writes to.
#[derive(Clone, Debug)]
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) struct Dialling {
    pub(crate) largest_record: u32,
    pub(crate) redial: Duration,
    pub(crate) log: tracing::Dispatch,
}

/// The links to every remembered relay, held until [`Remote::stop`].
pub(crate) struct Remote {
    heard: Receiver<Heard>,
    /// Every remembered relay's key and the name the user knows it by.
    relays: Vec<(PublicKey, String)>,
    /// The session streams of each relay that is dialled.
    streams: Relays,
    stopping: Arc<AtomicBool>,
    /// Each relay's link thread.
    threads: Vec<thread::JoinHandle<()>>,
}

/// How long a dropped [`Remote`] waits for its links to close, so their
/// Close goes out before the monitor's process ends.
const CLOSING: Duration = Duration::from_secs(2);

impl Remote {
    /// Starts holding the link of each relay remembered in `home`, dialling
    /// each one not disconnected. A store that cannot be read is an error.
    pub(crate) fn start(home: &HomeLayout, dialling: Dialling) -> io::Result<Self> {
        let remembered = remembered(home)?;
        let (report, heard) = mpsc::channel();
        let stopping = Arc::new(AtomicBool::new(false));
        let relays = remembered.iter().map(named).collect();
        #[cfg(unix)]
        let (streams, threads) = hold::all(home, &remembered, dialling, &report, &stopping)?;
        #[cfg(not(unix))]
        let (streams, threads) = {
            let _ = (dialling, report);
            (std::collections::BTreeMap::new(), Vec::new())
        };
        Ok(Self {
            heard,
            relays,
            streams: Relays::new(streams),
            stopping,
            threads,
        })
    }

    /// Every remembered relay, by key, with its name.
    pub(crate) fn relays(&self) -> &[(PublicKey, String)] {
        &self.relays
    }

    /// The session streams of every relay that is dialled, for the client
    /// supervisor to open.
    pub(crate) fn streams(&self) -> Relays {
        self.streams.clone()
    }

    /// What the links heard since the last call.
    pub(crate) fn heard(&self) -> Vec<Heard> {
        self.heard.try_iter().collect()
    }

    /// Every link closes as "hub monitor stopped", and none is dialled
    /// again.
    pub(crate) fn stop(&self) {
        self.stopping.store(true, Ordering::Relaxed);
    }
}

impl Drop for Remote {
    /// Every link closes as "hub monitor stopped": each thread is given
    /// [`CLOSING`] to send its Close, and one still dialling is left.
    fn drop(&mut self) {
        self.stop();
        let deadline = Instant::now() + CLOSING;
        while Instant::now() < deadline && self.threads.iter().any(|link| !link.is_finished()) {
            thread::sleep(Duration::from_millis(10));
        }
    }
}

/// The relays `home` remembers; none without a `links/` folder.
#[cfg(unix)]
fn remembered(home: &HomeLayout) -> io::Result<Vec<Relay>> {
    if !home.links().exists() {
        return Ok(Vec::new());
    }
    let store = climon2_platform::key_storage::KeyStore::open(&home.links())?;
    let relays = climon2_core::pairing::load_relays(&store)?;
    Ok(relays.records().to_vec())
}

/// Monitor links are for macOS and Linux only (spec #488, Out of scope).
#[cfg(not(unix))]
fn remembered(_: &HomeLayout) -> io::Result<Vec<Relay>> {
    Ok(Vec::new())
}

/// A relay's key and name, as the machine column shows it.
fn named(relay: &Relay) -> (PublicKey, String) {
    let key = PublicKey::from_bytes(*relay.relay_public_key.as_bytes());
    (key, relay.name.clone())
}

#[cfg(unix)]
mod hold {
    //! One relay's link, held on a thread of its own.
    use super::{Dialling, Heard};
    use crate::relayed::Relayed;
    use climon2_core::{
        layout::HomeLayout,
        pairing::{self, Relay},
    };
    use climon2_link::{
        Carrier, Ended, Hello, HubClose, HubEnd, HubLink, Link, Next, PublicKey, Randomness,
        RelayRecord, Revisions, StaticKey, Time, display_name, drive,
    };
    use climon2_platform::{
        clock, host_name,
        key_storage::KeyStore,
        link_socket::{self, LinkStream},
        randomness,
    };
    use std::{
        collections::BTreeMap,
        io,
        sync::{
            Arc,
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
    /// How often the relay's record is read again while it is linked or
    /// disconnected, so its user's disconnect and reconnect act at once.
    const WATCH: Duration = Duration::from_millis(200);

    /// Every relay's session streams, by its key.
    type Streams = BTreeMap<PublicKey, Arc<Relayed>>;

    /// Holds the link of each of `remembered`, each on a thread of its
    /// own; their session streams, by relay, and the threads.
    pub(super) fn all(
        home: &HomeLayout,
        remembered: &[Relay],
        dialling: Dialling,
        report: &Sender<Heard>,
        stopping: &Arc<AtomicBool>,
    ) -> io::Result<(Streams, Vec<thread::JoinHandle<()>>)> {
        let mut streams = BTreeMap::new();
        let mut threads = Vec::new();
        for relay in remembered {
            let relayed = Arc::new(Relayed::new()?);
            let dialling = dialling.clone();
            threads.push(start(home, relay, dialling, report, stopping, &relayed)?);
            streams.insert(super::named(relay).0, relayed);
        }
        Ok((streams, threads))
    }

    /// Holds `relay`'s link on a thread of its own, reporting on `report`
    /// until `stopping`.
    fn start(
        home: &HomeLayout,
        relay: &Relay,
        dialling: Dialling,
        report: &Sender<Heard>,
        stopping: &Arc<AtomicBool>,
        relayed: &Arc<Relayed>,
    ) -> io::Result<thread::JoinHandle<()>> {
        let held = Held {
            store: KeyStore::open(&home.links())?,
            relay: PublicKey::from_bytes(*relay.relay_public_key.as_bytes()),
            dialling,
            report: report.clone(),
            stopping: Arc::clone(stopping),
            relayed: Arc::clone(relayed),
        };
        thread::Builder::new()
            .name("relay link".into())
            .spawn(move || {
                let log = held.dialling.log.clone();
                tracing::dispatcher::with_default(&log, || held.hold());
            })
    }

    /// One relay's link and what it needs.
    struct Held {
        store: KeyStore,
        relay: PublicKey,
        dialling: Dialling,
        report: Sender<Heard>,
        stopping: Arc<AtomicBool>,
        /// Its session streams.
        relayed: Arc<Relayed>,
    }

    impl Held {
        /// Dials and holds the link, then dials again after the wait,
        /// while the relay is still remembered; while its user has it
        /// disconnected, waits for a reconnect.
        fn hold(&self) {
            while !self.stopping() {
                let Some(relay) = self.current() else {
                    return;
                };
                if relay.disconnected {
                    self.rest(WATCH);
                    continue;
                }
                if let Err(error) = self.link(&relay) {
                    tracing::info!(%error, relay = relay.name, "relay link failed");
                }
                self.rest(self.dialling.redial);
            }
        }

        fn stopping(&self) -> bool {
            self.stopping.load(Ordering::Relaxed)
        }

        /// The relay's record as the store holds it now, while it is
        /// remembered.
        fn current(&self) -> Option<Relay> {
            let relays = pairing::load_relays(&self.store)
                .inspect_err(|error| tracing::warn!(%error, "relay store unreadable"))
                .ok()?;
            let key = |relay: &&Relay| relay.relay_public_key.as_bytes() == self.relay.as_bytes();
            relays.records().iter().find(key).cloned()
        }

        /// One link connection to `relay`, driven until it ends.
        fn link(&self, relay: &Relay) -> io::Result<()> {
            let stream = link_socket::dial_named(&relay.address, CONNECT_WAIT)?;
            let own = StaticKey::from_private(*relay.private_key.expose());
            let name = display_name(&host_name::get().unwrap_or_default());
            let largest = self.dialling.largest_record;
            let hello = Hello::new(env!("CARGO_PKG_VERSION"), &name, largest)
                .expect("this release's Hello is valid");
            let mut end = HubEnd::dialling(Revisions::published(), own, self.relay, hello);
            let mut linked = None;
            let mut watched = Instant::now();
            let between = |end: &mut HubEnd| Ok(self.between(end, &mut linked, &mut watched));
            let driven = drive(&mut end, &mut Wire(stream), &mut System, between);
            if let Some(connection) = linked {
                self.relayed.lost(connection);
            }
            tracing::info!(relay = relay.name, ended = %ending(end.link()), "relay link ended");
            driven
        }

        /// Between two steps of the link: its establishment and what the
        /// relay advertised go to the monitor, the session streams' records
        /// both ways, and a stopping monitor, or the user's disconnect,
        /// closes it.
        fn between(
            &self,
            end: &mut HubEnd,
            linked: &mut Option<u64>,
            watched: &mut Instant,
        ) -> Next {
            let sent = self.heard(end, linked);
            let Some(reason) = self.closing(watched) else {
                return [Next::Wait, Next::Step][usize::from(sent)];
            };
            match end.close(reason) {
                Ok(()) => Next::Step,
                Err(_) => Next::Stop,
            }
        }

        /// Why the link must close now, if it must: the monitor is
        /// stopping, or, read again once [`WATCH`] has passed since
        /// `watched`, the relay's record says its user disconnected it.
        fn closing(&self, watched: &mut Instant) -> Option<HubClose> {
            if self.stopping() {
                return Some(HubClose::Stopped);
            }
            if watched.elapsed() < WATCH {
                return None;
            }
            *watched = Instant::now();
            let disconnected = self.current().is_some_and(|relay| relay.disconnected);
            disconnected.then_some(HubClose::Disconnected)
        }

        /// The link's establishment, once, and what the relay advertised
        /// since the last step go to the monitor; what the relay sent on
        /// session streams goes to them, and what they have to send goes
        /// out. Whether anything was given to send.
        fn heard(&self, end: &mut HubEnd, linked: &mut Option<u64>) -> bool {
            if linked.is_none() && matches!(end.link(), Link::Established(_)) {
                *linked = Some(self.relayed.linked());
                let _ = self.report.send(Heard::Linked(self.relay));
            }
            let Some(connection) = *linked else {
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

        /// What the relay sent goes to the monitor, or to its stream.
        fn record(&self, connection: u64, record: RelayRecord) {
            match record {
                RelayRecord::Advertisement(advertisement) => {
                    let advertised = Heard::Advertised(self.relay, advertisement);
                    let _ = self.report.send(advertised);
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

        /// Waits `wait`, or until the monitor stops.
        fn rest(&self, wait: Duration) {
            let until = Instant::now() + wait;
            while !self.stopping() && Instant::now() < until {
                thread::sleep(TICK);
            }
        }
    }

    /// How a link ended, as the monitor log says: the reason either end
    /// gave, "link lost" for an established link that ended without one,
    /// and "no link" for a connection that never linked.
    pub(super) fn ending(link: &HubLink) -> String {
        match link {
            Link::Ended(Ended::Left(reason)) => reason.to_string(),
            Link::Ended(Ended::Closed(reason)) => reason.to_string(),
            Link::Ended(Ended::Lost) => "link lost".to_owned(),
            _ => "no link".to_owned(),
        }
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
            self.0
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
}
