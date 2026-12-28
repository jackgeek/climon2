//! Test tools for a link connection (#494): the on-path proxy between two
//! real ends, and the link peer stand-in, which speaks the link's bytes
//! itself so that a test can send one deliberate defect. Neither ships.

// Each test binary compiles this module for itself and uses its own part.
#![allow(dead_code)]

/// The link peers' own handshake: a second one, written over the primitive
/// crates, that shares no code with the handshake under test. The file
/// stands alone, so it is included here; the link crate cannot depend on
/// the link peers.
#[path = "../../../climon2-link-peers/src/handshake.rs"]
pub mod peers_handshake;

use crate::support::Seeded;
use crate::support::pairing::uninvited;
use climon2_link::{
    End, Hello, HubEnd, Input, MonitorInstance, Output, PublicKey, Randomness, RelayEnd, Revisions,
    StaticKey, Time,
};
use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

pub const SECOND: Duration = Duration::from_secs(1);
pub const NANOSECOND: Duration = Duration::from_nanos(1);

/// The opening request page's example: a hub monitor that links and
/// supports link revision 1.
pub const REQUEST: [u8; 26] = *b"c2link\r\n\x02\x01\x00\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\0";
/// The opening reply page's first example: revision 1 chosen.
pub const REPLY: [u8; 20] = *b"\x01\x00\x01\x01\x00\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\0";
/// The Hello page's example record: release `2.4.0`, name `atlas`, no
/// capabilities, records up to 1,048,576 bytes, monitor instance
/// `8f3a…c2d1`.
pub const HELLO: [u8; 43] = [
    0x01, 0x00, 0x00, 0x00, 0x05, 0x32, 0x2e, 0x34, 0x2e, 0x30, 0x00, 0x00, 0x00, 0x05, 0x61, 0x74,
    0x6c, 0x61, 0x73, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x8f, 0x3a, 0x51, 0x0c, 0xe7,
    0x44, 0x9b, 0x20, 0xd6, 0x18, 0xa3, 0x7f, 0x05, 0xbe, 0xc2, 0xd1,
];
/// The monitor instance ID of the Hello page's example.
pub const INSTANCE: [u8; 16] = [
    0x8f, 0x3a, 0x51, 0x0c, 0xe7, 0x44, 0x9b, 0x20, 0xd6, 0x18, 0xa3, 0x7f, 0x05, 0xbe, 0xc2, 0xd1,
];
/// The size on the wire of a handshake initiation and of a handshake reply,
/// lengths included.
pub const INITIATION: usize = 2 + 1296;
pub const HANDSHAKE_REPLY: usize = 2 + 1152;

pub fn hex(text: &str) -> Vec<u8> {
    let text: String = text.split_whitespace().collect();
    let digit = |at: usize| u8::from_str_radix(&text[at..at + 2], 16).expect("hex");
    (0..text.len()).step_by(2).map(digit).collect()
}

pub fn revision_1() -> Revisions {
    Revisions::new(&[1]).expect("a valid revision list")
}

/// The Hello of the Hello page's example.
pub fn hello() -> Hello {
    Hello::new("2.4.0", "atlas", 1_048_576)
        .expect("a valid Hello")
        .from_monitor(MonitorInstance::from_bytes(INSTANCE))
}

/// A static key whose private key is `byte` 32 times.
pub fn key(byte: u8) -> StaticKey {
    StaticKey::from_private([byte; 32])
}

/// The hub monitor's static key and the relay's identity key of most tests.
pub fn hub_key() -> StaticKey {
    key(0x11)
}
pub fn relay_key() -> StaticKey {
    key(0x22)
}

/// A hub monitor's end that links with the relay it pinned as `relay`.
pub fn hub_end(own: StaticKey, relay: PublicKey) -> HubEnd {
    HubEnd::dialling(revision_1(), own, relay, hello())
}

/// The Hello of the relays of most tests: the smallest ceiling allowed.
pub fn relay_hello() -> Hello {
    Hello::new("2.5.1", "forge", 16_384).expect("a valid Hello")
}

/// That Hello's record, tag included: a relay's monitor instance is 16
/// zero bytes.
pub fn relay_hello_record() -> Vec<u8> {
    [
        &b"\x01\0\0\0\x052.5.1\0\0\0\x05forge\0\0\0\0\0\0\x40\0"[..],
        &[0; 16],
    ]
    .concat()
}

/// A relay's end that remembers the hub monitors `remembered`.
pub fn relay_end(identity: StaticKey, remembered: &[PublicKey]) -> RelayEnd {
    RelayEnd::new(revision_1(), uninvited()).linking(identity, remembered.to_vec(), relay_hello())
}

