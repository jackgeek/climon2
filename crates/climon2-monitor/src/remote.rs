//! The hub monitor's links to the relays it remembers (#502; spec #488,
//! ADR 0011): one thread per relay that is not disconnected dials it,
//! holds the link and hands what the relay advertises to the monitor,
//! which applies it on its own thread. A link that ends is dialled again
//! after `monitor.limits.retry.initial_ms`; the redial backoff and its
//! reset come with #504. A relay that refuses the link as incompatible,
//! sharing no link revision, is dialled again at the slow pace, once a
//! minute varied by `retry.jitter_percent` (K8, #508). Each dial
//! reads the relay's record afresh, so a changed address is dialled and a
//! relay that was forgotten or disconnected is not. Each relay's link also
//! carries the session streams the client supervisor opens to its sessions
//! (#503, `relayed.rs`). The bytes are the link code's (`climon2-link`).
//!
//! A monitor whose home has no `links/` folder remembers no relay and
//! creates none.
use crate::{relayed::Relays, supervisor::backoff};
use climon2_core::{config::Backoff, layout::HomeLayout, pairing::Relay};
use climon2_link::{Advertisement, PublicKey};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    time::Duration,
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
    /// The relay refused the link: it shares no link revision with this
    /// monitor. Heard once each time it starts refusing.
    Incompatible(PublicKey),
}

/// How long the hub monitor waits, before jitter, to dial again a relay
/// that refused its link as incompatible: a release constant (K8).
const SLOW_PACE_MS: u32 = 60_000;

/// How the hub monitor links: the ceiling its Hello states, how long it
/// waits before dialling a relay again, and how much the slow pace varies.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) struct Dialling {
    pub(crate) largest_record: u32,
    pub(crate) redial: Duration,
    pub(crate) jitter_percent: u32,
}

#[cfg_attr(not(unix), allow(dead_code))]
impl Dialling {
    /// How long to wait before the next dial of a relay, by `random`, a
    /// uniformly random value: the slow pace when it refused the link as
    /// `incompatible`, 60 seconds varied either way by the jitter and
    /// never growing, otherwise the ordinary wait.
    fn wait(&self, incompatible: bool, random: u64) -> Duration {
        let slow = Backoff {
            initial_ms: SLOW_PACE_MS,
            cap_ms: u32::MAX,
            jitter_percent: self.jitter_percent,
        };
        [self.redial, backoff::delay(slow, 0, random)][usize::from(incompatible)]
    }
}

/// The links to every remembered relay, held until [`Remote::stop`].
pub(crate) struct Remote {
    heard: Receiver<Heard>,
    /// Every remembered relay's key and the name the user knows it by.
    relays: Vec<(PublicKey, String)>,
    /// The session streams of each relay that is dialled.
    streams: Relays,
    stopping: Arc<AtomicBool>,
}

