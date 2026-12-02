//! A hostile relay (spec #488; acceptance, Hostile relay): a link peer
//! stand-in in the relay's role. It pairs through the link code, suggesting
//! the name the test chose, then serves the hub monitor's link connections
//! one after another as the test planned them. A held connection uses the
//! link code and lies only as an honest relay's records allow: about its
//! own name and sessions. A broken connection builds its own bytes after
//! the handshake, so that it can send what the link code never would.
//! Neither ships.

use crate::stand_in::{Seeded, run};
use climon2_link::{
    Advertisement, Carrier, Hello, HubRecord, Introduction, Invitation, Invitations, Link, Next,
    PublicKey, Randomness, RelayEnd, RelayRecord, RelayStream, Revisions, StaticKey, Time, drive,
};
use snow::params::{CipherChoice, DHChoice, HashChoice};
use snow::resolvers::{CryptoResolver, DefaultResolver};
use snow::types::{Cipher, Dh, Hash, Random};
use std::{
    io::{self, ErrorKind, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(20);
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
    heard: Receiver<Heard>,
    served: Option<JoinHandle<()>>,
}

impl HostileRelay {
    /// Starts a relay that suggests `name`, in pairing and in its Hello.
    pub fn start(name: &str, plans: Vec<Plan>) -> Self {
        let mut randomness = Seeded::now();
        let mut private = [0; 32];
        randomness.fill(&mut private);
        let identity = StaticKey::from_private(private);
        let introduction = Introduction::new(*identity.public().as_bytes(), name).unwrap();
        let invitations = Invitations::new(introduction);
        let started = Instant::now();
        let pin = invitations.mint(Time::since_start(started.elapsed()), &mut randomness);
        climon2_test_term::blanket::pin(&pin.to_string());
        climon2_test_term::blanket::key(&private);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let moving_on = Arc::new(AtomicBool::new(false));
        let (tell, heard) = mpsc::channel();
        let server = Server {
            listener,
            invitations,
            identity,
            private,
            name: name.to_owned(),
            started,
            moving_on: Arc::clone(&moving_on),
            tell,
        };
        let served = thread::spawn(move || server.serve(plans, &mut randomness));
        Self {
            address,
            pin: pin.to_string(),
            moving_on,
            heard,
            served: Some(served),
        }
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
        self.heard.recv_timeout(WAIT * 2).unwrap()
    }

    /// Waits until every plan is served; the listener closes with it.
    pub fn finish(mut self) {
        self.move_on();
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
    started: Instant,
    moving_on: Arc<AtomicBool>,
    tell: Sender<Heard>,
}

impl Server {
    fn serve(&self, plans: Vec<Plan>, randomness: &mut Seeded) {
        let mut pairing = RelayEnd::new(Revisions::published(), self.invitations.clone());
        run(&mut pairing, &self.listener, self.started, randomness);
        let now = Time::since_start(self.started.elapsed());
        let Invitation::Paired(hub) = self.invitations.invitation(now) else {
            return;
        };
        let hub = PublicKey::from_bytes(*hub.key());
        // `c2 monitor pair` reports a pairing only once its first link
        // succeeds, and ends that link itself.
        let Some(stream) = self.accept() else {
            return;
        };
        self.held(
            stream,
            hub,
            Vec::new(),
            Box::new(|_| Vec::new()),
            randomness,
        );
        for plan in plans {
            let Some(stream) = self.accept() else {
                return;
            };
            let heard = match plan {
                Plan::Held { advertised, answer } => {
                    Heard::Held(self.held(stream, hub, advertised, answer, randomness))
                }
                Plan::Broken(units) => Heard::Broken(self.broken(stream, &units, randomness)),
            };
            let _ = self.tell.send(heard);
        }
    }

    /// The next link connection, unless none comes in time.
    fn accept(&self) -> Option<TcpStream> {
        self.listener.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + WAIT;
        while Instant::now() < deadline {
            if let Ok((stream, _)) = self.listener.accept() {
                stream.set_nonblocking(false).unwrap();
                self.moving_on.store(false, Ordering::Relaxed);
                return Some(stream);
            }
            thread::sleep(TICK);
        }
        None
    }

    /// Holds one link connection with the link code until the test moves
    /// on or the hub monitor ends it; every session-stream record it heard.
    fn held(
        &self,
        stream: TcpStream,
        hub: PublicKey,
        advertised: Vec<Advertisement>,
        mut answer: Answer,
        randomness: &mut Seeded,
    ) -> Vec<HubRecord> {
        let hello = Hello::new(RELEASE, &self.name, 1_048_576).unwrap();
        let mut link = RelayEnd::new(Revisions::published(), self.invitations.clone()).linking(
            self.identity.clone(),
            vec![hub],
            hello,
        );
        let mut unsaid = Some(advertised);
        let mut heard = Vec::new();
        let between = |end: &mut RelayEnd| {
            if self.moving_on.load(Ordering::Relaxed) {
                return Ok(Next::Stop);
            }
            if !matches!(end.link(), Link::Established(_)) {
                return Ok(Next::Wait);
            }
            let mut sent = false;
            for advertisement in unsaid.take().into_iter().flatten() {
                sent |= end.send(&RelayRecord::Advertisement(advertisement)).is_ok();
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
            stream,
            started: self.started,
        };
        let _ = drive(&mut link, &mut wire, randomness, between);
        heard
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
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let mut request = [0; 26];
        stream.read_exact(&mut request).unwrap();
        stream.write_all(&REPLY).unwrap();
        let prologue = [&request[..], &REPLY].concat();
        let mut ephemeral = [0; 32];
        randomness.fill(&mut ephemeral);
        let mut handshake = builder(&self.private, &prologue, ephemeral)
            .build_responder()
            .unwrap();
        let initiation = framed_read(&mut stream).unwrap();
        handshake.read_message(&initiation, &mut [0; 96]).unwrap();
        let mut reply = [0; 48];
        handshake.write_message(&[], &mut reply).unwrap();
        stream.write_all(&framed(&reply)).unwrap();
        let mut transport = handshake.into_transport_mode().unwrap();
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

/// One TCP connection whose waits are short, so that a word to move on is
/// heard between them.
struct Quick {
    stream: TcpStream,
    started: Instant,
}

impl Carrier for Quick {
    fn now(&mut self) -> Time {
        Time::since_start(self.started.elapsed())
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.stream.write_all(bytes)
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        let wait = wait.unwrap_or(TICK).clamp(Duration::from_millis(1), TICK);
        self.stream.set_read_timeout(Some(wait))?;
        self.stream
            .read(buffer)
            .map_err(|error| match error.kind() {
                ErrorKind::WouldBlock => ErrorKind::TimedOut.into(),
                _ => error,
            })
    }
}

/// The Noise suite of link revision 1 as `snow` builds it, with the
/// ephemeral private key the stand-in drew.
struct Suite([u8; 32]);

struct Ephemeral([u8; 32]);

impl Random for Ephemeral {
    fn try_fill_bytes(&mut self, bytes: &mut [u8]) -> Result<(), snow::Error> {
        bytes.copy_from_slice(&self.0);
        Ok(())
    }
}

impl CryptoResolver for Suite {
    fn resolve_rng(&self) -> Option<Box<dyn Random>> {
        Some(Box::new(Ephemeral(self.0)))
    }
    fn resolve_dh(&self, choice: &DHChoice) -> Option<Box<dyn Dh>> {
        DefaultResolver.resolve_dh(choice)
    }
    fn resolve_hash(&self, choice: &HashChoice) -> Option<Box<dyn Hash>> {
        DefaultResolver.resolve_hash(choice)
    }
    fn resolve_cipher(&self, choice: &CipherChoice) -> Option<Box<dyn Cipher>> {
        DefaultResolver.resolve_cipher(choice)
    }
}

fn builder<'a>(
    private: &'a [u8; 32],
    prologue: &'a [u8],
    ephemeral: [u8; 32],
) -> snow::Builder<'a> {
    let name = "Noise_IK_25519_ChaChaPoly_SHA256".parse().unwrap();
    snow::Builder::with_resolver(name, Box::new(Suite(ephemeral)))
        .local_private_key(private)
        .unwrap()
        .prologue(prologue)
        .unwrap()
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
fn seal(transport: &mut snow::TransportState, stream: u32, record: &[u8]) -> Vec<u8> {
    let mut plaintext = stream.to_be_bytes().to_vec();
    plaintext.push(0);
    plaintext.extend(record);
    let mut ciphertext = vec![0; plaintext.len() + 16];
    transport
        .write_message(&plaintext, &mut ciphertext)
        .unwrap();
    framed(&ciphertext)
}

/// The plaintext of one unit's ciphertext.
fn open(transport: &mut snow::TransportState, ciphertext: &[u8]) -> Vec<u8> {
    let mut plaintext = vec![0; ciphertext.len()];
    let size = transport.read_message(ciphertext, &mut plaintext).unwrap();
    plaintext.truncate(size);
    plaintext
}
