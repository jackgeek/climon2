//! The pinned-key handshake at the Link layer (#494): hybrid Noise `IK` bound to
//! the opening exchange, then Hello each way. The expected bytes come from
//! the protocol pages and from climon2's frozen vectors
//! (`vectors/handshake_vectors.txt`), which an independent reference
//! computed (`vectors/handshake_reference.py`), not the crate under test.

mod samples;
mod support;
mod transcript;
mod wire;

use climon2_link::{
    End, Ended, HubEnd, Input, Link, Opening, PairingRun, Peer, Randomness, RelayEnd, Revisions,
    StaticKey, Time,
};
use std::collections::BTreeSet;
use std::time::Duration;
use support::pairing::{invited, uninvited};
use support::{Harness, Seeded};
use wire::{
    Counted, HANDSHAKE_REPLY, INITIATION, OnPath, REPLY, REQUEST, SECOND, StandIn, Way, frozen,
    frozen_draws, hello, hub_end, hub_key, paired, relay_end, relay_key, revision_1, step,
};

/// SEC-08: a link connection run with the frozen vector's keys and
/// randomness puts exactly the vector's bytes on the wire, so changing the
/// handshake code, or replacing or upgrading a cryptographic crate, cannot
/// change them unnoticed. The prologue is the opening transcript, so the
/// vector also freezes how the opening exchange is bound into the
/// handshake. Each end draws twice, in the vector's order: 32 then 64 bytes
/// for the hub monitor, 32 then 32 for the relay.
#[test]
fn sec_08_a_link_connection_gives_climon2s_frozen_bytes() {
    let vector = frozen("connection");
    let (mut hub, mut relay) = paired();
    let mut hub_randomness = Counted::new(frozen_draws("hub"));
    let mut relay_randomness = Counted::new(frozen_draws("relay"));
    let now = Time::since_start(Duration::ZERO);
    let mut hub_step = |input| hub.step(now, input, &mut hub_randomness);
    let mut relay_step = |input| relay.step(now, input, &mut relay_randomness);

    assert_eq!(hub_key().public().as_bytes()[..], vector["hub_public"]);
    assert_eq!(relay_key().public().as_bytes()[..], vector["relay_public"]);
    assert_eq!(
        (&REQUEST[..], &REPLY[..]),
        (&vector["request"][..], &vector["reply"][..])
    );
    assert_eq!(hub_step(Input::Tick).bytes, REQUEST);
    relay_step(Input::Tick);
    assert_eq!(relay_step(Input::Bytes(&REQUEST)).bytes, REPLY);
    let initiation = hub_step(Input::Bytes(&REPLY)).bytes;
    assert_eq!(initiation, vector["initiation"]);
    let reply = relay_step(Input::Bytes(&initiation)).bytes;
    assert_eq!(reply, vector["handshake_reply"]);
    let hub_hello = hub_step(Input::Bytes(&reply)).bytes;
    assert_eq!(hub_hello, vector["hub_hello"]);
    let relay_hello = relay_step(Input::Bytes(&hub_hello)).bytes;
    assert_eq!(relay_hello, vector["relay_hello"]);
    let last = hub_step(Input::Bytes(&relay_hello));
    assert!(last.bytes.is_empty() && !last.close);

    assert_eq!(
        hub.link(),
        &Link::Established(Peer {
            key: relay_key().public(),
            hello: wire::relay_hello(),
            shared: BTreeSet::new(),
        })
    );
    assert_eq!(
        relay.link(),
        &Link::Established(Peer {
            key: hub_key().public(),
            hello: hello(),
            shared: BTreeSet::new(),
        })
    );
    assert_eq!(hub_randomness.draws, [32, 64]);
    assert_eq!(relay_randomness.draws, [32, 32]);
}

/// SEC-08, frozen vector 3: every part of this initiation decrypts, but its
/// ML-KEM encapsulation key fails the check FIPS 203 requires. The relay
/// ends the connection with no reply, as for an initiation that does not
/// decrypt, and has made both its draws.
#[test]
fn sec_08_a_bad_encapsulation_key_ends_the_connection_with_no_reply() {
    let vector = frozen("bad encapsulation key");
    let (_, mut relay) = paired();
    let mut randomness = Counted::new(frozen_draws("relay"));
    let now = Time::since_start(Duration::ZERO);
    let mut step = |input| relay.step(now, input, &mut randomness);
    step(Input::Tick);
    assert_eq!(step(Input::Bytes(&REQUEST)).bytes, REPLY);
    assert_eq!(vector["initiation"].len(), INITIATION);
    let output = step(Input::Bytes(&vector["initiation"]));
    assert!(output.bytes.is_empty() && output.close);
    assert_eq!(relay.link(), &Link::Ended(Ended::Failed));
    assert_eq!(randomness.draws, [32, 32]);
}

