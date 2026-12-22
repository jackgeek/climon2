//! The capture's hub monitor: a link peer stand-in that pairs with a
//! packaged relay, links, sends what the capture tells it, and writes down
//! in order every record it sends and every record of the recorded session
//! it receives, with the client interface event each Event carries.

use super::event;
use crate::{content::Entry, stand_in::LinkClock};
use climon2_link::{
    Advertisement, Carrier, Hello, HubClose, HubEnd, HubRecord, Introduction, Link, Next,
    PairingRun, Pin, PublicKey, Randomness, RelayRecord, RelayStream, Revisions, StaticKey, Time,
    drive,
};
use climon2_platform::link_socket::LinkStream;
use std::{
    io,
    net::{SocketAddr, TcpStream},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

/// A linked capture hub.
pub struct Hub {
    orders: Sender<HubRecord>,
    journal: Arc<Mutex<Vec<Entry>>>,
    linked: JoinHandle<()>,
    /// The clock its link runs on.
    clock: LinkClock,
}

impl Hub {
    /// Pairs with the relay at `relay` with `pin`, then links and records
    /// what concerns the session `session`.
    pub fn link(relay: SocketAddr, pin: &str, session: [u8; 16]) -> Self {
        let clock = LinkClock::default();
        let mut randomness = Seeded(0x518);
        let mut private = [0; 32];
        randomness.fill(&mut private);
        let own = StaticKey::from_private(private);
        let introduction = Introduction::new(*own.public().as_bytes(), "capture").unwrap();
        let pin = Pin::parse(pin).expect("the relay's PIN");
        let mut pairing = HubEnd::pair(Revisions::published(), pin, introduction);
        let mut wire = Wire::dial(relay, &clock);
        drive(&mut pairing, &mut wire, &mut randomness, |_| Ok(Next::Wait)).unwrap();
        let PairingRun::Paired(paired) = pairing.pairing() else {
            panic!("pairing failed: {:?}", pairing.pairing());
        };
        let key = PublicKey::from_bytes(*paired.key());
        let hello = Hello::new("0.0.0-capture", "capture", 1_048_576).unwrap();
        let mut end = HubEnd::dialling(Revisions::published(), own, key, hello);
        let (orders, ordered) = mpsc::channel();
        let journal = Arc::new(Mutex::new(Vec::new()));
        let book = Arc::clone(&journal);
        let linking = clock.clone();
        let linked = thread::spawn(move || {
            let mut wire = Wire::dial(relay, &linking);
            let between = |end: &mut HubEnd| Ok(follow(end, &ordered, &book, session));
            drive(&mut end, &mut wire, &mut randomness, between).unwrap();
        });
        Self {
            orders,
            journal,
            linked,
            clock,
        }
    }

    /// The clock its link runs on, which stands still until its capture
    /// has it follow the relay's hook clock file.
    pub fn clock(&self) -> &LinkClock {
        &self.clock
    }

    /// Sends `record` to the relay.
    pub fn send(&self, record: HubRecord) {
        self.orders.send(record).unwrap();
    }

    /// Waits until the journal satisfies `done`.
    pub fn until(&self, what: &str, done: impl Fn(&[Entry]) -> bool) {
        climon2_test_term::give_up::until(|gave_up| {
            if done(&self.journal.lock().unwrap()) {
                return Some(());
            }
            if gave_up {
                let journal = crate::content::write(&[], &self.journal.lock().unwrap());
                let path = std::env::temp_dir().join("capture_content-failed.txt");
                std::fs::write(&path, journal).unwrap();
                panic!("no {what}; what the hub saw is in {}", path.display());
            }
            None
        });
    }

    /// What it has written down so far.
    pub fn journal(&self) -> Vec<Entry> {
        self.journal.lock().unwrap().clone()
    }

    /// Drops the link and gives the journal.
    pub fn finish(self) -> Vec<Entry> {
        drop(self.orders);
        self.linked.join().unwrap();
        Arc::try_unwrap(self.journal).unwrap().into_inner().unwrap()
    }
}

/// Between two steps: what arrived is written down, and the next order is
/// sent and written down. A closed order channel ends the link.
fn follow(
    end: &mut HubEnd,
    ordered: &Receiver<HubRecord>,
    journal: &Mutex<Vec<Entry>>,
    session: [u8; 16],
) -> Next {
    if !matches!(end.link(), Link::Established(_)) {
        return Next::Wait;
    }
    let mut journal = journal.lock().unwrap();
    for record in end.records() {
        journal.extend(entries(&record, session));
    }
    match ordered.try_recv() {
        Ok(record) => {
            let (stream, bytes) = record.plaintext();
            end.send(&record).unwrap();
            journal.push(Entry::Hub(stream, bytes));
            Next::Step
        }
        Err(mpsc::TryRecvError::Empty) => Next::Wait,
        Err(mpsc::TryRecvError::Disconnected) => {
            let _ = end.close(HubClose::Stopped);
            Next::Step
        }
    }
}

/// What a fixture holds of `record`: on stream 0 only the recorded
/// session's advertisement; each Event after the event it carries.
fn entries(record: &RelayRecord, session: [u8; 16]) -> Vec<Entry> {
    let (stream, bytes) = record.plaintext();
    match record {
        RelayRecord::Advertisement(Advertisement::Session(advertised))
            if advertised.id == session =>
        {
            vec![Entry::Relay(stream, bytes)]
        }
        RelayRecord::Advertisement(_) => Vec::new(),
        RelayRecord::Stream {
            record: RelayStream::Event(carried),
            ..
        } => vec![
            Entry::Event(stream, event::json(carried).to_string()),
            Entry::Relay(stream, bytes),
        ],
        RelayRecord::Stream { .. } => vec![Entry::Relay(stream, bytes)],
    }
}

/// One link connection, read through the link socket as a hub monitor
/// reads its link.
struct Wire {
    stream: LinkStream,
    clock: LinkClock,
}

impl Wire {
    /// A connection to the relay at `relay`, on loopback: it connects or
    /// is refused at once.
    fn dial(relay: SocketAddr, clock: &LinkClock) -> Self {
        Self {
            stream: TcpStream::connect(relay).unwrap().into(),
            clock: clock.clone(),
        }
    }
}

impl Carrier for Wire {
    fn now(&mut self) -> Time {
        self.clock.now()
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.stream.write_all(bytes)
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        // Short waits, so orders go out promptly.
        let tick = Duration::from_millis(5);
        let wait = wait
            .map_or(tick, |wait| wait.min(tick))
            .max(Duration::from_millis(1));
        self.stream.read(buffer, wait)
    }
}

/// Test randomness: the SplitMix64 generator, which is not for secrets.
struct Seeded(u64);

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