/// The two ends of one remembered pairing.
pub fn paired() -> (HubEnd, RelayEnd) {
    (
        hub_end(hub_key(), relay_key().public()),
        relay_end(relay_key(), &[hub_key().public()]),
    )
}

/// Randomness that gives out exactly the bytes a test wrote, in order.
pub struct Fixed(pub VecDeque<u8>);

impl Fixed {
    pub fn new(bytes: &[u8]) -> Self {
        Self(bytes.iter().copied().collect())
    }
}

impl Randomness for Fixed {
    fn fill(&mut self, bytes: &mut [u8]) {
        for byte in bytes {
            *byte = self.0.pop_front().expect("the test supplied enough bytes");
        }
    }
}

/// One of climon2's frozen vectors for the pinned-key handshake, by its
/// title in `vectors/handshake_vectors.txt`: each name's bytes. The
/// independent reference `vectors/handshake_reference.py` computed them,
/// not the crate under test. The layout is in the file's header.
pub fn frozen(title: &str) -> BTreeMap<String, Vec<u8>> {
    let text = include_str!("../vectors/handshake_vectors.txt");
    let mut vector: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut name = String::new();
    let start = format!("[{title}]");
    let lines = text.lines().skip_while(|line| *line != start).skip(1);
    for line in lines.take_while(|line| !line.starts_with('[')) {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with(' ') {
            vector
                .get_mut(&name)
                .expect("a name before its bytes")
                .extend(hex(line));
        } else {
            name = line.trim().to_owned();
            vector.insert(name.clone(), Vec::new());
        }
    }
    assert!(!vector.is_empty(), "no vector called {title}");
    vector
}

/// The randomness of one end of the frozen whole connection: its two draws
/// in order, `who` being `hub` or `relay`.
pub fn frozen_draws(who: &str) -> Fixed {
    let vector = frozen("connection");
    let draws = [
        &vector[&format!("{who}_draw_1")][..],
        &vector[&format!("{who}_draw_2")],
    ];
    Fixed::new(&draws.concat())
}

/// Randomness that gives out a [`Fixed`]'s bytes and writes down the size
/// of each draw, so that a test can hold an end to the order of its draws.
pub struct Counted {
    pub fixed: Fixed,
    pub draws: Vec<usize>,
}

impl Counted {
    pub fn new(fixed: Fixed) -> Self {
        let draws = Vec::new();
        Self { fixed, draws }
    }
}

impl Randomness for Counted {
    fn fill(&mut self, bytes: &mut [u8]) {
        self.draws.push(bytes.len());
        self.fixed.fill(bytes);
    }
}

/// Steps `end` once at the time `at`, with randomness of no interest.
pub fn step(end: &mut impl End, at: Duration, input: Input<'_>) -> Output {
    end.step(
        Time::since_start(at),
        input,
        &mut Seeded::new(at.as_nanos() as u64 + 7),
    )
}

/// What the on-path proxy changes, batch by batch. It sees each batch of
/// bytes one end hands the byte stream and returns what arrives instead.
pub type Edit = Box<dyn FnMut(Way, Vec<u8>) -> Vec<u8>>;

/// A direction of the byte stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    ToRelay,
    ToHub,
}

/// The on-path proxy, as the relay's end sees it: it stands between the
/// relay's end and the harness's byte streams, so every byte either way
/// passes through `edit`. A close passes as it is: the proxy cannot hide
/// one.
pub struct OnPath<E> {
    pub end: E,
    pub edit: Edit,
}

impl<E> OnPath<E> {
    /// A proxy that changes nothing until a test gives it an edit.
    pub fn new(end: E) -> Self {
        Self {
            end,
            edit: Box::new(|_, bytes| bytes),
        }
    }
}

impl<E: End> End for OnPath<E> {
    fn step(&mut self, now: Time, input: Input<'_>, randomness: &mut dyn Randomness) -> Output {
        let arriving;
        let input = match input {
            Input::Bytes(bytes) => {
                arriving = (self.edit)(Way::ToRelay, bytes.to_vec());
                match arriving.is_empty() {
                    true => Input::Tick,
                    false => Input::Bytes(&arriving),
                }
            }
            other => other,
        };
        let output = self.end.step(now, input, randomness);
        Output {
            bytes: match output.bytes.is_empty() {
                true => output.bytes,
                false => (self.edit)(Way::ToHub, output.bytes),
            },
            ..output
        }
    }
}

/// Splits bytes that hold only whole units into those units, lengths
/// included.
pub fn units(mut bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut units = Vec::new();
    while !bytes.is_empty() {
        let length = usize::from(u16::from_be_bytes([bytes[0], bytes[1]]));
        let (unit, rest) = bytes.split_at(2 + length);
        units.push(unit.to_vec());
        bytes = rest;
    }
    units
}