/// SEC-08, frozen vector 4: this reply's ML-KEM ciphertext was altered
/// before the relay encrypted it, so that part decrypts. The hub monitor
/// decapsulates another secret, the payload's tag fails and the dial fails:
/// the ML-KEM secret entered the key.
#[test]
fn sec_08_an_altered_ciphertext_fails_the_dial_on_the_payloads_tag() {
    let connection = frozen("connection");
    let vector = frozen("altered ciphertext");
    let (mut hub, _) = paired();
    let mut randomness = frozen_draws("hub");
    let now = Time::since_start(Duration::ZERO);
    let mut step = |input| hub.step(now, input, &mut randomness);
    step(Input::Tick);
    assert_eq!(step(Input::Bytes(&REPLY)).bytes, connection["initiation"]);
    assert_eq!(vector["handshake_reply"].len(), HANDSHAKE_REPLY);
    // Only the ciphertext's part and the payload's tag differ from the
    // reply the hub monitor accepts.
    let good = &connection["handshake_reply"];
    assert_eq!(vector["handshake_reply"][..34], good[..34]);
    assert_ne!(vector["handshake_reply"][34..], good[34..]);
    let output = step(Input::Bytes(&vector["handshake_reply"]));
    assert!(output.bytes.is_empty() && output.close);
    assert_eq!(hub.link(), &Link::Ended(Ended::Failed));
}

/// REV-07: the handshake transcript is this frozen vector, and every
/// refusal transcript and the short link start with its handshake, so
/// their handshake bytes were computed by the independent reference.
#[test]
fn rev_07_the_link_transcripts_hold_the_frozen_handshake() {
    let vector = frozen("connection");
    let from_hub = [&REQUEST[..], &vector["initiation"], &vector["hub_hello"]].concat();
    let from_relay = [&REPLY[..], &vector["handshake_reply"]].concat();
    let handshake = transcript::load(1, "handshake");
    assert_eq!(handshake.sent_by(transcript::Side::Hub), from_hub);
    let relay_hello = [&from_relay[..], &vector["relay_hello"]].concat();
    assert_eq!(handshake.sent_by(transcript::Side::Relay), relay_hello);
    let names = [
        "refusal-not-paired",
        "refusal-on-hold",
        "refusal-busy",
        "refusal-replaced",
        "refusal-full",
        "link",
    ];
    for name in names {
        let transcript = transcript::load(1, name);
        let hub = transcript.sent_by(transcript::Side::Hub);
        let relay = transcript.sent_by(transcript::Side::Relay);
        assert_eq!(hub[..from_hub.len()], from_hub, "{name}");
        assert_eq!(relay[..from_relay.len()], from_relay, "{name}");
    }
}

/// The two ends of one remembered pairing, joined through an on-path proxy
/// that changes nothing until a test gives it an edit, and linked.
fn linked() -> Harness<HubEnd, OnPath<RelayEnd>> {
    let (hub, relay) = paired();
    let mut harness = Harness::new(hub, OnPath::new(relay));
    harness.run();
    assert!(matches!(harness.hub.link(), Link::Established(_)));
    assert!(matches!(harness.relay.end.link(), Link::Established(_)));
    harness
}

/// The handshake messages have the layouts of the handshake pages: a
/// length of 1296 and of 1152, then that many bytes. The Hello that follows is
/// one unit: the Hello page's 43-byte example behind the 5 bytes of stream
/// and flags, and a 16-byte tag.
#[test]
fn the_handshake_messages_have_the_published_layout() {
    let harness = linked();

    let from_hub = &harness.sent_by_hub()[REQUEST.len()..];
    assert_eq!(from_hub[..2], 1296u16.to_be_bytes());
    assert_eq!(from_hub.len(), INITIATION + 2 + 5 + 43 + 16);
    assert_eq!(from_hub[INITIATION..INITIATION + 2], [0x00, 0x40]);
    let from_relay = &harness.sent_by_relay()[REPLY.len()..];
    assert_eq!(from_relay[..2], 1152u16.to_be_bytes());
    assert_eq!(
        from_relay[HANDSHAKE_REPLY..HANDSHAKE_REPLY + 2],
        [0x00, 0x40]
    );
    assert!(!harness.hub_closed() && !harness.relay_closed());
}

