//! The on-path proxy (spec #488; acceptance, Evidence policy): a test-only
//! TCP proxy between a hub monitor and a relay on loopback. It stands for
//! every attacker on the path of a monitor link. Each chunk it reads passes
//! through its tamper before it is sent on, so a test can drop, delay,
//! reorder, replay, edit or inject bytes; it uses no operating-system
//! network tooling. It records every connection's bytes in each direction
//! as it sent them on, and each connection it accepted. It reads no clock:
//! it marks each accept for the release-timing suite (`proxy accepted`,
//! #1820), which times the dials it accepted. A holding proxy keeps
//! the relay's side of a connection open after the hub monitor closes its
//! side, as a half-dead path does. A proxy told to refuse closes each new
//! connection at once and records nothing of it, which keeps a dropped link
//! down until a test has looked at the gap.

use std::{
    io::{Read, Write},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

/// Which way a chunk is going.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    ToRelay,
    ToHub,
}

/// Where a chunk stands: its connection, counted from 0 in the order they
/// were made, its direction, and how many bytes went that way before it.
#[derive(Clone, Copy, Debug)]
pub struct Chunk {
    pub connection: usize,
    pub direction: Direction,
    pub offset: usize,
}

/// What the proxy does with each chunk: the bytes it sends on in its place.
pub type Tamper = dyn FnMut(Chunk, &[u8]) -> Vec<u8> + Send;

/// One connection's bytes, as the proxy sent them on.
#[derive(Clone, Debug, Default)]
pub struct Carried {
    pub to_relay: Vec<u8>,
    pub to_hub: Vec<u8>,
}

impl Carried {
    fn side(&mut self, direction: Direction) -> &mut Vec<u8> {
        match direction {
            Direction::ToRelay => &mut self.to_relay,
            Direction::ToHub => &mut self.to_hub,
        }
    }
}

pub struct Proxy {
    address: SocketAddr,
    carried: Arc<Mutex<Vec<Carried>>>,
    sides: Arc<Mutex<Vec<Sides>>>,
    accepted: Arc<Mutex<Vec<usize>>>,
    stopping: Arc<AtomicBool>,
    refusing: Arc<AtomicBool>,
    acceptor: Option<JoinHandle<()>>,
}

/// What every connection of one proxy shares.
#[derive(Clone)]
struct Shared {
    relay: SocketAddr,
    carried: Arc<Mutex<Vec<Carried>>>,
    accepted: Arc<Mutex<Vec<usize>>>,
    tamper: Arc<Mutex<Box<Tamper>>>,
    /// Whether each new connection is closed at once, unrecorded.
    refusing: Arc<AtomicBool>,
    /// The relay's side of each connection whose hub monitor side closed,
    /// when the proxy holds them open.
    held: Option<Arc<Mutex<Vec<TcpStream>>>>,
    /// Where each connection sends on, for bytes a test injects.
    sides: Arc<Mutex<Vec<Sides>>>,
}

/// Where one connection sends on, each way, until that way's pump ends.
struct Sides {
    connection: usize,
    to_relay: Option<TcpStream>,
    to_hub: Option<TcpStream>,
}

impl Sides {
    fn side(&mut self, direction: Direction) -> &mut Option<TcpStream> {
        match direction {
            Direction::ToRelay => &mut self.to_relay,
            Direction::ToHub => &mut self.to_hub,
        }
    }
}

/// `direction` of `connection` in `sides`.
fn side(sides: &mut [Sides], connection: usize, direction: Direction) -> &mut Option<TcpStream> {
    let sides = sides
        .iter_mut()
        .find(|sides| sides.connection == connection);
    sides
        .expect("the proxy carried the connection")
        .side(direction)
}

impl Proxy {
    /// A proxy to `relay` that carries every byte unchanged.
    pub fn faithful(relay: SocketAddr) -> Self {
        Self::tampering(relay, |_, bytes| bytes.to_vec())
    }

    /// A proxy to `relay` that sends on what `tamper` makes of each chunk.
    pub fn tampering(
        relay: SocketAddr,
        tamper: impl FnMut(Chunk, &[u8]) -> Vec<u8> + Send + 'static,
    ) -> Self {
        Self::started(relay, Box::new(tamper), None)
    }

    /// As [`Proxy::tampering`], but once a hub monitor closes its side of
    /// a connection the proxy holds the relay's side open, sending it
    /// nothing more, until the proxy is dropped.
    pub fn holding(
        relay: SocketAddr,
        tamper: impl FnMut(Chunk, &[u8]) -> Vec<u8> + Send + 'static,
    ) -> Self {
        Self::started(relay, Box::new(tamper), Some(Arc::default()))
    }

