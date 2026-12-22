//! A hostile relay (spec #488; acceptance, Hostile relay): a link peer
//! stand-in in the relay's role. It pairs through the link code, suggesting
//! the name the test chose, then serves the hub monitor's link connections
//! one after another as the test planned them. A held connection uses the
//! link code and lies only as an honest relay's records allow: about its
//! own name and sessions. A broken connection builds its own bytes after
//! the handshake, so that it can send what the link code never would.
//! Neither ships.
//!
//! It sets no time limit of its own on the hub monitor (#1707). It waits for
//! each connection until the test finishes, and a held connection lost
//! before its link is established does not use up its plan: the hub
//! monitor's redial is served with it. On a loaded machine either can
//! happen with nothing wrong, and then a relay that gave up, or moved on to
//! the next plan, would leave the hub monitor dialling a closed port.

use crate::handshake::{self, Transport};
use crate::stand_in::{LinkClock, MINTED, Seeded, run};
use climon2_link::{
    Advertisement, Carrier, Hello, HubRecord, Introduction, Invitation, Invitations, Link, Next,
    PublicKey, Randomness, RelayEnd, RelayRecord, RelayStream, Revisions, StaticKey, Time, drive,
};
use climon2_platform::link_socket::LinkStream;
use climon2_test_term::give_up;
use std::{
    io::{self, Read, Write},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

/// How long one wait for bytes lasts on a held connection, so that the
/// test's word to move on is noticed.
const TICK: Duration = Duration::from_millis(10);
/// The opening reply page's first example: revision 1 chosen.
const REPLY: [u8; 20] = *b"\x01\x00\x01\x01\x00\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\0";
/// The release a hostile relay's Hello states: it sets the host's title
/// and breaks a log line.
const RELEASE: &str = "\x1b]2;PWNED-RELEASE\x07\r\n0.0.0";

/// What a held connection answers to each record the hub monitor sends on
/// a session stream.
pub type Answer = Box<dyn FnMut(&HubRecord) -> Vec<RelayStream> + Send>;

/// One link connection, as the test plans it.
pub enum Plan {
    /// Held with the link code: once it is established, it advertises
    /// `advertised`, answers the session streams with `answer`, and holds
    /// on until the test calls [`HostileRelay::move_on`].
    Held {
        advertised: Vec<Advertisement>,
        answer: Answer,
    },
    /// Built by hand: after the handshake and the two Hellos it sends one
    /// unit for each of these, a stream and a whole record on it, then
    /// reads what the hub monitor sends until it closes the connection.
    Broken(Vec<(u32, Vec<u8>)>),
}

/// What one planned connection heard from the hub monitor.
#[derive(Debug)]
pub enum Heard {
    /// A held connection: every session-stream record the hub monitor sent.
    Held(Vec<HubRecord>),
    /// A broken one: the plaintext of every unit the hub monitor sent after
    /// its Hello.
    Broken(Vec<Vec<u8>>),
}

/// A hostile relay that has one invitation open and serves the planned
/// link connections in order once it has paired.
pub struct HostileRelay {
    address: SocketAddr,
    pin: String,
    moving_on: Arc<AtomicBool>,
    finishing: Arc<AtomicBool>,
    heard: Receiver<Heard>,
    served: Option<JoinHandle<()>>,
    /// The clock its links run on.
    clock: LinkClock,
}

impl HostileRelay {
    /// Starts a relay that suggests `name`, in pairing and in its Hello.
    pub fn start(name: &str, plans: Vec<Plan>) -> Self {
        let mut randomness = Seeded::fresh();
        let mut private = [0; 32];
        randomness.fill(&mut private);
        let identity = StaticKey::from_private(private);
        let introduction = Introduction::new(*identity.public().as_bytes(), name).unwrap();
        let invitations = Invitations::new(introduction);
        let pin = invitations.mint(MINTED, &mut randomness);
        climon2_test_term::blanket::pin(&pin.to_string());
        climon2_test_term::blanket::key(&private);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let moving_on = Arc::new(AtomicBool::new(false));
        let finishing = Arc::new(AtomicBool::new(false));
        let (tell, heard) = mpsc::channel();
        let clock = LinkClock::default();
        let server = Server {
            listener,
            invitations,
            identity,
            private,
            name: name.to_owned(),
            clock: clock.clone(),
            moving_on: Arc::clone(&moving_on),
            finishing: Arc::clone(&finishing),
            tell,
        };
        let served = thread::spawn(move || server.serve(plans, &mut randomness));
        Self {
            address,
            pin: pin.to_string(),
            moving_on,
            finishing,
            heard,
            served: Some(served),
            clock,
        }
    }

    /// The clock its links run on, which stands still until its test has
    /// it follow a hook clock's file.
    pub fn clock(&self) -> &LinkClock {
        &self.clock
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// The PIN of its one invitation.
    pub fn pin(&self) -> &str {
        &self.pin
    }

    /// Ends the held connection by closing its byte stream, without a
    /// Close: the hub monitor's next dial is served by the next plan.
    pub fn move_on(&self) {
        self.moving_on.store(true, Ordering::Relaxed);
    }

    /// What the next planned connection heard, once it is over.
    pub fn heard(&self) -> Heard {
        give_up::wait_for("a planned connection over", || self.heard.try_recv().ok())
    }

    /// Ends the held connection and serves no other; the listener closes.
    pub fn finish(mut self) {
        self.finishing.store(true, Ordering::Relaxed);
        self.move_on();
        // Wakes a wait for the next connection, which then sees the finish.
        // The listener may be closed already, when every plan is served.
        let _ = TcpStream::connect(self.address);
        self.served.take().unwrap().join().unwrap();
    }
}

/// What a hostile relay serves with.
struct Server {
    listener: TcpListener,
    invitations: Invitations,
    identity: StaticKey,
    /// The identity's private key, which a broken connection's handshake
    /// needs.
    private: [u8; 32],
    name: String,
    clock: LinkClock,
    moving_on: Arc<AtomicBool>,
    finishing: Arc<AtomicBool>,
    tell: Sender<Heard>,
}

impl Server {
    fn serve(&self, plans: Vec<Plan>, randomness: &mut Seeded) {
        let mut pairing = RelayEnd::new(Revisions::published(), self.invitations.clone());
        run(&mut pairing, &self.listener, &self.clock, randomness);
        let Invitation::Paired(hub) = self.invitations.invitation(MINTED) else {
            return;
        };
        let hub = PublicKey::from_bytes(*hub.key());
        // `c2 monitor pair` reports a pairing only once its first link
        // succeeds, and ends that link itself.
        let pairing_link = Plan::Held {
            advertised: Vec::new(),
            answer: Box::new(|_| Vec::new()),
        };
        if self.played(pairing_link, hub, randomness).is_none() {
            return;
        }
        for plan in plans {
            let Some(heard) = self.played(plan, hub, randomness) else {
                return;
            };
            let _ = self.tell.send(heard);
        }
    }

    /// What `plan` heard on the connection it was played to its end on.
    /// A held plan is played again on the next connection while none
    /// establishes its link. Nothing once the test finishes.
    fn played(&self, mut plan: Plan, hub: PublicKey, randomness: &mut Seeded) -> Option<Heard> {
        loop {
            let stream = self.accept()?;
            match &mut plan {
                Plan::Held { advertised, answer } => {
                    if let Some(heard) = self.held(stream, hub, advertised, answer, randomness) {
                        return Some(Heard::Held(heard));
                    }
                }
                Plan::Broken(units) => {
                    return Some(Heard::Broken(self.broken(stream, units, randomness)));
                }
            }
        }
    }

    /// The next link connection, however long it takes, unless the test
    /// finishes first.
    fn accept(&self) -> Option<TcpStream> {
        let (stream, _) = self.listener.accept().ok()?;
        if self.finishing.load(Ordering::Relaxed) {
            return None;
        }
        self.moving_on.store(false, Ordering::Relaxed);
        Some(stream)
    }

    /// Holds one link connection with the link code until the test moves
    /// on or the hub monitor ends it; every session-stream record it heard,
    /// unless the connection ended before its link was established with
    /// the test not moving on.
    fn held(
        &self,
        stream: TcpStream,
        hub: PublicKey,
        advertised: &[Advertisement],
        answer: &mut Answer,
        randomness: &mut Seeded,
    ) -> Option<Vec<HubRecord>> {
        let hello = Hello::new(RELEASE, &self.name, 1_048_576).unwrap();
        let mut link = RelayEnd::new(Revisions::published(), self.invitations.clone()).linking(
            self.identity.clone(),
            vec![hub],
            hello,
        );
        let mut unsaid = Some(advertised);
        let mut heard = Vec::new();
        let mut established = false;
        let between = |end: &mut RelayEnd| {
            if self.moving_on.load(Ordering::Relaxed) {
                return Ok(Next::Stop);
            }
            if !matches!(end.link(), Link::Established(_)) {
                return Ok(Next::Wait);
            }
            established = true;
            let mut sent = false;
            for advertisement in unsaid.take().into_iter().flatten() {
                let advertisement = RelayRecord::Advertisement(advertisement.clone());
                sent |= end.send(&advertisement).is_ok();
            }
            for record in end.records() {
                for answered in answer(&record) {
                    let stream = record.stream;
                    let record = RelayRecord::Stream {
                        stream,
                        record: answered,
                    };
                    sent |= end.send(&record).is_ok();
                }
                heard.push(record);
            }
            Ok([Next::Wait, Next::Step][usize::from(sent)])
        };
        let mut wire = Quick {
            stream: stream.into(),
            clock: self.clock.clone(),
        };
        let _ = drive(&mut link, &mut wire, randomness, between);
        let played = established || self.moving_on.load(Ordering::Relaxed);
        played.then_some(heard)
    }

    /// Runs one link connection by hand: the opening exchange, the
    /// handshake and the Hellos as the link code would, then `units`; the
    /// plaintext of every unit the hub monitor sent after its Hello.
    fn broken(
        &self,
        mut stream: TcpStream,
        units: &[(u32, Vec<u8>)],
        randomness: &mut Seeded,
    ) -> Vec<Vec<u8>> {
        // A hub monitor that never answers ends its test as hung.
        let ending = stream.try_clone().unwrap();
        let _watch = give_up::watch(move || {
            let _ = ending.shutdown(Shutdown::Both);
        });
        let mut request = [0; 26];
        stream.read_exact(&mut request).unwrap();
        stream.write_all(&REPLY).unwrap();
        let prologue = [&request[..], &REPLY].concat();
        let mut ephemeral = [0; 32];
        randomness.fill(&mut ephemeral);
        let mut encapsulation = [0; 32];
        randomness.fill(&mut encapsulation);
        let initiation = framed_read(&mut stream).unwrap();
        let answered = handshake::answer(
            &prologue,
            self.private,
            ephemeral,
            encapsulation,
            &initiation,
        )
        .unwrap();
        stream.write_all(&framed(&answered.reply)).unwrap();
        let mut transport = answered.transport;
        let hello = open(&mut transport, &framed_read(&mut stream).unwrap());
        assert_eq!(hello[..6], [0, 0, 0, 0, 0, 0x01], "the hub monitor's Hello");
        let own = hello_record(RELEASE, &self.name, 1_048_576);
        let mut sent = seal(&mut transport, 0, &own);
        for (on, record) in units {
            sent.extend(seal(&mut transport, *on, record));
        }
        stream.write_all(&sent).unwrap();
        let mut heard = Vec::new();
        while let Some(unit) = framed_read(&mut stream) {
            heard.push(open(&mut transport, &unit));
        }
        heard
    }
}

/// The Hello record, tag included, of a relay of `release` named `name`
/// that accepts records up to `largest` bytes and lists no capability, as
/// the Hello page lays it out. Its monitor instance is 16 zero bytes.
fn hello_record(release: &str, name: &str, largest: u32) -> Vec<u8> {
    let mut record = vec![0x01];
    for text in [release, name] {
        record.extend((text.len() as u32).to_be_bytes());
        record.extend(text.as_bytes());
    }
    record.extend(0u32.to_be_bytes());
    record.extend(largest.to_be_bytes());
    record.extend(<[u8; 16]>::default());
    record
}

/// One link connection whose waits are short, so that a word to move on is
/// heard between them, read through the link socket as a relay reads its
/// link.
struct Quick {
    stream: LinkStream,
    clock: LinkClock,
}

impl Carrier for Quick {
    fn now(&mut self) -> Time {
        self.clock.now()
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.stream.write_all(bytes)
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        let wait = wait.unwrap_or(TICK).clamp(Duration::from_millis(1), TICK);
        self.stream.read(buffer, wait)
    }
}

/// `message` behind its big-endian `u16` length.
fn framed(message: &[u8]) -> Vec<u8> {
    let mut bytes = (message.len() as u16).to_be_bytes().to_vec();
    bytes.extend(message);
    bytes
}

/// The next length-prefixed message, or nothing once the byte stream ends.
fn framed_read(stream: &mut TcpStream) -> Option<Vec<u8>> {
    let mut length = [0; 2];
    stream.read_exact(&mut length).ok()?;
    let mut message = vec![0; usize::from(u16::from_be_bytes(length))];
    stream.read_exact(&mut message).ok()?;
    Some(message)
}

/// The unit that carries `record` whole on `stream`, as the units section
/// lays it out.
fn seal(transport: &mut Transport, stream: u32, record: &[u8]) -> Vec<u8> {
    let mut plaintext = stream.to_be_bytes().to_vec();
    plaintext.push(0);
    plaintext.extend(record);
    framed(&transport.seal(&plaintext))
}

/// The plaintext of one unit's ciphertext.
fn open(transport: &mut Transport, ciphertext: &[u8]) -> Vec<u8> {
    transport.open(ciphertext).unwrap()
}