/// Every run of the 16 bytes in `bytes`.
fn windows(bytes: &[u8]) -> Vec<&[u8]> {
    bytes.windows(16).collect()
}

/// SEC-01: two connections of the same remembered pairing each draw a
/// fresh ephemeral key from the caller's randomness, so they share no
/// session key and no ciphertext, even of the same Hello.
#[test]
fn sec_01_each_connection_uses_fresh_ephemeral_keys() {
    let connection = |hub_seed: u64, relay_seed: u64| {
        let (hub, relay) = paired();
        let mut harness = Harness::with_seeds(hub, relay, hub_seed, relay_seed);
        harness.run();
        assert!(matches!(harness.hub.link(), Link::Established(_)));
        assert!(matches!(harness.relay.link(), Link::Established(_)));
        let mut drawn = [0; 32];
        Seeded::new(hub_seed).fill(&mut drawn);
        let ephemeral = StaticKey::from_private(drawn).public();
        let sent = harness.sent_by_hub()[REQUEST.len()..].to_vec();
        assert_eq!(sent[2..34], ephemeral.as_bytes()[..], "drawn, not made up");
        let received = harness.sent_by_relay()[REPLY.len()..].to_vec();
        [sent, received].concat()
    };
    let first = connection(1, 2);
    let second = connection(3, 4);

    let shared: Vec<_> = windows(&first)
        .into_iter()
        .filter(|window| windows(&second).contains(window))
        .collect();
    assert!(shared.is_empty(), "shared ciphertext: {shared:02x?}");
}

/// SEC-01: each end of an established link knows the other by the static
/// key it pinned, and records cross both ways on any stream.
#[test]
fn sec_01_an_established_link_carries_records_both_ways() {
    let mut harness = linked();

    let open = samples::from_hub(1, samples::open_stream());
    harness.hub.send(&open).expect("sent");
    harness.run();
    assert_eq!(harness.relay.end.records(), [open]);

    let snapshot = samples::advertise(climon2_link::Advertisement::SnapshotComplete);
    let opened = samples::from_relay(1, samples::stream_opened());
    harness.relay.end.send(&snapshot).expect("sent");
    harness.relay.end.send(&opened).expect("sent");
    harness.run();
    assert_eq!(harness.hub.records(), [snapshot, opened]);
    assert!(harness.relay.end.records().is_empty(), "taken once");
    assert!(harness.hub.records().is_empty(), "taken once");
}

/// A link connection survives a byte stream that hands its bytes over one
/// at a time: no handshake message or unit depends on arriving whole.
#[test]
fn a_link_is_established_one_byte_at_a_time() {
    let (hub, relay) = paired();
    let mut harness = Harness::new(hub, relay);
    harness.fragment(1);
    harness.run();

    assert!(matches!(harness.hub.link(), Link::Established(_)));
    assert!(matches!(harness.relay.link(), Link::Established(_)));
}

fn revisions(list: &[u16]) -> Revisions {
    Revisions::new(list).expect("a valid revision list")
}

