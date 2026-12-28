//! The link peer stand-in (spec #488; acceptance, Evidence policy): a
//! test-only relay that speaks the monitor link's bytes itself, over
//! loopback, exact or with one deliberate defect. It is built from the link
//! code's own relay end, so an exact stand-in is an honest relay with no
//! terminal, no store and no sessions.

use crate::peer_timing::Started;
use climon2_link::{
    Advertisement, Carrier, Hello, Introduction, Invitation, Invitations, Link, Next, PublicKey,
    Randomness, RelayClose, RelayEnd, RelayRecord, Revisions, StaticKey, Time, drive,
};
use climon2_platform::link_socket::LinkStream;
use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
    io,
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

/// The one thing a stand-in relay gets wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Defect {
    /// None: it pairs, then links, as an honest relay does.
    Exact,
    /// It pairs with its identity key, then answers the hub monitor's first
    /// pinned-key link with another key.
    LinksWithAnotherKey,
    /// It supports link revisions 2 and 3 only, so it shares none with
    /// this release and refuses the opening.
    SharesNoRevision,
}

/// The link revisions of a stand-in that shares none with this release.
pub fn unshared() -> Revisions {
    Revisions::new(&[2, 3]).unwrap()
}

/// A stand-in relay serving one pairing connection and the link connection
/// after it, or, advertising, every link connection until it finishes.
pub struct StandInRelay {
    address: SocketAddr,
    pin: String,
    identity: StaticKey,
    served: Option<JoinHandle<()>>,
    finishing: Arc<AtomicBool>,
    refusing: Arc<AtomicBool>,
    refused: Arc<AtomicUsize>,
    /// How many link connections a serving stand-in has taken.
    dials: Arc<AtomicUsize>,
    /// The clock its links run on.
    clock: LinkClock,
}

impl StandInRelay {
    pub fn start(defect: Defect) -> Self {
        let mut randomness = Seeded::fresh();
        let identity = key(&mut randomness);
        let introduction = Introduction::new(*identity.public().as_bytes(), "stand-in").unwrap();
        let invitations = Invitations::new(introduction);
        let clock = LinkClock::default();
        let pin = invitations.mint(MINTED, &mut randomness);
        climon2_test_term::blanket::pin(&pin.to_string());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let linking = match defect {
            Defect::Exact | Defect::SharesNoRevision => identity.clone(),
            Defect::LinksWithAnotherKey => key(&mut randomness),
        };
        let revisions = match defect {
            Defect::SharesNoRevision => unshared(),
            _ => Revisions::published(),
        };
        let served = {
            let clock = clock.clone();
            thread::spawn(move || {
                serve(
                    &listener,
                    (&invitations, revisions),
                    linking,
                    &clock,
                    &mut randomness,
                );
            })
        };
        Self {
            address,
            pin: pin.to_string(),
            identity,
            served: Some(served),
            finishing: Arc::new(AtomicBool::new(false)),
            refusing: Arc::new(AtomicBool::new(false)),
            refused: Arc::new(AtomicUsize::new(0)),
            dials: Arc::new(AtomicUsize::new(0)),
            clock,
        }
    }

    /// An exact stand-in that pairs once, then serves link connections from
    /// the hub monitor it paired with until it finishes, advertising
    /// `advertised` on each once it is established. Each link stays up
    /// until the hub monitor ends it.
    pub fn advertising(advertised: Vec<Advertisement>) -> Self {
        Self::advertising_as("0.0.0-stand-in", advertised)
    }

    /// [`StandInRelay::advertising`], stating `release` in each Hello.
    pub fn advertising_as(release: &str, advertised: Vec<Advertisement>) -> Self {
        Self::serving_as(release, None, move || {
            let mut unsaid = Some(advertised.clone());
            Box::new(move |end: &mut RelayEnd| advertise(end, &mut unsaid))
        })
    }

    /// An exact stand-in that pairs once and takes the first `taken` link
    /// connections after it, each with a script of its own from `script`,
    /// then refuses every later one with `reason`, as a relay on hold or
    /// busy with another hub monitor does.
    pub fn refusing_after(
        taken: usize,
        reason: RelayClose,
        script: impl Fn() -> Script + Send + 'static,
    ) -> Self {
        Self::serving_as("0.0.0-stand-in", Some((taken, reason)), script)
    }