impl Remote {
    /// Starts a link to each relay remembered in `home` that is not
    /// disconnected, each logging to `dispatch`. A store that cannot be
    /// read is an error.
    pub(crate) fn start(
        home: &HomeLayout,
        dialling: Dialling,
        dispatch: &tracing::Dispatch,
    ) -> io::Result<Self> {
        let remembered = remembered(home)?;
        let (report, heard) = mpsc::channel();
        let stopping = Arc::new(AtomicBool::new(false));
        let relays = remembered.iter().map(named).collect();
        #[cfg(unix)]
        let streams = hold::all(home, &remembered, (dialling, dispatch), &report, &stopping)?;
        #[cfg(not(unix))]
        let streams = {
            let _ = (dialling, dispatch, report);
            std::collections::BTreeMap::new()
        };
        Ok(Self {
            heard,
            relays,
            streams: Relays::new(streams),
            stopping,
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
    fn drop(&mut self) {
        self.stop();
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
        Carrier, Hello, HubClose, HubEnd, Link, Next, Opening, PublicKey, Randomness, RelayRecord,
        Revisions, StaticKey, Time, display_name, drive,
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

    /// Holds the link of each of `remembered` that is not disconnected,
    /// each on a thread of its own that logs to the dispatch `dialling`
    /// names; their session streams, by relay.
    pub(super) fn all(
        home: &HomeLayout,
        remembered: &[Relay],
        dialling: (Dialling, &tracing::Dispatch),
        report: &Sender<Heard>,
        stopping: &Arc<AtomicBool>,
    ) -> io::Result<BTreeMap<PublicKey, Arc<Relayed>>> {
        let mut streams = BTreeMap::new();
        for relay in remembered.iter().filter(|relay| !relay.disconnected) {
            let relayed = Arc::new(Relayed::new()?);
            start(home, relay, dialling, report, stopping, &relayed)?;
            streams.insert(super::named(relay).0, relayed);
        }
        Ok(streams)
    }

    /// Holds `relay`'s link on a thread of its own, reporting on `report`
    /// until `stopping`.
    fn start(
        home: &HomeLayout,
        relay: &Relay,
        (dialling, dispatch): (Dialling, &tracing::Dispatch),
        report: &Sender<Heard>,
        stopping: &Arc<AtomicBool>,
        relayed: &Arc<Relayed>,
    ) -> io::Result<()> {
        let dispatch = dispatch.clone();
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
            .spawn(move || tracing::dispatcher::with_default(&dispatch, || held.hold()))?;
        Ok(())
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
        /// while the relay is still remembered and not disconnected.
        fn hold(&self) {
            let mut refused = None;
            while !self.stopping() {
                let Some(relay) = self.current() else {
                    return;
                };
                let ended = self.link(&relay);
                let incompatible = self.judge(&relay, ended, &mut refused);
                self.rest(self.dialling.wait(incompatible, super::backoff::random()));
            }
        }

        /// How a link connection to `relay` ended: whether the relay
        /// refused it as incompatible. One that starts refusing, or
        /// refuses with another list than it `refused` with last, is
        /// logged with both lists and the machine to upgrade, and heard by
        /// the monitor: a change of link state, not every dial.
        fn judge(
            &self,
            relay: &Relay,
            ended: io::Result<Option<Revisions>>,
            refused: &mut Option<Revisions>,
        ) -> bool {
            let theirs = ended
                // Every failed dial ends here, so it is not a change of
                // link state for the log (R, spec #488 story 112).
                .inspect_err(
                    |error| tracing::debug!(%error, relay = relay.name, "relay link ended"),
                )
                .unwrap_or_default();
            if let Some(revisions) = theirs
                .as_ref()
                .filter(|theirs| Some(*theirs) != refused.as_ref())
            {
                let why = crate::links::incompatible(&Revisions::published(), revisions);
                tracing::warn!(relay = relay.name, "relay link refused: {why}");
                let _ = self.report.send(Heard::Incompatible(self.relay));
            }
            let incompatible = theirs.is_some();
            *refused = theirs;
            incompatible
        }

        fn stopping(&self) -> bool {
            self.stopping.load(Ordering::Relaxed)
        }

        /// The relay's record as the store holds it now, while it is
        /// remembered and not disconnected.
        fn current(&self) -> Option<Relay> {
            let relays = pairing::load_relays(&self.store)
                .inspect_err(|error| tracing::warn!(%error, "relay store unreadable"))
                .ok()?;
            let key = |relay: &&Relay| relay.relay_public_key.as_bytes() == self.relay.as_bytes();
            let relay = relays.records().iter().find(key)?;
            (!relay.disconnected).then(|| relay.clone())
        }

        /// One link connection to `relay`, driven until it ends: the
        /// relay's link revisions when it refused the link as
        /// incompatible.
        fn link(&self, relay: &Relay) -> io::Result<Option<Revisions>> {
            let stream = link_socket::dial_named(&relay.address, CONNECT_WAIT)?;
            let own = StaticKey::from_private(*relay.private_key.expose());
            let name = display_name(&host_name::get().unwrap_or_default());
            let largest = self.dialling.largest_record;
            let hello = Hello::new(env!("CARGO_PKG_VERSION"), &name, largest)
                .expect("this release's Hello is valid");
            let mut end = HubEnd::dialling(Revisions::published(), own, self.relay, hello);
            let mut linked = None;
            let between = |end: &mut HubEnd| Ok(self.between(end, &relay.name, &mut linked));
            let driven = drive(&mut end, &mut Wire(stream), &mut System, between);
            if let Some(connection) = linked {
                self.relayed.lost(connection);
            }
            driven.map(|()| match end.opening() {
                Opening::Incompatible { theirs } => Some(theirs.clone()),
                _ => None,
            })
        }

        /// Between two steps of the link: its establishment and what the
        /// relay advertised go to the monitor, the session streams' records
        /// both ways, and a stopping monitor closes it.
        fn between(&self, end: &mut HubEnd, name: &str, linked: &mut Option<u64>) -> Next {
            let sent = self.heard(end, name, linked);
            if !self.stopping() {
                return [Next::Wait, Next::Step][usize::from(sent)];
            }
            match end.close(HubClose::Stopped) {
                Ok(()) => Next::Step,
                Err(_) => Next::Stop,
            }
        }

        /// The link's establishment, once, and what the relay advertised
        /// since the last step go to the monitor; what the relay sent on
        /// session streams goes to them, and what they have to send goes
        /// out. Whether anything was given to send.
        fn heard(&self, end: &mut HubEnd, name: &str, linked: &mut Option<u64>) -> bool {
            self.established(end, name, linked);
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

        /// The link to the relay the user calls `name` is established,
        /// once: the monitor hears of it, and the log records it with the
        /// release the relay stated, as hostile text (V14, R16).
        fn established(&self, end: &HubEnd, name: &str, linked: &mut Option<u64>) {
            let (None, Link::Established(peer)) = (*linked, end.link()) else {
                return;
            };
            *linked = Some(self.relayed.linked());
            let release = display_name(peer.hello.release());
            tracing::info!(relay = name, release, "relay linked");
            let _ = self.report.send(Heard::Linked(self.relay));
        }

        /// What the relay sent goes to the monitor, or to its stream.
        fn record(&self, connection: u64, record: RelayRecord) {
            match record {
                RelayRecord::Advertisement(advertisement) => {
                    self.relayed.advertised(&advertisement);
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

        /// Waits `wait` before the next dial, or until the monitor stops.
        fn rest(&self, wait: Duration) {
            let until = Instant::now() + wait;
            while !self.stopping() {
                let Some(left) = until.checked_duration_since(Instant::now()) else {
                    return;
                };
                thread::sleep(left.min(TICK));
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// K8 and REV-02 (pure supplement): a relay that refused its link as
    /// incompatible is dialled again at the slow pace, 60 seconds varied
    /// either way by `retry.jitter_percent` and never growing past it;
    /// any other ending waits the ordinary redial.
    #[test]
    fn an_incompatible_relay_waits_the_slow_pace() {
        let dialling = Dialling {
            largest_record: 4_096,
            redial: Duration::from_millis(200),
            jitter_percent: 20,
        };
        let millis = |incompatible, random| dialling.wait(incompatible, random).as_millis();
        assert_eq!(millis(false, 7), 200);
        assert_eq!(millis(true, 0), 48_000);
        assert_eq!(millis(true, 12_000), 60_000);
        assert_eq!(millis(true, 24_000), 72_000);
        let steady = Dialling {
            jitter_percent: 0,
            ..dialling
        };
        assert_eq!(steady.wait(true, 5).as_millis(), 60_000);
    }
}