/// REV-03: the proxy edits a revision list so that each end still accepts
/// the opening exchange it saw. The two transcripts then differ, the relay
/// cannot decrypt the handshake initiation, and it closes without a byte;
/// the hub monitor's dial fails. Neither end tries another revision.
#[test]
fn rev_03_an_edited_revision_list_fails_the_key_exchange() {
    // The hub monitor supports revision 1 and the relay 1 and 2. The proxy
    // adds revision 3 to the request, or revision 3 to the reply.
    let add_to_request = |way: Way, mut bytes: Vec<u8>| {
        if way == Way::ToRelay && bytes.len() == REQUEST.len() {
            bytes[9] = 2;
            bytes[12..14].copy_from_slice(&[0x00, 0x03]);
        }
        bytes
    };
    let add_to_reply = |way: Way, mut bytes: Vec<u8>| {
        if way == Way::ToHub && bytes.len() == REPLY.len() {
            bytes[3] = 3;
            bytes[8..10].copy_from_slice(&[0x00, 0x03]);
        }
        bytes
    };
    let edits: [(&str, wire::Edit); 2] = [
        ("request", Box::new(add_to_request)),
        ("reply", Box::new(add_to_reply)),
    ];
    for (edited, edit) in edits {
        let relay = RelayEnd::new(revisions(&[1, 2]), uninvited()).linking(
            relay_key(),
            vec![hub_key().public()],
            wire::relay_hello(),
        );
        let mut on_path = OnPath::new(relay);
        on_path.edit = edit;
        let mut harness = Harness::new(hub_end(hub_key(), relay_key().public()), on_path);
        harness.run();

        let opened = |opening: &Opening| matches!(opening, Opening::Opened(o) if o.revision == 1);
        assert!(opened(harness.hub.opening()), "{edited}");
        assert!(opened(harness.relay.end.opening()), "{edited}");
        assert_eq!(
            harness.relay.end.link(),
            &Link::Ended(Ended::Failed),
            "{edited}"
        );
        assert_eq!(harness.hub.link(), &Link::Ended(Ended::Failed), "{edited}");
        assert_eq!(harness.sent_by_relay().len(), REPLY.len(), "{edited}");
        assert_eq!(
            harness.sent_by_hub().len(),
            REQUEST.len() + INITIATION,
            "{edited}"
        );
        assert!(harness.relay_closed() && harness.hub_closed(), "{edited}");
    }
}

/// The control: the same ends, with no edit, link.
#[test]
fn ends_with_different_revision_lists_link_on_the_highest_shared() {
    let relay = RelayEnd::new(revisions(&[1, 2]), uninvited()).linking(
        relay_key(),
        vec![hub_key().public()],
        wire::relay_hello(),
    );
    let mut harness = Harness::new(hub_end(hub_key(), relay_key().public()), relay);
    harness.run();

    assert!(matches!(harness.hub.link(), Link::Established(_)));
    assert!(matches!(harness.relay.link(), Link::Established(_)));
}

/// A hub monitor that holds no keys runs the opening exchange alone: it has
/// no link, and nothing can be sent on one.
#[test]
fn an_end_without_keys_has_no_link() {
    let mut hub = HubEnd::new(climon2_link::Purpose::Link, revision_1());
    let mut relay = RelayEnd::new(revision_1(), uninvited());

    assert_eq!(hub.link(), &Link::Pending);
    assert_eq!(relay.link(), &Link::Pending);
    let refused = Err(climon2_link::Refused::NotLinked);
    let snapshot = samples::advertise(climon2_link::Advertisement::SnapshotComplete);
    assert_eq!(
        hub.send(&samples::from_hub(1, samples::open_stream())),
        refused
    );
    assert_eq!(relay.send(&snapshot), refused);
    assert_eq!(hub.close(climon2_link::HubClose::Stopped), refused);
    assert_eq!(relay.close(climon2_link::RelayClose::Stopping), refused);
    assert!(hub.records().is_empty() && relay.records().is_empty());

    step(&mut hub, Duration::ZERO, Input::Tick);
    let output = step(&mut hub, Duration::ZERO, Input::Bytes(&REPLY));
    assert!(output.bytes.is_empty() && !output.close);
}

/// A static key shows its public half when debugged, never its private
/// half.
#[test]
fn a_static_key_never_shows_its_private_key() {
    let shown = format!("{:?}", hub_key());

    assert!(
        shown.contains(&format!("{:?}", hub_key().public())),
        "{shown}"
    );
    assert!(!shown.contains("17, 17"), "{shown}");
}

