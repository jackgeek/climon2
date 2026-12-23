//! #1626 (spec #488): the Pair layer of ADV-02. A packaged relay, with a
//! real session daemon behind it, advertises its session to a reading
//! stand-in hub monitor, paired as a packaged hub monitor pairs, over
//! loopback. The stand-in ([`reader`]) is the link code's own hub end on the
//! relay's clock, which stands still in a test build (#1883). The Session record's layout is `climon2-link`'s to prove, and
//! what the relay puts in it `climon2-relay`'s `advertise`; here the
//! packaged relay shows the same over a real connection.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_link_peers::reader;
use serde_json::Value;
use support::{
    Package,
    pair::{StillLinks, links_file, pair},
};

/// 64 hexadecimal digits as 32 bytes.
fn key(hex: &Value) -> [u8; 32] {
    let hex = hex.as_str().unwrap();
    let mut key = [0; 32];
    for (at, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * at..2 * at + 2], 16).unwrap();
    }
    key
}

/// The keys `hub` holds for the one relay it remembers: its own private
/// key and the relay's public key.
fn keys(hub: &Package) -> ([u8; 32], [u8; 32]) {
    let file = links_file(hub, "relays.json").unwrap();
    let record = &file["relays"][0];
    (
        key(&record["private_key"]),
        key(&record["relay_public_key"]),
    )
}

/// ADV-02 at the Pair layer (A): a stand-in hub monitor paired with a
/// packaged relay reads its advertisement. Each Session record carries the
/// session id, the command, arguments and working directory as the session
/// was started, its depth, creation time and release. The session's socket
/// path, its daemon's process id and start time appear in none of its
/// fields.
#[test]
fn adv_02_each_advertised_session_carries_what_it_ran_and_nothing_private() {
    let hub = Package::new();
    let still = StillLinks::new(&hub);
    let mut relay = still.relay();
    pair(&hub, &mut relay);
    let advertised = reader::snapshot(relay.listen(), keys(&hub), relay.link_clock());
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