    /// An exact stand-in that pairs once, then serves link connections from
    /// the hub monitor it paired with until it finishes, each with a script
    /// of its own from `script`: between two steps of the link, the script
    /// sees the relay's end and says what comes next. Each link stays up
    /// until the hub monitor ends it.
    pub fn serving(script: impl Fn() -> Script + Send + 'static) -> Self {
        Self::serving_as("0.0.0-stand-in", None, script)
    }

    /// [`StandInRelay::serving`], stating `release` in each Hello, and,
    /// given a `refusal` of how many links to take and why, refusing every
    /// link after those.
    fn serving_as(
        release: &str,
        refusal: Option<(usize, RelayClose)>,
        script: impl Fn() -> Script + Send + 'static,
    ) -> Self {
        let mut randomness = Seeded::fresh();
        let identity = key(&mut randomness);
        let introduction = Introduction::new(*identity.public().as_bytes(), "stand-in").unwrap();
        let invitations = Invitations::new(introduction);
        let pin = invitations.mint(MINTED, &mut randomness);
        climon2_test_term::blanket::pin(&pin.to_string());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let finishing = Arc::new(AtomicBool::new(false));
        let refusing = Arc::new(AtomicBool::new(false));
        let refused = Arc::new(AtomicUsize::new(0));
        let dials = Arc::new(AtomicUsize::new(0));
        let clock = LinkClock::default();
        let advertiser = Advertiser {
            listener,
            invitations,
            identity: identity.clone(),
            script: Box::new(script),
            release: release.to_owned(),
            refusal,
            clock: clock.clone(),
            finishing: Arc::clone(&finishing),
            refusing: Arc::clone(&refusing),
            refused: Arc::clone(&refused),
            dials: Arc::clone(&dials),
        };
        let served = thread::spawn(move || advertiser.serve(&mut randomness));
        Self {
            address,
            pin: pin.to_string(),
            identity,
            served: Some(served),
            finishing,
            refusing,
            refused,
            dials,
            clock,
        }
    }

    /// An advertising stand-in drops its link and from then on shares no
    /// link revision with this release: it refuses every dial in the
    /// opening, as a relay of another release would.
    pub fn refuse(&self) {
        self.refusing.store(true, Ordering::Relaxed);
    }

    /// How many dials an advertising stand-in has refused.
    pub fn refused(&self) -> usize {
        self.refused.load(Ordering::Relaxed)
    }

