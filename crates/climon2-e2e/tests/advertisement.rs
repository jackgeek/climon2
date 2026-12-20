//! #1626 (spec #488): the Pair layer of ADV-02. A packaged relay, with a
//! real session daemon behind it, advertises its session to a reading
//! stand-in hub monitor, paired as a packaged hub monitor pairs, over
//! loopback. The stand-in is the link code's own hub end on a clock that
//! stands still: it only reads the advertisement, so no timer of the link
//! comes due. The Session record's layout is `climon2-link`'s to prove, and
//! what the relay puts in it `climon2-relay`'s `advertise`; here the
//! packaged relay shows the same over a real connection.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_link::{
    Advertisement, Carrier, Hello, HubClose, HubEnd, Next, PublicKey, Randomness, RelayRecord,
    Revisions, Session, StaticKey, Time, drive,
};
use climon2_test_term::give_up;
use serde_json::Value;
use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
    sync::mpsc,
    thread,
    time::Duration,
};
use support::{
    Package,
    pair::{RelayHome, links_file, pair},
};

/// A link's byte stream on a clock that stands still at its start.
struct Still(TcpStream);

impl Carrier for Still {
    fn now(&mut self) -> Time {
        Time::since_start(Duration::ZERO)
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.write_all(bytes)
    }

    /// Waits for bytes however long they take: on a clock that stands
    /// still, no deadline of the link comes due.
    fn receive(&mut self, buffer: &mut [u8], _wait: Option<Duration>) -> io::Result<usize> {
        self.0.read(buffer)
    }
}

/// Bytes that are not random, which is all a stand-in reading an
/// advertisement needs.
struct Counting(u8);

impl Randomness for Counting {
    fn fill(&mut self, bytes: &mut [u8]) {
        for byte in bytes {
            self.0 = self.0.wrapping_add(1);
            *byte = self.0;
        }
    }
}

/// 64 hexadecimal digits as 32 bytes.
fn key(hex: &Value) -> [u8; 32] {
    let hex = hex.as_str().unwrap();
    let mut key = [0; 32];
    for (at, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * at..2 * at + 2], 16).unwrap();
    }
    key
}

/// Links with the relay at `relay` as `hub`'s hub monitor, with the keys
/// its pairing stored, and gives every session the relay advertises up to
/// Snapshot complete; then closes the link as disconnected.
fn snapshot(relay: SocketAddr, hub: &Package) -> Vec<Session> {
    let file = links_file(hub, "relays.json").unwrap();
    let record = &file["relays"][0];
    let own = StaticKey::from_private(key(&record["private_key"]));
    let relay_key = PublicKey::from_bytes(key(&record["relay_public_key"]));
    let hello = Hello::new("9.9.9", "stand-in", 1_048_576).unwrap();
    let mut end = HubEnd::dialling(Revisions::published(), own, relay_key, hello);
    let (sent, read) = mpsc::channel();
    thread::spawn(move || {
        let mut advertised = Vec::new();
        let between = |end: &mut HubEnd| {
            for record in end.records() {
                match record {
                    RelayRecord::Advertisement(Advertisement::Session(listed)) => {
                        advertised.push(listed);
                    }
                    RelayRecord::Advertisement(Advertisement::SnapshotComplete) => {
                        end.close(HubClose::Disconnected).unwrap();
                        return Ok(Next::Step);
                    }
                    _ => {}
                }
            }
            Ok(Next::Wait)
        };
        let mut wire = Still(TcpStream::connect(relay).unwrap());
        drive(&mut end, &mut wire, &mut Counting(0), between).unwrap();
        let _ = sent.send(advertised);
    });
    give_up::wait_for("the relay's snapshot", || read.try_recv().ok())
}

/// ADV-02 at the Pair layer (A): a stand-in hub monitor paired with a
/// packaged relay reads its advertisement. Each Session record carries the
/// session id, the command, arguments and working directory as the session
/// was started, its depth, creation time and release. The session's socket
/// path, its daemon's process id and start time appear in none of its
/// fields.
#[test]
fn adv_02_each_advertised_session_carries_what_it_ran_and_nothing_private() {
    let mut relay = RelayHome::start();
    let hub = Package::new();
    pair(&hub, &mut relay);
    let advertised = snapshot(relay.listen(), &hub);
    let [session] = &advertised[..] else {
        panic!("{} sessions", advertised.len());
    };
    let metadata = relay.package.metadata();
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    assert_eq!(session.id, metadata.session_id.bytes());
    assert_eq!(
        session.id,
        relay
            .session()
            .parse::<climon2_core::SessionId>()
            .unwrap()
            .bytes()
    );
    assert_eq!(session.depth, 1);
    assert_eq!(session.release, env!("CARGO_PKG_VERSION"));
    assert_eq!(text(&session.command), "/bin/bash");
    let arguments: Vec<_> = session.arguments.iter().map(|a| text(a)).collect();
    assert_eq!(arguments, metadata.args);
    assert_eq!(arguments[0], "-c");
    assert!(arguments[1].starts_with("until "), "{arguments:?}");
    assert_eq!(text(&session.working_directory), metadata.cwd.as_str());
    let fields = [
        text(&session.command),
        arguments.join(" "),
        text(&session.working_directory),
        text(&session.created_at),
        session.release.clone(),
    ]
    .join("\n");
    let socket = metadata.socket_path.as_str();
    let socket_name = socket.rsplit('/').next().unwrap().to_owned();
    assert!(!fields.contains(&socket_name), "{socket_name}: {fields}");
    // The process id and start time are numbers: they must not be any
    // whole number in the fields.
    let numbers: Vec<&str> = fields
        .split(|character: char| !character.is_ascii_digit())
        .filter(|number| !number.is_empty())
        .collect();
    for private in [
        metadata.daemon_pid.to_string(),
        metadata.daemon_start_time.to_string(),
    ] {
        assert!(!numbers.contains(&private.as_str()), "{private}: {fields}");
    }
    relay.stop();
    hub.assert_clean();
}
