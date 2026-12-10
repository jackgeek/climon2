//! A stand-in hub monitor: it pairs with a relay from the PIN the relay's
//! user would read out, then dials and holds one link, on loopback. It is
//! built from the link code's own hub end, so it is an honest hub monitor
//! with no terminal, no store and no sessions. A [`Monitor`] is one monitor
//! of its hub home that sends the records its test gives it, so several of
//! one home can open and control a relay's sessions (#713).

use climon2_link::{
    Carrier, Hello, HubClose, HubEnd, HubRecord, Introduction, Link, MonitorInstance, Next,
    PairingRun, Pin, PublicKey, Randomness, RelayClose, RelayRecord, Revisions, StaticKey, Time,
    drive,
};
use climon2_platform::link_socket::{self, LinkStream};
use std::{
    io::{self, ErrorKind, Read, Write},
    net::{SocketAddr, TcpStream},
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// How a stand-in hub monitor's link ended.
pub type HubLink = Link<HubClose, RelayClose>;

/// A stand-in hub monitor paired with one relay: its own key, and the
/// relay's.
pub struct Paired {
    own: StaticKey,
    relay: PublicKey,
}

impl Paired {
    /// The relay's identity, as the pairing learned it.
    pub fn relay(&self) -> PublicKey {
        self.relay
    }

    /// The monitor of this hub home whose monitor instance ID is 16 bytes
    /// of `instance` links with the relay at `address`, over the socket a
    /// hub monitor dials with, waiting at most `wait` to connect. It sends
    /// what its test gives it and leaves when its test says.
    pub fn monitor(&self, address: SocketAddr, instance: u8, wait: Duration) -> Monitor {
        let hello = Hello::new("9.9.9", "laptop", 1 << 20).expect("a valid hello");
        let hello = hello.from_monitor(MonitorInstance::from_bytes([instance; 16]));
        let mut hub = HubEnd::dialling(Revisions::published(), self.own.clone(), self.relay, hello);
        let (orders, ordered) = mpsc::channel();
        let (hears, heard) = mpsc::channel();
        let linked = thread::spawn(move || {
            let stream = link_socket::dial(address, wait).expect("the relay's address");
            let mut wire = Socket(stream, Instant::now());
            let between = |hub: &mut HubEnd| Ok(follow(hub, &ordered, &hears));
            let _ = drive(&mut hub, &mut wire, &mut System, between);
            hub.link().clone()
        });
        Monitor {
            orders,
            heard,
            linked,
        }
    }
}

/// One linked monitor of a stand-in hub home.
pub struct Monitor {
    orders: Sender<HubRecord>,
    heard: Receiver<RelayRecord>,
    linked: JoinHandle<HubLink>,
}

impl Monitor {
    /// Sends `record` to the relay, once linked.
    pub fn send(&self, record: HubRecord) {
        self.orders.send(record).expect("a monitor still linked");
    }

    /// The first record the relay sends from now on that `wanted` gives
    /// something of, waiting at most `wait` for each record.
    pub fn hears<T>(&self, wait: Duration, wanted: impl Fn(&RelayRecord) -> Option<T>) -> T {
        let mut passed = Vec::new();
        loop {
            let Ok(record) = self.heard.recv_timeout(wait) else {
                panic!("no such record of the relay's; it sent {passed:?}");
            };
            if let Some(found) = wanted(&record) {
                return found;
            }
            passed.push(record);
        }
    }

    /// Closes its link as "hub monitor stopped", and gives how it ended.
    pub fn leave(self) -> HubLink {
        drop(self.orders);
        self.linked.join().expect("a monitor's thread")
    }
}

/// Between two steps of a linked [`Monitor`]: what arrived goes to its
/// test, and the next record its test gave goes out. Once its test lets it
/// go, it closes the link.
fn follow(hub: &mut HubEnd, ordered: &Receiver<HubRecord>, hears: &Sender<RelayRecord>) -> Next {
    if !matches!(hub.link(), Link::Established(_)) {
        return Next::Wait;
    }
    for record in hub.records() {
        let _ = hears.send(record);
    }
    match ordered.try_recv() {
        Ok(record) => {
            hub.send(&record).expect("a record the link takes");
            Next::Step
        }
        Err(TryRecvError::Empty) => Next::Wait,
        Err(TryRecvError::Disconnected) => {
            let _ = hub.close(HubClose::Stopped);
            Next::Step
        }
    }
}

/// A [`Monitor`]'s connection, on a clock that starts with it. It looks
/// for what its test gave it every few milliseconds.
struct Socket(LinkStream, Instant);

impl Carrier for Socket {
    fn now(&mut self) -> Time {
        Time::since_start(self.1.elapsed())
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.write_all(bytes)
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        let look = Duration::from_millis(5);
        let wait = wait.map_or(look, |wait| wait.clamp(Duration::from_millis(1), look));
        self.0.read(buffer, wait)
    }
}

/// Pairs with the relay at `address` using the invitation's `pin`, as the
/// hub monitor named `laptop`, waiting at most `wait` for each read.
pub fn pair(address: SocketAddr, pin: &str, wait: Duration) -> io::Result<Paired> {
    let mut private = [0; 32];
    climon2_platform::randomness::fill(&mut private)?;
    let own = StaticKey::from_private(private);
    let introduction = Introduction::new(*own.public().as_bytes(), "laptop")
        .ok_or_else(|| io::Error::other("an introduction the link code refuses"))?;
    let pin = Pin::parse(pin).ok_or_else(|| io::Error::other(format!("no PIN: {pin:?}")))?;
    let mut pairing = HubEnd::pair(Revisions::published(), pin, introduction);
    drive(&mut pairing, &mut dial(address, wait)?, &mut System, |_| {
        Ok(Next::Wait)
    })?;
    let PairingRun::Paired(relay) = pairing.pairing().clone() else {
        return Err(io::Error::other(format!(
            "the stand-in did not pair: {:?}",
            pairing.pairing()
        )));
    };
    let relay = PublicKey::from_bytes(*relay.key());
    Ok(Paired { own, relay })
}

/// Dials the relay at `address` it paired with and holds the link on a
/// thread of its own until the link ends, which the thread gives.
pub fn link(address: SocketAddr, paired: Paired, wait: Duration) -> JoinHandle<HubLink> {
    thread::spawn(move || {
        let hello = Hello::new("9.9.9", "laptop", 1 << 20).expect("a valid hello");
        let mut hub = HubEnd::dialling(Revisions::published(), paired.own, paired.relay, hello);
        if let Ok(mut dialled) = dial(address, wait) {
            let _ = drive(&mut hub, &mut dialled, &mut System, |_| Ok(Next::Wait));
        }
        hub.link().clone()
    })
}

/// One TCP connection on a clock that starts with it, and the longest a
/// read waits when the link code names no wait.
struct Dialled(TcpStream, Instant, Duration);

fn dial(address: SocketAddr, wait: Duration) -> io::Result<Dialled> {
    let stream = TcpStream::connect_timeout(&address, wait)?;
    Ok(Dialled(stream, Instant::now(), wait))
}

impl Carrier for Dialled {
    fn now(&mut self) -> Time {
        Time::since_start(self.1.elapsed())
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.write_all(bytes)
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        let wait = wait.unwrap_or(self.2).max(Duration::from_millis(1));
        self.0.set_read_timeout(Some(wait))?;
        self.0.read(buffer).map_err(|error| match error.kind() {
            ErrorKind::WouldBlock => ErrorKind::TimedOut.into(),
            _ => error,
        })
    }
}

/// The operating system's generator.
struct System;

impl Randomness for System {
    fn fill(&mut self, bytes: &mut [u8]) {
        climon2_platform::randomness::fill(bytes).expect("the system's generator");
    }
}