    /// How many link connections a serving stand-in has taken since it
    /// paired, its pairing's first link among them.
    pub fn dials(&self) -> usize {
        self.dials.load(Ordering::Relaxed)
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// The PIN of its one invitation.
    pub fn pin(&self) -> &str {
        &self.pin
    }

    /// The clock its links run on, which stands still until its test has
    /// it follow a hook clock's file.
    pub fn clock(&self) -> &LinkClock {
        &self.clock
    }

    /// The key it hands over when it pairs.
    pub fn identity(&self) -> PublicKey {
        self.identity.public()
    }

    /// Waits until it has served both connections, or the first alone when
    /// no pairing came of it; an advertising stand-in stops serving once
    /// its current connection ends.
    pub fn finish(mut self) {
        self.finishing.store(true, Ordering::Relaxed);
        // An advertising stand-in waiting for a dial takes this one, sees
        // it is finishing and stops; one that is not, or no longer listens,
        // never takes it.
        let _ = TcpStream::connect(self.address);
        self.served.take().unwrap().join().unwrap();
    }
}

/// What a serving stand-in does between two steps of one link.
pub type Script = Box<dyn FnMut(&mut RelayEnd) -> Next>;

/// What a serving stand-in serves.
struct Advertiser {
    listener: TcpListener,
    invitations: Invitations,
    identity: StaticKey,
    script: Box<dyn Fn() -> Script + Send>,
    release: String,
    /// How many links it takes before it refuses every later one, and
    /// what with, if it refuses any.
    refusal: Option<(usize, RelayClose)>,
    clock: LinkClock,
    finishing: Arc<AtomicBool>,
    refusing: Arc<AtomicBool>,
    refused: Arc<AtomicUsize>,
    dials: Arc<AtomicUsize>,
}

impl Advertiser {
    fn serve(&self, randomness: &mut Seeded) {
        let mut pairing = RelayEnd::new(Revisions::published(), self.invitations.clone());
        run(&mut pairing, &self.listener, &self.clock, randomness);
        let Invitation::Paired(hub) = self.invitations.invitation(MINTED) else {
            return;
        };
        let remembered = vec![PublicKey::from_bytes(*hub.key())];
        let mut linked = 0;
        loop {
            let accepted = self.listener.accept();
            if self.finishing.load(Ordering::Relaxed) {
                return;
            }
            let Ok((stream, _)) = accepted else {
                continue;
            };
            self.dials.fetch_add(1, Ordering::Relaxed);
            let refusing = self.refusing.load(Ordering::Relaxed);
            let revisions = [Revisions::published(), unshared()][usize::from(refusing)].clone();
            let hello = Hello::new(&self.release, "stand-in", 1_048_576).unwrap();
            let mut link = RelayEnd::new(revisions, self.invitations.clone()).linking(
                self.identity.clone(),
                remembered.clone(),
                hello,
            );
            let refused = self.refusal.filter(|&(taken, _)| linked >= taken);
            if let Some((_, reason)) = refused {
                link = link.admitting(move |_, _| Some(reason));
            }
            linked += 1;
            let mut wire = Wire {
                stream: stream.into(),
                clock: self.clock.clone(),
            };
            let mut script = (self.script)();
            // A link up when the stand-in starts refusing is dropped; a
            // connection it refuses runs until the opening closes it.
            let between = |end: &mut RelayEnd| {
                let dropped = !refusing && self.refusing.load(Ordering::Relaxed);
                Ok([script(end), Next::Stop][usize::from(dropped)])
            };
            drive(&mut link, &mut wire, randomness, between).unwrap();
            if refusing {
                self.refused.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

/// Once the link is established, sends what is still unsaid.
fn advertise(end: &mut RelayEnd, unsaid: &mut Option<Vec<Advertisement>>) -> Next {
    if !matches!(end.link(), Link::Established(_)) {
        return Next::Wait;
    }
    let Some(advertised) = unsaid.take() else {
        return Next::Wait;
    };
    for advertisement in advertised {
        end.send(&RelayRecord::Advertisement(advertisement))
            .unwrap();
    }
    Next::Step
}

fn serve(
    listener: &TcpListener,
    (invitations, revisions): (&Invitations, Revisions),
    linking: StaticKey,
    clock: &LinkClock,
    randomness: &mut Seeded,
) {
    let mut pairing = RelayEnd::new(revisions, invitations.clone());
    run(&mut pairing, listener, clock, randomness);
    let Invitation::Paired(hub) = invitations.invitation(MINTED) else {
        return;
    };
    let hello = Hello::new("0.0.0-stand-in", "stand-in", 1_048_576).unwrap();
    let remembered = vec![PublicKey::from_bytes(*hub.key())];
    let mut link = RelayEnd::new(Revisions::published(), invitations.clone())
        .linking(linking, remembered, hello);
    run(&mut link, listener, clock, randomness);
}

/// Serves one connection `listener` accepts as `end`, on `clock`, until the
/// link code is done with it.
pub fn run(end: &mut RelayEnd, listener: &TcpListener, clock: &LinkClock, randomness: &mut Seeded) {
    let (stream, _) = listener.accept().unwrap();
    let mut wire = Wire {
        stream: stream.into(),
        clock: clock.clone(),
    };
    drive(end, &mut wire, randomness, |_| Ok(Next::Wait)).unwrap();
}

pub(crate) fn key(randomness: &mut Seeded) -> StaticKey {
    let mut private = [0; 32];
    randomness.fill(&mut private);
    StaticKey::from_private(private)
}

/// A link's connection. It closes as a relay's does, its stream waiting a
/// moment for the hub monitor to end too, so that a Close that crosses the
/// hub monitor's keepalive is not lost to a reset.
pub(crate) struct Wire {
    pub(crate) stream: LinkStream,
    pub(crate) clock: LinkClock,
}

impl Carrier for Wire {
    fn now(&mut self) -> Time {
        self.clock.now()
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.stream.write_all(bytes)
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        self.stream.read(buffer, self.clock.look(wait))
    }
}

/// The moment on a [`LinkClock`] a stand-in mints its invitation at, and
/// reads its pairing's outcome at: the clock's start. A Live invitation
/// only expires and a Paired one stays so, so this moment tells how the
/// pairing ended as well as any later one.
pub const MINTED: Time = Time::since_start(Duration::ZERO);

/// A link peer's link clock (#1796, #1798). In a test build's run it reads
/// no real time: it stands still at its start until it follows the file of
/// a test's hook clock (`climon2_test_term::hook_clock::StillClock`), the
/// file a hub monitor's `CLIMON2_MONITOR_LINK_CLOCK` or a relay's
/// `CLIMON2_RELAY_CLOCK` names: from then on it reads what the test set
/// there, so the test moves the peer and the process it faces together. A
/// peer on a clock that stands still sends no keepalive and notices no
/// silence, so the process it faces must stand still too, or move with it.
///
/// Against a release archive ([`archive`]) the process it faces reads no
/// hook and keeps real time, so a new clock keeps real time as well, as
/// the real peer it plays would (owner, Q15): its keepalives keep the link
/// up past 15 s. A clock told to follow a file follows it in either run.
/// Every connection of one peer shares it.
#[derive(Clone, Debug)]
pub struct LinkClock(Arc<Mutex<Reading>>);

/// What a [`LinkClock`] reads: the file it follows, if it follows one; when
/// it started in real time, if it keeps real time; and the time it last
/// read.
#[derive(Debug, Default)]
struct Reading {
    file: Option<PathBuf>,
    started: Option<Started>,
    at: Duration,
}

/// Whether the tests run against a release archive, which
/// `CLIMON2_E2E_ARCHIVE` names: its processes read no hook clock.
pub fn archive() -> bool {
    std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some()
}

impl Default for LinkClock {
    /// A clock that keeps real time against a release archive, and that
    /// otherwise stands still at its start.
    fn default() -> Self {
        if archive() {
            Self::real()
        } else {
            Self::still()
        }
    }
}

/// The hook variable that names a test build's relay its clock's file.
const RELAY_CLOCK: &str = "CLIMON2_RELAY_CLOCK";

/// The longest a peer's wait for bytes lasts before it reads its clock
/// again, so that a time its test sets is acted on at once.
const LOOK: Duration = Duration::from_millis(20);

impl LinkClock {
    /// A clock that stands still at its start until it follows a file.
    pub fn still() -> Self {
        Self(Arc::default())
    }

    /// A clock that keeps real time from now until it follows a file, as
    /// the real peer a stand-in plays against a release archive does.
    pub fn real() -> Self {
        let reading = Reading {
            started: Some(Started::now()),
            ..Reading::default()
        };
        Self(Arc::new(Mutex::new(reading)))
    }

    /// The clock of a stand-in hub monitor that faces a packaged relay
    /// started with `env`: it follows the still clock the relay reads, and
    /// against a release archive, whose relay reads none, it keeps real
    /// time as the relay does. Every stand-in hub monitor takes its clock
    /// from its relay so, and none pairs a still clock with a relay on real
    /// time, which would lose the link after 15 s without a keepalive
    /// (#1883).
    ///
    /// # Panics
    ///
    /// In a test build, when `env` names the relay no clock: start it on
    /// one that stands still.
    pub fn of_relay(env: &[(String, String)]) -> Self {
        if archive() {
            return Self::real();
        }
        let named = env.iter().find(|(name, _)| name == RELAY_CLOCK);
        let (_, file) = named.unwrap_or_else(|| {
            panic!("a stand-in hub monitor's relay runs on real time: start it with {RELAY_CLOCK}")
        });
        Self::following(Path::new(file))
    }

    /// A clock that follows the hook clock file `file` from the start.
    pub fn following(file: &Path) -> Self {
        let clock = Self::still();
        clock.follow(file);
        clock
    }

    /// From now on this clock reads the hook clock file `file`.
    pub fn follow(&self, file: &Path) {
        self.0.lock().unwrap().file = Some(file.to_owned());
    }

    /// The time now on this clock.
    pub fn now(&self) -> Time {
        Time::since_start(self.running())
    }

    /// How far past its start this clock is now: what its file last said,
    /// or the real time since it started if it keeps real time and follows
    /// no file, or nothing. A file being replaced, or that says no time,
    /// leaves it where it was, and it never goes back.
    pub fn running(&self) -> Duration {
        let mut reading = self.0.lock().unwrap();
        let said = match &reading.file {
            Some(file) => said(file),
            None => reading.started.map(Started::running),
        };
        if let Some(said) = said {
            reading.at = reading.at.max(said);
        }
        reading.at
    }

    /// How long a peer waits for bytes when the link code says `wait`:
    /// never longer than [`LOOK`], so a time its test sets is seen.
    pub fn look(&self, wait: Option<Duration>) -> Duration {
        wait.unwrap_or(LOOK).clamp(Duration::from_millis(1), LOOK)
    }
}

/// The time a hook clock file says: `=` and a number of milliseconds.
fn said(file: &Path) -> Option<Duration> {
    let text = std::fs::read_to_string(file).ok()?;
    let millis = text.trim().strip_prefix('=')?.parse().ok()?;
    Some(Duration::from_millis(millis))
}

/// Test randomness, seeded from the standard library's per-process random
/// keys: the SplitMix64 generator, which is not for secrets.
pub struct Seeded(u64);

impl Seeded {
    /// A generator seeded afresh, unlike any other of the run.
    pub fn fresh() -> Self {
        Self(RandomState::new().build_hasher().finish())
    }
}

impl Randomness for Seeded {
    fn fill(&mut self, bytes: &mut [u8]) {
        for byte in bytes {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut mixed = self.0;
            mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            *byte = (mixed ^ (mixed >> 31)) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_test_term::hook_clock::StillClock;
    use std::{
        io::{Read, Write},
        net::TcpStream,
    };

    /// #1883: a stand-in hub monitor's clock moves with its relay's, and a
    /// relay that reads no still clock is refused.
    #[test]
    fn a_hub_stand_in_reads_its_relays_clock_and_refuses_a_relay_on_real_time() {
        let folder = tempfile::tempdir().unwrap();
        let relay = StillClock::stopped(folder.path().join("relay-clock"));
        let named = |name: &str| (name.to_owned(), relay.file().to_str().unwrap().to_owned());
        let clock = LinkClock::of_relay(&[named("OTHER"), named(RELAY_CLOCK)]);
        assert_eq!(clock.running(), Duration::ZERO);
        relay.set(15_000);
        assert_eq!(clock.running(), Duration::from_secs(15));
        let refused = std::panic::catch_unwind(|| LinkClock::of_relay(&[named("OTHER")]));
        assert!(refused.is_err());
    }

    /// A stand-in that closes while bytes wait unread, as a keepalive that
    /// crosses its Close does, ends the connection instead of resetting it:
    /// a reset can take the Close with it before the hub monitor reads it.
    #[test]
    fn a_close_crossing_unread_bytes_ends_the_connection_without_a_reset() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut hub = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (stream, _) = listener.accept().unwrap();
        hub.write_all(b"keepalive").unwrap();
        assert_eq!(stream.peek(&mut [0]).unwrap(), 1);
        let mut wire = Wire {
            stream: stream.into(),
            clock: LinkClock::still(),
        };
        wire.send(b"close").unwrap();
        let closing = thread::spawn(move || drop(wire));
        let mut heard = Vec::new();
        hub.read_to_end(&mut heard).unwrap();
        assert_eq!(heard, b"close");
        drop(hub);
        closing.join().unwrap();
    }
}