    fn started(
        relay: SocketAddr,
        tamper: Box<Tamper>,
        held: Option<Arc<Mutex<Vec<TcpStream>>>>,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let shared = Shared {
            relay,
            carried: Arc::default(),
            accepted: Arc::default(),
            tamper: Arc::new(Mutex::new(tamper)),
            refusing: Arc::default(),
            held,
            sides: Arc::default(),
        };
        let stopping = Arc::new(AtomicBool::new(false));
        let acceptor = {
            let (shared, stopping) = (shared.clone(), Arc::clone(&stopping));
            thread::spawn(move || accept(&listener, &shared, &stopping))
        };
        Self {
            address,
            carried: shared.carried,
            sides: shared.sides,
            accepted: shared.accepted,
            stopping,
            refusing: shared.refusing,
            acceptor: Some(acceptor),
        }
    }

    /// From now on, while `refusing`, the proxy closes each new connection
    /// at once: it reaches no relay and is not recorded or counted. The
    /// connections it carries already go on.
    pub fn refuse(&self, refusing: bool) {
        self.refusing.store(refusing, Ordering::SeqCst);
    }

    /// The number of each connection the proxy accepted, in order: the
    /// refused ones are not among them.
    pub fn accepted(&self) -> Vec<usize> {
        self.accepted.lock().unwrap().clone()
    }

    /// Where a hub monitor dials the proxy.
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Every connection so far, in the order they were made.
    pub fn carried(&self) -> Vec<Carried> {
        self.carried.lock().unwrap().clone()
    }

    /// Sends `bytes` on `direction` of `connection` now, as if the proxy
    /// had read them there, and records them as carried: a test that kept
    /// back what a tamper dropped sends it late (#807).
    pub fn inject(&self, connection: usize, direction: Direction, bytes: &[u8]) {
        let mut sides = self.sides.lock().unwrap();
        let to = side(&mut sides, connection, direction).as_mut();
        to.expect("the proxy still carries that way")
            .write_all(bytes)
            .unwrap();
        self.carried.lock().unwrap()[connection]
            .side(direction)
            .extend(bytes);
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::SeqCst);
        // The acceptor, waiting for a dial, takes this one, sees the proxy
        // stopping and stops.
        let _ = TcpStream::connect(self.address);
        if let Some(acceptor) = self.acceptor.take() {
            acceptor.join().unwrap();
        }
    }
}

fn accept(listener: &TcpListener, shared: &Shared, stopping: &AtomicBool) {
    loop {
        let hub = match listener.accept() {
            Ok((hub, _)) => hub,
            Err(error) => panic!("the proxy cannot accept: {error}"),
        };
        if stopping.load(Ordering::SeqCst) {
            return;
        }
        if shared.refusing.load(Ordering::SeqCst) {
            continue;
        }
        climon2_test_term::release_timing::mark("proxy accepted");
        let connection = {
            let mut carried = shared.carried.lock().unwrap();
            carried.push(Carried::default());
            carried.len() - 1
        };
        shared.accepted.lock().unwrap().push(connection);
        let Ok(to_relay) = TcpStream::connect(shared.relay) else {
            continue;
        };
        shared.sides.lock().unwrap().push(Sides {
            connection,
            to_relay: Some(to_relay.try_clone().unwrap()),
            to_hub: Some(hub.try_clone().unwrap()),
        });
        for (from, to, direction) in [
            (
                hub.try_clone().unwrap(),
                to_relay.try_clone().unwrap(),
                Direction::ToRelay,
            ),
            (to_relay, hub, Direction::ToHub),
        ] {
            let shared = shared.clone();
            thread::spawn(move || pump(from, to, connection, direction, &shared));
        }
    }
}

/// Carries one direction of one connection until its sender closes, then
/// closes that direction on the other side, unless the proxy holds the
/// relay's side open.
fn pump(
    mut from: TcpStream,
    mut to: TcpStream,
    connection: usize,
    direction: Direction,
    shared: &Shared,
) {
    let mut buffer = [0; 16_384];
    let mut offset = 0;
    while let Ok(count @ 1..) = from.read(&mut buffer) {
        let chunk = Chunk {
            connection,
            direction,
            offset,
        };
        offset += count;
        let bytes = (shared.tamper.lock().unwrap())(chunk, &buffer[..count]);
        shared.carried.lock().unwrap()[connection]
            .side(direction)
            .extend(&bytes);
        if to.write_all(&bytes).is_err() {
            break;
        }
    }
    side(&mut shared.sides.lock().unwrap(), connection, direction).take();
    match (&shared.held, direction) {
        (Some(held), Direction::ToRelay) => held.lock().unwrap().push(to),
        _ => {
            let _ = to.shutdown(Shutdown::Write);
        }
    }
}