fn framed(message: &[u8]) -> Vec<u8> {
    let mut bytes = (message.len() as u16).to_be_bytes().to_vec();
    bytes.extend(message);
    bytes
}

/// The link peer stand-in: it runs the opening exchange and the handshake
/// against one real end, then sends and reads whatever units a test asks.
pub struct StandIn {
    transport: peers_handshake::Transport,
    /// What the real end sent in the step that completed the handshake.
    pub first: Output,
}

impl StandIn {
    /// Dials `relay` at time zero as a hub monitor whose static private key
    /// is `own` and which pinned `pinned`, up to the end of the handshake.
    pub fn dial(relay: &mut RelayEnd, own: [u8; 32], pinned: PublicKey) -> Self {
        step(relay, Duration::ZERO, Input::Tick);
        let reply = step(relay, Duration::ZERO, Input::Bytes(&REQUEST)).bytes;
        let prologue = [&REQUEST[..], &reply].concat();
        let (hub, message) =
            peers_handshake::Hub::begin(&prologue, own, *pinned.as_bytes(), [0x33; 32], [0x34; 64]);
        let first = step(relay, Duration::ZERO, Input::Bytes(&framed(&message)));
        assert_eq!(first.bytes.len(), HANDSHAKE_REPLY, "a handshake reply");
        Self {
            transport: hub
                .finish(&first.bytes[2..])
                .expect("a reply that decrypts"),
            first,
        }
    }

    /// Answers the dial of `hub` at time zero as a relay whose identity
    /// private key is `identity`, up to the end of the handshake and the
    /// hub monitor's Hello, which `first` holds.
    pub fn answer(hub: &mut HubEnd, identity: [u8; 32]) -> Self {
        Self::answering(hub, identity, &HELLO)
    }

    /// The same, for a hub monitor whose Hello record is `stated`.
    pub fn answering(hub: &mut HubEnd, identity: [u8; 32], stated: &[u8]) -> Self {
        let request = step(hub, Duration::ZERO, Input::Tick).bytes;
        let initiation = step(hub, Duration::ZERO, Input::Bytes(&REPLY)).bytes;
        assert_eq!(initiation.len(), INITIATION, "a handshake initiation");
        let prologue = [&request[..], &REPLY].concat();
        let answered = peers_handshake::answer(
            &prologue,
            identity,
            [0x44; 32],
            [0x45; 32],
            &initiation[2..],
        )
        .expect("an initiation that decrypts");
        let first = step(hub, Duration::ZERO, Input::Bytes(&framed(&answered.reply)));
        let mut stand_in = Self {
            transport: answered.transport,
            first,
        };
        let hello = stand_in.open(&stand_in.first.bytes.clone());
        assert_eq!(
            hello,
            [[&[0; 5][..], stated].concat()],
            "the hub monitor's Hello"
        );
        stand_in
    }

    /// Whether a relay whose identity private key is `identity` can read
    /// the handshake initiation `initiation`, length included, over
    /// `prologue`.
    pub fn can_read(initiation: &[u8], identity: [u8; 32], prologue: &[u8]) -> bool {
        peers_handshake::answer(prologue, identity, [0x44; 32], [0x45; 32], &initiation[2..])
            .is_some()
    }

    /// The next unit this end sends, holding `plaintext` whatever it is.
    pub fn seal(&mut self, plaintext: &[u8]) -> Vec<u8> {
        framed(&self.transport.seal(plaintext))
    }

    /// The next unit this end sends: one fragment on `stream`.
    pub fn unit(&mut self, stream: u32, flags: u8, fragment: &[u8]) -> Vec<u8> {
        let mut plaintext = stream.to_be_bytes().to_vec();
        plaintext.push(flags);
        plaintext.extend(fragment);
        self.seal(&plaintext)
    }

    /// The units that carry `record` on `stream`, each fragment as long as
    /// a unit allows.
    pub fn fragmented(&mut self, stream: u32, record: &[u8]) -> Vec<u8> {
        let fragments: Vec<_> = record.chunks(16_363).collect();
        let last = fragments.len() - 1;
        let unit =
            |(at, fragment): (usize, &&[u8])| self.unit(stream, u8::from(at < last), fragment);
        fragments
            .iter()
            .enumerate()
            .map(unit)
            .collect::<Vec<_>>()
            .concat()
    }

    /// A whole record on stream 0 in one unit.
    pub fn record(&mut self, record: &[u8]) -> Vec<u8> {
        self.unit(0, 0, record)
    }

    /// The plaintext of every unit in `bytes`, which the real end sent.
    pub fn open(&mut self, bytes: &[u8]) -> Vec<Vec<u8>> {
        let open = |unit: Vec<u8>| {
            self.transport
                .open(&unit[2..])
                .expect("a unit that decrypts")
        };
        units(bytes).into_iter().map(open).collect()
    }
}