/// A handshake message whose length is not the published one ends the
/// connection with no reply as soon as the length arrives, and so do bytes
/// behind a whole handshake message, which nothing sends before it is
/// answered.
#[test]
fn a_handshake_message_of_another_length_ends_the_connection_at_once() {
    let initiation = {
        let mut hub = hub_end(hub_key(), relay_key().public());
        step(&mut hub, Duration::ZERO, Input::Tick);
        step(&mut hub, Duration::ZERO, Input::Bytes(&REPLY)).bytes
    };
    let crowded = [&initiation[..], &[0]].concat();
    for (what, bytes) in [
        ("length 97", &[0x00, 0x61][..]),
        ("a byte behind", &crowded),
    ] {
        let mut relay = relay_end(relay_key(), &[hub_key().public()]);
        step(&mut relay, Duration::ZERO, Input::Tick);
        step(&mut relay, Duration::ZERO, Input::Bytes(&REQUEST));
        let output = step(&mut relay, SECOND, Input::Bytes(bytes));
        assert!(output.close && output.bytes.is_empty(), "{what}");
        assert_eq!(relay.link(), &Link::Ended(Ended::Failed), "{what}");
    }

    let mut hub = hub_end(hub_key(), relay_key().public());
    step(&mut hub, Duration::ZERO, Input::Tick);
    step(&mut hub, Duration::ZERO, Input::Bytes(&REPLY));
    let output = step(&mut hub, SECOND, Input::Bytes(&[0x00, 0x2f]));
    assert!(output.close && output.bytes.is_empty());
    assert_eq!(hub.link(), &Link::Ended(Ended::Failed));
}

/// A Hello that arrives at the very moment of the deadline is in time, at
/// either end. Once the link is established the deadline named is the next
/// keepalive's, 5 seconds after the end last sent: the relay sent its
/// Hello now, and the hub monitor, silent since its own Hello, sends a
/// keepalive now.
#[test]
fn a_hello_at_the_deadline_is_in_time() {
    let keepalive_due = Some(Time::since_start(35 * SECOND));
    let mut relay = relay_end(relay_key(), &[hub_key().public()]);
    let mut stand_in = StandIn::dial(&mut relay, [0x11; 32], relay_key().public());
    let hello = stand_in.record(&wire::HELLO);
    let output = step(&mut relay, 30 * SECOND, Input::Bytes(&hello));
    assert!(!output.close);
    assert_eq!(output.deadline, keepalive_due);
    assert!(matches!(relay.link(), Link::Established(_)));

    let mut hub = hub_end(hub_key(), relay_key().public());
    let mut stand_in = StandIn::answer(&mut hub, [0x22; 32]);
    let hello = stand_in.record(&wire::relay_hello_record());
    let output = step(&mut hub, 30 * SECOND, Input::Bytes(&hello));
    assert!(!output.close);
    assert_eq!(output.deadline, keepalive_due);
    assert_eq!(stand_in.open(&output.bytes), [[0; 5]], "a keepalive");
    assert!(matches!(hub.link(), Link::Established(_)));
}

/// The relay's 30 seconds run from accepting the connection, not from the
/// opening request.
#[test]
fn the_relays_deadline_runs_from_accepting() {
    let mut relay = relay_end(relay_key(), &[hub_key().public()]);
    step(&mut relay, 4 * SECOND, Input::Tick);
    let output = step(&mut relay, 9 * SECOND, Input::Bytes(&REQUEST));

    assert_eq!(output.bytes, REPLY);
    assert_eq!(output.deadline, Some(Time::since_start(34 * SECOND)));
}

/// A hub monitor holding keys whose opening exchange fails has no link: it
/// closes and sends nothing more.
#[test]
fn a_failed_opening_fails_the_link() {
    let mut hub = hub_end(hub_key(), relay_key().public());
    step(&mut hub, Duration::ZERO, Input::Tick);
    let mut refusal = REPLY;
    refusal[0] = 2;
    refusal[2] = 0;
    refusal[5] = 2;
    let output = step(&mut hub, Duration::ZERO, Input::Bytes(&refusal));

    assert!(matches!(hub.opening(), Opening::Incompatible { .. }));
    assert!(output.close && output.bytes.is_empty());
    assert_eq!(hub.link(), &Link::Ended(Ended::Failed));

    let mut relay = relay_end(relay_key(), &[hub_key().public()]);
    let mut malformed = REQUEST;
    malformed[0] = b'C';
    let output = step(&mut relay, Duration::ZERO, Input::Bytes(&malformed));
    assert!(output.close && output.bytes.is_empty());
    assert_eq!(relay.link(), &Link::Ended(Ended::Failed));
}

