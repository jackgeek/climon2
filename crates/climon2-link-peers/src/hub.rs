//! A stand-in hub monitor: it pairs with a relay from the PIN the relay's
//! user would read out, then dials and holds one link, on loopback. It is
//! built from the link code's own hub end, so it is an honest hub monitor
//! with no terminal, no store and no sessions.

use climon2_link::{
    Carrier, Hello, HubClose, HubEnd, Introduction, Link, Next, PairingRun, Pin, PublicKey,
    Randomness, RelayClose, Revisions, StaticKey, Time, drive,
};
use std::{
    io::{self, ErrorKind, Read, Write},
    net::{SocketAddr, TcpStream},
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