/// A relay holding keys that a hub monitor reaches to pair starts no
/// handshake: the connection carries a pairing run, which reads a handshake
/// initiation as a malformed share.
#[test]
fn a_relay_reached_to_pair_starts_no_handshake() {
    let mut relay = RelayEnd::new(revision_1(), invited().0).linking(
        relay_key(),
        vec![hub_key().public()],
        wire::relay_hello(),
    );
    let mut request = REQUEST;
    request[8] = 0x01;
    let output = step(&mut relay, Duration::ZERO, Input::Bytes(&request));
    assert_eq!(output.bytes, REPLY);
    assert_eq!(relay.pairing(), &PairingRun::Pending);

    let mut hub = hub_end(hub_key(), relay_key().public());
    step(&mut hub, Duration::ZERO, Input::Tick);
    let initiation = step(&mut hub, Duration::ZERO, Input::Bytes(&REPLY)).bytes;
    let output = step(&mut relay, SECOND, Input::Bytes(&initiation));
    assert!(output.bytes.is_empty(), "no handshake reply");
    assert!(output.close);
    assert_eq!(relay.link(), &Link::Pending);
    assert_eq!(relay.pairing(), &PairingRun::Failed { counted: false });
}

/// What one link run with these Hellos shows: what each end learnt of the
/// other's release, whether the link is up at both ends, and the records
/// each end received. The release and the suggested name travel only
/// inside the encrypted link: neither release's bytes, nor either name's
/// (SEL-08), cross the wire in the clear.
fn run_with_releases(hub_release: &str, relay_release: &str) -> (String, String, Vec<String>) {
    let hub_hello = climon2_link::Hello::new(hub_release, "atlas", 1_048_576).unwrap();
    let relay_hello = climon2_link::Hello::new(relay_release, "forge", 16_384).unwrap();
    let hub = HubEnd::dialling(revision_1(), hub_key(), relay_key().public(), hub_hello);
    let relay = RelayEnd::new(revision_1(), uninvited()).linking(
        relay_key(),
        vec![hub_key().public()],
        relay_hello,
    );
    let mut harness = Harness::new(hub, relay);
    harness.run();
    let open = samples::from_hub(1, samples::open_stream());
    harness.hub.send(&open).expect("sent");
    let snapshot = samples::advertise(climon2_link::Advertisement::SnapshotComplete);
    harness.relay.send(&snapshot).expect("sent");
    harness.run();
    for (sent, release) in [
        (harness.sent_by_hub(), hub_release),
        (harness.sent_by_relay(), relay_release),
        (harness.sent_by_hub(), "atlas"),
        (harness.sent_by_relay(), "forge"),
    ] {
        let clear = sent.windows(release.len()).any(|w| w == release.as_bytes());
        assert!(!clear, "{release:?} crossed in the clear");
    }
    let up = !harness.hub_closed() && !harness.relay_closed();
    let heard = vec![
        format!("{:?}", harness.relay.records()),
        format!("{:?}", harness.hub.records()),
        format!("up {up}"),
    ];
    (
        release(harness.relay.link()),
        release(harness.hub.link()),
        heard,
    )
}

/// The release the other end stated in its Hello, once linked.
fn release<O: std::fmt::Debug, T: std::fmt::Debug>(link: &Link<O, T>) -> String {
    match link {
        Link::Established(Peer { hello, .. }) => hello.release().to_owned(),
        other => panic!("not linked: {other:?}"),
    }
}

/// REV-05 (V14): stand-ins on either end that report an older, a newer and
/// a malformed release version link exactly as two ends of one release
/// do. Each end learns the other's release verbatim, from its Hello and
/// nowhere else, and nothing else differs between the runs.
#[test]
fn rev_05_no_behaviour_depends_on_the_other_ends_release() {
    let baseline = run_with_releases("2.4.0", "2.4.0");
    assert_eq!(baseline.0, "2.4.0");
    for reported in [
        "0.0.1",
        "99.12.7",
        "not-a-version",
        "2.4\u{1b}[2J",
        "v?.?.?-\u{1f6a7}",
    ] {
        let (heard_by_relay, _, stand_in_hub) = run_with_releases(reported, "2.4.0");
        assert_eq!(heard_by_relay, reported);
        assert_eq!(stand_in_hub, baseline.2, "a hub monitor of {reported:?}");
        let (_, heard_by_hub, stand_in_relay) = run_with_releases("2.4.0", reported);
        assert_eq!(heard_by_hub, reported);
        assert_eq!(stand_in_relay, baseline.2, "a relay of {reported:?}");
    }
}
